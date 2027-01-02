//! Tagged PDF structure tree construction (ISO 32000-2, 14.7 and 14.8; ISO 14289).
//!
//! Builds `/StructTreeRoot`, `/ParentTree`, `/RoleMap`, `/Alt`, `/ActualText`, `/E`, `/T`,
//! `/Lang`, `/Artifact`, and table attributes (`TH` with `/Scope`, `RowSpan`, `ColSpan`, and
//! `Headers`).

use std::collections::{BTreeMap, HashMap};

use rupdf_codec::crypto::md5;
pub use rupdf_display::{ListNumbering, StructureAttributes, TableScope};
use rupdf_display::{MetatextKind, StructureRole};

use super::conformance::WriterConformanceState;
use super::error::WritePdfError;
use super::objects::{Target, pack, write_name_tree_target, write_number_tree_target};
use crate::syntax::object::int;
use crate::syntax::{
    Dict, Edit, Name, ObjRef, Object, PdfString, read_number_tree, write_number_tree,
};

/// Standard PDF 2.0 structure namespace URI (ISO 32000-2, 14.8.6).
const PDF2_STANDARD_NAMESPACE: &str = "http://iso.org/pdf2/ssn";

/// Lookup map from written structure elements to their indirect [`ObjRef`]s for PDF 2.0 /
/// PDF/UA-2 `/SD` structure destinations (ISO 14289-2, 8.8).
#[derive(Debug, Default, Clone)]
pub(super) struct StructureDestMap {
    root_elem: Option<ObjRef>,
    id_to_elem: HashMap<String, ObjRef>,
    page_first_elem: HashMap<ObjRef, ObjRef>,
    page_headings: HashMap<ObjRef, Vec<ObjRef>>,
}

impl StructureDestMap {
    /// Resolves a structure element [`ObjRef`] for a link or outline targeting `page_ref` (and
    /// optional named anchor / element ID `name_hint`), falling back to the page's first heading,
    /// the page's first tagged element, or the root `Document` element.
    #[must_use]
    pub(super) fn resolve(&self, page_ref: ObjRef, name_hint: Option<&str>) -> Option<ObjRef> {
        if let Some(hint) = name_hint
            && let Some(&elem) = self.id_to_elem.get(hint)
        {
            return Some(elem);
        }
        if let Some(headings) = self.page_headings.get(&page_ref)
            && let Some(&first_h) = headings.first()
        {
            return Some(first_h);
        }
        self.page_first_elem
            .get(&page_ref)
            .copied()
            .or(self.root_elem)
    }

    /// Resolves a structure element [`ObjRef`] for a named destination without a page hint.
    #[must_use]
    pub(super) fn resolve_named(&self, name: &str) -> Option<ObjRef> {
        self.id_to_elem.get(name).copied().or(self.root_elem)
    }
}

/// Handle identifying an element inside [`StructureBuilder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StructureNodeId(pub(super) usize);

#[derive(Debug, Clone)]
enum Kid {
    Element(usize),
    Mcid {
        page_ref: ObjRef,
        stm_ref: Option<ObjRef>,
        mcid: i64,
    },
    ObjectRef {
        page_ref: ObjRef,
        annot_ref: ObjRef,
    },
}

#[derive(Debug, Clone)]
struct ElementNode {
    name: String,
    role: Option<StructureRole>,
    parent: Option<usize>,
    page_ref: Option<ObjRef>,
    /// Upstream element index from `Event::BeginStructure` for merging cross-page `Table`s.
    source_index: u32,
    attrs: StructureAttributes,
    kids: Vec<Kid>,
}

/// Marks the paragraphs that hold content without an element of its own.
const CONTENT_PARAGRAPH: u32 = u32::MAX;

/// Accumulates the logical structure tree of a tagged PDF document across pages.
#[derive(Debug, Default)]
pub struct StructureBuilder {
    nodes: Vec<ElementNode>,
    /// Stack of open structure elements `(node_index, is_auto_li)` starting at root `Document` (0).
    stack: Vec<(usize, bool)>,
    /// Custom structure type name -> standard PDF role name (`/RoleMap`).
    role_map: BTreeMap<String, String>,
    /// Per-page parent tree entries: `struct_parents_key -> Vec<element_index>` indexed by MCID.
    page_parents: BTreeMap<i64, Vec<usize>>,
    /// Per-annotation parent tree entries: `struct_parent_key -> element_index`.
    object_parents: BTreeMap<i64, usize>,
    /// Next available `/ParentTree` key.
    next_parent_key: i64,
    /// Last seen heading level (1..=6) for PDF/UA heading order diagnostics.
    last_heading: Option<u8>,
    /// Emit PDF 2.0 `/NS` (`http://iso.org/pdf2/ssn`) on standard elements (PDF 2.0 / PDF/UA-2).
    use_pdf2_ns: bool,
}

impl StructureBuilder {
    /// Creates an empty structure builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty structure builder configured for PDF 2.0 / PDF/UA-2 namespaces when
    /// `use_pdf2_ns` is `true`.
    #[must_use]
    pub(super) fn with_pdf2_namespace(use_pdf2_ns: bool) -> Self {
        Self {
            use_pdf2_ns,
            ..Self::default()
        }
    }

    /// Creates a structure builder whose `/ParentTree` keys begin at `start_key` so newly inserted
    /// pages and objects never collide with an existing document's `/ParentTree`.
    #[must_use]
    pub(super) fn with_start_key(start_key: i64) -> Self {
        Self {
            next_parent_key: start_key.max(0),
            ..Self::default()
        }
    }

    /// Returns `true` when at least one structure element has been added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Ensures the root `Document` element exists and returns its index (`0`).
    fn ensure_root(&mut self) -> usize {
        if self.nodes.is_empty() {
            self.nodes.push(ElementNode {
                name: "Document".to_owned(),
                role: Some(StructureRole::Document),
                parent: None,
                page_ref: None,
                source_index: 0,
                attrs: StructureAttributes::default(),
                kids: Vec::new(),
            });
            self.stack.push((0, false));
        }
        0
    }

    /// Allocates a new `/StructParents` key for a page.
    pub(super) fn alloc_page_key(&mut self) -> i64 {
        let key = self.next_parent_key;
        self.next_parent_key += 1;
        key
    }

    /// Allocates a new `/StructParent` key for an annotation or external object.
    pub(super) fn alloc_object_key(&mut self) -> i64 {
        let key = self.next_parent_key;
        self.next_parent_key += 1;
        key
    }

