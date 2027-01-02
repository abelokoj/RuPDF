//! Logical structure tree editing and heuristic auto-tagging for untagged PDFs
//! (ISO 32000-2, clauses 14.6 to 14.8; `PDF/UA`).
//!
//! - [`TagEditor`] loads an existing `/StructTreeRoot` (or initializes a new `Document` root),
//!   exposes safe tree manipulation (`set_role`, `set_alt_text`, `set_actual_text`, `set_lang`,
//!   `add_child`, `remove_node`, `reorder_children`), and commits valid `/StructTreeRoot`,
//!   `/RoleMap`, `/ParentTree`, and `/MarkInfo << /Marked true >>` structures back into a [`File`].
//! - [`auto_tag_pdf`] inspects page content operators (text sizes, vertical gaps, bullet prefixes,
//!   images, and vector artwork) to wrap untagged page content in marked-content sequences
//!   (`BDC`/`EMC` with `/MCID`) and construct a logical structure tree (`Document` ->
//!   `H1`/`H2`/`H3`/`P`/`L`/`LI`/`Figure`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use rupdf_codec::encode_flate;
use rupdf_core::{Matrix, Point, Rect};
use rupdf_display::StructureRole;

use super::error::InteractiveError;
use super::read;
use crate::PdfDocument;
use crate::content::{
    Operation, OperationParser, PathPainting, Properties, TextItem, write_operations,
};
use crate::resource::LoaderOptions;
use crate::syntax::{
    Dict, Edit, File, Name, ObjRef, Object, Page, PdfString, Stream, decode_pdf_doc,
    read_name_tree, read_number_tree, write_name_tree, write_number_tree,
};
use crate::writer::{HeadingLevels, XmpPacket, heading_level};

/// Maximum structure elements visited when reading an existing `/StructTreeRoot`.
const MAX_TREE_NODES: usize = 100_000;

/// Maximum nesting depth when reading an existing `/StructTreeRoot`.
const MAX_TREE_DEPTH: usize = 256;

/// Compression level for rewritten page content streams.
const FLATE_LEVEL: u8 = 6;

/// Handle identifying a [`TagNode`] inside a [`TagEditor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TagNodeId(pub usize);

/// One ordered child item inside a structure element's `/K` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagChild {
    /// A child logical structure element.
    Elem(TagNodeId),
    /// A marked-content sequence (`/MCID`) on zero-based `page`.
    Mcid {
        /// Zero-based page index where this marked-content sequence resides.
        page: usize,
        /// Marked-content identifier (`/MCID`).
        mcid: i32,
    },
    /// An object reference (`/Type /OBJR`), such as a link annotation, form widget, or `XObject`.
    Objr {
        /// Indirect reference to the referenced PDF object (`/Obj`).
        obj: ObjRef,
        /// Optional zero-based page index (`/Pg`) on which the object appears.
        page: Option<usize>,
    },
}

/// One logical structure element inside [`TagEditor`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TagNode {
    /// Arena identifier of this node.
    pub id: TagNodeId,
    /// Structure type (`/S`), such as `"Document"`, `"H1"`, `"P"`, `"L"`, `"LI"`, or `"Figure"`.
    pub role: String,
    /// Optional human-readable title (`/T`).
    pub title: Option<String>,
    /// Optional alternate description (`/Alt`).
    pub alt: Option<String>,
    /// Optional replacement text (`/ActualText`).
    pub actual_text: Option<String>,
    /// Optional `BCP 47` language override (`/Lang`).
    pub lang: Option<String>,
    /// Zero-based page index (`/Pg`) associated with this element's marked content, if any.
    pub page_index: Option<usize>,
    /// Marked-content identifiers (`/MCID`) directly owned by this element.
    pub mcids: Vec<i64>,
    /// Ordered child structure elements.
    pub children: Vec<TagNodeId>,
    /// Authoritative ordered `/K` kids preserving interleaved elements, multi-page `MCR`s, and
    /// `/OBJR` references.
    pub kids: Vec<TagChild>,
}

/// Per-node PDF attributes preserved across [`TagEditor::load`] and [`TagEditor::commit`].
#[derive(Debug, Clone, Default)]
struct NodeExtras {
    attributes: Option<Object>,
    classes: Option<Object>,
    revision: Option<i64>,
    element_id: Option<PdfString>,
    namespace: Option<Object>,
    expansion: Option<String>,
}

#[derive(Debug, Clone)]
enum IdTreeTarget {
    Node(TagNodeId),
    Raw(Object),
}

#[derive(Debug, Clone)]
enum PreservedParentSlot {
    Node(TagNodeId),
    Raw(Object),
}

#[derive(Debug, Clone)]
enum PreservedParentEntry {
    NodeRef(TagNodeId),
    NodeArray(Vec<PreservedParentSlot>),
    Raw(Object),
}

/// Editable in-memory representation of a PDF document's `/StructTreeRoot`.
#[derive(Debug, Clone)]
pub struct TagEditor {
    nodes: Vec<Option<TagNode>>,
    parents: Vec<Option<TagNodeId>>,
    extras: Vec<NodeExtras>,
    root: TagNodeId,
    role_map: BTreeMap<String, String>,
    document_lang: Option<String>,
    id_tree: Vec<(PdfString, IdTreeTarget)>,
    class_map: Option<Object>,
    namespaces: Option<Object>,
    preserved_parent_tree: Vec<(i64, PreservedParentEntry)>,
}

impl TagEditor {
    /// Loads the existing `/StructTreeRoot` from `file`, or initializes an empty `Document` root
    /// when the file is untagged.
    #[must_use]
    pub fn load(file: &File) -> Self {
        let mut editor = Self::new_empty();
        let catalog = file.root();
        editor.document_lang = read::text(file, &catalog, "Lang");

        let struct_root_obj = file.get(&catalog, "StructTreeRoot");
        let Some(struct_root) = struct_root_obj.as_dict() else {
            return editor;
        };

        editor.class_map = struct_root.get("ClassMap").cloned();
        editor.namespaces = struct_root.get("Namespaces").cloned();

        if let Some(rm) = file.get(struct_root, "RoleMap").as_dict() {
            for (k, v) in rm.iter() {
                if let Some(target) = file.resolve(v).as_name() {
                    editor
                        .role_map
                        .insert(k.to_text().into_owned(), target.to_text().into_owned());
                }
            }
        }

        let mut page_obj_to_idx: HashMap<u32, usize> = HashMap::new();
        let mut page_struct_parents: HashSet<i64> = HashSet::new();
        for idx in 0..file.page_count() {
            if let Ok(page) = file.page(idx) {
                if let Some(id) = page.id() {
                    page_obj_to_idx.insert(id.number, idx);
                }
                if let Some(sp) = file.get(page.dict(), "StructParents").as_int() {
                    page_struct_parents.insert(sp);
                }
            }
        }

        let mut orig_ref_to_node: HashMap<u32, TagNodeId> = HashMap::new();
        if let Some(root_k) = struct_root.get("K") {
            let mut visited: HashSet<u32> = HashSet::new();
            let mut loaded_roots = Vec::new();
            load_k_entries(
                file,
                root_k,
                None,
                None,
                &page_obj_to_idx,
                &mut orig_ref_to_node,
                &mut visited,
                0,
                &mut editor,
                &mut loaded_roots,
            );

            if loaded_roots.len() == 1 {
                let single = loaded_roots[0];
                // Replace synthetic root with the single top-level structure element.
                editor.nodes[editor.root.0] = None;
                editor.parents[single.0] = None;
                editor.root = single;
            } else if !loaded_roots.is_empty() {
                for child in loaded_roots {
                    editor.parents[child.0] = Some(editor.root);
                    if let Some(root_node) = editor.nodes[editor.root.0].as_mut() {
                        root_node.children.push(child);
                        root_node.kids.push(TagChild::Elem(child));
                    }
                }
            }
        }

        if let Some(id_tree_obj) = struct_root.get("IDTree") {
            for (id_key, val) in read_name_tree(file, id_tree_obj) {
                let target = val
                    .as_reference()
                    .and_then(|r| orig_ref_to_node.get(&r.number).copied())
                    .map_or(IdTreeTarget::Raw(val), IdTreeTarget::Node);
                editor.id_tree.push((id_key, target));
            }
        }

        if let Some(pt_obj) = struct_root.get("ParentTree") {
            for (key, val) in read_number_tree(file, pt_obj) {
                let resolved = file.resolve(&val);
                if page_struct_parents.contains(&key) && resolved.as_array().is_some() {
                    // Page MCID arrays are rebuilt from `TagChild::Mcid` on commit.
                    continue;
                }
                let entry = if let Some(r) = val.as_reference() {
                    if let Some(&node_id) = orig_ref_to_node.get(&r.number) {
                        PreservedParentEntry::NodeRef(node_id)
                    } else if let Object::Array(arr) = resolved {
                        PreservedParentEntry::NodeArray(map_parent_array_slots(
                            &arr,
                            &orig_ref_to_node,
                        ))
                    } else {
                        PreservedParentEntry::Raw(val)
                    }
                } else if let Object::Array(arr) = val {
                    PreservedParentEntry::NodeArray(map_parent_array_slots(&arr, &orig_ref_to_node))
                } else {
                    PreservedParentEntry::Raw(val)
                };
                editor.preserved_parent_tree.push((key, entry));
            }
        }

        editor
    }

    /// Creates a new [`TagEditor`] containing a single empty `Document` root node.
    #[must_use]
    pub fn new_empty() -> Self {
        let root = TagNodeId(0);
        let root_node = TagNode {
            id: root,
            role: "Document".to_owned(),
            title: None,
            alt: None,
            actual_text: None,
            lang: None,
            page_index: None,
            mcids: Vec::new(),
            children: Vec::new(),
            kids: Vec::new(),
        };
        Self {
            nodes: vec![Some(root_node)],
            parents: vec![None],
            extras: vec![NodeExtras::default()],
            root,
            role_map: BTreeMap::new(),
            document_lang: None,
            id_tree: Vec::new(),
            class_map: None,
            namespaces: None,
            preserved_parent_tree: Vec::new(),
        }
    }

    /// Returns the identifier of the root structure element.
    #[must_use]
    pub const fn root(&self) -> TagNodeId {
        self.root
    }

    /// Returns a shared reference to the node identified by `id`, if present.
    #[must_use]
    pub fn node(&self, id: TagNodeId) -> Option<&TagNode> {
        self.nodes.get(id.0)?.as_ref()
    }

    /// Returns the custom role mapping table (`/RoleMap`).
    #[must_use]
    pub const fn role_map(&self) -> &BTreeMap<String, String> {
        &self.role_map
    }

    /// Adds or updates a `/RoleMap` entry mapping `custom_role` to `standard_role`.
    pub fn set_role_mapping(
        &mut self,
        custom_role: impl Into<String>,
        standard_role: impl Into<String>,
    ) {
        self.role_map
            .insert(custom_role.into(), standard_role.into());
    }

    /// Sets the document-level `/Catalog /Lang` tag written on [`Self::commit`].
    pub fn set_document_lang(&mut self, lang: Option<String>) {
        self.document_lang = lang;
    }

    /// Sets the structure type (`/S`) of `id`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` does not exist or `role` is empty.
    pub fn set_role(
        &mut self,
        id: TagNodeId,
        role: impl Into<String>,
    ) -> Result<(), InteractiveError> {
        let role = role.into();
        if role.trim().is_empty() {
            return Err(InteractiveError::InvalidData("tag role must not be empty"));
        }
        let node = self.node_mut(id)?;
        node.role = role;
        Ok(())
    }

    /// Sets or clears `/T` (title) on `id`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` does not exist.
    pub fn set_title(
        &mut self,
        id: TagNodeId,
        title: Option<String>,
    ) -> Result<(), InteractiveError> {
        self.node_mut(id)?.title = title;
        Ok(())
    }

    /// Sets or clears `/Alt` (alternate description) on `id`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` does not exist.
    pub fn set_alt_text(
        &mut self,
        id: TagNodeId,
        alt: Option<String>,
    ) -> Result<(), InteractiveError> {
        self.node_mut(id)?.alt = alt;
        Ok(())
    }

    /// Sets or clears `/ActualText` (replacement text) on `id`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` does not exist.
    pub fn set_actual_text(
        &mut self,
        id: TagNodeId,
        actual_text: Option<String>,
    ) -> Result<(), InteractiveError> {
        self.node_mut(id)?.actual_text = actual_text;
        Ok(())
    }

    /// Sets or clears `/Lang` (`BCP 47` language tag) on `id`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` does not exist.
    pub fn set_lang(
        &mut self,
        id: TagNodeId,
        lang: Option<String>,
    ) -> Result<(), InteractiveError> {
        self.node_mut(id)?.lang = lang;
        Ok(())
    }

    /// Sets the page index and marked-content IDs owned by `id`.
    ///
    /// Preserves any existing child elements and `/OBJR` items in [`TagNode::kids`], replacing
    /// only marked-content entries.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` does not exist.
    pub fn set_page_mcids(
        &mut self,
        id: TagNodeId,
        page_index: Option<usize>,
        mcids: Vec<i64>,
    ) -> Result<(), InteractiveError> {
        let node = self.node_mut(id)?;
        node.page_index = page_index;
        node.mcids = mcids.clone();
        node.kids
            .retain(|kid| !matches!(kid, TagChild::Mcid { .. }));
        if let Some(page) = page_index {
            for mcid in mcids {
                if let Ok(mcid_i32) = i32::try_from(mcid) {
                    node.kids.push(TagChild::Mcid {
                        page,
                        mcid: mcid_i32,
                    });
                }
            }
        }
        Ok(())
    }

    /// Appends a marked-content child (`/MCID`) on `page` to `parent`, preserving reading order
    /// across interleaved child elements, multi-page `MCR`s, and `/OBJR` items.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `parent` does not exist.
    pub fn add_mcid(
        &mut self,
        parent: TagNodeId,
        page: usize,
        mcid: i32,
    ) -> Result<(), InteractiveError> {
        let node = self.node_mut(parent)?;
        if node.page_index.is_none() {
            node.page_index = Some(page);
        }
        node.mcids.push(i64::from(mcid));
        node.kids.push(TagChild::Mcid { page, mcid });
        Ok(())
    }

    /// Appends an object reference (`/Type /OBJR`) child to `parent`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `parent` does not exist.
    pub fn add_objr(
        &mut self,
        parent: TagNodeId,
        obj: ObjRef,
        page: Option<usize>,
    ) -> Result<(), InteractiveError> {
        let node = self.node_mut(parent)?;
        node.kids.push(TagChild::Objr { obj, page });
        Ok(())
    }

    /// Appends a new child node with `role` under `parent` and returns its [`TagNodeId`].
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `parent` does not exist or `role` is empty.
    pub fn add_child(
        &mut self,
        parent: TagNodeId,
        role: impl Into<String>,
    ) -> Result<TagNodeId, InteractiveError> {
        let role = role.into();
        if role.trim().is_empty() {
            return Err(InteractiveError::InvalidData("tag role must not be empty"));
        }
        if self.node(parent).is_none() {
            return Err(InteractiveError::InvalidData("parent tag node not found"));
        }
        let id = self.alloc_node(role, Some(parent));
        if let Some(parent_node) = self.nodes[parent.0].as_mut() {
            parent_node.children.push(id);
            parent_node.kids.push(TagChild::Elem(id));
        }
        Ok(id)
    }

