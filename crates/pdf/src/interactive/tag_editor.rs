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
use rupdf_core::Matrix;
use rupdf_display::StructureRole;

use super::error::InteractiveError;
use super::read;
use crate::content::{Operation, OperationParser, Properties, TextItem, write_operations};
use crate::syntax::{
    Dict, Edit, File, Name, ObjRef, Object, PdfString, Stream, decode_pdf_doc, read_name_tree,
    read_number_tree, write_name_tree, write_number_tree,
};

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
    /// Default `/Alt` description assigned to detected `Figure` elements.
    pub default_figure_alt: String,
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
            default_figure_alt: "Figure".to_owned(),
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
    /// Number of heading elements (`H1`, `H2`, `H3`) created.
    pub headings: usize,
    /// Number of paragraph elements (`P`) created.
    pub paragraphs: usize,
    /// Number of list containers (`L`) created.
    pub lists: usize,
    /// Number of list item elements (`LI`) created.
    pub list_items: usize,
    /// Number of figure elements (`Figure`) created.
    pub figures: usize,
    /// Total marked-content IDs (`/MCID`) inserted across all pages.
    pub total_mcids: usize,
    /// `true` when the document was already tagged and [`TagOverwritePolicy::PreserveExisting`]
    /// skipped modification.
    pub skipped_already_tagged: bool,
}

/// Automatically tags an untagged PDF using layout heuristics (font size ratios for `H1`/`H2`/`H3`,
/// bullet/numbered prefix detection for `L`/`LI`, text runs for `P`, and images or vector graphics
/// for `Figure`).
///
/// Wraps page content operators in `/<Tag> << /MCID n >> BDC ... EMC` sequences and builds a
/// complete `/StructTreeRoot`, `/ParentTree`, and `/MarkInfo << /Marked true >>`.
///
/// # Errors
///
/// Returns [`InteractiveError::Syntax`] if any page dictionary cannot be read or updated.
pub fn auto_tag_pdf(
    file: &File,
    options: &AutoTagOptions,
) -> Result<(File, AutoTagReport), InteractiveError> {
    let root = file.root();
    let already_tagged = read::bool(file, &read::dict(file, &root, "MarkInfo"), "Marked")
        == Some(true)
        && file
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
    let mut all_font_sizes: Vec<f32> = Vec::new();

    for idx in 0..page_count {
        let page = file.page(idx)?;
        let content = read_page_content(file, &page);
        let ops: Vec<Operation> = OperationParser::new(&content, 64).collect();
        collect_font_sizes(&ops, &mut all_font_sizes);
        page_ops.push(ops);
    }

    let body_size = median_font_size(&mut all_font_sizes).unwrap_or(11.0);
    let mut editor = TagEditor::new_empty();
    let doc_root = editor.root();
    let lang = options
        .language
        .clone()
        .or_else(|| read::text(file, &root, "Lang"));
    editor.set_document_lang(lang);

    let mut edit = Edit::new(file);
    let mut report = AutoTagReport::default();

    for (page_idx, ops) in page_ops.into_iter().enumerate() {
        let page = file.page(page_idx)?;
        let Some(page_id) = page.id() else {
            continue;
        };
        let xobject_kinds = collect_xobject_kinds(file, &page, body_size, options);
        let mcid_prop_names = collect_mcid_property_names(file, &page);
        let (tagged_ops, items) =
            tag_page_operations(&ops, &xobject_kinds, &mcid_prop_names, body_size, options);

        let mut active_list: Option<TagNodeId> = None;
        for item in &items {
            match item.kind {
                DetectedKind::ListItem => {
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
                    editor.set_page_mcids(li, Some(page_idx), vec![item.mcid])?;
                    report.list_items += 1;
                }
                DetectedKind::Heading(level) => {
                    active_list = None;
                    let role = match level {
                        1 => "H1",
                        2 => "H2",
                        _ => "H3",
                    };
                    let node = editor.add_child(doc_root, role)?;
                    editor.set_page_mcids(node, Some(page_idx), vec![item.mcid])?;
                    report.headings += 1;
                }
                DetectedKind::Paragraph => {
                    active_list = None;
                    let node = editor.add_child(doc_root, "P")?;
                    editor.set_page_mcids(node, Some(page_idx), vec![item.mcid])?;
                    report.paragraphs += 1;
                }
                DetectedKind::Figure => {
                    active_list = None;
                    let node = editor.add_child(doc_root, "Figure")?;
                    editor.set_page_mcids(node, Some(page_idx), vec![item.mcid])?;
                    editor.set_alt_text(node, Some(options.default_figure_alt.clone()))?;
                    report.figures += 1;
                }
            }
        }
        report.total_mcids += items.len();
        report.pages_tagged += 1;

        let encoded = write_operations(&tagged_ops);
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
        })?;
    }

    let with_content = edit.commit();
    let tagged = editor.commit(&with_content)?;
    Ok((tagged, report))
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
            Self::Heading(1) => "H1",
            Self::Heading(2) => "H2",
            Self::Heading(_) => "H3",
            Self::Paragraph => "P",
            Self::ListItem => "LI",
            Self::Figure => "Figure",
        }
    }
}