    /// Opens a structure element as a child of the currently open element.
    ///
    /// If `name` is not a standard PDF role name and `role` is `Some`, an entry is automatically
    /// added to `/RoleMap`.
    pub fn begin_element(
        &mut self,
        role: Option<StructureRole>,
        name: &str,
        page_ref: Option<ObjRef>,
        attrs: StructureAttributes,
    ) -> StructureNodeId {
        self.begin_element_with_index(role, name, page_ref, 0, attrs)
    }

    /// Opens a structure element with an upstream `source_index` used to keep cross-page `Table`
    /// and `TBody` elements unified across page breaks.
    pub(super) fn begin_element_with_index(
        &mut self,
        role: Option<StructureRole>,
        name: &str,
        page_ref: Option<ObjRef>,
        source_index: u32,
        mut attrs: StructureAttributes,
    ) -> StructureNodeId {
        let root = self.ensure_root();
        let mut elem_name = if name.is_empty() {
            role.map_or("Span", StructureRole::name).to_owned()
        } else {
            name.to_owned()
        };
        let eff_role = role.or_else(|| StructureRole::from_name(&elem_name));

        // PDF/UA-2 (ISO 14289-2, 8.2.5.12) forbids unnumbered `H`; promote to `H1`.
        if self.use_pdf2_ns && elem_name == "H" {
            elem_name = "H1".to_owned();
        }

        // Handle RoleMap entries cleanly for PDF 1.7 vs PDF 2.0.
        if !self.use_pdf2_ns {
            if let Some(fallback) = pdf17_role_fallback(&elem_name) {
                self.role_map
                    .entry(elem_name.clone())
                    .or_insert_with(|| fallback.to_owned());
            } else if let Some(std_role) = role {
                let std_name = std_role.name();
                let mapped_std = pdf17_role_fallback(std_name).unwrap_or(std_name);
                if elem_name != mapped_std && StructureRole::from_name(&elem_name).is_none() {
                    self.role_map
                        .entry(elem_name.clone())
                        .or_insert_with(|| mapped_std.to_owned());
                }
            }
        } else if let Some(std_role) = role {
            let std_name = std_role.name();
            if elem_name != std_name && !is_pdf2_standard_role(&elem_name) {
                self.role_map
                    .entry(elem_name.clone())
                    .or_insert_with(|| std_name.to_owned());
            }
        }

        // Ensure `Formula` with MathML source always carries readable `/Alt` fallback text.
        if eff_role == Some(StructureRole::Formula)
            && attrs.alt.as_deref().is_none_or(|s| s.trim().is_empty())
            && attrs
                .actual_text
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
            && let Some(mml) = &attrs.math_ml
        {
            let plain = mathml_fallback_alt(mml);
            if !plain.is_empty() {
                attrs.alt = Some(plain);
            }
        }

        // Automatically wrap bare `Lbl`/`LBody` inside `L` (e.g. HTML `<dl>` definition lists)
        // inside a synthetic `LI` so PDF/UA-1 (7.2 tests 18-19) and PDF/UA-2 stay valid.
        if matches!(
            eff_role,
            Some(StructureRole::Label | StructureRole::ListBody)
        ) {
            let top = self.stack.last().copied().unwrap_or((root, false));
            if top.1 && eff_role == Some(StructureRole::Label) {
                // Starting the next `<dt>` closes the previous auto-wrapped `LI`.
                self.stack.pop();
            }
            let cur_top = self.stack.last().copied().unwrap_or((root, false));
            if self.nodes[cur_top.0].role == Some(StructureRole::List) {
                let li_idx = self.nodes.len();
                self.nodes.push(ElementNode {
                    name: "LI".to_owned(),
                    role: Some(StructureRole::ListItem),
                    parent: Some(cur_top.0),
                    page_ref,
                    source_index: 0,
                    attrs: StructureAttributes::default(),
                    kids: Vec::new(),
                });
                self.nodes[cur_top.0].kids.push(Kid::Element(li_idx));
                self.stack.push((li_idx, true));
            }
        } else if self.stack.last().is_some_and(|&(_, auto_li)| auto_li)
            && self.stack.len() >= 2
            && self.nodes[self.stack[self.stack.len() - 2].0].role == Some(StructureRole::List)
            && matches!(eff_role, Some(StructureRole::ListItem))
        {
            self.stack.pop();
        }

        let parent = self.stack.last().map_or(root, |&(idx, _)| idx);

        // PDF 2.0 allows no block in a paragraph or heading, and no run of text directly in the
        // document (ISO 32005, Table 5).
        let parent_role = self.enclosing_role(parent);
        let is_text_block =
            parent_role == Some(StructureRole::Paragraph) || heading_level(parent_role).is_some();
        let pdf2_role = match eff_role {
            Some(StructureRole::Paragraph | StructureRole::Div) if is_text_block => {
                Some(StructureRole::Span)
            }
            Some(StructureRole::Span | StructureRole::Strong | StructureRole::Em)
                if self.holds_blocks_only(parent) =>
            {
                Some(StructureRole::Paragraph)
            }
            // PDF 2.0 has another name for notes.
            Some(StructureRole::Note) => Some(StructureRole::FeNote),
            _ => None,
        };
        let eff_role = match pdf2_role.filter(|_| self.use_pdf2_ns) {
            Some(role) => {
                role.name().clone_into(&mut elem_name);
                Some(role)
            }
            None => eff_role,
        };

        // Avoid nesting a redundant top-level Document directly inside the synthetic Document root.
        if parent == 0
            && self.nodes[0].kids.is_empty()
            && eff_role == Some(StructureRole::Document)
            && elem_name == "Document"
        {
            self.nodes[0].attrs = attrs;
            self.stack.push((0, false));
            return StructureNodeId(0);
        }

        // Keep one logical `Table` (and `TBody`) element across page breaks when a continuation
        // arrives on a later page with the same non-zero `source_index` or matching `/ID`.
        if matches!(
            eff_role,
            Some(StructureRole::Table | StructureRole::TableBody)
        ) && let Some(&Kid::Element(prev_idx)) = self.nodes[parent].kids.last()
        {
            let prev = &self.nodes[prev_idx];
            let same_role = prev.role == eff_role && prev.name == elem_name;
            let same_id = attrs.id.is_some() && prev.attrs.id == attrs.id;
            let cross_page_continuation =
                source_index != 0 && prev.source_index == source_index && prev.page_ref != page_ref;
            if same_role && (same_id || cross_page_continuation) {
                self.stack.push((prev_idx, false));
                return StructureNodeId(prev_idx);
            }
        }

        let index = self.nodes.len();
        self.nodes.push(ElementNode {
            name: elem_name,
            role: eff_role,
            parent: Some(parent),
            page_ref,
            source_index,
            attrs,
            kids: Vec::new(),
        });
        self.nodes[parent].kids.push(Kid::Element(index));
        self.stack.push((index, false));
        StructureNodeId(index)
    }