    /// Removes `id` and its entire subtree from the structure tree.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `id` is the root node or does not exist.
    pub fn remove_node(&mut self, id: TagNodeId) -> Result<(), InteractiveError> {
        if id == self.root {
            return Err(InteractiveError::InvalidData(
                "cannot remove the root structure element",
            ));
        }
        if self.node(id).is_none() {
            return Err(InteractiveError::InvalidData("tag node not found"));
        }
        if let Some(parent_id) = self.parents.get(id.0).copied().flatten()
            && let Some(parent) = self.nodes.get_mut(parent_id.0).and_then(Option::as_mut)
        {
            parent.children.retain(|&c| c != id);
            parent.kids.retain(|&k| k != TagChild::Elem(id));
        }
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(node) = self.nodes.get_mut(cur.0).and_then(Option::take) {
                self.parents[cur.0] = None;
                stack.extend(node.children);
            }
        }
        Ok(())
    }

    /// Reorders the direct element children of `parent` according to `new_order`, keeping any
    /// interleaved marked-content and `/OBJR` slots in their relative positions.
    ///
    /// `new_order` must be an exact permutation of `parent`'s current child list.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::InvalidData`] if `parent` does not exist or `new_order` is not
    /// an exact permutation of its children.
    pub fn reorder_children(
        &mut self,
        parent: TagNodeId,
        new_order: &[TagNodeId],
    ) -> Result<(), InteractiveError> {
        let node = self.node_mut(parent)?;
        if node.children.len() != new_order.len() {
            return Err(InteractiveError::InvalidData(
                "new_order length must match current children count",
            ));
        }
        let existing: HashSet<TagNodeId> = node.children.iter().copied().collect();
        let incoming: HashSet<TagNodeId> = new_order.iter().copied().collect();
        if existing != incoming {
            return Err(InteractiveError::InvalidData(
                "new_order must be an exact permutation of parent's children",
            ));
        }
        node.children = new_order.to_vec();
        let mut elem_iter = new_order.iter().copied();
        for kid in &mut node.kids {
            if matches!(kid, TagChild::Elem(_))
                && let Some(next_id) = elem_iter.next()
            {
                *kid = TagChild::Elem(next_id);
            }
        }
        Ok(())
    }

    /// Returns all live nodes in pre-order traversal along with their tree depth (root = 0).
    #[must_use]
    pub fn preorder(&self) -> Vec<(usize, &TagNode)> {
        let mut out = Vec::new();
        let mut stack = vec![(0_usize, self.root)];
        let mut seen = HashSet::new();
        while let Some((depth, id)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(node) = self.node(id) else {
                continue;
            };
            out.push((depth, node));
            for &child in node.children.iter().rev() {
                stack.push((depth + 1, child));
            }
        }
        out
    }

    /// Renumbers headings so that they start at `H1` and never skip a level.
    ///
    /// Returns the number of changed headings.
    pub fn normalize_headings(&mut self) -> usize {
        let mut levels = HeadingLevels::default();
        let changes: Vec<(TagNodeId, String)> = self
            .preorder()
            .into_iter()
            .filter_map(|(_, node)| {
                let level = heading_level(StructureRole::from_name(&node.role))?;
                let written = levels.next(level);
                (written != level).then(|| (node.id, format!("H{written}")))
            })
            .collect();
        let changed = changes.len();
        for (id, role) in changes {
            if let Ok(node) = self.node_mut(id) {
                node.role = role;
            }
        }
        changed
    }

    /// Formats the structure tree as an indented plain-text outline for inspection.
    #[must_use]
    pub fn dump_tree(&self) -> String {
        let mut out = String::new();
        for (depth, node) in self.preorder() {
            for _ in 0..depth {
                out.push_str("  ");
            }
            let _ = write!(out, "#{} <{}>", node.id.0, node.role);
            if let Some(pg) = node.page_index {
                let _ = write!(out, " page={}", pg + 1);
            }
            if !node.mcids.is_empty() {
                let _ = write!(out, " mcids={:?}", node.mcids);
            }
            if let Some(alt) = &node.alt {
                let _ = write!(out, " alt={alt:?}");
            }
            if let Some(actual) = &node.actual_text {
                let _ = write!(out, " actual={actual:?}");
            }
            if let Some(lang) = &node.lang {
                let _ = write!(out, " lang={lang:?}");
            }
            out.push('\n');
        }
        out
    }

    /// Writes this structure tree into `file` as `/StructTreeRoot`, `/RoleMap`, `/ParentTree`,
    /// per-page `/StructParents`, and `/MarkInfo << /Marked true >>`.
    ///
    /// # Errors
    ///
    /// Returns [`InteractiveError::Syntax`] if a referenced page is out of range or cannot be
    /// updated.
    pub fn commit(&self, file: &File) -> Result<File, InteractiveError> {
        let mut edit = Edit::new(file);
        let page_count = file.page_count();
        let mut page_refs: Vec<Option<ObjRef>> = Vec::with_capacity(page_count);
        for idx in 0..page_count {
            let page = file.page(idx)?;
            page_refs.push(page.id());
        }

        let order = self.preorder();
        let struct_root_ref = edit.allocate();

        let mut id_to_ref: HashMap<TagNodeId, ObjRef> = HashMap::with_capacity(order.len());
        for (_, node) in &order {
            id_to_ref.insert(node.id, edit.allocate());
        }

        // Map page_index -> (MCID -> ObjRef).
        let mut page_mcid_parents: BTreeMap<usize, BTreeMap<i64, ObjRef>> = BTreeMap::new();
        let mut auto_role_map = self.role_map.clone();

        for (_, node) in &order {
            let elem_ref = id_to_ref[&node.id];
            if StructureRole::from_name(&node.role).is_none()
                && !auto_role_map.contains_key(&node.role)
            {
                auto_role_map.insert(node.role.clone(), "Span".to_owned());
            }

            let parent_ref = self
                .parents
                .get(node.id.0)
                .copied()
                .flatten()
                .and_then(|pid| id_to_ref.get(&pid).copied())
                .unwrap_or(struct_root_ref);

            let mut dict = Dict::new();
            dict.set("Type", Object::name("StructElem"));
            dict.set("S", Object::name(&node.role));
            dict.set("P", parent_ref);

            let node_page_ref = node
                .page_index
                .and_then(|pg| page_refs.get(pg).copied().flatten());
            if let Some(pg_ref) = node_page_ref {
                dict.set("Pg", pg_ref);
            }
            if let Some(title) = &node.title {
                dict.set("T", PdfString::from_text(title));
            }
            if let Some(alt) = &node.alt {
                dict.set("Alt", PdfString::from_text(alt));
            }
            if let Some(actual) = &node.actual_text {
                dict.set("ActualText", PdfString::from_text(actual));
            }
            if let Some(lang) = &node.lang {
                dict.set("Lang", PdfString::from_text(lang));
            }
            if let Some(extras) = self.extras.get(node.id.0) {
                if let Some(attr) = &extras.attributes {
                    dict.set("A", attr.clone());
                }
                if let Some(classes) = &extras.classes {
                    dict.set("C", classes.clone());
                }
                if let Some(rev) = extras.revision {
                    dict.set("R", rev);
                }
                if let Some(elem_id) = &extras.element_id {
                    dict.set("ID", elem_id.clone());
                }
                if let Some(ns) = &extras.namespace {
                    dict.set("NS", ns.clone());
                }
                if let Some(exp) = &extras.expansion {
                    dict.set("E", PdfString::from_text(exp));
                }
            }

            let mut kids: Vec<Object> = Vec::with_capacity(node.kids.len());
            for &kid in &node.kids {
                match kid {
                    TagChild::Elem(child_id) => {
                        if let Some(&child_ref) = id_to_ref.get(&child_id) {
                            kids.push(Object::Reference(child_ref));
                        }
                    }
                    TagChild::Mcid { page, mcid } => {
                        let mcid_i64 = i64::from(mcid);
                        page_mcid_parents
                            .entry(page)
                            .or_default()
                            .insert(mcid_i64, elem_ref);
                        if node.page_index == Some(page) {
                            kids.push(Object::Int(mcid_i64));
                        } else {
                            let mut mcr = Dict::new();
                            mcr.set("Type", Object::name("MCR"));
                            if let Some(pg_ref) = page_refs.get(page).copied().flatten() {
                                mcr.set("Pg", pg_ref);
                            }
                            mcr.set("MCID", mcid_i64);
                            kids.push(Object::Dict(Arc::new(mcr)));
                        }
                    }
                    TagChild::Objr { obj, page } => {
                        let mut objr = Dict::new();
                        objr.set("Type", Object::name("OBJR"));
                        if let Some(pg_idx) = page
                            && let Some(pg_ref) = page_refs.get(pg_idx).copied().flatten()
                        {
                            objr.set("Pg", pg_ref);
                        }
                        objr.set("Obj", obj);
                        kids.push(Object::Dict(Arc::new(objr)));
                    }
                }
            }
            if kids.len() == 1 {
                dict.set("K", kids.remove(0));
            } else if !kids.is_empty() {
                dict.set("K", kids);
            }
            edit.set(elem_ref, dict);
        }

        // Preserve non-page /ParentTree entries (e.g. annotation /StructParent and Form XObject
        // /StructParents) with remapped StructElem references.
        let mut parent_tree_entries: Vec<(i64, Object)> = Vec::new();
        let mut next_parent_key = 0_i64;
        for (key, preserved) in &self.preserved_parent_tree {
            let value = match preserved {
                PreservedParentEntry::NodeRef(node_id) => {
                    let Some(&new_ref) = id_to_ref.get(node_id) else {
                        continue;
                    };
                    Object::Reference(new_ref)
                }
                PreservedParentEntry::NodeArray(slots) => {
                    let mapped: Vec<Object> = slots
                        .iter()
                        .map(|slot| match slot {
                            PreservedParentSlot::Node(node_id) => id_to_ref
                                .get(node_id)
                                .copied()
                                .map_or(Object::Null, Object::Reference),
                            PreservedParentSlot::Raw(obj) => obj.clone(),
                        })
                        .collect();
                    Object::Reference(edit.add(mapped))
                }
                PreservedParentEntry::Raw(obj) => obj.clone(),
            };
            parent_tree_entries.push((*key, value));
            if *key >= next_parent_key {
                next_parent_key = key.saturating_add(1);
            }
        }

        // Build per-page /ParentTree entries and assign /StructParents on tagged pages;
        // clear stale /StructParents on pages no longer referenced by any MCID.
        for (pg_idx, page_id_opt) in page_refs.iter().enumerate() {
            let Some(page_id) = *page_id_opt else {
                continue;
            };
            if let Some(mcid_map) = page_mcid_parents.remove(&pg_idx) {
                let max_mcid = mcid_map
                    .keys()
                    .copied()
                    .filter(|&m| m >= 0)
                    .max()
                    .unwrap_or(-1);
                let slot_count = usize::try_from(max_mcid + 1).unwrap_or(0);
                let mut arr = vec![Object::Null; slot_count];
                for (mcid, elem_ref) in mcid_map {
                    if let Ok(slot) = usize::try_from(mcid)
                        && slot < arr.len()
                    {
                        arr[slot] = Object::Reference(elem_ref);
                    }
                }
                let key = next_parent_key;
                next_parent_key = next_parent_key.saturating_add(1);
                let arr_ref = edit.add(arr);
                parent_tree_entries.push((key, Object::Reference(arr_ref)));

                edit.update_dict(page_id, |page_dict| {
                    page_dict.set("StructParents", key);
                    if !page_dict.contains_key("Tabs") {
                        page_dict.set("Tabs", Object::name("S"));
                    }
                })?;
            } else if file
                .page(pg_idx)
                .ok()
                .is_some_and(|p| p.dict().contains_key("StructParents"))
            {
                edit.update_dict(page_id, |page_dict| {
                    page_dict.remove("StructParents");
                })?;
            }
        }

        let parent_tree_obj = write_number_tree(&mut edit, parent_tree_entries);
        let parent_tree_ref = match parent_tree_obj {
            Object::Reference(r) => r,
            other => edit.add(other),
        };

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        if let Some(&root_elem_ref) = id_to_ref.get(&self.root) {
            sr.set("K", root_elem_ref);
        }
        sr.set("ParentTree", parent_tree_ref);
        sr.set("ParentTreeNextKey", next_parent_key);
        if !auto_role_map.is_empty() {
            let mut rm = Dict::new();
            for (custom, std_name) in &auto_role_map {
                rm.insert(Name::new(custom), Object::name(std_name));
            }
            sr.set("RoleMap", rm);
        }
        if !self.id_tree.is_empty() {
            let remapped: Vec<(PdfString, Object)> = self
                .id_tree
                .iter()
                .filter_map(|(k, target)| match target {
                    IdTreeTarget::Node(node_id) => id_to_ref
                        .get(node_id)
                        .copied()
                        .map(|r| (k.clone(), Object::Reference(r))),
                    IdTreeTarget::Raw(obj) => Some((k.clone(), obj.clone())),
                })
                .collect();
            if !remapped.is_empty() {
                let id_tree_obj = write_name_tree(&mut edit, remapped);
                let id_tree_ref = match id_tree_obj {
                    Object::Reference(r) => r,
                    other => edit.add(other),
                };
                sr.set("IDTree", id_tree_ref);
            }
        }
        if let Some(cm) = &self.class_map {
            sr.set("ClassMap", cm.clone());
        }
        if let Some(ns) = &self.namespaces {
            sr.set("Namespaces", ns.clone());
        }
        edit.set(struct_root_ref, sr);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        edit.update_root(|root| {
            root.set("StructTreeRoot", struct_root_ref);
            root.set("MarkInfo", mark_info);
            if let Some(lang) = &self.document_lang
                && !lang.trim().is_empty()
            {
                root.set("Lang", PdfString::from_text(lang.trim()));
            }
        });

        Ok(edit.commit())
    }

    fn alloc_node(&mut self, role: String, parent: Option<TagNodeId>) -> TagNodeId {
        let id = TagNodeId(self.nodes.len());
        self.nodes.push(Some(TagNode {
            id,
            role,
            title: None,
            alt: None,
            actual_text: None,
            lang: None,
            page_index: None,
            mcids: Vec::new(),
            children: Vec::new(),
            kids: Vec::new(),
        }));
        self.parents.push(parent);
        self.extras.push(NodeExtras::default());
        id
    }

    fn node_mut(&mut self, id: TagNodeId) -> Result<&mut TagNode, InteractiveError> {
        self.nodes
            .get_mut(id.0)
            .and_then(Option::as_mut)
            .ok_or(InteractiveError::InvalidData("tag node not found"))
    }

    fn set_table_scope(&mut self, id: TagNodeId, scope: &str) {
        if let Some(extras) = self.extras.get_mut(id.0) {
            let mut attr = Dict::new();
            attr.set("O", Object::name("Table"));
            attr.set("Scope", Object::name(scope));
            extras.attributes = Some(attr.into());
        }
    }

    fn reserve_parent_tree_node(&mut self, id: TagNodeId) -> i64 {
        let next_key = self
            .preserved_parent_tree
            .iter()
            .map(|(k, _)| k.saturating_add(1))
            .max()
            .unwrap_or(0);
        self.preserved_parent_tree
            .push((next_key, PreservedParentEntry::NodeRef(id)));
        next_key
    }
}