struct TaggedItem {
    kind: DetectedKind,
    mcid: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XObjectTagKind {
    Image,
    Form(DetectedKind),
    AlreadyStructuredForm,
}

#[derive(Debug, Clone, Copy)]
struct MarkedFrame {
    strip: bool,
    is_artifact: bool,
}

fn has_mcid_property(properties: Option<&Properties>, mcid_prop_names: &HashSet<Name>) -> bool {
    match properties {
        Some(Properties::Inline(dict)) => dict.contains_key("MCID"),
        Some(Properties::Named(name)) => mcid_prop_names.contains(name),
        None => false,
    }
}

struct TextChunk {
    ops: Vec<Operation>,
    text: String,
    max_effective_size: f32,
    leading_dy: f32,
    in_artifact: bool,
}

impl TextChunk {
    fn new(in_artifact: bool) -> Self {
        Self {
            ops: Vec::new(),
            text: String::new(),
            max_effective_size: 0.0,
            leading_dy: 0.0,
            in_artifact,
        }
    }

    fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

enum TextBlockPart {
    RawOp(Operation),
    Run {
        kind: Option<DetectedKind>,
        ops: Vec<Operation>,
    },
}

#[expect(
    clippy::too_many_arguments,
    reason = "BT..ET segmentation needs graphics/marked-content state and classification options"
)]
fn tag_text_block(
    block_ops: &[Operation],
    ctm: Matrix,
    font_size: &mut f32,
    body_size: f32,
    options: &AutoTagOptions,
    mcid_prop_names: &HashSet<Name>,
    marked_stack: &mut Vec<MarkedFrame>,
    artifact_depth: &mut usize,
    next_mcid: &mut i64,
    out: &mut Vec<Operation>,
    items: &mut Vec<TaggedItem>,
) {
    // Strip the outer BT and optional trailing ET to inspect inner ops.
    let inner_start = 1;
    let has_end_text = block_ops.len() > 1 && matches!(block_ops.last(), Some(Operation::EndText));
    let inner_end = if has_end_text {
        block_ops.len() - 1
    } else {
        block_ops.len()
    };
    let inner = &block_ops[inner_start..inner_end];

    let mut local_size = *font_size;
    let mut text_scale_y = 1.0_f32;
    let mut prev_tm_y: Option<f32> = None;
    let mut saw_preserved_marked = false;

    let mut parts: Vec<TextBlockPart> = Vec::new();
    let mut cur = TextChunk::new(*artifact_depth > 0);
    let mut pending_chunks: Vec<TextChunk> = Vec::new();

    let flush_pending_chunks = |pending: &mut Vec<TextChunk>,
                                parts: &mut Vec<TextBlockPart>,
                                body_size: f32,
                                options: &AutoTagOptions| {
        let mut merged: Vec<(Option<DetectedKind>, Vec<Operation>, f32)> = Vec::new();
        for chunk in pending.drain(..) {
            if chunk.ops.is_empty() {
                continue;
            }
            let kind = if !chunk.in_artifact && chunk.has_text() {
                let eff = if chunk.max_effective_size > 0.0 {
                    chunk.max_effective_size
                } else {
                    body_size
                };
                Some(classify_text_block(&chunk.text, eff, body_size, options))
            } else {
                None
            };
            let eff_for_gap = if chunk.max_effective_size > 0.0 {
                chunk.max_effective_size
            } else {
                body_size
            };
            let can_merge = if let Some((prev_kind, _, prev_size)) = merged.last() {
                match (*prev_kind, kind) {
                    (Some(pk), Some(ck)) if pk == ck && !matches!(ck, DetectedKind::ListItem) => {
                        let gap_limit = prev_size.max(eff_for_gap).max(1.0) * 1.8;
                        chunk.leading_dy.abs() <= gap_limit
                    }
                    (None, None) => true,
                    _ => false,
                }
            } else {
                false
            };
            if can_merge {
                if let Some((_, prev_ops, prev_size)) = merged.last_mut() {
                    prev_ops.extend(chunk.ops);
                    *prev_size = prev_size.max(eff_for_gap);
                }
            } else {
                merged.push((kind, chunk.ops, eff_for_gap));
            }
        }
        for (kind, ops, _) in merged {
            parts.push(TextBlockPart::Run { kind, ops });
        }
    };

    for op in inner {
        match op {
            Operation::BeginMarked { tag, properties } => {
                if has_mcid_property(properties.as_ref(), mcid_prop_names) {
                    marked_stack.push(MarkedFrame {
                        strip: true,
                        is_artifact: false,
                    });
                } else {
                    saw_preserved_marked = true;
                    if !cur.ops.is_empty() {
                        pending_chunks.push(cur);
                        cur = TextChunk::new(*artifact_depth > 0);
                    }
                    flush_pending_chunks(&mut pending_chunks, &mut parts, body_size, options);
                    let is_artifact = *tag == "Artifact";
                    marked_stack.push(MarkedFrame {
                        strip: false,
                        is_artifact,
                    });
                    if is_artifact {
                        *artifact_depth += 1;
                    }
                    parts.push(TextBlockPart::RawOp(op.clone()));
                    cur = TextChunk::new(*artifact_depth > 0);
                }
            }
            Operation::EndMarked => {
                if let Some(frame) = marked_stack.pop()
                    && !frame.strip
                {
                    saw_preserved_marked = true;
                    if !cur.ops.is_empty() {
                        pending_chunks.push(cur);
                        cur = TextChunk::new(*artifact_depth > 0);
                    }
                    flush_pending_chunks(&mut pending_chunks, &mut parts, body_size, options);
                    if frame.is_artifact {
                        *artifact_depth = artifact_depth.saturating_sub(1);
                    }
                    parts.push(TextBlockPart::RawOp(op.clone()));
                    cur = TextChunk::new(*artifact_depth > 0);
                }
            }
            Operation::MarkPoint { properties, .. } => {
                if !has_mcid_property(properties.as_ref(), mcid_prop_names) {
                    cur.ops.push(op.clone());
                }
            }
            Operation::Font { size, .. } => {
                let new_size = size.abs();
                if cur.has_text() && (new_size - local_size).abs() > 0.25 {
                    pending_chunks.push(cur);
                    cur = TextChunk::new(*artifact_depth > 0);
                }
                local_size = new_size;
                cur.ops.push(op.clone());
            }
            Operation::MoveText(pt) | Operation::MoveTextSetLeading(pt) => {
                if cur.has_text() && pt.y.abs() > 0.5 {
                    pending_chunks.push(cur);
                    cur = TextChunk::new(*artifact_depth > 0);
                    cur.leading_dy = pt.y;
                }
                cur.ops.push(op.clone());
            }
            Operation::NextLine => {
                if cur.has_text() {
                    pending_chunks.push(cur);
                    cur = TextChunk::new(*artifact_depth > 0);
                }
                cur.ops.push(op.clone());
            }
            Operation::TextMatrix(tm) => {
                let s = tm.d.hypot(tm.c).max(tm.a.hypot(tm.b));
                let dy = prev_tm_y.map_or(0.0, |py| tm.f - py);
                if cur.has_text()
                    && (dy.abs() > 0.5 || (s > 0.0 && (s - text_scale_y).abs() > 0.05))
                {
                    pending_chunks.push(cur);
                    cur = TextChunk::new(*artifact_depth > 0);
                    cur.leading_dy = dy;
                }
                if s > 0.0 {
                    text_scale_y = s;
                }
                prev_tm_y = Some(tm.f);
                cur.ops.push(op.clone());
            }
            Operation::ShowText(s) => {
                let eff = effective_text_size(local_size, text_scale_y, ctm);
                if eff > cur.max_effective_size {
                    cur.max_effective_size = eff;
                }
                cur.text.push_str(&decode_pdf_doc(s.as_bytes()));
                cur.ops.push(op.clone());
            }
            Operation::NextLineShow(s) | Operation::NextLineShowSpaced { text: s, .. } => {
                if cur.has_text() {
                    pending_chunks.push(cur);
                    cur = TextChunk::new(*artifact_depth > 0);
                }
                let eff = effective_text_size(local_size, text_scale_y, ctm);
                if eff > cur.max_effective_size {
                    cur.max_effective_size = eff;
                }
                cur.text.push_str(&decode_pdf_doc(s.as_bytes()));
                cur.ops.push(op.clone());
            }
            Operation::ShowAdjusted(arr) => {
                let eff = effective_text_size(local_size, text_scale_y, ctm);
                if eff > cur.max_effective_size {
                    cur.max_effective_size = eff;
                }
                for ti in arr.iter() {
                    if let TextItem::Text(s) = ti {
                        cur.text.push_str(&decode_pdf_doc(s.as_bytes()));
                    }
                }
                cur.ops.push(op.clone());
            }
            _ => {
                cur.ops.push(op.clone());
            }
        }
    }
    if !cur.ops.is_empty() {
        pending_chunks.push(cur);
    }
    flush_pending_chunks(&mut pending_chunks, &mut parts, body_size, options);
    *font_size = local_size;

    let tagged_run_count = parts
        .iter()
        .filter(|p| matches!(p, TextBlockPart::Run { kind: Some(_), .. }))
        .count();

    if !saw_preserved_marked && tagged_run_count == 1 && parts.len() == 1 {
        if let Some(TextBlockPart::Run {
            kind: Some(kind),
            ops: run_ops,
        }) = parts.into_iter().next()
        {
            let mcid = *next_mcid;
            *next_mcid += 1;
            out.push(make_bdc(kind.pdf_tag(), mcid));
            out.push(Operation::BeginText);
            out.extend(run_ops);
            if has_end_text {
                out.push(Operation::EndText);
            }
            out.push(Operation::EndMarked);
            items.push(TaggedItem { kind, mcid });
        }
        return;
    }

    out.push(Operation::BeginText);
    for part in parts {
        match part {
            TextBlockPart::RawOp(op) => out.push(op),
            TextBlockPart::Run {
                kind: Some(kind),
                ops: run_ops,
            } => {
                let mcid = *next_mcid;
                *next_mcid += 1;
                out.push(make_bdc(kind.pdf_tag(), mcid));
                out.extend(run_ops);
                out.push(Operation::EndMarked);
                items.push(TaggedItem { kind, mcid });
            }
            TextBlockPart::Run {
                kind: None,
                ops: run_ops,
            } => {
                out.extend(run_ops);
            }
        }
    }
    if has_end_text {
        out.push(Operation::EndText);
    }
}