    /// Closes the most recently opened structure element.
    pub fn end_element(&mut self) {
        // If an auto-wrapped `LI` is sitting on top of `L` and the caller closes `L`, pop the
        // auto-wrapped `LI` first so `L` itself closes cleanly.
        if self.stack.len() > 2 && self.stack.last().is_some_and(|&(_, auto_li)| auto_li) {
            self.stack.pop();
        }
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    /// Returns the currently open structure element index, if any (excluding empty tree).
    #[must_use]
    pub(super) fn current(&self) -> Option<usize> {
        self.stack.last().map(|&(idx, _)| idx)
    }

    /// Attaches a metatext property (`/Alt`, `/E`, or `/T`) to the current element when
    /// semantically appropriate.
    ///
    /// Never overwrites `/ActualText` on an enclosing block structure element (such as `P`,
    /// `H1`..`H6`, `LI`, `TD`, `TH`) from an inline `BeginMetatext` (V-20): inline `ActualText`
    /// belongs strictly on the inline `/Span << /ActualText (...) >> BDC ... EMC` sequence around
    /// the affected glyph(s).
    pub(super) fn set_metatext(&mut self, kind: MetatextKind, text: &str) {
        let Some(idx) = self.current() else {
            return;
        };
        let Some(node) = self.nodes.get_mut(idx) else {
            return;
        };
        let role = node.role.or_else(|| StructureRole::from_name(&node.name));
        match kind {
            MetatextKind::Alternate => {
                if matches!(
                    role,
                    Some(
                        StructureRole::Figure
                            | StructureRole::Formula
                            | StructureRole::Form
                            | StructureRole::Link
                    )
                ) && node.attrs.alt.is_none()
                {
                    node.attrs.alt = Some(text.to_owned());
                }
            }
            MetatextKind::ActualText => {
                // Only attach to a dedicated inline `Span` that has no kids/ActualText yet; never
                // stamp inline soft-hyphen ActualText onto an enclosing paragraph or block (V-20).
                if role == Some(StructureRole::Span)
                    && node.kids.is_empty()
                    && node.attrs.actual_text.is_none()
                {
                    node.attrs.actual_text = Some(text.to_owned());
                }
            }
            MetatextKind::Expansion => {
                if role == Some(StructureRole::Span) && node.attrs.expansion.is_none() {
                    node.attrs.expansion = Some(text.to_owned());
                }
            }
            MetatextKind::Title => {
                if node.attrs.title.is_none() {
                    node.attrs.title = Some(text.to_owned());
                }
            }
        }
    }

    /// Sets the BCP 47 language on the current structure element if not already set.
    pub(super) fn set_language(&mut self, language: &str) {
        if let Some(idx) = self.current()
            && let Some(node) = self.nodes.get_mut(idx)
            && node.attrs.language.is_none()
        {
            node.attrs.language = Some(language.to_owned());
        }
    }

    /// Returns the role of the closest element, from `idx` up, that is no plain group or text run.
    fn enclosing_role(&self, idx: usize) -> Option<StructureRole> {
        std::iter::successors(Some(idx), |&idx| self.nodes[idx].parent)
            .filter_map(|idx| self.nodes[idx].role)
            .find(|role| {
                !matches!(
                    role,
                    StructureRole::Div
                        | StructureRole::NonStruct
                        | StructureRole::Span
                        | StructureRole::Strong
                        | StructureRole::Em
                )
            })
    }

    /// Returns whether `idx` is the document or a plain group directly in it.
    fn holds_blocks_only(&self, idx: usize) -> bool {
        matches!(
            self.nodes[idx].role,
            Some(StructureRole::Document | StructureRole::Div | StructureRole::NonStruct)
        ) && self.enclosing_role(idx) == Some(StructureRole::Document)
    }

    /// Returns a `P` at the end of `document` for content that has no element of its own.
    ///
    /// PDF 2.0 allows no content directly in `Document` (ISO 32005, Table 5).
    fn content_paragraph(&mut self, document: usize) -> usize {
        if let Some(&Kid::Element(last)) = self.nodes[document].kids.last()
            && self.nodes[last].source_index == CONTENT_PARAGRAPH
        {
            return last;
        }
        let idx = self.nodes.len();
        self.nodes.push(ElementNode {
            name: "P".to_owned(),
            role: Some(StructureRole::Paragraph),
            parent: Some(document),
            page_ref: None,
            source_index: CONTENT_PARAGRAPH,
            attrs: StructureAttributes::default(),
            kids: Vec::new(),
        });
        self.nodes[document].kids.push(Kid::Element(idx));
        idx
    }

    /// Records a marked-content identifier (`MCID`) on `page_ref` (or inside Form `XObject`
    /// `stm_ref` when `Some`) under the current element and registers it in `/ParentTree`.
    pub(super) fn add_mcid_in_stream(
        &mut self,
        stream_key: i64,
        page_ref: ObjRef,
        stm_ref: Option<ObjRef>,
        mcid: i64,
    ) -> Option<&str> {
        let mut idx = self.current()?;
        if self.use_pdf2_ns && self.holds_blocks_only(idx) {
            idx = self.content_paragraph(idx);
        }
        let entries = self.page_parents.entry(stream_key).or_default();
        let slot = usize::try_from(mcid).ok()?;
        if entries.len() <= slot {
            entries.resize(slot + 1, idx);
        } else {
            entries[slot] = idx;
        }
        let node = self.nodes.get_mut(idx)?;
        if node.page_ref.is_none() {
            node.page_ref = Some(page_ref);
        }
        node.kids.push(Kid::Mcid {
            page_ref,
            stm_ref,
            mcid,
        });
        Some(node.name.as_str())
    }

    /// Attaches a link annotation object reference (`OBJR`) into the structure tree and returns
    /// its `/StructParent` key.
    ///
    /// Pairs with the next unmatched `Link` structure element already created on `page_ref` (so
    /// text MCIDs and the annotation `OBJR` live inside the same `Link` element per ISO 14289-1
    /// 7.18.5 / ISO 14289-2 8.9.2.4), creating a new `Link` element only when none exists.
    pub(super) fn add_link_annotation(
        &mut self,
        page_ref: ObjRef,
        annot_ref: ObjRef,
        alt: Option<&str>,
    ) -> i64 {
        let root = self.ensure_root();
        let parent = self.stack.last().map_or(root, |&(idx, _)| idx);
        let existing_link_on_page = self.nodes.iter().enumerate().find_map(|(idx, node)| {
            let is_link = node.role == Some(StructureRole::Link) || node.name == "Link";
            let on_page = node.page_ref == Some(page_ref);
            let has_objr = node
                .kids
                .iter()
                .any(|kid| matches!(kid, Kid::ObjectRef { .. }));
            (is_link && on_page && !has_objr).then_some(idx)
        });
        let link_idx = if self
            .nodes
            .get(parent)
            .is_some_and(|n| n.role == Some(StructureRole::Link))
        {
            parent
        } else if let Some(existing) = existing_link_on_page {
            if let Some(desc) = alt.filter(|s| !s.trim().is_empty())
                && self.nodes[existing].attrs.alt.is_none()
            {
                self.nodes[existing].attrs.alt = Some(desc.to_owned());
            }
            existing
        } else {
            let idx = self.nodes.len();
            let mut attrs = StructureAttributes::default();
            attrs.alt = alt.map(str::to_owned);
            self.nodes.push(ElementNode {
                name: "Link".to_owned(),
                role: Some(StructureRole::Link),
                parent: Some(parent),
                page_ref: Some(page_ref),
                source_index: 0,
                attrs,
                kids: Vec::new(),
            });
            self.nodes[parent].kids.push(Kid::Element(idx));
            idx
        };
        self.nodes[link_idx].kids.push(Kid::ObjectRef {
            page_ref,
            annot_ref,
        });
        let key = self.alloc_object_key();
        self.object_parents.insert(key, link_idx);
        key
    }

    /// Renumbers headings so that they start at `H1` and never skip a level (ISO 14289-1, 7.4.2).
    ///
    /// The order and the nesting of the headings stay as they are. Returns the number of changes.
    pub(super) fn normalize_headings(&mut self) -> usize {
        let mut changed = 0;
        let mut levels = HeadingLevels::default();
        let mut pending = if self.nodes.is_empty() {
            Vec::new()
        } else {
            vec![0]
        };
        while let Some(idx) = pending.pop() {
            pending.extend(
                self.nodes[idx]
                    .kids
                    .iter()
                    .rev()
                    .filter_map(|kid| match kid {
                        Kid::Element(child) => Some(*child),
                        _ => None,
                    }),
            );
            let node = &mut self.nodes[idx];
            let role = node.role.or_else(|| StructureRole::from_name(&node.name));
            let Some(level) = heading_level(role) else {
                continue;
            };
            let written = levels.next(level);
            if written != level {
                node.name = format!("H{written}");
                node.role = StructureRole::from_name(&node.name);
                changed += 1;
            }
        }
        changed
    }

    /// Adds empty `TD` cells so that all rows of a table span the same number of columns, and cuts
    /// row spans that reach below the last row (ISO 14289-1, 7.2; ISO 14289-2, 8.2.5.26).
    pub(super) fn complete_table_rows(&mut self) {
        const MAX_TABLE_COLS: usize = 1_024;
        let tables: Vec<usize> = (0..self.nodes.len())
            .filter(|&idx| self.nodes[idx].role == Some(StructureRole::Table))
            .collect();
        for table in tables {
            let mut rows = Vec::new();
            for group in self.element_kids(table) {
                match self.nodes[group].role {
                    Some(StructureRole::TableRow) => rows.push(group),
                    Some(
                        StructureRole::TableHead
                        | StructureRole::TableBody
                        | StructureRole::TableFoot,
                    ) => rows.extend(
                        self.element_kids(group)
                            .into_iter()
                            .filter(|&row| self.nodes[row].role == Some(StructureRole::TableRow)),
                    ),
                    _ => {}
                }
            }
            // For each column, how many more rows a cell from above still covers.
            let mut covered: Vec<u32> = Vec::new();
            let mut used = Vec::with_capacity(rows.len());
            for (number, &row) in rows.iter().enumerate() {
                let rows_left = u32::try_from(rows.len() - number).unwrap_or(u32::MAX);
                let mut filled: Vec<bool> = covered.iter().map(|&left| left > 0).collect();
                for left in &mut covered {
                    *left = left.saturating_sub(1);
                }
                let mut column = 0;
                for cell in self.element_kids(row) {
                    while filled.get(column).copied().unwrap_or(false) {
                        column += 1;
                    }
                    let attrs = &mut self.nodes[cell].attrs;
                    if attrs.row_span.is_some_and(|span| span > rows_left) {
                        attrs.row_span = (rows_left > 1).then_some(rows_left);
                    }
                    let below = attrs.row_span.unwrap_or(1).max(1) - 1;
                    let col_span =
                        (attrs.col_span.unwrap_or(1).max(1) as usize).min(MAX_TABLE_COLS);
                    let end = column.saturating_add(col_span).min(MAX_TABLE_COLS);
                    if column >= end {
                        break;
                    }
                    if filled.len() < end {
                        filled.resize(end, false);
                        covered.resize(end, 0);
                    }
                    filled[column..end].fill(true);
                    for left in &mut covered[column..end] {
                        *left = (*left).max(below);
                    }
                    column = end;
                }
                used.push(filled.iter().filter(|&&is_filled| is_filled).count());
            }
            let width = covered.len();
            for (&row, used) in rows.iter().zip(used) {
                for _ in used..width {
                    let cell = self.nodes.len();
                    self.nodes.push(ElementNode {
                        name: StructureRole::TableData.name().to_owned(),
                        role: Some(StructureRole::TableData),
                        parent: Some(row),
                        page_ref: self.nodes[row].page_ref,
                        source_index: 0,
                        attrs: StructureAttributes::default(),
                        kids: Vec::new(),
                    });
                    self.nodes[row].kids.push(Kid::Element(cell));
                }
            }
        }
    }

    /// Returns the structure elements directly inside an element.
    fn element_kids(&self, idx: usize) -> Vec<usize> {
        self.nodes[idx]
            .kids
            .iter()
            .filter_map(|kid| match kid {
                Kid::Element(child) => Some(*child),
                _ => None,
            })
            .collect()
    }

    /// Evaluates structure-tree conformance metrics into `state` before writing.
    pub(super) fn audit(&mut self, state: &mut WriterConformanceState) {
        state.has_structure = !self.nodes.is_empty();
        self.last_heading = None;
        for node in &self.nodes {
            let role = node.role.or_else(|| StructureRole::from_name(&node.name));
            if role == Some(StructureRole::Figure) {
                let has_alt = node
                    .attrs
                    .alt
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                    || node
                        .attrs
                        .actual_text
                        .as_deref()
                        .is_some_and(|s| !s.trim().is_empty());
                if !has_alt {
                    state.figures_missing_alt += 1;
                }
            }
            if let Some(level) = heading_level(role) {
                if let Some(prev) = self.last_heading
                    && level > prev + 1
                {
                    state.heading_skips.push((prev, level));
                }
                self.last_heading = Some(level);
            }
        }
    }

    /// Writes `/StructTreeRoot`, all structure elements, `/ParentTree`, `/RoleMap`, `/IDTree`,
    /// PDF 2.0 `/Namespaces`, and Formula `MathML` `/AF` streams to `target`.
    ///
    /// Returns `Ok(None)` if no structure elements were created.
    pub(super) fn write<T: Target + ?Sized>(
        &self,
        target: &mut T,
    ) -> Result<Option<(ObjRef, StructureDestMap)>, WritePdfError> {
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let struct_root_ref = target.allocate()?;
        let mut elem_refs = Vec::with_capacity(self.nodes.len());
        for _ in 0..self.nodes.len() {
            elem_refs.push(target.allocate()?);
        }

        let pdf2_ns_ref = if self.use_pdf2_ns {
            let mut ns = Dict::new();
            ns.set("Type", Object::name("Namespace"));
            ns.set("NS", PdfString::new(PDF2_STANDARD_NAMESPACE.as_bytes()));
            Some(target.add(ns)?)
        } else {
            None
        };

        let mut dest_map = StructureDestMap {
            root_elem: Some(elem_refs[0]),
            ..StructureDestMap::default()
        };
        let mut id_entries: Vec<(PdfString, Object)> = Vec::new();
        let mut formula_seq = 0usize;

        // Emit every structure element dictionary.
        for (idx, node) in self.nodes.iter().enumerate() {
            let emitted_name = if self.should_promote_div_to_sect(node) {
                "Sect"
            } else {
                node.name.as_str()
            };
            let mut dict = Dict::new();
            dict.set("Type", Object::name("StructElem"));
            dict.set("S", Object::name(emitted_name));
            if let Some(ns_ref) = pdf2_ns_ref
                && is_pdf2_standard_role(emitted_name)
            {
                dict.set("NS", ns_ref);
            }
            let parent_ref = match node.parent {
                Some(p) => elem_refs[p],
                None => struct_root_ref,
            };
            dict.set("P", parent_ref);
            if let Some(pg) = node.page_ref {
                dict.set("Pg", pg);
                if idx > 0 {
                    dest_map.page_first_elem.entry(pg).or_insert(elem_refs[idx]);
                    if heading_level(node.role).is_some() {
                        dest_map
                            .page_headings
                            .entry(pg)
                            .or_default()
                            .push(elem_refs[idx]);
                    }
                }
            }
            if let Some(alt) = &node.attrs.alt {
                dict.set("Alt", PdfString::from_text(alt));
            }
            if let Some(actual) = &node.attrs.actual_text {
                dict.set("ActualText", PdfString::from_text(actual));
            }
            if let Some(exp) = &node.attrs.expansion {
                dict.set("E", PdfString::from_text(exp));
            }
            if let Some(title) = &node.attrs.title {
                dict.set("T", PdfString::from_text(title));
            }
            if let Some(lang) = &node.attrs.language {
                dict.set("Lang", PdfString::from_text(lang));
            }
            if let Some(elem_id) = &node.attrs.id {
                let id_str = PdfString::new(elem_id.as_bytes());
                dict.set("ID", id_str.clone());
                id_entries.push((id_str, Object::Reference(elem_refs[idx])));
                dest_map
                    .id_to_elem
                    .entry(elem_id.clone())
                    .or_insert(elem_refs[idx]);
            }
            let list_num_override = (self.use_pdf2_ns
                && self.list_has_labels(node)
                && matches!(node.attrs.list_numbering, None | Some(ListNumbering::None)))
            .then_some("Description");
            if let Some(attr_obj) = build_structure_attributes(&node.attrs, list_num_override) {
                dict.set("A", attr_obj);
            }
            if let Some(mml) = &node.attrs.math_ml
                && !mml.trim().is_empty()
            {
                formula_seq += 1;
                let af_ref = write_mathml_filespec(target, mml, formula_seq)?;
                dict.set("AF", vec![Object::Reference(af_ref)]);
            }

            let kids: Vec<Object> = node
                .kids
                .iter()
                .map(|kid| match *kid {
                    Kid::Element(child_idx) => Object::Reference(elem_refs[child_idx]),
                    Kid::Mcid {
                        page_ref,
                        stm_ref,
                        mcid,
                    } => {
                        if stm_ref.is_none() && node.page_ref == Some(page_ref) {
                            Object::Int(mcid)
                        } else {
                            let mut mcr = Dict::new();
                            mcr.set("Type", Object::name("MCR"));
                            mcr.set("Pg", page_ref);
                            if let Some(stm) = stm_ref {
                                mcr.set("Stm", stm);
                            }
                            mcr.set("MCID", mcid);
                            mcr.into()
                        }
                    }
                    Kid::ObjectRef {
                        page_ref,
                        annot_ref,
                    } => {
                        let mut objr = Dict::new();
                        objr.set("Type", Object::name("OBJR"));
                        objr.set("Pg", page_ref);
                        objr.set("Obj", annot_ref);
                        objr.into()
                    }
                })
                .collect();
            if kids.len() == 1 {
                dict.set("K", kids[0].clone());
            } else if !kids.is_empty() {
                dict.set("K", kids);
            }
            target.put(elem_refs[idx], dict.into())?;
        }

        // Build /ParentTree number tree.
        let mut parent_entries: Vec<(i64, Object)> = Vec::new();
        for (&page_key, elem_indices) in &self.page_parents {
            let arr: Vec<Object> = elem_indices
                .iter()
                .map(|&idx| Object::Reference(elem_refs[idx]))
                .collect();
            let arr_ref = target.add(arr)?;
            parent_entries.push((page_key, arr_ref.into()));
        }
        for (&obj_key, &elem_idx) in &self.object_parents {
            parent_entries.push((obj_key, Object::Reference(elem_refs[elem_idx])));
        }
        let parent_tree = write_number_tree_target(target, parent_entries)?;
        let parent_tree_ref = target.add(parent_tree)?;

        let mut root_dict = Dict::new();
        root_dict.set("Type", Object::name("StructTreeRoot"));
        root_dict.set("K", elem_refs[0]);
        root_dict.set("ParentTree", parent_tree_ref);
        root_dict.set("ParentTreeNextKey", self.next_parent_key);
        if let Some(ns_ref) = pdf2_ns_ref {
            root_dict.set("Namespaces", vec![Object::Reference(ns_ref)]);
        }
        if !id_entries.is_empty() {
            let id_tree = write_name_tree_target(target, id_entries)?;
            let id_tree_ref = target.add(id_tree)?;
            root_dict.set("IDTree", id_tree_ref);
        }
        if !self.role_map.is_empty() {
            let mut rm = Dict::new();
            for (custom, std_name) in &self.role_map {
                rm.insert(Name::new(custom), Object::name(std_name));
            }
            root_dict.set("RoleMap", rm);
        }
        target.put(struct_root_ref, root_dict.into())?;
        Ok(Some((struct_root_ref, dest_map)))
    }

    /// Writes a new `/StructTreeRoot` or merges newly created structure elements, `/ParentTree`
    /// entries, and `/RoleMap` mappings into an existing `/StructTreeRoot` on `edit`.
    pub(super) fn write_or_merge(&self, edit: &mut Edit) -> Result<Option<ObjRef>, WritePdfError> {
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let snap = edit.file().clone();
        let catalog = snap.root();
        let existing_sr_entry = catalog.get("StructTreeRoot").cloned();
        let Some(existing_sr) = existing_sr_entry
            .as_ref()
            .and_then(|o| snap.resolve(o).as_dict().cloned())
        else {
            return Ok(self.write(edit)?.map(|(sr, _)| sr));
        };

        let struct_root_ref = match existing_sr_entry.as_ref().and_then(Object::as_reference) {
            Some(id) if snap.object(id).as_dict().is_some() => id,
            _ => edit.allocate(),
        };

        let mut elem_refs = Vec::with_capacity(self.nodes.len());
        for _ in 0..self.nodes.len() {
            elem_refs.push(edit.allocate());
        }

        // If node 0 is our synthetic Document wrapper without direct MCIDs/attributes, attach its
        // top-level child elements straight onto the existing StructTreeRoot so we don't nest a
        // duplicate Document node when editing an already-tagged document.
        let unwrap_synthetic_doc = self.nodes[0].name == "Document"
            && self.nodes[0].attrs == StructureAttributes::default()
            && self.nodes[0]
                .kids
                .iter()
                .all(|k| matches!(k, Kid::Element(_)));

        for (idx, node) in self.nodes.iter().enumerate() {
            if idx == 0 && unwrap_synthetic_doc {
                continue;
            }
            let mut dict = Dict::new();
            dict.set("Type", Object::name("StructElem"));
            dict.set("S", Object::name(&node.name));
            let parent_ref = match node.parent {
                Some(0) if unwrap_synthetic_doc => struct_root_ref,
                Some(p) => elem_refs[p],
                None => struct_root_ref,
            };
            dict.set("P", parent_ref);
            if let Some(pg) = node.page_ref {
                dict.set("Pg", pg);
            }
            if let Some(alt) = &node.attrs.alt {
                dict.set("Alt", PdfString::from_text(alt));
            }
            if let Some(actual) = &node.attrs.actual_text {
                dict.set("ActualText", PdfString::from_text(actual));
            }
            if let Some(exp) = &node.attrs.expansion {
                dict.set("E", PdfString::from_text(exp));
            }
            if let Some(title) = &node.attrs.title {
                dict.set("T", PdfString::from_text(title));
            }
            if let Some(lang) = &node.attrs.language {
                dict.set("Lang", PdfString::from_text(lang));
            }
            if let Some(elem_id) = &node.attrs.id {
                dict.set("ID", PdfString::new(elem_id.as_bytes()));
            }
            let list_num_override = (self.use_pdf2_ns
                && self.list_has_labels(node)
                && matches!(node.attrs.list_numbering, None | Some(ListNumbering::None)))
            .then_some("Description");
            if let Some(attr_obj) = build_structure_attributes(&node.attrs, list_num_override) {
                dict.set("A", attr_obj);
            }

            let kids: Vec<Object> = node
                .kids
                .iter()
                .map(|kid| match *kid {
                    Kid::Element(child_idx) => Object::Reference(elem_refs[child_idx]),
                    Kid::Mcid {
                        page_ref,
                        stm_ref,
                        mcid,
                    } => {
                        if stm_ref.is_none() && node.page_ref == Some(page_ref) {
                            Object::Int(mcid)
                        } else {
                            let mut mcr = Dict::new();
                            mcr.set("Type", Object::name("MCR"));
                            mcr.set("Pg", page_ref);
                            if let Some(stm) = stm_ref {
                                mcr.set("Stm", stm);
                            }
                            mcr.set("MCID", mcid);
                            mcr.into()
                        }
                    }
                    Kid::ObjectRef {
                        page_ref,
                        annot_ref,
                    } => {
                        let mut objr = Dict::new();
                        objr.set("Type", Object::name("OBJR"));
                        objr.set("Pg", page_ref);
                        objr.set("Obj", annot_ref);
                        objr.into()
                    }
                })
                .collect();
            if kids.len() == 1 {
                dict.set("K", kids[0].clone());
            } else if !kids.is_empty() {
                dict.set("K", kids);
            }
            edit.set(elem_refs[idx], dict);
        }

        let new_top_kids: Vec<Object> = if unwrap_synthetic_doc {
            self.nodes[0]
                .kids
                .iter()
                .filter_map(|k| match *k {
                    Kid::Element(c) => Some(Object::Reference(elem_refs[c])),
                    _ => None,
                })
                .collect()
        } else {
            vec![Object::Reference(elem_refs[0])]
        };

        let mut merged_k: Vec<Object> = match existing_sr.get("K") {
            None => Vec::new(),
            Some(k_obj) => match snap.resolve(k_obj) {
                Object::Array(arr) => arr.to_vec(),
                Object::Null => Vec::new(),
                _ => vec![k_obj.clone()],
            },
        };
        merged_k.extend(new_top_kids);

        let mut parent_entries: Vec<(i64, Object)> = existing_sr
            .get("ParentTree")
            .map(|pt| read_number_tree(&snap, pt))
            .unwrap_or_default();
        for (&page_key, elem_indices) in &self.page_parents {
            let arr: Vec<Object> = elem_indices
                .iter()
                .map(|&idx| Object::Reference(elem_refs[idx]))
                .collect();
            let arr_ref = edit.add(arr);
            parent_entries.retain(|(k, _)| *k != page_key);
            parent_entries.push((page_key, arr_ref.into()));
        }
        for (&obj_key, &elem_idx) in &self.object_parents {
            parent_entries.retain(|(k, _)| *k != obj_key);
            parent_entries.push((obj_key, Object::Reference(elem_refs[elem_idx])));
        }
        let parent_tree_obj = write_number_tree(edit, parent_entries);
        let parent_tree_ref = match parent_tree_obj {
            Object::Reference(r) => r,
            other => edit.add(other),
        };

        let mut updated_sr = existing_sr;
        updated_sr.set("Type", Object::name("StructTreeRoot"));
        if merged_k.len() == 1 {
            updated_sr.set("K", merged_k.remove(0));
        } else if !merged_k.is_empty() {
            updated_sr.set("K", merged_k);
        }
        updated_sr.set("ParentTree", parent_tree_ref);
        let prev_next = snap
            .get(&updated_sr, "ParentTreeNextKey")
            .as_int()
            .unwrap_or(0);
        updated_sr.set("ParentTreeNextKey", prev_next.max(self.next_parent_key));

        if !self.role_map.is_empty() {
            let mut rm = snap
                .get(&updated_sr, "RoleMap")
                .as_dict()
                .cloned()
                .unwrap_or_default();
            for (custom, std_name) in &self.role_map {
                if !rm.contains_key(custom) {
                    rm.insert(Name::new(custom), Object::name(std_name));
                }
            }
            updated_sr.set("RoleMap", rm);
        }

        edit.set(struct_root_ref, updated_sr);
        Ok(Some(struct_root_ref))
    }
    /// In PDF 2.0 / PDF/UA-2 (`ISO/TS 32005` Table 5), `Div` is transparent for parent-child
    /// containment, so a `Caption` inside a top-level `Div` (such as HTML `<figure>` wrapping
    /// `<Figure>` + `<figcaption>`) inherits `Document` as its effective parent and violates
    /// `Table 5. Document-Caption-1`. Promoting that `Div` to `Sect` when all children are valid
    /// `Sect` children satisfies ISO/TS 32005 and PDF/UA-2 without changing PDF 1.7 / PDF/UA-1.
    fn should_promote_div_to_sect(&self, node: &ElementNode) -> bool {
        if !self.use_pdf2_ns || node.name != "Div" {
            return false;
        }
        let mut cursor = node.parent;
        let under_document = loop {
            let Some(p_idx) = cursor else {
                break false;
            };
            let Some(parent) = self.nodes.get(p_idx) else {
                break false;
            };
            match parent.name.as_str() {
                "Div" | "NonStruct" => cursor = parent.parent,
                "Document" | "DocumentFragment" => break true,
                _ => break false,
            }
        };
        if !under_document {
            return false;
        }
        let mut has_caption = false;
        for kid in &node.kids {
            match *kid {
                Kid::Element(c_idx) => {
                    let Some(child) = self.nodes.get(c_idx) else {
                        return false;
                    };
                    if child.name == "Caption" {
                        has_caption = true;
                    }
                    if !is_valid_sect_child(&child.name) {
                        return false;
                    }
                }
                Kid::Mcid { .. } | Kid::ObjectRef { .. } => return false,
            }
        }
        has_caption
    }

    fn list_has_labels(&self, node: &ElementNode) -> bool {
        if node.role != Some(StructureRole::List) && node.name != "L" {
            return false;
        }
        node.kids.iter().any(|kid| {
            let Kid::Element(li_idx) = *kid else {
                return false;
            };
            let Some(li) = self.nodes.get(li_idx) else {
                return false;
            };
            (li.role == Some(StructureRole::ListItem) || li.name == "LI")
                && li.kids.iter().any(|lk| {
                    matches!(
                        *lk,
                        Kid::Element(lbl_idx)
                            if self.nodes.get(lbl_idx).is_some_and(|n| {
                                n.role == Some(StructureRole::Label) || n.name == "Lbl"
                            })
                    )
                })
        })
    }
}

fn build_structure_attributes(
    attrs: &StructureAttributes,
    list_numbering_override: Option<&'static str>,
) -> Option<Object> {
    let mut dicts: Vec<Object> = Vec::new();
    let has_table = attrs.table_scope.is_some()
        || attrs.row_span.is_some_and(|n| n > 1)
        || attrs.col_span.is_some_and(|n| n > 1)
        || !attrs.headers.is_empty()
        || attrs.table_summary.is_some();
    if has_table {
        let mut dict = Dict::new();
        dict.set("O", Object::name("Table"));
        if let Some(scope) = attrs.table_scope {
            dict.set("Scope", Object::name(scope.pdf_name()));
        }
        if let Some(rows) = attrs.row_span.filter(|&n| n > 1) {
            dict.set("RowSpan", int(rows as usize));
        }
        if let Some(cols) = attrs.col_span.filter(|&n| n > 1) {
            dict.set("ColSpan", int(cols as usize));
        }
        if !attrs.headers.is_empty() {
            let headers: Vec<Object> = attrs
                .headers
                .iter()
                .map(|h| Object::String(PdfString::new(h.as_bytes())))
                .collect();
            dict.set("Headers", headers);
        }
        if let Some(summary) = &attrs.table_summary {
            dict.set("Summary", PdfString::from_text(summary));
        }
        dicts.push(dict.into());
    }
    if let Some(num_name) =
        list_numbering_override.or_else(|| attrs.list_numbering.map(ListNumbering::pdf_name))
    {
        let mut dict = Dict::new();
        dict.set("O", Object::name("List"));
        dict.set("ListNumbering", Object::name(num_name));
        dicts.push(dict.into());
    }
    match dicts.len() {
        0 => None,
        1 => dicts.pop(),
        _ => Some(dicts.into()),
    }
}

fn write_mathml_filespec<T: Target + ?Sized>(
    target: &mut T,
    mathml: &str,
    seq: usize,
) -> Result<ObjRef, WritePdfError> {
    let data = mathml.as_bytes();
    let filename = format!("formula-{seq}.mml");
    let mut params = Dict::new();
    params.set("Size", int(data.len()));
    params.set("CheckSum", PdfString::new_hex(md5(data)));
    params.set("ModDate", PdfString::new(b"D:20260101000000Z"));
    let mut stream_dict = Dict::new();
    stream_dict.set("Type", Object::name("EmbeddedFile"));
    stream_dict.set("Subtype", Object::name("application/mathml+xml"));
    stream_dict.set("Params", params);
    let ef_ref = target.add(pack(stream_dict, data.to_vec()))?;

    let mut ef = Dict::new();
    ef.set("F", ef_ref);
    ef.set("UF", ef_ref);

    let mut fs = Dict::new();
    fs.set("Type", Object::name("Filespec"));
    fs.set("F", PdfString::from_text(&filename));
    fs.set("UF", PdfString::from_text(&filename));
    fs.set("EF", ef);
    fs.set("Desc", PdfString::from_text("MathML formula"));
    fs.set("AFRelationship", Object::name("Supplement"));
    target.add(fs)
}

fn mathml_fallback_alt(mathml: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut last_space = true;
    for ch in mathml.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !last_space && !out.is_empty() {
                    out.push(' ');
                    last_space = true;
                }
            }
            '>' => in_tag = false,
            _ if in_tag => {}
            c if c.is_whitespace() => {
                if !last_space && !out.is_empty() {
                    out.push(' ');
                    last_space = true;
                }
            }
            c => {
                out.push(c);
                last_space = false;
            }
        }
    }
    out.trim().to_owned()
}