fn map_parent_array_slots(
    arr: &[Object],
    orig_ref_to_node: &HashMap<u32, TagNodeId>,
) -> Vec<PreservedParentSlot> {
    arr.iter()
        .map(|item| {
            item.as_reference()
                .and_then(|r| orig_ref_to_node.get(&r.number).copied())
                .map_or_else(
                    || PreservedParentSlot::Raw(item.clone()),
                    PreservedParentSlot::Node,
                )
        })
        .collect()
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive structure loader passes shared read-only maps and cycle tracker"
)]
fn load_k_entries(
    file: &File,
    item: &Object,
    parent: Option<TagNodeId>,
    parent_page: Option<usize>,
    page_obj_to_idx: &HashMap<u32, usize>,
    orig_ref_to_node: &mut HashMap<u32, TagNodeId>,
    visited: &mut HashSet<u32>,
    depth: usize,
    editor: &mut TagEditor,
    out_roots: &mut Vec<TagNodeId>,
) {
    if depth >= MAX_TREE_DEPTH || editor.nodes.len() >= MAX_TREE_NODES {
        return;
    }
    let item_ref = item.as_reference();
    if let Some(obj_ref) = item_ref
        && !visited.insert(obj_ref.number)
    {
        return;
    }
    match file.resolve(item) {
        Object::Array(items) => {
            for kid in items.iter() {
                load_k_entries(
                    file,
                    kid,
                    parent,
                    parent_page,
                    page_obj_to_idx,
                    orig_ref_to_node,
                    visited,
                    depth + 1,
                    editor,
                    out_roots,
                );
            }
        }
        Object::Dict(dict) => {
            let obj_type = read::name_text(file, &dict, "Type");
            if obj_type.as_deref() == Some("MCR") {
                if let Some(parent_id) = parent
                    && let Some(mcid) = file.get(&dict, "MCID").as_int()
                {
                    let pg_idx = dict
                        .get("Pg")
                        .and_then(Object::as_reference)
                        .and_then(|r| page_obj_to_idx.get(&r.number).copied())
                        .or(parent_page);
                    if let Some(pnode) = editor.nodes[parent_id.0].as_mut() {
                        if pnode.page_index.is_none() {
                            pnode.page_index = pg_idx;
                        }
                        pnode.mcids.push(mcid);
                        if let (Some(page), Ok(mcid_i32)) = (pg_idx, i32::try_from(mcid)) {
                            pnode.kids.push(TagChild::Mcid {
                                page,
                                mcid: mcid_i32,
                            });
                        }
                    }
                }
                return;
            }
            if obj_type.as_deref() == Some("OBJR") {
                if let Some(parent_id) = parent
                    && let Some(obj) = dict.get("Obj").and_then(Object::as_reference)
                {
                    let pg_idx = dict
                        .get("Pg")
                        .and_then(Object::as_reference)
                        .and_then(|r| page_obj_to_idx.get(&r.number).copied());
                    if let Some(pnode) = editor.nodes[parent_id.0].as_mut() {
                        pnode.kids.push(TagChild::Objr { obj, page: pg_idx });
                    }
                }
                return;
            }
            let Some(role) = read::name_text(file, &dict, "S") else {
                return;
            };
            let id = editor.alloc_node(role, parent);
            if let Some(obj_ref) = item_ref {
                orig_ref_to_node.insert(obj_ref.number, id);
            }
            let page_index = dict
                .get("Pg")
                .and_then(Object::as_reference)
                .and_then(|r| page_obj_to_idx.get(&r.number).copied());
            if let Some(node) = editor.nodes[id.0].as_mut() {
                node.title = read::text(file, &dict, "T");
                node.alt = read::text(file, &dict, "Alt");
                node.actual_text = read::text(file, &dict, "ActualText");
                node.lang = read::text(file, &dict, "Lang");
                node.page_index = page_index;
            }
            editor.extras[id.0] = NodeExtras {
                attributes: dict.get("A").cloned(),
                classes: dict.get("C").cloned(),
                revision: file.get(&dict, "R").as_int(),
                element_id: file.get(&dict, "ID").as_string().cloned(),
                namespace: dict.get("NS").cloned(),
                expansion: read::text(file, &dict, "E"),
            };

            if let Some(parent_id) = parent {
                if let Some(pnode) = editor.nodes[parent_id.0].as_mut() {
                    pnode.children.push(id);
                    pnode.kids.push(TagChild::Elem(id));
                }
            } else {
                out_roots.push(id);
            }

            if let Some(k) = dict.get("K") {
                load_k_entries(
                    file,
                    k,
                    Some(id),
                    page_index,
                    page_obj_to_idx,
                    orig_ref_to_node,
                    visited,
                    depth + 1,
                    editor,
                    out_roots,
                );
            }
        }
        Object::Int(mcid) => {
            if let Some(parent_id) = parent
                && let Some(pnode) = editor.nodes[parent_id.0].as_mut()
            {
                pnode.mcids.push(mcid);
                if let (Some(page), Ok(mcid_i32)) =
                    (pnode.page_index.or(parent_page), i32::try_from(mcid))
                {
                    pnode.kids.push(TagChild::Mcid {
                        page,
                        mcid: mcid_i32,
                    });
                }
            }
        }
        _ => {}
    }
}

// =========================================================================
// Heuristic Auto-Tagger (E-50)
// =========================================================================

/// Whether [`auto_tag_pdf`] replaces an existing `/StructTreeRoot` or preserves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TagOverwritePolicy {
    /// Leave documents that already have a valid `/StructTreeRoot` untouched.
    #[default]
    PreserveExisting,
    /// Rebuild page marked content and `/StructTreeRoot` even if tags already exist.
    ReplaceExisting,
}

/// Heuristic thresholds and defaults for [`auto_tag_pdf`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AutoTagOptions {
    /// Optional `BCP 47` language tag written to `/Catalog /Lang` when absent.
    pub language: Option<String>,
    /// Minimum ratio of text size to median body size classified as `H1` (default `1.6`).
    pub h1_ratio: f32,
    /// Minimum ratio of text size to median body size classified as `H2` (default `1.35`).
    pub h2_ratio: f32,
    /// Minimum ratio of text size to median body size classified as `H3` (default `1.15`).
    pub h3_ratio: f32,
    /// Optional `/Alt` description assigned to detected `Figure` elements.
    ///
    /// Defaults to `None` so untitled figures are never given fabricated descriptions; figures
    /// without `/Alt` are recorded in [`AutoTagReport::figures_missing_alt`] for human review.
    pub default_figure_alt: Option<String>,
    /// Whether to overwrite an existing structure tree.
    pub overwrite: TagOverwritePolicy,
}

impl Default for AutoTagOptions {
    fn default() -> Self {
        Self {
            language: None,
            h1_ratio: 1.6,
            h2_ratio: 1.35,
            h3_ratio: 1.15,
            default_figure_alt: None,
            overwrite: TagOverwritePolicy::PreserveExisting,
        }
    }
}

/// Summary of structure tags generated by [`auto_tag_pdf`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct AutoTagReport {
    /// Number of pages whose content streams were tagged.
    pub pages_tagged: usize,
    /// Number of heading elements (`H1`..=`H6`) created.
    pub headings: usize,
    /// Number of paragraph elements (`P`) created.
    pub paragraphs: usize,
    /// Number of list containers (`L`) created.
    pub lists: usize,
    /// Number of list item elements (`LI`) created.
    pub list_items: usize,
    /// Number of table elements (`Table`) created.
    pub tables: usize,
    /// Number of link structure elements (`Link`) created.
    pub links: usize,
    /// Number of figure elements (`Figure`) created.
    pub figures: usize,
    /// Number of `/Artifact` sequences created (decorative vector graphics and repeated
    /// headers/footers).
    pub artifacts: usize,
    /// Total marked-content IDs (`/MCID`) inserted across all pages.
    pub total_mcids: usize,
    /// Node identifiers of `Figure` elements lacking `/Alt` descriptions that require human review.
    pub figures_missing_alt: Vec<TagNodeId>,
    /// Human-actionable accessibility warnings (for example figures missing `/Alt` or missing
    /// document metadata).
    pub warnings: Vec<String>,
    /// `true` when the document was already tagged and [`TagOverwritePolicy::PreserveExisting`]
    /// skipped modification.
    pub skipped_already_tagged: bool,
}

/// Looks up an existing PDF 2.0 standard structure namespace in `/StructTreeRoot /Namespaces`.
fn find_pdf2_namespace(file: &File, tree_id: ObjRef) -> Option<ObjRef> {
    let tree_obj = file.object(tree_id);
    let tree = tree_obj.as_dict()?;
    let Object::Array(spaces) = file.get(tree, "Namespaces") else {
        return None;
    };
    spaces.iter().find_map(|entry| {
        let ns_ref = entry.as_reference()?;
        let ns_obj = file.object(ns_ref);
        let ns_dict = ns_obj.as_dict()?;
        let uri = file.get(ns_dict, "NS").as_string()?.to_text();
        (uri == "http://iso.org/pdf2/ssn").then_some(ns_ref)
    })
}

/// Gives a tagged file what PDF/UA-2 asks for beyond PDF/UA-1.
///
/// The file becomes PDF 2.0 (ISO 14289-2, 6.1), its tags get the PDF 2.0 name space (8.2.5.2), and
/// links and bookmarks inside the document also point at a tag (8.8).
#[must_use]
pub fn upgrade_tags_to_pdf2(file: &File) -> File {
    let mut edit = Edit::new(file);
    let root = file.root();
    let Some(tree_id) = root.get("StructTreeRoot").and_then(Object::as_reference) else {
        return file.clone();
    };
    edit.update_root(|root| {
        root.set("Version", Object::name("2.0"));
    });
    // Reuse an existing PDF 2.0 standard structure namespace so repeated upgrades stay idempotent.
    let (namespace, added_namespace) = if let Some(ns_ref) = find_pdf2_namespace(file, tree_id) {
        (ns_ref, false)
    } else {
        let mut ns = Dict::new();
        ns.set("Type", Object::name("Namespace"));
        ns.set("NS", PdfString::from_text("http://iso.org/pdf2/ssn"));
        (edit.add(ns), true)
    };

    let page_numbers: HashMap<u32, usize> = (0..file.page_count())
        .filter_map(|idx| Some((file.page(idx).ok()?.id()?.number, idx)))
        .collect();
    let mut first_tags: HashMap<usize, ObjRef> = HashMap::new();
    let mut stack = Vec::new();
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    if let Some(kids) = file
        .object(tree_id)
        .as_dict()
        .and_then(|d| d.get("K").cloned())
    {
        stack.push(kids);
    }
    while let Some(kid) = stack.pop() {
        if let Object::Array(items) = &kid {
            stack.extend(items.iter().rev().cloned());
            continue;
        }
        let Some(id) = kid.as_reference() else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        match file.object(id) {
            Object::Array(items) => stack.extend(items.iter().rev().cloned()),
            Object::Dict(dict) if dict.contains_key("S") => {
                if let Some(page) = dict
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .and_then(|page| page_numbers.get(&page.number))
                {
                    first_tags.entry(*page).or_insert(id);
                }
                if let Some(kids) = dict.get("K") {
                    stack.push(kids.clone());
                }
                ids.push(id);
            }
            _ => {}
        }
    }
    for id in ids {
        let Object::Dict(dict) = file.object(id) else {
            continue;
        };
        let is_note = dict
            .get("S")
            .and_then(Object::as_name)
            .is_some_and(|s| *s == "Note");
        let missing_ns = !dict.contains_key("NS");
        if !missing_ns && !is_note {
            continue;
        }
        let mut dict = Dict::clone(&dict);
        // PDF 2.0 has another name for notes.
        if is_note {
            dict.set("S", Object::name("FENote"));
        }
        if missing_ns {
            dict.set("NS", namespace);
        }
        edit.set(id, dict);
    }
    if added_namespace && let Some(mut tree) = file.object(tree_id).as_dict().cloned() {
        let mut spaces = match file.get(&tree, "Namespaces") {
            Object::Array(items) => Vec::clone(&items),
            _ => Vec::new(),
        };
        spaces.push(Object::Reference(namespace));
        tree.set("Namespaces", spaces);
        edit.set(tree_id, tree);
    }

    let document = PdfDocument::new(file.clone(), LoaderOptions::default());
    for id in file.object_ids() {
        let Object::Dict(dict) = file.object(id) else {
            continue;
        };
        // Links and bookmarks have a `Dest`, or a `GoTo` action in `A`.
        let is_link = file
            .get(&dict, "Subtype")
            .as_name()
            .is_some_and(|name| *name == "Link");
        if !is_link && !(dict.contains_key("Title") && dict.contains_key("Parent")) {
            continue;
        }
        let action = file.get(&dict, "A").as_dict().cloned();
        let goal = match &action {
            Some(action)
                if file
                    .get(action, "S")
                    .as_name()
                    .is_some_and(|s| *s == "GoTo")
                    && !action.contains_key("SD") =>
            {
                action.get("D").cloned()
            }
            Some(_) => None,
            None => dict.get("Dest").cloned(),
        };
        let Some(goal) = goal else {
            continue;
        };
        let Some(&tag) = document
            .destination(&goal)
            .and_then(|place| first_tags.get(&place.page))
        else {
            continue;
        };
        let mut action = action.unwrap_or_default();
        action.set("S", Object::name("GoTo"));
        action.set("D", goal);
        action.set("SD", vec![Object::Reference(tag), Object::name("Fit")]);
        let mut dict = Dict::clone(&dict);
        dict.remove("Dest");
        dict.set("A", Object::Dict(Arc::new(action)));
        edit.set(id, dict);
    }
    edit.commit()
}