fn tag_page_operations(
    ops: &[Operation],
    xobject_kinds: &HashMap<Name, XObjectTagKind>,
    mcid_prop_names: &HashSet<Name>,
    body_size: f32,
    options: &AutoTagOptions,
) -> (Vec<Operation>, Vec<TaggedItem>) {
    let mut out: Vec<Operation> = Vec::with_capacity(ops.len() + 32);
    let mut items: Vec<TaggedItem> = Vec::new();
    let mut next_mcid = 0_i64;

    let mut ctm = Matrix::IDENTITY;
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut marked_stack: Vec<MarkedFrame> = Vec::new();
    let mut artifact_depth = 0_usize;
    let mut font_size = body_size;
    let mut i = 0;

    while i < ops.len() {
        match &ops[i] {
            Operation::Save => {
                ctm_stack.push(ctm);
                out.push(ops[i].clone());
                i += 1;
            }
            Operation::Restore => {
                ctm = ctm_stack.pop().unwrap_or(Matrix::IDENTITY);
                out.push(ops[i].clone());
                i += 1;
            }
            Operation::Concat(m) => {
                ctm = m.concat(ctm);
                out.push(ops[i].clone());
                i += 1;
            }
            Operation::Font { size, .. } => {
                font_size = size.abs();
                out.push(ops[i].clone());
                i += 1;
            }
            // Strip only marked-content sequences carrying /MCID; preserve /OC layers and
            // non-MCID /Artifact wrappers intact.
            Operation::BeginMarked { tag, properties } => {
                if has_mcid_property(properties.as_ref(), mcid_prop_names) {
                    marked_stack.push(MarkedFrame {
                        strip: true,
                        is_artifact: false,
                    });
                } else {
                    let is_artifact = *tag == "Artifact";
                    marked_stack.push(MarkedFrame {
                        strip: false,
                        is_artifact,
                    });
                    if is_artifact {
                        artifact_depth += 1;
                    }
                    out.push(ops[i].clone());
                }
                i += 1;
            }
            Operation::EndMarked => {
                if let Some(frame) = marked_stack.pop()
                    && !frame.strip
                {
                    if frame.is_artifact {
                        artifact_depth = artifact_depth.saturating_sub(1);
                    }
                    out.push(ops[i].clone());
                }
                i += 1;
            }
            Operation::MarkPoint { properties, .. } => {
                if !has_mcid_property(properties.as_ref(), mcid_prop_names) {
                    out.push(ops[i].clone());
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
                tag_text_block(
                    &ops[start..end],
                    ctm,
                    &mut font_size,
                    body_size,
                    options,
                    mcid_prop_names,
                    &mut marked_stack,
                    &mut artifact_depth,
                    &mut next_mcid,
                    &mut out,
                    &mut items,
                );
                i = end;
            }
            Operation::XObject(name) if artifact_depth == 0 => {
                match xobject_kinds.get(name).copied() {
                    Some(XObjectTagKind::Image) => {
                        let mcid = next_mcid;
                        next_mcid += 1;
                        out.push(make_bdc("Figure", mcid));
                        out.push(ops[i].clone());
                        out.push(Operation::EndMarked);
                        items.push(TaggedItem {
                            kind: DetectedKind::Figure,
                            mcid,
                        });
                    }
                    Some(XObjectTagKind::Form(kind)) => {
                        let mcid = next_mcid;
                        next_mcid += 1;
                        out.push(make_bdc(kind.pdf_tag(), mcid));
                        out.push(ops[i].clone());
                        out.push(Operation::EndMarked);
                        items.push(TaggedItem { kind, mcid });
                    }
                    Some(XObjectTagKind::AlreadyStructuredForm) | None => {
                        out.push(ops[i].clone());
                    }
                }
                i += 1;
            }
            Operation::InlineImage(_) | Operation::Shading(_) if artifact_depth == 0 => {
                let mcid = next_mcid;
                next_mcid += 1;
                out.push(make_bdc("Figure", mcid));
                out.push(ops[i].clone());
                out.push(Operation::EndMarked);
                items.push(TaggedItem {
                    kind: DetectedKind::Figure,
                    mcid,
                });
                i += 1;
            }
            op if op.builds_path() => {
                // Collect a contiguous path construction + painting sequence.
                let start = i;
                let mut end = i + 1;
                let mut paints = false;
                while end < ops.len() {
                    let cur = &ops[end];
                    if cur.builds_path() || matches!(cur, Operation::Clip(_)) {
                        end += 1;
                    } else if let Operation::PaintPath(p) = cur {
                        paints = !matches!(p, crate::content::PathPainting::Discard);
                        end += 1;
                        break;
                    } else {
                        break;
                    }
                }
                if paints && artifact_depth == 0 {
                    let mcid = next_mcid;
                    next_mcid += 1;
                    out.push(make_bdc("Figure", mcid));
                    out.extend_from_slice(&ops[start..end]);
                    out.push(Operation::EndMarked);
                    items.push(TaggedItem {
                        kind: DetectedKind::Figure,
                        mcid,
                    });
                } else {
                    out.extend_from_slice(&ops[start..end]);
                }
                i = end;
            }
            _ => {
                out.push(ops[i].clone());
                i += 1;
            }
        }
    }

    (out, items)
}

fn make_bdc(tag: &str, mcid: i64) -> Operation {
    let mut props = Dict::new();
    props.set("MCID", mcid);
    Operation::BeginMarked {
        tag: Name::new(tag),
        properties: Some(Properties::Inline(Arc::new(props))),
    }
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

fn read_page_content(file: &File, page: &crate::syntax::Page) -> Vec<u8> {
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

fn collect_mcid_property_names(file: &File, page: &crate::syntax::Page) -> HashSet<Name> {
    let mut names = HashSet::new();
    let Some(res_obj) = page.attribute("Resources") else {
        return names;
    };
    let Some(res) = file.resolve(res_obj).as_dict().cloned() else {
        return names;
    };
    if let Some(props) = file.get(&res, "Properties").as_dict() {
        for (name, val) in props.iter() {
            if file
                .resolve(val)
                .as_dict()
                .is_some_and(|d| d.contains_key("MCID"))
            {
                names.insert(name.clone());
            }
        }
    }
    names
}

fn collect_xobject_kinds(
    file: &File,
    page: &crate::syntax::Page,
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
                let kind = classify_form_xobject(&form_ops, body_size, options);
                kinds.insert(name.clone(), XObjectTagKind::Form(kind));
            }
        }
    }
    kinds
}

fn classify_form_xobject(
    ops: &[Operation],
    body_size: f32,
    options: &AutoTagOptions,
) -> DetectedKind {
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
    if text.trim().is_empty() {
        DetectedKind::Figure
    } else {
        let eff = if max_size > 0.0 { max_size } else { body_size };
        classify_text_block(&text, eff, body_size, options)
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
10 10 80 40 re f";
        let file = make_untagged_pdf(content);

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
        assert_eq!(report.total_mcids, 6);

        let root = tagged.root();
        assert_eq!(
            tagged
                .get(&root, "MarkInfo")
                .as_dict()
                .and_then(|d| tagged.get(d, "Marked").as_bool()),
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
        let form_content = "0 0 50 50 re f";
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
             6 0 obj << /Type /XObject /Subtype /Form /BBox [0 0 50 50] /Length {} >>\nstream\n{form_content}\nendstream\nendobj\n\
             7 0 obj << /Type /OCG /Name (Layer 1) >> endobj\n\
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
        // Only /Fm1 is tagged as Figure; Footer stamp inside /Artifact is NOT tagged.
        assert_eq!(report.figures, 1);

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
}