/// PDF 2.0-only standard structure types that require a `/RoleMap` entry in PDF 1.7 / PDF/UA-1.
fn pdf17_role_fallback(name: &str) -> Option<&'static str> {
    match name {
        "Strong" | "Em" | "Sub" => Some("Span"),
        "Title" => Some("P"),
        "Aside" => Some("Sect"),
        "FENote" => Some("Note"),
        "DocumentFragment" => Some("Part"),
        _ => None,
    }
}

/// Returns `true` if `name` is a standard structure element type in the PDF 2.0 namespace
/// (`http://iso.org/pdf2/ssn`, ISO 32000-2, 14.8.4).
///
/// Legacy PDF 1.7-only types (`Art`, `BlockQuote`, `Code`, `Quote`, `Note`, `Reference`,
/// `BibEntry`, `TOC`, `TOCI`, `Index`) intentionally return `false` so they remain in the
/// default PDF 1.7 namespace (`http://iso.org/pdf/ssn`) per ISO/TS 32005 rather than being
/// mislabelled as `http://iso.org/pdf2/ssn`.
fn is_pdf2_standard_role(name: &str) -> bool {
    matches!(
        name,
        "Document"
            | "DocumentFragment"
            | "Part"
            | "Sect"
            | "Div"
            | "Aside"
            | "NonStruct"
            | "P"
            | "H"
            | "H1"
            | "H2"
            | "H3"
            | "H4"
            | "H5"
            | "H6"
            | "Title"
            | "FENote"
            | "Sub"
            | "Lbl"
            | "Span"
            | "Em"
            | "Strong"
            | "Link"
            | "Annot"
            | "Form"
            | "Ruby"
            | "RB"
            | "RT"
            | "RP"
            | "Warichu"
            | "WT"
            | "WP"
            | "L"
            | "LI"
            | "LBody"
            | "Table"
            | "TR"
            | "TH"
            | "TD"
            | "THead"
            | "TBody"
            | "TFoot"
            | "Caption"
            | "Figure"
            | "Formula"
            | "Artifact"
    )
}