/// Automatically tags an untagged PDF using layout heuristics (monotonic headings `H1`..=`H6`,
/// bullet/numbered lists `L`/`LI`, aligned tables `Table`/`TR`/`TH`/`TD`, link annotations via
/// `Link` `/OBJR`, text runs for `P`, genuine raster images for `Figure`, and decorative vector
/// paths or repeated headers/footers as `/Artifact`).
///
/// Wraps page content operators in `/<Tag> << /MCID n >> BDC ... EMC` or `/Artifact` sequences and
/// builds a complete `/StructTreeRoot`, `/ParentTree`, `/MarkInfo << /Marked true >>`,
/// `/ViewerPreferences << /DisplayDocTitle true >>`, and per-page `/Tabs /S`.
///
/// # Errors
///
/// Returns [`InteractiveError::Syntax`] if any page dictionary cannot be read or updated.
pub fn auto_tag_pdf(
    file: &File,
    options: &AutoTagOptions,
) -> Result<(File, AutoTagReport), InteractiveError> {
    let root = file.root();
    let already_tagged = file
        .get(&root, "StructTreeRoot")
        .as_dict()
        .is_some_and(|d| d.contains_key("K"));

    if already_tagged && options.overwrite == TagOverwritePolicy::PreserveExisting {
        return Ok((
            file.clone(),
            AutoTagReport {
                skipped_already_tagged: true,
                ..AutoTagReport::default()
            },
        ));
    }

    let page_count = file.page_count();
    let mut page_ops: Vec<Vec<Operation>> = Vec::with_capacity(page_count);
    let mut page_boxes: Vec<Rect> = Vec::with_capacity(page_count);
    let mut all_font_sizes: Vec<f32> = Vec::new();

    for idx in 0..page_count {
        let page = file.page(idx)?;
        let content = read_page_content(file, &page);
        let ops: Vec<Operation> = OperationParser::new(&content, 64).collect();
        collect_font_sizes(&ops, &mut all_font_sizes);
        page_boxes.push(page.media_box(file));
        page_ops.push(ops);
    }

    let body_size = median_font_size(&mut all_font_sizes).unwrap_or(11.0);

    // Descriptions that people wrote are worth more than the old tags, so keep them.
    let mut old_alts: HashMap<usize, HashMap<i64, String>> = HashMap::new();
    if already_tagged {
        for (_, node) in TagEditor::load(file).preorder() {
            let Some(alt) = node.alt.as_ref().filter(|alt| !alt.trim().is_empty()) else {
                continue;
            };
            for kid in &node.kids {
                if let TagChild::Mcid { page, mcid } = *kid {
                    old_alts
                        .entry(page)
                        .or_default()
                        .insert(i64::from(mcid), alt.clone());
                }
            }
        }
    }

    // Phase 1: Parse each page into structured elements with positioned text runs.
    let mut parsed_pages: Vec<ParsedPage> = Vec::with_capacity(page_count);
    for (page_idx, ops) in page_ops.into_iter().enumerate() {
        let page = file.page(page_idx)?;
        let xobject_kinds = collect_xobject_kinds(file, &page, body_size, options);
        let mcid_prop_names = collect_mcid_property_names(file, &page);
        let parsed = parse_page_segments(
            &ops,
            old_alts.get(&page_idx),
            page_boxes[page_idx],
            &xobject_kinds,
            &mcid_prop_names,
            body_size,
            options,
        );
        parsed_pages.push(parsed);
    }

    // Phase 1b: Detect repeated headers/footers and page numbers across multi-page documents.
    if page_count >= 2 {
        mark_pagination_artifacts(&mut parsed_pages);
    }

    // Phase 1c: Detect aligned multi-column tabular grids per page.
    for parsed in &mut parsed_pages {
        detect_page_tables(parsed, body_size);
    }

    // Phase 1d: Normalize heading levels across the whole document so the first heading is always
    // H1 and no heading level ever jumps by more than +1.
    normalize_document_headings(&mut parsed_pages);

    // Phase 2: Emit tagged content streams, build structure tree, tag Link annotations, and set
    // document accessibility metadata.
    let mut editor = TagEditor::new_empty();
    let doc_root = editor.root();
    let lang = options
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            read::text(file, &root, "Lang")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        });
    editor.set_document_lang(lang.clone());

    let mut edit = Edit::new(file);
    let mut report = AutoTagReport::default();

    let default_alt = options
        .default_figure_alt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    for (page_idx, parsed) in parsed_pages.iter().enumerate() {
        let page = file.page(page_idx)?;
        let Some(page_id) = page.id() else {
            continue;
        };

        let emitted = emit_tagged_page_operations(parsed, body_size);
        report.artifacts += emitted.artifacts;
        report.total_mcids += emitted.mcid_count;

        let mut active_list: Option<TagNodeId> = None;
        let mut last_described: Option<(TagNodeId, &str)> = None;
        let mut emitted_tables: HashSet<usize> = HashSet::new();

        for item in &emitted.items {
            match item {
                EmittedItem::ListItem { mcid } => {
                    let list_id = match active_list {
                        Some(id) => id,
                        None => {
                            let id = editor.add_child(doc_root, "L")?;
                            report.lists += 1;
                            active_list = Some(id);
                            id
                        }
                    };
                    let li = editor.add_child(list_id, "LI")?;
                    editor.set_page_mcids(li, Some(page_idx), vec![*mcid])?;
                    report.list_items += 1;
                }
                EmittedItem::Heading { level, mcid } => {
                    active_list = None;
                    let node = editor.add_child(doc_root, heading_role(*level))?;
                    editor.set_page_mcids(node, Some(page_idx), vec![*mcid])?;
                    report.headings += 1;
                }
                EmittedItem::Paragraph { mcid } => {
                    active_list = None;
                    let node = editor.add_child(doc_root, "P")?;
                    editor.set_page_mcids(node, Some(page_idx), vec![*mcid])?;
                    report.paragraphs += 1;
                }
                EmittedItem::Figure { mcid, alt: old_alt } => {
                    active_list = None;
                    // The parts of a picture that the author described once stay one figure.
                    if let Some((node, described)) = last_described
                        && old_alt.as_deref() == Some(described)
                        && let Ok(part) = i32::try_from(*mcid)
                    {
                        editor.add_mcid(node, page_idx, part)?;
                        continue;
                    }
                    let node = editor.add_child(doc_root, "Figure")?;
                    editor.set_page_mcids(node, Some(page_idx), vec![*mcid])?;
                    last_described = old_alt.as_deref().map(|alt| (node, alt));
                    if let Some(alt) = old_alt.as_deref().or(default_alt) {
                        editor.set_alt_text(node, Some(alt.to_owned()))?;
                    } else {
                        report.figures_missing_alt.push(node);
                    }
                    report.figures += 1;
                }
                EmittedItem::Table { table_idx } => {
                    active_list = None;
                    if emitted_tables.insert(*table_idx)
                        && let Some(table) = parsed.tables.get(*table_idx)
                    {
                        let table_node = editor.add_child(doc_root, "Table")?;
                        report.tables += 1;
                        for r in 0..table.num_rows {
                            let tr = editor.add_child(table_node, "TR")?;
                            for c in 0..table.num_cols {
                                let role = if r == 0 { "TH" } else { "TD" };
                                let cell_node = editor.add_child(tr, role)?;
                                if r == 0 {
                                    editor.set_table_scope(cell_node, "Column");
                                }
                                if let Some(mcids) =
                                    emitted.table_cell_mcids.get(&(*table_idx, r, c))
                                {
                                    for &mcid in mcids {
                                        if let Ok(mcid_i32) = i32::try_from(mcid) {
                                            editor.add_mcid(cell_node, page_idx, mcid_i32)?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Tag every visible Link annotation on this page via Link + /OBJR + /StructParent + /Contents.
        let annots_updated = tag_page_link_annotations(
            file,
            &page,
            page_idx,
            parsed,
            &mut edit,
            &mut editor,
            &mut report,
        )?;

        report.pages_tagged += 1;

        let encoded = write_operations(&emitted.ops);
        let mut stm_dict = Dict::new();
        let compressed = encode_flate(&encoded, FLATE_LEVEL);
        let stream = if compressed.len() < encoded.len() {
            stm_dict.set("Filter", Object::name("FlateDecode"));
            Stream::new(stm_dict, compressed)
        } else {
            Stream::new(stm_dict, encoded)
        };
        let stm_ref = edit.add(stream);
        edit.update_dict(page_id, |dict| {
            dict.set("Contents", stm_ref);
            dict.set("Tabs", Object::name("S"));
            if let Some(new_annots) = annots_updated {
                dict.set("Annots", new_annots);
            }
        })?;
    }

    // Ensure /ViewerPreferences << /DisplayDocTitle true >> on the catalog.
    let mut viewer_prefs = read::dict(file, &root, "ViewerPreferences");
    viewer_prefs.set("DisplayDocTitle", true);
    edit.update_root(|cat| {
        cat.set("ViewerPreferences", viewer_prefs);
    });

    if !report.figures_missing_alt.is_empty() {
        report.warnings.push(format!(
            "{} figure(s) have no /Alt description and require human review",
            report.figures_missing_alt.len()
        ));
    }
    if lang.is_none() {
        report.warnings.push(
            "document has no /Lang set; specify a BCP 47 language tag for accessibility".to_owned(),
        );
    }
    let has_info_title = file
        .get(file.trailer(), "Info")
        .as_dict()
        .and_then(|info| read::text(file, info, "Title"))
        .is_some_and(|t| !t.trim().is_empty());
    let has_xmp_title = XmpPacket::from_file(file)
        .and_then(|xmp| xmp.title)
        .is_some_and(|t| !t.trim().is_empty());
    if !has_info_title && !has_xmp_title {
        report
            .warnings
            .push("document has no title; set a descriptive document title".to_owned());
    }

    let with_content = edit.commit();
    let tagged = editor.commit(&with_content)?;
    Ok((tagged, report))
}

const fn heading_role(level: u8) -> &'static str {
    match level {
        1 => "H1",
        2 => "H2",
        3 => "H3",
        4 => "H4",
        5 => "H5",
        _ => "H6",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetectedKind {
    Heading(u8),
    Paragraph,
    ListItem,
    Figure,
}

impl DetectedKind {
    const fn pdf_tag(self) -> &'static str {
        match self {
            Self::Heading(level) => heading_role(level),
            Self::Paragraph => "P",
            Self::ListItem => "LI",
            Self::Figure => "Figure",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunRole {
    Heading(u8),
    Paragraph,
    ListItem,
    TableHeader {
        table_idx: usize,
        row: usize,
        col: usize,
    },
    TableCell {
        table_idx: usize,
        row: usize,
        col: usize,
    },
    PaginationArtifact,
    Raw,
}

impl RunRole {
    const fn pdf_tag(self) -> Option<&'static str> {
        match self {
            Self::Heading(level) => Some(heading_role(level)),
            Self::Paragraph => Some("P"),
            Self::ListItem => Some("LI"),
            Self::TableHeader { .. } => Some("TH"),
            Self::TableCell { .. } => Some("TD"),
            Self::PaginationArtifact | Self::Raw => None,
        }
    }
}

struct TextRunInfo {
    text: String,
    effective_size: f32,
    pos: Point,
    bbox: Rect,
    leading_dy: f32,
    same_line_split: bool,
    role: RunRole,
}

struct DetectedTable {
    num_rows: usize,
    num_cols: usize,
}

enum TextBlockPart {
    RawOp(Operation),
    Run { run_idx: usize, ops: Vec<Operation> },
}

enum PageElem {
    RawOp(Operation),
    TextBlock {
        has_end_text: bool,
        saw_preserved_marked: bool,
        parts: Vec<TextBlockPart>,
    },
    Figure {
        op: Operation,
        alt: Option<String>,
    },
    FormText {
        op: Operation,
        kind: DetectedKind,
    },
    VectorArtifact(Vec<Operation>),
}

struct ParsedPage {
    media_box: Rect,
    elems: Vec<PageElem>,
    runs: Vec<TextRunInfo>,
    tables: Vec<DetectedTable>,
}

enum EmittedItem {
    Heading { level: u8, mcid: i64 },
    Paragraph { mcid: i64 },
    ListItem { mcid: i64 },
    Figure { mcid: i64, alt: Option<String> },
    Table { table_idx: usize },
}

struct EmittedPage {
    ops: Vec<Operation>,
    items: Vec<EmittedItem>,
    table_cell_mcids: HashMap<(usize, usize, usize), Vec<i64>>,
    mcid_count: usize,
    artifacts: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XObjectTagKind {
    Image,
    Form(DetectedKind),
    ArtifactForm,
    AlreadyStructuredForm,
}

#[derive(Debug, Clone, Copy)]
struct MarkedFrame {
    strip: bool,
    /// Old number of this sequence, to find the description by the author.
    old_mcid: Option<i64>,
    is_artifact: bool,
}

fn has_mcid_property(properties: Option<&Properties>, mcid_prop_map: &HashMap<Name, i64>) -> bool {
    match properties {
        Some(Properties::Inline(dict)) => dict.contains_key("MCID"),
        Some(Properties::Named(name)) => mcid_prop_map.contains_key(name),
        None => false,
    }
}

fn mcid_from_properties(
    properties: Option<&Properties>,
    mcid_prop_map: &HashMap<Name, i64>,
) -> Option<i64> {
    match properties {
        Some(Properties::Inline(dict)) => match dict.get("MCID") {
            Some(Object::Int(mcid)) => Some(*mcid),
            _ => None,
        },
        Some(Properties::Named(name)) => mcid_prop_map.get(name).copied(),
        None => None,
    }
}

struct TextChunk {
    ops: Vec<Operation>,
    text: String,
    max_effective_size: f32,
    leading_dy: f32,
    same_line_split: bool,
    start_pos: Option<Point>,
    end_x: f32,
    in_artifact: bool,
}

impl TextChunk {
    fn new(in_artifact: bool) -> Self {
        Self {
            ops: Vec::new(),
            text: String::new(),
            max_effective_size: 0.0,
            leading_dy: 0.0,
            same_line_split: false,
            start_pos: None,
            end_x: 0.0,
            in_artifact,
        }
    }

    fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
    }

    fn record_show(&mut self, decoded: &str, pos: Point, eff_size: f32) {
        if eff_size > self.max_effective_size {
            self.max_effective_size = eff_size;
        }
        if self.start_pos.is_none() {
            self.start_pos = Some(pos);
            self.end_x = pos.x;
        }
        let est_w = (decoded.chars().count() as f32) * eff_size.max(1.0) * 0.52;
        self.end_x = self.end_x.max(pos.x) + est_w;
        self.text.push_str(decoded);
    }

    fn into_run_info(
        self,
        body_size: f32,
        options: &AutoTagOptions,
    ) -> (TextRunInfo, Vec<Operation>) {
        let eff = if self.max_effective_size > 0.0 {
            self.max_effective_size
        } else {
            body_size
        };
        let pos = self.start_pos.unwrap_or(Point::new(0.0, 0.0));
        let width = (self.end_x - pos.x).max(eff * 0.5);
        let bbox = Rect::new(pos.x, pos.y - eff * 0.25, pos.x + width, pos.y + eff * 0.95);
        let role = if !self.in_artifact && self.has_text() {
            match classify_text_block(&self.text, eff, body_size, options) {
                DetectedKind::Heading(lvl) => RunRole::Heading(lvl),
                DetectedKind::Paragraph => RunRole::Paragraph,
                DetectedKind::ListItem => RunRole::ListItem,
                DetectedKind::Figure => RunRole::Raw,
            }
        } else {
            RunRole::Raw
        };
        let info = TextRunInfo {
            text: self.text,
            effective_size: eff,
            pos,
            bbox,
            leading_dy: self.leading_dy,
            same_line_split: self.same_line_split,
            role,
        };
        (info, self.ops)
    }
}

struct ParseState<'a> {
    ctm: Matrix,
    font_size: f32,
    leading: f32,
    body_size: f32,
    options: &'a AutoTagOptions,
    mcid_prop_names: &'a HashMap<Name, i64>,
    marked_stack: Vec<MarkedFrame>,
    artifact_depth: usize,
    runs: Vec<TextRunInfo>,
}

impl ParseState<'_> {
    /// Returns the description that the old tags gave to the current content.
    fn old_alt(&self, alts: Option<&HashMap<i64, String>>) -> Option<String> {
        let mcid = self.marked_stack.iter().rev().find_map(|f| f.old_mcid)?;
        alts?.get(&mcid).cloned()
    }
}

fn parse_text_block(block_ops: &[Operation], state: &mut ParseState<'_>) -> PageElem {
    let inner_start = 1;
    let has_end_text = block_ops.len() > 1 && matches!(block_ops.last(), Some(Operation::EndText));
    let inner_end = if has_end_text {
        block_ops.len() - 1
    } else {
        block_ops.len()
    };
    let inner = &block_ops[inner_start..inner_end];

    let mut local_size = state.font_size;
    let mut local_leading = state.leading;
    let mut tm = Matrix::IDENTITY;
    let mut tlm = Matrix::IDENTITY;
    let mut text_scale_y = 1.0_f32;
    let mut saw_preserved_marked = false;

    let mut parts: Vec<TextBlockPart> = Vec::new();
    let mut cur = TextChunk::new(state.artifact_depth > 0);

    let push_chunk = |chunk: TextChunk,
                      parts: &mut Vec<TextBlockPart>,
                      runs: &mut Vec<TextRunInfo>,
                      body_size: f32,
                      options: &AutoTagOptions| {
        if chunk.ops.is_empty() {
            return;
        }
        let (info, ops) = chunk.into_run_info(body_size, options);
        let run_idx = runs.len();
        runs.push(info);
        parts.push(TextBlockPart::Run { run_idx, ops });
    };

    for op in inner {
        match op {
            Operation::BeginMarked { tag, properties } => {
                if has_mcid_property(properties.as_ref(), state.mcid_prop_names) {
                    state.marked_stack.push(MarkedFrame {
                        strip: true,
                        old_mcid: mcid_from_properties(properties.as_ref(), state.mcid_prop_names),
                        is_artifact: false,
                    });
                } else {
                    saw_preserved_marked = true;
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    let is_artifact = *tag == "Artifact";
                    state.marked_stack.push(MarkedFrame {
                        strip: false,
                        old_mcid: None,
                        is_artifact,
                    });
                    if is_artifact {
                        state.artifact_depth += 1;
                    }
                    parts.push(TextBlockPart::RawOp(op.clone()));
                    cur = TextChunk::new(state.artifact_depth > 0);
                }
            }
            Operation::EndMarked => {
                if let Some(frame) = state.marked_stack.pop()
                    && !frame.strip
                {
                    saw_preserved_marked = true;
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    if frame.is_artifact {
                        state.artifact_depth = state.artifact_depth.saturating_sub(1);
                    }
                    parts.push(TextBlockPart::RawOp(op.clone()));
                    cur = TextChunk::new(state.artifact_depth > 0);
                }
            }
            Operation::MarkPoint { properties, .. } => {
                if !has_mcid_property(properties.as_ref(), state.mcid_prop_names) {
                    cur.ops.push(op.clone());
                }
            }
            Operation::Font { size, .. } => {
                let new_size = size.abs();
                if cur.has_text() && (new_size - local_size).abs() > 0.25 {
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    cur = TextChunk::new(state.artifact_depth > 0);
                }
                local_size = new_size;
                cur.ops.push(op.clone());
            }
            Operation::Leading(tl) => {
                local_leading = *tl;
                cur.ops.push(op.clone());
            }
            Operation::MoveText(pt) | Operation::MoveTextSetLeading(pt) => {
                if matches!(op, Operation::MoveTextSetLeading(_)) {
                    local_leading = -pt.y;
                }
                let prev_pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                tlm = Matrix::translate(pt.x, pt.y).concat(tlm);
                tm = tlm;
                let new_pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                let dy = new_pos.y - prev_pos.y;
                let eff = effective_text_size(local_size, text_scale_y, state.ctm).max(1.0);
                let horiz_jump = cur.start_pos.is_some_and(|sp| {
                    (new_pos.x - cur.end_x) > eff * 1.4 || new_pos.x < sp.x - eff * 0.5
                });
                if cur.has_text() && (dy.abs() > 0.5 || horiz_jump) {
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    cur = TextChunk::new(state.artifact_depth > 0);
                    cur.leading_dy = dy;
                    cur.same_line_split = dy.abs() <= 0.5 && horiz_jump;
                }
                cur.ops.push(op.clone());
            }
            Operation::NextLine => {
                let prev_pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                tlm = Matrix::translate(0.0, -local_leading).concat(tlm);
                tm = tlm;
                let new_pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                if cur.has_text() {
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    cur = TextChunk::new(state.artifact_depth > 0);
                    cur.leading_dy = new_pos.y - prev_pos.y;
                }
                cur.ops.push(op.clone());
            }
            Operation::TextMatrix(new_tm) => {
                let prev_pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                let s = new_tm.d.hypot(new_tm.c).max(new_tm.a.hypot(new_tm.b));
                let new_pos = new_tm
                    .concat(state.ctm)
                    .transform_point(Point::new(0.0, 0.0));
                let dy = new_pos.y - prev_pos.y;
                let eff = effective_text_size(local_size, text_scale_y, state.ctm).max(1.0);
                let horiz_jump = cur.start_pos.is_some_and(|sp| {
                    (new_pos.x - cur.end_x) > eff * 1.4 || new_pos.x < sp.x - eff * 0.5
                });
                let scale_changed = s > 0.0 && (s - text_scale_y).abs() > 0.05;
                if cur.has_text() && (dy.abs() > 0.5 || horiz_jump || scale_changed) {
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    cur = TextChunk::new(state.artifact_depth > 0);
                    cur.leading_dy = dy;
                    cur.same_line_split = dy.abs() <= 0.5 && horiz_jump;
                }
                tm = *new_tm;
                tlm = *new_tm;
                if s > 0.0 {
                    text_scale_y = s;
                }
                cur.ops.push(op.clone());
            }
            Operation::ShowText(s) => {
                let pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                let eff = effective_text_size(local_size, text_scale_y, state.ctm);
                let decoded = decode_pdf_doc(s.as_bytes());
                cur.record_show(&decoded, pos, eff);
                cur.ops.push(op.clone());
            }
            Operation::NextLineShow(s) | Operation::NextLineShowSpaced { text: s, .. } => {
                let prev_pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                tlm = Matrix::translate(0.0, -local_leading).concat(tlm);
                tm = tlm;
                let pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                if cur.has_text() {
                    push_chunk(
                        cur,
                        &mut parts,
                        &mut state.runs,
                        state.body_size,
                        state.options,
                    );
                    cur = TextChunk::new(state.artifact_depth > 0);
                    cur.leading_dy = pos.y - prev_pos.y;
                }
                let eff = effective_text_size(local_size, text_scale_y, state.ctm);
                let decoded = decode_pdf_doc(s.as_bytes());
                cur.record_show(&decoded, pos, eff);
                cur.ops.push(op.clone());
            }
            Operation::ShowAdjusted(arr) => {
                let pos = tm.concat(state.ctm).transform_point(Point::new(0.0, 0.0));
                let eff = effective_text_size(local_size, text_scale_y, state.ctm);
                let mut decoded = String::new();
                for ti in arr.iter() {
                    if let TextItem::Text(s) = ti {
                        decoded.push_str(&decode_pdf_doc(s.as_bytes()));
                    }
                }
                cur.record_show(&decoded, pos, eff);
                cur.ops.push(op.clone());
            }
            _ => {
                cur.ops.push(op.clone());
            }
        }
    }

    push_chunk(
        cur,
        &mut parts,
        &mut state.runs,
        state.body_size,
        state.options,
    );
    state.font_size = local_size;
    state.leading = local_leading;

    PageElem::TextBlock {
        has_end_text,
        saw_preserved_marked,
        parts,
    }
}

fn parse_page_segments(
    ops: &[Operation],
    old_alts: Option<&HashMap<i64, String>>,
    media_box: Rect,
    xobject_kinds: &HashMap<Name, XObjectTagKind>,
    mcid_prop_names: &HashMap<Name, i64>,
    body_size: f32,
    options: &AutoTagOptions,
) -> ParsedPage {
    let mut elems: Vec<PageElem> = Vec::with_capacity(ops.len());
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut state = ParseState {
        ctm: Matrix::IDENTITY,
        font_size: body_size,
        leading: body_size * 1.2,
        body_size,
        options,
        mcid_prop_names,
        marked_stack: Vec::new(),
        artifact_depth: 0,
        runs: Vec::new(),
    };

    let mut i = 0;
    while i < ops.len() {
        match &ops[i] {
            Operation::Save => {
                ctm_stack.push(state.ctm);
                elems.push(PageElem::RawOp(ops[i].clone()));
                i += 1;
            }
            Operation::Restore => {
                state.ctm = ctm_stack.pop().unwrap_or(Matrix::IDENTITY);
                elems.push(PageElem::RawOp(ops[i].clone()));
                i += 1;
            }
            Operation::Concat(m) => {
                state.ctm = m.concat(state.ctm);
                elems.push(PageElem::RawOp(ops[i].clone()));
                i += 1;
            }
            Operation::Font { size, .. } => {
                state.font_size = size.abs();
                elems.push(PageElem::RawOp(ops[i].clone()));
                i += 1;
            }
            Operation::Leading(tl) => {
                state.leading = *tl;
                elems.push(PageElem::RawOp(ops[i].clone()));
                i += 1;
            }
            // Strip only marked-content sequences carrying /MCID; preserve /OC layers and
            // non-MCID /Artifact wrappers intact.
            Operation::BeginMarked { tag, properties } => {
                if has_mcid_property(properties.as_ref(), mcid_prop_names) {
                    state.marked_stack.push(MarkedFrame {
                        strip: true,
                        old_mcid: mcid_from_properties(properties.as_ref(), mcid_prop_names),
                        is_artifact: false,
                    });
                } else {
                    let is_artifact = *tag == "Artifact";
                    state.marked_stack.push(MarkedFrame {
                        strip: false,
                        old_mcid: None,
                        is_artifact,
                    });
                    if is_artifact {
                        state.artifact_depth += 1;
                    }
                    elems.push(PageElem::RawOp(ops[i].clone()));
                }
                i += 1;
            }
            Operation::EndMarked => {
                if let Some(frame) = state.marked_stack.pop()
                    && !frame.strip
                {
                    if frame.is_artifact {
                        state.artifact_depth = state.artifact_depth.saturating_sub(1);
                    }
                    elems.push(PageElem::RawOp(ops[i].clone()));
                }
                i += 1;
            }
            Operation::MarkPoint { properties, .. } => {
                if !has_mcid_property(properties.as_ref(), mcid_prop_names) {
                    elems.push(PageElem::RawOp(ops[i].clone()));
                }
                i += 1;
            }
            Operation::BeginText => {
                let start = i;
                let mut end = i + 1;
                while end < ops.len() {
                    if matches!(ops[end], Operation::EndText) {
                        end += 1;
                        break;
                    }
                    end += 1;
                }
                elems.push(parse_text_block(&ops[start..end], &mut state));
                i = end;
            }
            Operation::XObject(name) if state.artifact_depth == 0 => {
                match xobject_kinds.get(name).copied() {
                    Some(XObjectTagKind::Image | XObjectTagKind::Form(DetectedKind::Figure)) => {
                        elems.push(PageElem::Figure {
                            op: ops[i].clone(),
                            alt: state.old_alt(old_alts),
                        });
                    }
                    Some(XObjectTagKind::Form(kind)) => {
                        elems.push(PageElem::FormText {
                            op: ops[i].clone(),
                            kind,
                        });
                    }
                    Some(XObjectTagKind::ArtifactForm) => {
                        elems.push(PageElem::VectorArtifact(vec![ops[i].clone()]));
                    }
                    Some(XObjectTagKind::AlreadyStructuredForm) | None => {
                        elems.push(PageElem::RawOp(ops[i].clone()));
                    }
                }
                i += 1;
            }
            Operation::InlineImage(_) if state.artifact_depth == 0 => {
                elems.push(PageElem::Figure {
                    op: ops[i].clone(),
                    alt: state.old_alt(old_alts),
                });
                i += 1;
            }
            Operation::Shading(_) if state.artifact_depth == 0 => {
                elems.push(PageElem::VectorArtifact(vec![ops[i].clone()]));
                i += 1;
            }
            op if is_path_construction_op(op) => {
                // Collect a contiguous path construction + painting sequence.
                let start = i;
                let mut end = i + 1;
                let mut paints = false;
                while end < ops.len() {
                    let cur = &ops[end];
                    if is_path_construction_op(cur) || matches!(cur, Operation::Clip(_)) {
                        end += 1;
                    } else if let Operation::PaintPath(p) = cur {
                        paints = !matches!(p, PathPainting::Discard);
                        end += 1;
                        break;
                    } else {
                        break;
                    }
                }
                if paints && state.artifact_depth == 0 {
                    elems.push(PageElem::VectorArtifact(ops[start..end].to_vec()));
                } else {
                    for raw_op in &ops[start..end] {
                        elems.push(PageElem::RawOp(raw_op.clone()));
                    }
                }
                i = end;
            }
            _ => {
                elems.push(PageElem::RawOp(ops[i].clone()));
                i += 1;
            }
        }
    }

    ParsedPage {
        media_box,
        elems,
        runs: state.runs,
        tables: Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MarginBand {
    Top,
    Bottom,
}

fn margin_band(pos: Point, media_box: Rect) -> Option<MarginBand> {
    let height = media_box.height();
    if !height.is_finite() || height <= 1.0 {
        return None;
    }
    let rel_y = (pos.y - media_box.y0) / height;
    if rel_y >= 0.88 {
        Some(MarginBand::Top)
    } else if rel_y <= 0.12 {
        Some(MarginBand::Bottom)
    } else {
        None
    }
}

fn normalize_margin_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = true;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else if ch.is_ascii_digit() {
            out.push('#');
            prev_space = false;
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        }
    }
    out
}

fn is_standalone_page_number(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return false;
    }
    let cleaned = trimmed.trim_matches(|c: char| matches!(c, '-' | '\u{2013}' | '\u{2014}' | ' '));
    if cleaned.is_empty() {
        return false;
    }
    if cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let lower = cleaned.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("page ") {
        let rest = rest.trim();
        if rest.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
        if let Some((a, b)) = rest.split_once(" of ") {
            return !a.is_empty()
                && !b.is_empty()
                && a.trim().bytes().all(|c| c.is_ascii_digit())
                && b.trim().bytes().all(|c| c.is_ascii_digit());
        }
    }
    if let Some((a, b)) = lower.split_once('/') {
        let a = a.trim();
        let b = b.trim();
        return !a.is_empty()
            && !b.is_empty()
            && a.bytes().all(|c| c.is_ascii_digit())
            && b.bytes().all(|c| c.is_ascii_digit());
    }
    false
}

fn mark_pagination_artifacts(pages: &mut [ParsedPage]) {
    let mut band_pages: HashMap<(MarginBand, String), HashSet<usize>> = HashMap::new();
    for (page_idx, page) in pages.iter().enumerate() {
        for run in &page.runs {
            if run.role == RunRole::Raw {
                continue;
            }
            if let Some(band) = margin_band(run.pos, page.media_box) {
                let norm = normalize_margin_text(&run.text);
                if !norm.is_empty() {
                    band_pages.entry((band, norm)).or_default().insert(page_idx);
                }
            }
        }
    }

    for page in pages {
        let mb = page.media_box;
        for run in &mut page.runs {
            if run.role == RunRole::Raw {
                continue;
            }
            let Some(band) = margin_band(run.pos, mb) else {
                continue;
            };
            let norm = normalize_margin_text(&run.text);
            let repeats = band_pages
                .get(&(band, norm))
                .is_some_and(|set| set.len() >= 2);
            if repeats || is_standalone_page_number(&run.text) {
                run.role = RunRole::PaginationArtifact;
            }
        }
    }
}

fn detect_page_tables(page: &mut ParsedPage, body_size: f32) {
    let mut candidates: Vec<usize> = page
        .runs
        .iter()
        .enumerate()
        .filter(|(_, r)| !matches!(r.role, RunRole::Raw | RunRole::PaginationArtifact))
        .map(|(idx, _)| idx)
        .collect();
    if candidates.len() < 4 {
        return;
    }

    candidates.sort_by(|&a, &b| {
        page.runs[b]
            .pos
            .y
            .total_cmp(&page.runs[a].pos.y)
            .then_with(|| page.runs[a].pos.x.total_cmp(&page.runs[b].pos.x))
    });

    let row_tol = (body_size * 0.65).max(4.0);
    let mut rows: Vec<(f32, Vec<usize>)> = Vec::new();
    for run_idx in candidates {
        let y = page.runs[run_idx].pos.y;
        if let Some((row_y, row_runs)) = rows.last_mut()
            && (*row_y - y).abs() <= row_tol
        {
            row_runs.push(run_idx);
        } else {
            rows.push((y, vec![run_idx]));
        }
    }
    for (_, row_runs) in &mut rows {
        row_runs.sort_by(|&a, &b| page.runs[a].pos.x.total_cmp(&page.runs[b].pos.x));
    }

    let max_row_gap = (body_size * 4.5).max(54.0);
    let min_col_gap = (body_size * 1.5).max(16.0);

    let mut i = 0;
    while i < rows.len() {
        if rows[i].1.len() < 2 {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        while end < rows.len() {
            let gap = rows[end - 1].0 - rows[end].0;
            if rows[end].1.len() >= 2 && gap > 0.0 && gap <= max_row_gap {
                end += 1;
            } else {
                break;
            }
        }
        if end - start >= 2
            && let Some((num_cols, assignments)) =
                match_table_columns(&rows[start..end], &page.runs, min_col_gap)
        {
            let table_idx = page.tables.len();
            let num_rows = end - start;
            page.tables.push(DetectedTable { num_rows, num_cols });
            for (r, row_assign) in assignments.into_iter().enumerate() {
                for (run_idx, col) in row_assign {
                    page.runs[run_idx].role = if r == 0 {
                        RunRole::TableHeader {
                            table_idx,
                            row: r,
                            col,
                        }
                    } else {
                        RunRole::TableCell {
                            table_idx,
                            row: r,
                            col,
                        }
                    };
                }
            }
        }
        i = end;
    }
}

type MatchedTableColumns = (usize, Vec<Vec<(usize, usize)>>);

fn match_table_columns(
    rows: &[(f32, Vec<usize>)],
    runs: &[TextRunInfo],
    min_col_gap: f32,
) -> Option<MatchedTableColumns> {
    let num_cols = rows.iter().map(|(_, r)| r.len()).max()?;
    if num_cols < 2 {
        return None;
    }

    // Compute average X anchor for each column from rows containing all `num_cols` cells.
    let mut col_sums = vec![0.0_f32; num_cols];
    let mut full_rows = 0_usize;
    for (_, row_runs) in rows {
        if row_runs.len() == num_cols {
            full_rows += 1;
            for (col, &run_idx) in row_runs.iter().enumerate() {
                col_sums[col] += runs[run_idx].pos.x;
            }
        }
    }
    if full_rows == 0 {
        return None;
    }
    let col_anchors: Vec<f32> = col_sums.iter().map(|s| s / full_rows as f32).collect();
    for pair in col_anchors.windows(2) {
        if pair[1] - pair[0] < min_col_gap {
            return None;
        }
    }

    // Guard against misclassifying two-column full-page prose as a 2-column table.
    if num_cols == 2 {
        let total_cells: usize = rows.iter().map(|(_, r)| r.len()).sum();
        let total_chars: usize = rows
            .iter()
            .flat_map(|(_, r)| r.iter())
            .map(|&idx| runs[idx].text.trim().chars().count())
            .sum();
        if total_cells > 0 && total_chars / total_cells > 80 {
            return None;
        }
    }

    let mut col_min_x = vec![f32::INFINITY; num_cols];
    let mut col_max_x = vec![f32::NEG_INFINITY; num_cols];
    let mut assignments: Vec<Vec<(usize, usize)>> = Vec::with_capacity(rows.len());

    for (_, row_runs) in rows {
        let mut used_cols: HashSet<usize> = HashSet::with_capacity(row_runs.len());
        let mut row_assign: Vec<(usize, usize)> = Vec::with_capacity(row_runs.len());
        for &run_idx in row_runs {
            let x = runs[run_idx].pos.x;
            let (best_col, best_dist) = col_anchors
                .iter()
                .enumerate()
                .map(|(c, &ax)| (c, (x - ax).abs()))
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            let max_tol = {
                let left_gap = if best_col > 0 {
                    (col_anchors[best_col] - col_anchors[best_col - 1]) * 0.48
                } else {
                    f32::INFINITY
                };
                let right_gap = if best_col + 1 < num_cols {
                    (col_anchors[best_col + 1] - col_anchors[best_col]) * 0.48
                } else {
                    f32::INFINITY
                };
                left_gap.min(right_gap).max(min_col_gap * 0.5)
            };
            if best_dist > max_tol || !used_cols.insert(best_col) {
                return None;
            }
            col_min_x[best_col] = col_min_x[best_col].min(x);
            col_max_x[best_col] = col_max_x[best_col].max(x);
            row_assign.push((run_idx, best_col));
        }
        assignments.push(row_assign);
    }

    // Verify column intervals are strictly separated left-to-right.
    for c in 0..num_cols - 1 {
        if col_max_x[c] + 1.0 >= col_min_x[c + 1] {
            return None;
        }
    }

    Some((num_cols, assignments))
}

fn normalize_document_headings(pages: &mut [ParsedPage]) {
    let mut min_raw: Option<u8> = None;
    for page in pages.iter() {
        for elem in &page.elems {
            match elem {
                PageElem::TextBlock { parts, .. } => {
                    for part in parts {
                        if let TextBlockPart::Run { run_idx, .. } = part
                            && let RunRole::Heading(lvl) = page.runs[*run_idx].role
                        {
                            min_raw = Some(min_raw.map_or(lvl, |m| m.min(lvl)));
                        }
                    }
                }
                PageElem::FormText {
                    kind: DetectedKind::Heading(lvl),
                    ..
                } => {
                    min_raw = Some(min_raw.map_or(*lvl, |m| m.min(*lvl)));
                }
                _ => {}
            }
        }
    }

    let Some(min_lvl) = min_raw else {
        return;
    };
    let shift = min_lvl.saturating_sub(1);
    let mut prev_level: Option<u8> = None;

    for page in pages.iter_mut() {
        for elem in &mut page.elems {
            match elem {
                PageElem::TextBlock { parts, .. } => {
                    for part in parts {
                        if let TextBlockPart::Run { run_idx, .. } = part
                            && let RunRole::Heading(raw) = page.runs[*run_idx].role
                        {
                            let shifted = raw.saturating_sub(shift).max(1);
                            let normalized = match prev_level {
                                None => 1,
                                Some(prev) => shifted.min(prev.saturating_add(1)).clamp(1, 6),
                            };
                            page.runs[*run_idx].role = RunRole::Heading(normalized);
                            prev_level = Some(normalized);
                        }
                    }
                }
                PageElem::FormText {
                    kind: DetectedKind::Heading(raw),
                    ..
                } => {
                    let shifted = raw.saturating_sub(shift).max(1);
                    let normalized = match prev_level {
                        None => 1,
                        Some(prev) => shifted.min(prev.saturating_add(1)).clamp(1, 6),
                    };
                    *raw = normalized;
                    prev_level = Some(normalized);
                }
                _ => {}
            }
        }
    }
}

/// More pictures than this on one page are the parts of one drawing, so they become one figure.
const MAX_FIGURES_PER_PAGE: usize = 20;

struct EmitPageState {
    next_mcid: i64,
    artifacts: usize,
    out: Vec<Operation>,
    items: Vec<EmittedItem>,
    table_cell_mcids: HashMap<(usize, usize, usize), Vec<i64>>,
}

fn emit_tagged_page_operations(parsed: &ParsedPage, body_size: f32) -> EmittedPage {
    let mut emit = EmitPageState {
        next_mcid: 0,
        artifacts: 0,
        out: Vec::with_capacity(parsed.elems.len() * 2 + 32),
        items: Vec::new(),
        table_cell_mcids: HashMap::new(),
    };

    let figures = parsed
        .elems
        .iter()
        .filter(|elem| matches!(elem, PageElem::Figure { .. }))
        .count();
    let join_figures = figures > MAX_FIGURES_PER_PAGE;
    let mut in_figure = false;
    let mut open_figure_alt: Option<&str> = None;
    for elem in &parsed.elems {
        if in_figure {
            match elem {
                PageElem::Figure { op, alt }
                    if alt.is_none() || alt.as_deref() == open_figure_alt =>
                {
                    emit.out.push(op.clone());
                    continue;
                }
                PageElem::VectorArtifact(vops) => {
                    emit.out.extend(vops.iter().cloned());
                    continue;
                }
                PageElem::RawOp(op)
                    if !matches!(op, Operation::BeginMarked { .. } | Operation::EndMarked) =>
                {
                    emit.out.push(op.clone());
                    continue;
                }
                _ => {
                    emit.out.push(Operation::EndMarked);
                    in_figure = false;
                    open_figure_alt = None;
                }
            }
        }
        match elem {
            PageElem::RawOp(op) => emit.out.push(op.clone()),
            PageElem::Figure { op, alt } => {
                let mcid = emit.next_mcid;
                emit.next_mcid += 1;
                emit.out.push(make_bdc("Figure", mcid));
                emit.out.push(op.clone());
                if join_figures {
                    in_figure = true;
                    open_figure_alt = alt.as_deref();
                } else {
                    emit.out.push(Operation::EndMarked);
                }
                emit.items.push(EmittedItem::Figure {
                    mcid,
                    alt: alt.clone(),
                });
            }
            PageElem::FormText { op, kind } => {
                let mcid = emit.next_mcid;
                emit.next_mcid += 1;
                emit.out.push(make_bdc(kind.pdf_tag(), mcid));
                emit.out.push(op.clone());
                emit.out.push(Operation::EndMarked);
                match *kind {
                    DetectedKind::Heading(level) => {
                        emit.items.push(EmittedItem::Heading { level, mcid });
                    }
                    DetectedKind::Paragraph => emit.items.push(EmittedItem::Paragraph { mcid }),
                    DetectedKind::ListItem => emit.items.push(EmittedItem::ListItem { mcid }),
                    DetectedKind::Figure => {
                        emit.items.push(EmittedItem::Figure { mcid, alt: None });
                    }
                }
            }
            PageElem::VectorArtifact(vops) => {
                emit.out.push(make_artifact_bmc());
                emit.out.extend(vops.iter().cloned());
                emit.out.push(Operation::EndMarked);
                emit.artifacts += 1;
            }
            PageElem::TextBlock {
                has_end_text,
                saw_preserved_marked,
                parts,
            } => {
                emit_text_block(
                    *has_end_text,
                    *saw_preserved_marked,
                    parts,
                    &parsed.runs,
                    body_size,
                    &mut emit,
                );
            }
        }
    }

    if in_figure {
        emit.out.push(Operation::EndMarked);
    }

    EmittedPage {
        ops: emit.out,
        items: emit.items,
        table_cell_mcids: emit.table_cell_mcids,
        mcid_count: usize::try_from(emit.next_mcid).unwrap_or(0),
        artifacts: emit.artifacts,
    }
}

enum CoalescedPart {
    RawOp(Operation),
    Run { role: RunRole, ops: Vec<Operation> },
}

fn emit_text_block(
    has_end_text: bool,
    saw_preserved_marked: bool,
    parts: &[TextBlockPart],
    runs: &[TextRunInfo],
    body_size: f32,
    emit: &mut EmitPageState,
) {
    // Coalesce vertically-adjacent same-role runs inside the same BT..ET when they belong to the
    // same paragraph or heading (never merging distinct list items, table cells, or split columns).
    let mut coalesced: Vec<CoalescedPart> = Vec::with_capacity(parts.len());
    let mut prev_meta: Option<(RunRole, f32, f32)> = None;

    for part in parts {
        match part {
            TextBlockPart::RawOp(op) => {
                prev_meta = None;
                coalesced.push(CoalescedPart::RawOp(op.clone()));
            }
            TextBlockPart::Run { run_idx, ops } => {
                let info = &runs[*run_idx];
                let eff = if info.effective_size > 0.0 {
                    info.effective_size
                } else {
                    body_size
                };
                let can_merge = if let Some((prev_role, prev_size, prev_x)) = prev_meta {
                    match (prev_role, info.role) {
                        (RunRole::Paragraph, RunRole::Paragraph)
                        | (RunRole::Heading(_), RunRole::Heading(_))
                            if prev_role == info.role && !info.same_line_split =>
                        {
                            let gap_limit = prev_size.max(eff).max(1.0) * 1.8;
                            let x_limit = prev_size.max(eff).max(1.0) * 4.0;
                            info.leading_dy.abs() <= gap_limit
                                && (info.pos.x - prev_x).abs() <= x_limit
                        }
                        (RunRole::Raw, RunRole::Raw) => true,
                        _ => false,
                    }
                } else {
                    false
                };

                if can_merge {
                    if let Some(CoalescedPart::Run { ops: prev_ops, .. }) = coalesced.last_mut() {
                        prev_ops.extend(ops.iter().cloned());
                    }
                    if let Some((_, prev_size, _)) = prev_meta.as_mut() {
                        *prev_size = prev_size.max(eff);
                    }
                } else {
                    prev_meta = Some((info.role, eff, info.pos.x));
                    coalesced.push(CoalescedPart::Run {
                        role: info.role,
                        ops: ops.clone(),
                    });
                }
            }
        }
    }

    let push_emitted_item = |role: RunRole, mcid: i64, emit: &mut EmitPageState| match role {
        RunRole::Heading(level) => emit.items.push(EmittedItem::Heading { level, mcid }),
        RunRole::Paragraph => emit.items.push(EmittedItem::Paragraph { mcid }),
        RunRole::ListItem => emit.items.push(EmittedItem::ListItem { mcid }),
        RunRole::TableHeader {
            table_idx,
            row,
            col,
        }
        | RunRole::TableCell {
            table_idx,
            row,
            col,
        } => {
            emit.table_cell_mcids
                .entry((table_idx, row, col))
                .or_default()
                .push(mcid);
            emit.items.push(EmittedItem::Table { table_idx });
        }
        RunRole::PaginationArtifact | RunRole::Raw => {}
    };

    if !saw_preserved_marked && coalesced.len() == 1 {
        if let Some(CoalescedPart::Run { role, ops: run_ops }) = coalesced.into_iter().next() {
            if let Some(tag) = role.pdf_tag() {
                let mcid = emit.next_mcid;
                emit.next_mcid += 1;
                emit.out.push(make_bdc(tag, mcid));
                emit.out.push(Operation::BeginText);
                emit.out.extend(run_ops);
                if has_end_text {
                    emit.out.push(Operation::EndText);
                }
                emit.out.push(Operation::EndMarked);
                push_emitted_item(role, mcid, emit);
            } else if role == RunRole::PaginationArtifact {
                emit.out.push(make_pagination_artifact_bdc());
                emit.out.push(Operation::BeginText);
                emit.out.extend(run_ops);
                if has_end_text {
                    emit.out.push(Operation::EndText);
                }
                emit.out.push(Operation::EndMarked);
                emit.artifacts += 1;
            } else {
                emit.out.push(Operation::BeginText);
                emit.out.extend(run_ops);
                if has_end_text {
                    emit.out.push(Operation::EndText);
                }
            }
        }
        return;
    }

    emit.out.push(Operation::BeginText);
    for part in coalesced {
        match part {
            CoalescedPart::RawOp(op) => emit.out.push(op),
            CoalescedPart::Run { role, ops: run_ops } => {
                if let Some(tag) = role.pdf_tag() {
                    let mcid = emit.next_mcid;
                    emit.next_mcid += 1;
                    emit.out.push(make_bdc(tag, mcid));
                    emit.out.extend(run_ops);
                    emit.out.push(Operation::EndMarked);
                    push_emitted_item(role, mcid, emit);
                } else if role == RunRole::PaginationArtifact {
                    emit.out.push(make_pagination_artifact_bdc());
                    emit.out.extend(run_ops);
                    emit.out.push(Operation::EndMarked);
                    emit.artifacts += 1;
                } else {
                    emit.out.extend(run_ops);
                }
            }
        }
    }
    if has_end_text {
        emit.out.push(Operation::EndText);
    }
}

fn tag_page_link_annotations(
    file: &File,
    page: &Page,
    page_idx: usize,
    parsed: &ParsedPage,
    edit: &mut Edit,
    editor: &mut TagEditor,
    report: &mut AutoTagReport,
) -> Result<Option<Vec<Object>>, InteractiveError> {
    let doc_root = editor.root();
    let annots_obj = file.get(page.dict(), "Annots");
    let Some(annots) = annots_obj.as_array() else {
        return Ok(None);
    };
    if annots.is_empty() {
        return Ok(None);
    }

    let mut updated_annots: Vec<Object> = Vec::with_capacity(annots.len());
    let mut annots_array_changed = false;

    for item in annots {
        let resolved = file.resolve(item);
        let Some(dict) = resolved.as_dict() else {
            updated_annots.push(item.clone());
            continue;
        };
        if read::name_text(file, dict, "Subtype").as_deref() != Some("Link") {
            updated_annots.push(item.clone());
            continue;
        }
        let flags = file.get(dict, "F").as_int().unwrap_or(0);
        if (flags & (1 | 2 | 32)) != 0 {
            updated_annots.push(item.clone());
            continue;
        }

        let contents = resolve_link_contents(file, dict, parsed);
        let link_node = editor.add_child(doc_root, "Link")?;
        if let Ok(node) = editor.node_mut(link_node) {
            node.page_index = Some(page_idx);
        }
        let sp_key = editor.reserve_parent_tree_node(link_node);

        let annot_ref = if let Some(existing_ref) = item.as_reference() {
            edit.update_dict(existing_ref, |ad| {
                ad.set("StructParent", sp_key);
                if read::text(file, ad, "Contents").is_none_or(|c| c.trim().is_empty()) {
                    ad.set("Contents", PdfString::from_text(&contents));
                }
            })?;
            updated_annots.push(item.clone());
            existing_ref
        } else {
            let mut promoted = dict.clone();
            promoted.set("StructParent", sp_key);
            if read::text(file, &promoted, "Contents").is_none_or(|c| c.trim().is_empty()) {
                promoted.set("Contents", PdfString::from_text(&contents));
            }
            let new_ref = edit.add(promoted);
            updated_annots.push(Object::Reference(new_ref));
            annots_array_changed = true;
            new_ref
        };

        editor.add_objr(link_node, annot_ref, Some(page_idx))?;
        report.links += 1;
    }

    Ok(annots_array_changed.then_some(updated_annots))
}

fn resolve_link_contents(file: &File, dict: &Dict, parsed: &ParsedPage) -> String {
    if let Some(existing) = read::text(file, dict, "Contents")
        && !existing.trim().is_empty()
    {
        return existing;
    }
    if let Some(action) = file.get(dict, "A").as_dict()
        && let Some(uri) = read::text(file, action, "URI")
        && !uri.trim().is_empty()
    {
        return uri;
    }
    if let Some(link_rect) = read::rect(file, dict, "Rect")
        && !link_rect.is_empty()
    {
        let mut overlapped: Vec<&str> = Vec::new();
        for run in &parsed.runs {
            let trimmed = run.text.trim();
            if !trimmed.is_empty() && !run.bbox.intersect(link_rect).is_empty() {
                overlapped.push(trimmed);
            }
        }
        if !overlapped.is_empty() {
            return overlapped.join(" ");
        }
    }
    if dict.contains_key("Dest")
        || file
            .get(dict, "A")
            .as_dict()
            .and_then(|a| read::name_text(file, a, "S"))
            .as_deref()
            == Some("GoTo")
    {
        return "Internal link".to_owned();
    }
    "Link".to_owned()
}

fn make_bdc(tag: &str, mcid: i64) -> Operation {
    let mut props = Dict::new();
    props.set("MCID", mcid);
    Operation::BeginMarked {
        tag: Name::new(tag),
        properties: Some(Properties::Inline(Arc::new(props))),
    }
}

fn make_artifact_bmc() -> Operation {
    Operation::BeginMarked {
        tag: Name::new("Artifact"),
        properties: None,
    }
}

fn make_pagination_artifact_bdc() -> Operation {
    let mut props = Dict::new();
    props.set("Type", Object::name("Pagination"));
    Operation::BeginMarked {
        tag: Name::new("Artifact"),
        properties: Some(Properties::Inline(Arc::new(props))),
    }
}

const fn is_path_construction_op(op: &Operation) -> bool {
    matches!(
        op,
        Operation::MoveTo(_)
            | Operation::LineTo(_)
            | Operation::CurveTo(..)
            | Operation::CurveFromCurrent(..)
            | Operation::CurveToFinal(..)
            | Operation::ClosePath
            | Operation::Rectangle { .. }
    )
}

fn effective_text_size(font_size: f32, text_scale: f32, ctm: Matrix) -> f32 {
    let ctm_scale = ctm.d.hypot(ctm.c).max(ctm.a.hypot(ctm.b)).max(1e-3);
    (font_size * text_scale * ctm_scale).abs()
}

fn classify_text_block(
    text: &str,
    effective_size: f32,
    body_size: f32,
    options: &AutoTagOptions,
) -> DetectedKind {
    let trimmed = text.trim();
    if is_bullet_or_numbered_item(trimmed) {
        return DetectedKind::ListItem;
    }
    let ratio = if body_size > 0.1 {
        effective_size / body_size
    } else {
        1.0
    };
    if ratio >= options.h1_ratio {
        DetectedKind::Heading(1)
    } else if ratio >= options.h2_ratio {
        DetectedKind::Heading(2)
    } else if ratio >= options.h3_ratio {
        DetectedKind::Heading(3)
    } else {
        DetectedKind::Paragraph
    }
}

fn is_bullet_or_numbered_item(trimmed: &str) -> bool {
    if trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("\u{2022}")
        || trimmed.starts_with("\u{2023}")
        || trimmed.starts_with("\u{25E6}")
        || trimmed.starts_with("\u{2043}")
    {
        return true;
    }
    // Check numbered prefix like "1. " or "12) ".
    let digits_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits_len) {
        let rest = &trimmed[digits_len..];
        if rest.starts_with(". ") || rest.starts_with(") ") {
            return true;
        }
    }
    false
}

fn collect_font_sizes(ops: &[Operation], sizes: &mut Vec<f32>) {
    let mut ctm = Matrix::IDENTITY;
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut current_size = 0.0_f32;
    let mut text_scale = 1.0_f32;
    for op in ops {
        match op {
            Operation::Save => ctm_stack.push(ctm),
            Operation::Restore => ctm = ctm_stack.pop().unwrap_or(Matrix::IDENTITY),
            Operation::Concat(m) => ctm = m.concat(ctm),
            Operation::BeginText => text_scale = 1.0,
            Operation::Font { size, .. } => current_size = size.abs(),
            Operation::TextMatrix(tm) => {
                let s = tm.d.hypot(tm.c).max(tm.a.hypot(tm.b));
                if s > 0.0 {
                    text_scale = s;
                }
            }
            Operation::ShowText(_)
            | Operation::ShowAdjusted(_)
            | Operation::NextLineShow(_)
            | Operation::NextLineShowSpaced { .. } => {
                let eff = effective_text_size(current_size, text_scale, ctm);
                if eff > 0.5 && eff.is_finite() {
                    sizes.push(eff);
                }
            }
            _ => {}
        }
    }
}

fn median_font_size(sizes: &mut [f32]) -> Option<f32> {
    if sizes.is_empty() {
        return None;
    }
    sizes.sort_by(|a, b| a.total_cmp(b));
    Some(sizes[sizes.len() / 2])
}

fn read_page_content(file: &File, page: &Page) -> Vec<u8> {
    let contents = file.get(page.dict(), "Contents");
    let parts = match &contents {
        Object::Array(arr) => arr.as_slice(),
        single => std::slice::from_ref(single),
    };
    let mut out = Vec::new();
    for part in parts {
        if let Object::Stream(stream) = file.resolve(part) {
            out.extend_from_slice(&file.stream_bytes(&stream).data);
            out.push(b'\n');
        }
    }
    out
}

fn collect_mcid_property_names(file: &File, page: &Page) -> HashMap<Name, i64> {
    let mut names = HashMap::new();
    let Some(res_obj) = page.attribute("Resources") else {
        return names;
    };
    let Some(res) = file.resolve(res_obj).as_dict().cloned() else {
        return names;
    };
    if let Some(props) = file.get(&res, "Properties").as_dict() {
        for (name, val) in props.iter() {
            if let Some(dict) = file.resolve(val).as_dict()
                && let Some(Object::Int(mcid)) = dict.get("MCID")
            {
                names.insert(name.clone(), *mcid);
            }
        }
    }
    names
}

fn collect_xobject_kinds(
    file: &File,
    page: &Page,
    body_size: f32,
    options: &AutoTagOptions,
) -> HashMap<Name, XObjectTagKind> {
    let mut kinds = HashMap::new();
    let Some(res_obj) = page.attribute("Resources") else {
        return kinds;
    };
    let Some(res) = file.resolve(res_obj).as_dict().cloned() else {
        return kinds;
    };
    if let Some(xobjs) = file.get(&res, "XObject").as_dict() {
        for (name, val) in xobjs.iter() {
            let Object::Stream(stream) = file.resolve(val) else {
                continue;
            };
            let subtype = file.get(&stream.dict, "Subtype");
            let Some(subtype_name) = subtype.as_name() else {
                continue;
            };
            if *subtype_name == "Image" {
                kinds.insert(name.clone(), XObjectTagKind::Image);
            } else if *subtype_name == "Form" {
                if stream.dict.contains_key("StructParents") {
                    kinds.insert(name.clone(), XObjectTagKind::AlreadyStructuredForm);
                    continue;
                }
                let form_bytes = file.stream_bytes(&stream).data;
                let form_ops: Vec<Operation> = OperationParser::new(&form_bytes, 64).collect();
                let form_has_image = form_xobject_has_image(file, &stream.dict, &form_ops);
                let kind = classify_form_xobject(&form_ops, form_has_image, body_size, options);
                kinds.insert(name.clone(), kind);
            }
        }
    }
    kinds
}

fn form_xobject_has_image(file: &File, form_dict: &Dict, ops: &[Operation]) -> bool {
    if ops.iter().any(|op| matches!(op, Operation::InlineImage(_))) {
        return true;
    }
    let res_obj = file.get(form_dict, "Resources");
    let Some(res) = res_obj.as_dict() else {
        return false;
    };
    let xobjs_obj = file.get(res, "XObject");
    let Some(xobjs) = xobjs_obj.as_dict() else {
        return false;
    };
    xobjs.iter().any(|(_, val)| {
        matches!(file.resolve(val), Object::Stream(s)
            if file.get(&s.dict, "Subtype").as_name().is_some_and(|n| *n == "Image"))
    })
}

fn classify_form_xobject(
    ops: &[Operation],
    has_image: bool,
    body_size: f32,
    options: &AutoTagOptions,
) -> XObjectTagKind {
    let mut text = String::new();
    let mut local_size = body_size;
    let mut max_size = 0.0_f32;
    let mut text_scale = 1.0_f32;
    for op in ops {
        match op {
            Operation::BeginText => text_scale = 1.0,
            Operation::Font { size, .. } => local_size = size.abs(),
            Operation::TextMatrix(tm) => {
                let s = tm.d.hypot(tm.c).max(tm.a.hypot(tm.b));
                if s > 0.0 {
                    text_scale = s;
                }
            }
            Operation::ShowText(s)
            | Operation::NextLineShow(s)
            | Operation::NextLineShowSpaced { text: s, .. } => {
                max_size = max_size.max((local_size * text_scale).abs());
                text.push_str(&decode_pdf_doc(s.as_bytes()));
            }
            Operation::ShowAdjusted(arr) => {
                max_size = max_size.max((local_size * text_scale).abs());
                for item in arr.iter() {
                    if let TextItem::Text(s) = item {
                        text.push_str(&decode_pdf_doc(s.as_bytes()));
                    }
                }
            }
            _ => {}
        }
    }
    if !text.trim().is_empty() {
        let eff = if max_size > 0.0 { max_size } else { body_size };
        XObjectTagKind::Form(classify_text_block(&text, eff, body_size, options))
    } else if has_image {
        XObjectTagKind::Form(DetectedKind::Figure)
    } else {
        XObjectTagKind::ArtifactForm
    }
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<TagNodeId>();
    assert_shared::<TagChild>();
    assert_shared::<TagNode>();
    assert_shared::<TagEditor>();
    assert_shared::<TagOverwritePolicy>();
    assert_shared::<AutoTagOptions>();
    assert_shared::<AutoTagReport>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::OpenOptions;

    fn make_untagged_pdf(content: &str) -> File {
        let raw = format!(
            "%PDF-1.7\n\
             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj\n\
             4 0 obj << /Length {} >>\nstream\n{content}\nendstream\nendobj\n\
             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
             trailer << /Root 1 0 R >>\nstartxref\n0\n%%EOF\n",
            content.len()
        );
        File::open(Arc::from(raw.into_bytes()), &OpenOptions::default()).expect("opens")
    }

    #[test]
    fn auto_tag_classifies_headings_paragraphs_lists_and_figures() {
        let content = "\
BT /F1 24 Tf 72 720 Td (Annual Report) Tj ET
BT /F1 12 Tf 72 680 Td (First body paragraph line.) Tj ET
BT /F1 12 Tf 72 660 Td (Second body paragraph line.) Tj ET
BT /F1 12 Tf 72 640 Td (- Bullet item one) Tj ET
BT /F1 12 Tf 72 620 Td (- Bullet item two) Tj ET
10 10 80 40 re f
q 80 0 0 40 72 500 cm /Im1 Do Q";
        let raw = format!(
            "%PDF-1.7\n\
             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> /XObject << /Im1 6 0 R >> >> >> endobj\n\
             4 0 obj << /Length {} >>\nstream\n{content}\nendstream\nendobj\n\
             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
             6 0 obj << /Type /XObject /Subtype /Image /Width 1 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray /Length 1 >>\nstream\n\x00\nendstream\nendobj\n\
             trailer << /Root 1 0 R >>\nstartxref\n0\n%%EOF\n",
            content.len()
        );
        let file = File::open(Arc::from(raw.into_bytes()), &OpenOptions::default()).expect("opens");

        let opts = AutoTagOptions {
            language: Some("en-US".to_owned()),
            ..Default::default()
        };
        let (tagged, report) = auto_tag_pdf(&file, &opts).expect("auto-tags");

        assert_eq!(report.pages_tagged, 1);
        assert_eq!(report.headings, 1);
        assert_eq!(report.paragraphs, 2);
        assert_eq!(report.lists, 1);
        assert_eq!(report.list_items, 2);
        assert_eq!(report.figures, 1);
        assert_eq!(report.artifacts, 1);
        assert_eq!(report.figures_missing_alt.len(), 1);
        assert_eq!(report.total_mcids, 6);

        let root = tagged.root();
        assert_eq!(
            tagged
                .get(&root, "MarkInfo")
                .as_dict()
                .and_then(|d| tagged.get(d, "Marked").as_bool()),
            Some(true)
        );
        assert_eq!(
            tagged
                .get(&root, "ViewerPreferences")
                .as_dict()
                .and_then(|d| tagged.get(d, "DisplayDocTitle").as_bool()),
            Some(true)
        );
        assert!(tagged.get(&root, "StructTreeRoot").as_dict().is_some());

        // Round-trip through TagEditor::load, edit alt text, reorder, and commit.
        let mut editor = TagEditor::load(&tagged);
        let root_id = editor.root();
        let children = editor.node(root_id).expect("root").children.clone();
        assert_eq!(children.len(), 5); // H1, P, P, L, Figure
        assert_eq!(editor.node(children[0]).expect("h1").role, "H1");
        assert_eq!(editor.node(children[3]).expect("list").role, "L");
        assert_eq!(editor.node(children[4]).expect("fig").role, "Figure");
        assert_eq!(
            editor.node(children[4]).expect("fig").alt,
            None,
            "auto_tag_pdf must never invent fake Figure alt text"
        );

        editor
            .set_alt_text(children[4], Some("Revenue Chart".to_owned()))
            .expect("sets alt");
        editor.set_role(children[0], "Title").expect("changes role");
        let mut reversed = children.clone();
        reversed.reverse();
        editor
            .reorder_children(root_id, &reversed)
            .expect("reorders");

        let recommitted = editor.commit(&tagged).expect("commits");
        let reloaded = TagEditor::load(&recommitted);
        let reloaded_children = reloaded
            .node(reloaded.root())
            .expect("root")
            .children
            .clone();
        assert_eq!(reloaded_children.len(), 5);
        assert_eq!(
            reloaded
                .node(reloaded_children[0])
                .expect("fig")
                .alt
                .as_deref(),
            Some("Revenue Chart")
        );
        assert_eq!(
            reloaded.node(reloaded_children[4]).expect("title").role,
            "Title"
        );
    }

    #[test]
    fn tag_editor_add_and_remove_nodes() {
        let file = make_untagged_pdf("BT /F1 12 Tf 10 10 Td (Hi) Tj ET");
        let mut editor = TagEditor::load(&file);
        let root = editor.root();
        let sect = editor.add_child(root, "Sect").expect("adds Sect");
        let p = editor.add_child(sect, "P").expect("adds P");
        editor.set_lang(p, Some("fr-FR".to_owned())).expect("lang");
        editor
            .set_actual_text(p, Some("Bonjour".to_owned()))
            .expect("actual");

        let saved = editor.commit(&file).expect("commits");
        let mut reloaded = TagEditor::load(&saved);
        assert!(reloaded.dump_tree().contains("<Sect>"));
        assert!(reloaded.dump_tree().contains("Bonjour"));

        let sect_id = reloaded.node(reloaded.root()).expect("root").children[0];
        reloaded.remove_node(sect_id).expect("removes subtree");
        assert!(
            reloaded
                .node(reloaded.root())
                .expect("root")
                .children
                .is_empty()
        );
    }

    #[test]
    fn tag_editor_preserves_interleaved_kids_objr_multipage_mcr_and_extras() {
        // Two-page tagged PDF with interleaved [MCID 0, <Link> with OBJR, MCID 1 on page 2],
        // /A, /C, /IDTree, /ClassMap, /Namespaces, and annotation /StructParent in /ParentTree.
        let raw = "\
%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R /StructTreeRoot 10 0 R /MarkInfo << /Marked true >> >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 612 792] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /StructParents 0 /Annots [5 0 R] >> endobj
4 0 obj << /Type /Page /Parent 2 0 R /StructParents 1 >> endobj
5 0 obj << /Type /Annot /Subtype /Link /Rect [10 10 100 30] /StructParent 5 >> endobj
10 0 obj << /Type /StructTreeRoot /K 11 0 R /ParentTree 15 0 R /IDTree << /Names [(para1) 12 0 R] >> /ClassMap << /Lead << /O /Layout /TextAlign /Justify >> >> /Namespaces [16 0 R] >> endobj
11 0 obj << /Type /StructElem /S /Document /P 10 0 R /K [12 0 R] >> endobj
12 0 obj << /Type /StructElem /S /P /P 11 0 R /Pg 3 0 R /ID (para1) /A << /O /Table /Scope /Column >> /C /Lead /K [0 13 0 R << /Type /MCR /Pg 4 0 R /MCID 0 >>] >> endobj
13 0 obj << /Type /StructElem /S /Link /P 12 0 R /Pg 3 0 R /K << /Type /OBJR /Pg 3 0 R /Obj 5 0 R >> >> endobj
15 0 obj << /Nums [0 [12 0 R] 1 [12 0 R] 5 13 0 R] >> endobj
16 0 obj << /Type /Namespace /NS (http://iso.org/pdf2/ssn) >> endobj
trailer << /Root 1 0 R >>
startxref
0
%%EOF
";
        let file = File::open(Arc::from(raw.as_bytes().to_vec()), &OpenOptions::default())
            .expect("opens tagged pdf");

        let mut editor = TagEditor::load(&file);
        let root_id = editor.root();
        let p_id = editor.node(root_id).expect("root").children[0];
        let p_node = editor.node(p_id).expect("p node");
        assert_eq!(p_node.kids.len(), 3);
        assert_eq!(p_node.kids[0], TagChild::Mcid { page: 0, mcid: 0 });
        assert!(matches!(p_node.kids[1], TagChild::Elem(_)));
        assert_eq!(p_node.kids[2], TagChild::Mcid { page: 1, mcid: 0 });

        let link_id = match p_node.kids[1] {
            TagChild::Elem(id) => id,
            other => panic!("expected Elem kid, got {other:?}"),
        };
        let link_node = editor.node(link_id).expect("link node");
        assert_eq!(
            link_node.kids,
            vec![TagChild::Objr {
                obj: ObjRef::new(5, 0),
                page: Some(0),
            }]
        );

        editor
            .set_alt_text(p_id, Some("Paragraph with link".to_owned()))
            .expect("sets alt");
        let committed = editor.commit(&file).expect("commits");

        // Reload and verify lossless preservation of reading order, multi-page MCR, OBJR,
        // /A, /C, /IDTree, /ClassMap, /Namespaces, and annotation /StructParent key 5.
        let reloaded = TagEditor::load(&committed);
        let rp_id = reloaded.node(reloaded.root()).expect("root").children[0];
        let rp = reloaded.node(rp_id).expect("reloaded p");
        assert_eq!(rp.kids.len(), 3);
        assert_eq!(rp.kids[0], TagChild::Mcid { page: 0, mcid: 0 });
        assert!(matches!(rp.kids[1], TagChild::Elem(_)));
        assert_eq!(rp.kids[2], TagChild::Mcid { page: 1, mcid: 0 });

        let sr = committed
            .get(&committed.root(), "StructTreeRoot")
            .as_dict()
            .expect("StructTreeRoot")
            .clone();
        assert!(sr.contains_key("ClassMap"));
        assert!(sr.contains_key("Namespaces"));
        let id_entries = read_name_tree(&committed, sr.get("IDTree").expect("IDTree"));
        assert_eq!(id_entries.len(), 1);
        let p_obj_ref = id_entries[0].1.as_reference().expect("remapped P ref");
        let p_dict = committed
            .object(p_obj_ref)
            .as_dict()
            .expect("P dict")
            .clone();
        assert!(p_dict.contains_key("A"));
        assert!(p_dict.contains_key("C"));

        let pt_entries = read_number_tree(&committed, sr.get("ParentTree").expect("ParentTree"));
        // Non-page annotation /StructParent key 5 must be preserved and point to remapped Link.
        let link_pt = pt_entries
            .iter()
            .find(|(k, _)| *k == 5)
            .expect("annotation StructParent 5 preserved");
        let link_ref = link_pt.1.as_reference().expect("Link StructElem ref");
        let link_dict = committed
            .object(link_ref)
            .as_dict()
            .expect("Link dict")
            .clone();
        assert!(
            committed
                .get(&link_dict, "S")
                .as_name()
                .is_some_and(|n| *n == "Link")
        );

        // Removing P clears stale /StructParents on both pages.
        let mut editor2 = TagEditor::load(&committed);
        let p2 = editor2.node(editor2.root()).expect("root").children[0];
        editor2.remove_node(p2).expect("removes p");
        let cleared = editor2.commit(&committed).expect("commits after removal");
        assert!(
            !cleared
                .page(0)
                .expect("p0")
                .dict()
                .contains_key("StructParents")
        );
        assert!(
            !cleared
                .page(1)
                .expect("p1")
                .dict()
                .contains_key("StructParents")
        );
    }

    #[test]
    fn auto_tag_preserves_oc_layers_and_artifacts_splits_bt_and_tags_forms() {
        let form_content = "q 50 0 0 50 0 0 cm /Im1 Do Q";
        let page_content = "/OC /OC1 BDC\n\
             BT\n\
             /F1 24 Tf 72 720 Td (Big Title) Tj\n\
             /F1 12 Tf 0 -30 Td (Body sentence one.) Tj\n\
             0 -14 Td (Body sentence two.) Tj\n\
             0 -14 Td (- List entry) Tj\n\
             ET\n\
             EMC\n\
             /Artifact << /RuPdfStampId (s1) >> BDC\n\
             BT /F1 10 Tf 72 20 Td (Footer stamp) Tj ET\n\
             EMC\n\
             /Fm1 Do";
        let raw = format!(
            "%PDF-1.7\n\
             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> /XObject << /Fm1 6 0 R >> /Properties << /OC1 7 0 R >> >> >> endobj\n\
             4 0 obj << /Length {} >>\nstream\n{page_content}\nendstream\nendobj\n\
             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
             6 0 obj << /Type /XObject /Subtype /Form /BBox [0 0 50 50] /Resources << /XObject << /Im1 8 0 R >> >> /Length {} >>\nstream\n{form_content}\nendstream\nendobj\n\
             7 0 obj << /Type /OCG /Name (Layer 1) >> endobj\n\
             8 0 obj << /Type /XObject /Subtype /Image /Width 1 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray /Length 1 >>\nstream\n\x00\nendstream\nendobj\n\
             trailer << /Root 1 0 R >>\nstartxref\n0\n%%EOF\n",
            page_content.len(),
            form_content.len()
        );
        let file = File::open(Arc::from(raw.into_bytes()), &OpenOptions::default()).expect("opens");

        let (tagged, report) = auto_tag_pdf(&file, &AutoTagOptions::default()).expect("auto-tags");
        assert_eq!(report.headings, 1);
        assert_eq!(report.paragraphs, 1);
        assert_eq!(report.lists, 1);
        assert_eq!(report.list_items, 1);
        // Only /Fm1 (containing raster image /Im1) is tagged as Figure; Footer stamp inside
        // /Artifact is NOT tagged.
        assert_eq!(report.figures, 1);
        assert_eq!(report.figures_missing_alt.len(), 1);

        let page = tagged.page(0).expect("page 0");
        let rewritten = read_page_content(&tagged, &page);
        let ops: Vec<Operation> = OperationParser::new(&rewritten, 64).collect();
        let has_oc = ops.iter().any(|op| {
            matches!(
                op,
                Operation::BeginMarked { tag, properties: Some(Properties::Named(n)) }
                if *tag == "OC" && *n == "OC1"
            )
        });
        let has_artifact = ops.iter().any(|op| {
            matches!(
                op,
                Operation::BeginMarked { tag, properties: Some(Properties::Inline(d)) }
                if *tag == "Artifact" && d.contains_key("RuPdfStampId")
            )
        });
        assert!(has_oc, "auto_tag_pdf must preserve /OC /OC1 BDC");
        assert!(has_artifact, "auto_tag_pdf must preserve /Artifact BDC");
        let begin_count = ops
            .iter()
            .filter(|op| matches!(op, Operation::BeginMarked { .. }))
            .count();
        let end_count = ops
            .iter()
            .filter(|op| matches!(op, Operation::EndMarked))
            .count();
        assert_eq!(begin_count, end_count, "BDC/EMC must stay balanced");
    }

    #[test]
    fn auto_tag_marks_vector_lines_as_artifacts_and_never_invents_figure_alt() {
        let mut content = String::from("BT /F1 12 Tf 72 720 Td (Bordered document body.) Tj ET\n");
        for i in 0..25 {
            let y = 100 + i * 10;
            let _ = writeln!(content, "72 {y} m 540 {y} l S");
            let _ = writeln!(content, "72 {y} 468 8 re S");
        }
        content.push_str("q 100 0 0 60 72 400 cm /Im1 Do Q\n");
        let raw = format!(
            "%PDF-1.7\n\
             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> /XObject << /Im1 6 0 R >> >> >> endobj\n\
             4 0 obj << /Length {} >>\nstream\n{content}\nendstream\nendobj\n\
             5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
             6 0 obj << /Type /XObject /Subtype /Image /Width 1 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray /Length 1 >>\nstream\n\x00\nendstream\nendobj\n\
             trailer << /Root 1 0 R >>\nstartxref\n0\n%%EOF\n",
            content.len()
        );
        let file = File::open(Arc::from(raw.into_bytes()), &OpenOptions::default()).expect("opens");

        let (tagged, report) = auto_tag_pdf(&file, &AutoTagOptions::default()).expect("auto-tags");
        assert_eq!(
            report.figures, 1,
            "only the 1 raster image becomes a Figure"
        );
        assert_eq!(
            report.artifacts, 50,
            "all 50 vector lines/rects become /Artifact"
        );
        assert_eq!(report.figures_missing_alt.len(), 1);
        assert!(
            report.warnings.iter().any(|w| w.contains("/Alt")),
            "expected missing /Alt warning: {:?}",
            report.warnings
        );

        let editor = TagEditor::load(&tagged);
        let figures: Vec<&TagNode> = editor
            .preorder()
            .into_iter()
            .map(|(_, n)| n)
            .filter(|n| n.role == "Figure")
            .collect();
        assert_eq!(figures.len(), 1);
        assert_eq!(figures[0].alt, None, "must not invent 'Figure' alt text");

        let page = tagged.page(0).expect("page 0");
        assert_eq!(
            tagged
                .get(page.dict(), "Tabs")
                .as_name()
                .map(|n| n.to_text().into_owned()),
            Some("S".to_owned())
        );
        let ops: Vec<Operation> =
            OperationParser::new(&read_page_content(&tagged, &page), 64).collect();
        let artifact_count = ops
            .iter()
            .filter(|op| matches!(op, Operation::BeginMarked { tag, .. } if *tag == "Artifact"))
            .count();
        assert_eq!(artifact_count, 50);
    }

    #[test]
    fn auto_tag_normalizes_headings_monotonically_with_zero_level_jumps() {
        let content = "\
BT /F1 24 Tf 72 720 Td (Main Heading) Tj ET
BT /F1 12 Tf 72 690 Td (Body paragraph one for median.) Tj ET
BT /F1 12 Tf 72 670 Td (Body paragraph two for median.) Tj ET
BT /F1 12 Tf 72 650 Td (Body paragraph three for median.) Tj ET
BT /F1 12 Tf 72 630 Td (Body paragraph four for median.) Tj ET
BT /F1 14 Tf 72 600 Td (Smaller Subheading) Tj ET
BT /F1 12 Tf 72 580 Td (More body text.) Tj ET
BT /F1 18 Tf 72 540 Td (Medium Section Heading) Tj ET";
        let file = make_untagged_pdf(content);

        let (tagged, report) = auto_tag_pdf(&file, &AutoTagOptions::default()).expect("auto-tags");
        assert_eq!(report.headings, 3);

        let editor = TagEditor::load(&tagged);
        let headings: Vec<String> = editor
            .preorder()
            .into_iter()
            .map(|(_, n)| n.role.clone())
            .filter(|r| matches!(r.as_str(), "H1" | "H2" | "H3" | "H4" | "H5" | "H6"))
            .collect();
        assert_eq!(headings, vec!["H1", "H2", "H2"]);
    }

    #[test]
    fn auto_tag_emits_tables_link_objr_and_pagination_artifacts() {
        // Two-page PDF with repeated top header + bottom page number, a 3x3 tabular grid,
        // and a Link annotation without /Contents.
        let page1_content = "\
BT /F1 10 Tf 72 760 Td (Quarterly Report Header) Tj ET
BT /F1 12 Tf 72 680 Td (Item) Tj ET
BT /F1 12 Tf 220 680 Td (Qty) Tj ET
BT /F1 12 Tf 360 680 Td (Price) Tj ET
BT /F1 12 Tf 72 660 Td (Apples) Tj ET
BT /F1 12 Tf 220 660 Td (10) Tj ET
BT /F1 12 Tf 360 660 Td ($5.00) Tj ET
BT /F1 12 Tf 72 640 Td (Oranges) Tj ET
BT /F1 12 Tf 220 640 Td (20) Tj ET
BT /F1 12 Tf 360 640 Td ($8.00) Tj ET
BT /F1 12 Tf 72 580 Td (Visit Example) Tj ET
BT /F1 10 Tf 280 30 Td (Page 1 of 2) Tj ET";
        let page2_content = "\
BT /F1 10 Tf 72 760 Td (Quarterly Report Header) Tj ET
BT /F1 12 Tf 72 680 Td (Second page paragraph.) Tj ET
BT /F1 10 Tf 280 30 Td (Page 2 of 2) Tj ET";
        let raw = format!(
            "%PDF-1.7\n\
             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 612 792] >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 5 0 R /Annots [7 0 R] /Resources << /Font << /F1 8 0 R >> >> >> endobj\n\
             4 0 obj << /Type /Page /Parent 2 0 R /Contents 6 0 R /Resources << /Font << /F1 8 0 R >> >> >> endobj\n\
             5 0 obj << /Length {} >>\nstream\n{page1_content}\nendstream\nendobj\n\
             6 0 obj << /Length {} >>\nstream\n{page2_content}\nendstream\nendobj\n\
             7 0 obj << /Type /Annot /Subtype /Link /Rect [70 570 180 595] /A << /S /URI /URI (https://example.org) >> >> endobj\n\
             8 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
             trailer << /Root 1 0 R >>\nstartxref\n0\n%%EOF\n",
            page1_content.len(),
            page2_content.len()
        );
        let file = File::open(Arc::from(raw.into_bytes()), &OpenOptions::default()).expect("opens");

        let opts = AutoTagOptions {
            language: Some("en-US".to_owned()),
            ..Default::default()
        };
        let (tagged, report) = auto_tag_pdf(&file, &opts).expect("auto-tags");

        assert_eq!(report.pages_tagged, 2);
        assert_eq!(report.tables, 1);
        assert_eq!(report.links, 1);
        // 2 repeated headers + 2 bottom page numbers = 4 pagination artifacts.
        assert_eq!(report.artifacts, 4);

        // Verify Table -> TR -> TH (with /O /Table /Scope /Column) / TD hierarchy.
        let editor = TagEditor::load(&tagged);
        let roles: Vec<&str> = editor
            .preorder()
            .into_iter()
            .map(|(_, n)| n.role.as_str())
            .collect();
        assert_eq!(roles.iter().filter(|&&r| r == "Table").count(), 1);
        assert_eq!(roles.iter().filter(|&&r| r == "TR").count(), 3);
        assert_eq!(roles.iter().filter(|&&r| r == "TH").count(), 3);
        assert_eq!(roles.iter().filter(|&&r| r == "TD").count(), 6);
        assert_eq!(roles.iter().filter(|&&r| r == "Link").count(), 1);

        // Verify TH nodes carry /A << /O /Table /Scope /Column >> in the committed PDF.
        let mut th_with_scope = 0_usize;
        for id in tagged.object_ids() {
            if let Object::Dict(d) = tagged.object(id)
                && tagged.get(&d, "S").as_name().is_some_and(|n| *n == "TH")
                && let Some(attr) = tagged.get(&d, "A").as_dict()
                && tagged
                    .get(attr, "O")
                    .as_name()
                    .is_some_and(|n| *n == "Table")
                && tagged
                    .get(attr, "Scope")
                    .as_name()
                    .is_some_and(|n| *n == "Column")
            {
                th_with_scope += 1;
            }
        }
        assert_eq!(th_with_scope, 3, "all 3 TH headers must have Scope /Column");

        // Verify Link annotation got /Contents, /StructParent, /OBJR, and /ParentTree entry.
        let annot = tagged
            .object(ObjRef::new(7, 0))
            .as_dict()
            .cloned()
            .expect("link annot");
        assert_eq!(
            read::text(&tagged, &annot, "Contents").as_deref(),
            Some("https://example.org")
        );
        let sp = tagged
            .get(&annot, "StructParent")
            .as_int()
            .expect("Link must have /StructParent");
        let sr = tagged
            .get(&tagged.root(), "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("StructTreeRoot");
        let pt = read_number_tree(&tagged, sr.get("ParentTree").expect("ParentTree"));
        let link_ref = pt
            .iter()
            .find(|(k, _)| *k == sp)
            .and_then(|(_, v)| v.as_reference())
            .expect("ParentTree entry for Link StructParent");
        let link_dict = tagged
            .object(link_ref)
            .as_dict()
            .cloned()
            .expect("Link StructElem");
        assert!(
            tagged
                .get(&link_dict, "S")
                .as_name()
                .is_some_and(|n| *n == "Link")
        );
        let k_dict = tagged
            .get(&link_dict, "K")
            .as_dict()
            .cloned()
            .expect("Link /K OBJR");
        assert!(
            tagged
                .get(&k_dict, "Type")
                .as_name()
                .is_some_and(|n| *n == "OBJR")
        );

        // Verify repeated headers/footers were wrapped in /Artifact << /Type /Pagination >> BDC.
        let p1_ops: Vec<Operation> = OperationParser::new(
            &read_page_content(&tagged, &tagged.page(0).expect("p0")),
            64,
        )
        .collect();
        let pagination_count = p1_ops
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    Operation::BeginMarked { tag, properties: Some(Properties::Inline(d)) }
                    if *tag == "Artifact"
                        && tagged.get(d, "Type").as_name().is_some_and(|n| *n == "Pagination")
                )
            })
            .count();
        assert_eq!(pagination_count, 2);

        // Verify PreserveExisting skips re-tagging an already tagged PDF.
        let (_, skipped_report) =
            auto_tag_pdf(&tagged, &AutoTagOptions::default()).expect("preserves");
        assert!(skipped_report.skipped_already_tagged);
    }

    #[test]
    fn upgrade_to_pdf2_adds_the_name_space_idempotently() {
        let file = make_untagged_pdf("BT /F1 24 Tf 72 700 Td (Hello) Tj ET");
        let (tagged, _) = auto_tag_pdf(&file, &AutoTagOptions::default()).expect("auto-tags");
        let upgraded = upgrade_tags_to_pdf2(&tagged);
        let root = upgraded.root();
        assert_eq!(upgraded.get(&root, "Version"), Object::name("2.0"));
        let tree = upgraded.get(&root, "StructTreeRoot");
        let ns_count = tree.as_dict().map_or(0, |t| {
            upgraded
                .get(t, "Namespaces")
                .as_array()
                .map_or(0, <[Object]>::len)
        });
        assert_eq!(ns_count, 1);

        let upgraded_twice = upgrade_tags_to_pdf2(&upgraded);
        let tree2 = upgraded_twice.get(&upgraded_twice.root(), "StructTreeRoot");
        let ns_count2 = tree2.as_dict().map_or(0, |t| {
            upgraded_twice
                .get(t, "Namespaces")
                .as_array()
                .map_or(0, <[Object]>::len)
        });
        assert_eq!(
            ns_count2, 1,
            "repeated upgrade must not duplicate /Namespaces"
        );
    }
}