/// Returns `true` if `name` is permitted as a direct structure child of `Sect` under
/// `ISO/TS 32005` Table 5 (excluding direct content / inline-only / sub-table / sub-list items).
fn is_valid_sect_child(name: &str) -> bool {
    matches!(
        name,
        "DocumentFragment"
            | "Part"
            | "Sect"
            | "Div"
            | "Aside"
            | "NonStruct"
            | "P"
            | "H1"
            | "H2"
            | "H3"
            | "H4"
            | "H5"
            | "H6"
            | "Title"
            | "FENote"
            | "Lbl"
            | "Link"
            | "Annot"
            | "Form"
            | "L"
            | "Table"
            | "Caption"
            | "Figure"
            | "Formula"
            | "Artifact"
            | "Art"
            | "BlockQuote"
            | "Code"
            | "Note"
            | "Reference"
            | "TOC"
            | "Index"
    )
}

/// Turns the heading levels of a source into levels that start at 1 and never skip one.
#[derive(Debug, Default)]
pub(crate) struct HeadingLevels {
    /// Open headings as `(level in the source, level written)`, from the outermost one.
    open: Vec<(u8, u8)>,
}

impl HeadingLevels {
    /// Returns the level (`1..=6`) to write for the next heading of the document.
    pub(crate) fn next(&mut self, source: u8) -> u8 {
        while self.open.last().is_some_and(|&(open, _)| open >= source) {
            self.open.pop();
        }
        let written = self
            .open
            .last()
            .map_or(1, |&(_, written)| (written + 1).min(6));
        self.open.push((source, written));
        written
    }
}

pub(crate) fn heading_level(role: Option<StructureRole>) -> Option<u8> {
    match role? {
        StructureRole::H1 => Some(1),
        StructureRole::H2 => Some(2),
        StructureRole::H3 => Some(3),
        StructureRole::H4 => Some(4),
        StructureRole::H5 => Some(5),
        StructureRole::H6 => Some(6),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(builder: &mut StructureBuilder, name: &str) -> usize {
        builder
            .begin_element(None, name, None, StructureAttributes::default())
            .0
    }

    #[test]
    fn headings_start_at_one_and_skip_no_level() {
        let mut builder = StructureBuilder::new();
        for name in ["H2", "H4", "H4", "H2"] {
            element(&mut builder, name);
            builder.end_element();
        }
        assert!(builder.normalize_headings() > 0);
        let names: Vec<&str> = builder.nodes[1..].iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["H1", "H2", "H2", "H1"]);
    }

    #[test]
    fn short_table_rows_get_empty_cells() {
        let mut builder = StructureBuilder::new();
        element(&mut builder, "Table");
        let mut rows = Vec::new();
        for cells in [3, 1] {
            rows.push(element(&mut builder, "TR"));
            for _ in 0..cells {
                element(&mut builder, "TD");
                builder.end_element();
            }
            builder.end_element();
        }
        builder.complete_table_rows();
        let cells: Vec<usize> = rows
            .iter()
            .map(|&row| builder.nodes[row].kids.len())
            .collect();
        assert_eq!(cells, [3, 3]);
    }

    #[test]
    fn pdf2_puts_loose_content_in_a_paragraph() {
        let page = ObjRef::new(1, 0);
        let mut builder = StructureBuilder::with_pdf2_namespace(true);
        element(&mut builder, "Div");
        let strong = element(&mut builder, "Strong");
        assert_eq!(builder.nodes[strong].name, "P");
        let inner = element(&mut builder, "P");
        assert_eq!(builder.nodes[inner].name, "Span");
        builder.end_element();
        builder.end_element();
        assert_eq!(builder.add_mcid_in_stream(0, page, None, 0), Some("P"));
    }
}
