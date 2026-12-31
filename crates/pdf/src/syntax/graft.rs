//! Copying objects and pages from one file into another.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use super::edit::Edit;
use super::error::SyntaxError;
use super::file::File;
use super::object::{Dict, Name, ObjRef, Object, PdfVersion, Stream};
use super::serialize::MAX_WRITE_DEPTH;
use super::string::PdfString;
use super::trees::{
    LabelRange, LabelStyle, read_name_tree, read_number_tree, write_name_tree, write_number_tree,
};

/// Maximum nesting depth when traversing `/StructTreeRoot` during merging.
const MAX_STRUCT_DEPTH: usize = 256;

/// Copies objects from one file into an [`Edit`] of another.
///
/// The graft remembers what it copied, so objects that several pages share are copied once. Use
/// one graft for each source file and target document.
///
/// Page tree nodes are never copied. A link to a page that has not been copied leads nowhere until
/// that page is copied too.
#[derive(Debug, Clone)]
pub struct Graft {
    source: File,
    map: HashMap<u32, ObjRef>,
}

impl Graft {
    /// Starts copying from `source`.
    #[must_use]
    pub fn new(source: &File) -> Self {
        Self {
            source: source.clone(),
            map: HashMap::new(),
        }
    }

    /// Returns the file that objects come from.
    #[must_use]
    pub const fn source(&self) -> &File {
        &self.source
    }

    /// Copies `object` and everything it refers to, and returns it with its new references.
    pub fn object(&mut self, edit: &mut Edit, object: &Object) -> Object {
        let mut waiting = Vec::new();
        let copied = self.translate(edit, object, &mut waiting, 0);
        self.finish(edit, waiting);
        copied
    }

    /// Copies pages into the target, before its page `at`, in the order given.
    ///
    /// Links between the copied pages keep working. Form fields come along with their widgets,
    /// but not the fields' parents, and the pages leave their logical structure behind.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::PageOutOfRange`] if a page or `at` does not exist, and
    /// [`SyntaxError::MissingData`] if a file is partly loaded.
    pub fn pages(
        &mut self,
        edit: &mut Edit,
        pages: &[usize],
        at: usize,
    ) -> Result<Vec<ObjRef>, SyntaxError> {
        let count = edit.file().page_index()?.entries.len();
        if at > count {
            return Err(SyntaxError::PageOutOfRange { index: at, count });
        }
        let found: Vec<_> = pages
            .iter()
            .map(|page| self.source.page(*page))
            .collect::<Result<_, _>>()?;
        // Give every page its new number first, so that links between them find it.
        let mut ids = Vec::with_capacity(found.len());
        for page in &found {
            let reserved = page
                .id()
                .map(|id| *self.map.entry(id.number).or_insert_with(|| edit.allocate()));
            let id = reserved
                .filter(|id| !ids.contains(id) && edit.file().object(*id).is_null())
                .unwrap_or_else(|| edit.allocate());
            ids.push(id);
        }
        let mut copies = Vec::with_capacity(found.len());
        for (page, id) in found.iter().zip(&ids) {
            let mut dict = page.to_standalone_dict();
            for key in ["Parent", "StructParents", "Tabs", "B"] {
                dict.remove(key);
            }
            let mut waiting = Vec::new();
            let dict = self.translate_dict(edit, &dict, &mut waiting, 0);
            self.finish(edit, waiting);
            copies.push((*id, dict));
        }
        edit.insert_pages_as(at, copies)?;
        Ok(ids)
    }

    /// Merges selected `pages` from `source` into `edit` at index `at`, preserving document-level
    /// structures alongside the copied pages:
    ///
    /// - Widget `/Parent` chains and pruned `/AcroForm` field hierarchies (disambiguating root
    ///   `/T` collisions across distinct merged files without dragging in uncopied pages),
    /// - `/OCProperties` optional-content layers (`/OCGs` and `/D` configuration arrays),
    /// - `/Outlines` bookmark trees (remapping destinations to grafted pages and omitting or
    ///   neutralizing links to unselected pages),
    /// - `/PageLabels` number trees (offsetting ranges at `at` and preventing earlier numbering
    ///   styles from bleeding into unlabelled appended sources),
    /// - Named destinations (`/Names /Dests` and legacy `/Catalog /Dests`),
    /// - Logical structure (`/StructTreeRoot`, `/ParentTree`, `/RoleMap`, `/IDTree`, `/ClassMap`,
    ///   `/Namespaces`, `/MarkInfo`, `/Lang`, `/ViewerPreferences`, and XMP `/Metadata`), pruning
    ///   references to unselected pages and disambiguating colliding `/ID` strings and `/Headers`
    ///   references across merged sources.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::PageOutOfRange`] if any index in `pages` or `at` is out of range,
    /// and [`SyntaxError::MissingData`] if a file is partly loaded.
    pub fn merge_pages(
        &mut self,
        edit: &mut Edit,
        pages: &[usize],
        at: usize,
    ) -> Result<Vec<ObjRef>, SyntaxError> {
        let before_count = edit.file().page_index()?.entries.len();
        if at > before_count {
            return Err(SyntaxError::PageOutOfRange {
                index: at,
                count: before_count,
            });
        }
        let found: Vec<_> = pages
            .iter()
            .map(|page| self.source.page(*page))
            .collect::<Result<_, _>>()?;
        if found.is_empty() {
            return Ok(Vec::new());
        }

        let target_had_page_labels = !edit.file().get(&edit.file().root(), "PageLabels").is_null();
        let before_labels = edit.file().page_labels();

        // Allocate target page object IDs first so internal links resolve cleanly.
        let mut ids = Vec::with_capacity(found.len());
        let mut copied_page_map: HashMap<u32, ObjRef> = HashMap::new();
        let mut page_index_to_new_ref: HashMap<usize, ObjRef> = HashMap::new();
        for ((&src_idx, page), slot) in pages.iter().zip(&found).zip(0..found.len()) {
            let _ = slot;
            let reserved = page
                .id()
                .map(|id| *self.map.entry(id.number).or_insert_with(|| edit.allocate()));
            let id = reserved
                .filter(|id| !ids.contains(id) && edit.file().object(*id).is_null())
                .unwrap_or_else(|| edit.allocate());
            if let Some(src_id) = page.id() {
                copied_page_map.entry(src_id.number).or_insert(id);
            }
            page_index_to_new_ref.entry(src_idx).or_insert(id);
            ids.push(id);
        }

        let mut all_source_page_nums = HashSet::new();
        if let Ok(src_index) = self.source.page_index() {
            for entry in &src_index.entries {
                if let Some(pid) = entry.kid.as_reference() {
                    all_source_page_nums.insert(pid.number);
                }
            }
        }

        // Collect existing target named destinations and pre-plan source named destinations so
        // colliding keys can be disambiguated consistently across annotations and outlines.
        let mut target_dests = collect_named_destinations(edit.file());
        let source_raw_dests = collect_named_destinations(&self.source);
        let mut valid_src_named_dests: HashSet<Vec<u8>> = HashSet::new();
        let mut dest_rename_map: HashMap<Vec<u8>, PdfString> = HashMap::new();
        let mut pending_src_dests: Vec<(PdfString, Object)> = Vec::new();

        for (raw_bytes, (orig_key, dest_obj)) in source_raw_dests {
            if !dest_targets_selected_page(
                &self.source,
                &dest_obj,
                &copied_page_map,
                &page_index_to_new_ref,
            ) {
                continue;
            }
            valid_src_named_dests.insert(raw_bytes.clone());
            let final_key = if target_dests.contains_key(&raw_bytes) {
                let base = String::from_utf8_lossy(&raw_bytes);
                let mut suffix = 2_usize;
                let chosen = loop {
                    let candidate = format!("{base}_{suffix}");
                    if !target_dests.contains_key(candidate.as_bytes())
                        && !dest_rename_map
                            .values()
                            .any(|v| v.as_bytes() == candidate.as_bytes())
                    {
                        break PdfString::from_text(&candidate);
                    }
                    suffix += 1;
                };
                dest_rename_map.insert(raw_bytes, chosen.clone());
                chosen
            } else {
                orig_key
            };
            pending_src_dests.push((final_key, dest_obj));
        }

        // Identify copied annotations, widgets, and their ancestor AcroForm fields.
        let mut copied_annot_nums = HashSet::new();
        let mut copied_annot_struct_parents: HashMap<u32, i64> = HashMap::new();
        let mut copied_widget_nums = HashSet::new();
        let mut copied_field_nums = HashSet::new();
        let mut widget_target_page: HashMap<u32, ObjRef> = HashMap::new();

        for (page, &new_page_id) in found.iter().zip(&ids) {
            let annots = self.source.get(page.dict(), "Annots");
            for item in annots.as_array().unwrap_or_default() {
                let resolved = self.source.resolve(item);
                let Some(adict) = resolved.as_dict() else {
                    continue;
                };
                if let Some(aid) = item.as_reference() {
                    copied_annot_nums.insert(aid.number);
                    if let Some(sp) = self.source.get(adict, "StructParent").as_int() {
                        copied_annot_struct_parents.insert(aid.number, sp);
                    }
                }
                let is_widget = self
                    .source
                    .get(adict, "Subtype")
                    .as_name()
                    .is_some_and(|n| *n == "Widget")
                    || adict.contains_key("FT");
                if !is_widget {
                    continue;
                }
                if let Some(wid) = item.as_reference() {
                    copied_widget_nums.insert(wid.number);
                    widget_target_page.entry(wid.number).or_insert(new_page_id);
                    if adict.contains_key("FT") || adict.contains_key("T") {
                        copied_field_nums.insert(wid.number);
                    }
                }
                let mut parent = adict.get("Parent").and_then(Object::as_reference);
                let mut hops = 0_usize;
                while let Some(pid) = parent {
                    if hops >= 64 || !copied_field_nums.insert(pid.number) {
                        break;
                    }
                    hops += 1;
                    parent = self
                        .source
                        .object(pid)
                        .as_dict()
                        .and_then(|d| d.get("Parent"))
                        .and_then(Object::as_reference);
                }
            }
        }

        let copied_pages_meta: Vec<(Option<u32>, ObjRef, Option<i64>)> = found
            .iter()
            .zip(&ids)
            .map(|(page, &new_id)| {
                let src_num = page.id().map(|id| id.number);
                let src_sp = self.source.get(page.dict(), "StructParents").as_int();
                (src_num, new_id, src_sp)
            })
            .collect();

        let plan = MergePlan {
            copied_page_map,
            page_index_to_new_ref,
            all_source_page_nums,
            copied_annot_nums,
            copied_annot_struct_parents,
            copied_widget_nums,
            copied_field_nums,
            widget_target_page,
            valid_src_named_dests,
            dest_rename_map,
        };

        // 1. Copy and insert selected pages (preserving `/Tabs` for structure tab order;
        // `/StructParents` is remapped cleanly in step 7 when merging `/StructTreeRoot`).
        let mut copies = Vec::with_capacity(found.len());
        for (page, &new_page_id) in found.iter().zip(&ids) {
            let mut dict = page.to_standalone_dict();
            for key in ["Parent", "StructParents", "B"] {
                dict.remove(key);
            }
            let mut waiting = Vec::new();
            let translated = self.translate_merge_dict(
                edit,
                &plan,
                None,
                Some(new_page_id),
                &dict,
                &mut waiting,
                0,
            );
            self.finish_merge(edit, &plan, waiting);
            copies.push((new_page_id, translated));
        }
        edit.insert_pages_as(at, copies)?;

        // 2. Merge /AcroForm.
        self.merge_acroform(edit, &plan, pages.len() == self.source.page_count());

        // 3. Merge /OCProperties.
        self.merge_oc_properties(edit, &plan);

        // 4. Merge Named Destinations (/Names /Dests and legacy /Catalog /Dests).
        if !pending_src_dests.is_empty() {
            for (final_key, dest_obj) in pending_src_dests {
                if let Some(remapped) = self.remap_dest_object(edit, &plan, &dest_obj) {
                    target_dests.insert(final_key.as_bytes().to_vec(), (final_key, remapped));
                }
            }
            let entries: Vec<(PdfString, Object)> = target_dests.into_values().collect();
            let dests_tree = write_name_tree(edit, entries);
            let existing_names = edit
                .file()
                .get(&edit.file().root(), "Names")
                .as_dict()
                .cloned()
                .unwrap_or_default();
            let mut names_dict = existing_names;
            names_dict.set("Dests", dests_tree);
            let names_ref = edit.add(names_dict);
            edit.update_root(|root| {
                root.set("Names", names_ref);
                root.remove("Dests");
            });
        }

        // 5. Merge /Outlines.
        self.merge_outlines(edit, &plan);

        // 6. Merge /PageLabels.
        self.merge_page_labels(
            edit,
            pages,
            at,
            before_count,
            target_had_page_labels,
            &before_labels,
        );

        // 7. Merge logical structure (/StructTreeRoot, /ParentTree, /RoleMap, /IDTree,
        // /ClassMap, /Namespaces) and accessibility metadata (/MarkInfo, /Lang,
        // /ViewerPreferences, XMP /Metadata, /Info).
        self.merge_structure_and_metadata(edit, &plan, &copied_pages_meta);

        Ok(ids)
    }

    /// Copies the objects in `waiting`, and those they refer to, until none are left.
    fn finish(&mut self, edit: &mut Edit, mut waiting: Vec<(ObjRef, Object)>) {
        while let Some((id, object)) = waiting.pop() {
            let copied = self.translate(edit, &object, &mut waiting, 0);
            edit.set(id, copied);
        }
    }

    /// Replaces the references in `object`. Objects seen for the first time join `waiting`.
    fn translate(
        &mut self,
        edit: &mut Edit,
        object: &Object,
        waiting: &mut Vec<(ObjRef, Object)>,
        depth: usize,
    ) -> Object {
        if depth > MAX_WRITE_DEPTH {
            return Object::Null;
        }
        match object {
            Object::Reference(id) => self.translate_reference(edit, *id, waiting),
            Object::Array(items) => {
                let items: Vec<Object> = items
                    .iter()
                    .map(|item| self.translate(edit, item, waiting, depth + 1))
                    .collect();
                items.into()
            }
            Object::Dict(dict) => self.translate_dict(edit, dict, waiting, depth + 1).into(),
            Object::Stream(stream) => {
                let mut dict = self.translate_dict(edit, &stream.dict, waiting, depth + 1);
                // The writer states the length itself.
                dict.remove("Length");
                Object::Stream(Arc::new(Stream {
                    dict,
                    data: stream.data.clone(),
                }))
            }
            other => other.clone(),
        }
    }

    fn translate_dict(
        &mut self,
        edit: &mut Edit,
        dict: &Dict,
        waiting: &mut Vec<(ObjRef, Object)>,
        depth: usize,
    ) -> Dict {
        // A widget's parent leads to the whole form, and through it to every other page.
        let is_annotation = dict.contains_key("Subtype") && dict.contains_key("Rect");
        dict.iter()
            .filter(|(key, _)| !(is_annotation && (**key == *"Parent" || **key == *"StructParent")))
            .map(|(key, value)| (key.clone(), self.translate(edit, value, waiting, depth)))
            .collect()
    }

    fn translate_reference(
        &mut self,
        edit: &mut Edit,
        id: ObjRef,
        waiting: &mut Vec<(ObjRef, Object)>,
    ) -> Object {
        if let Some(known) = self.map.get(&id.number) {
            return Object::Reference(*known);
        }
        let object = self.source.object(id);
        let dict = object.as_dict();
        if object.is_null() || dict.is_some_and(|dict| dict.is_type("Pages")) {
            return Object::Null;
        }
        let copy = edit.allocate();
        self.map.insert(id.number, copy);
        // A page only gets its number: it is filled in if the caller copies that page later.
        if !dict.is_some_and(|dict| dict.is_type("Page")) {
            waiting.push((copy, object));
        }
        Object::Reference(copy)
    }

    fn finish_merge(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        mut waiting: Vec<(ObjRef, Option<u32>, Object)>,
    ) {
        while let Some((dst_id, src_num, object)) = waiting.pop() {
            let copied = match &object {
                Object::Dict(dict) => self
                    .translate_merge_dict(edit, plan, src_num, None, dict, &mut waiting, 0)
                    .into(),
                Object::Stream(stream) => {
                    let mut dict = self.translate_merge_dict(
                        edit,
                        plan,
                        src_num,
                        None,
                        &stream.dict,
                        &mut waiting,
                        0,
                    );
                    dict.remove("Length");
                    Object::Stream(Arc::new(Stream {
                        dict,
                        data: stream.data.clone(),
                    }))
                }
                other => self.translate_merge(edit, plan, None, other, &mut waiting, 0),
            };
            edit.set(dst_id, copied);
        }
    }

    fn translate_merge(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        current_page: Option<ObjRef>,
        object: &Object,
        waiting: &mut Vec<(ObjRef, Option<u32>, Object)>,
        depth: usize,
    ) -> Object {
        if depth > MAX_WRITE_DEPTH {
            return Object::Null;
        }
        match object {
            Object::Reference(id) => self.translate_merge_reference(edit, plan, *id, waiting),
            Object::Array(items) => {
                let items: Vec<Object> = items
                    .iter()
                    .map(|item| {
                        self.translate_merge(edit, plan, current_page, item, waiting, depth + 1)
                    })
                    .collect();
                items.into()
            }
            Object::Dict(dict) => self
                .translate_merge_dict(edit, plan, None, current_page, dict, waiting, depth + 1)
                .into(),
            Object::Stream(stream) => {
                let mut dict = self.translate_merge_dict(
                    edit,
                    plan,
                    None,
                    current_page,
                    &stream.dict,
                    waiting,
                    depth + 1,
                );
                dict.remove("Length");
                Object::Stream(Arc::new(Stream {
                    dict,
                    data: stream.data.clone(),
                }))
            }
            other => other.clone(),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "recursive graft dictionary translation threads edit state, merge plan, object context, work queue, and depth"
    )]
    fn translate_merge_dict(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        src_num: Option<u32>,
        current_page: Option<ObjRef>,
        dict: &Dict,
        waiting: &mut Vec<(ObjRef, Option<u32>, Object)>,
        depth: usize,
    ) -> Dict {
        let is_field = src_num.is_some_and(|n| plan.copied_field_nums.contains(&n));
        let subtype = self.source.get(dict, "Subtype");
        let is_widget = subtype.as_name().is_some_and(|n| *n == "Widget")
            || src_num.is_some_and(|n| plan.copied_widget_nums.contains(&n));
        let is_annotation = dict.contains_key("Subtype") && dict.contains_key("Rect");

        let mut out = Dict::new();
        for (key, value) in dict.iter() {
            let key_bytes = key.as_bytes();

            // Strip stale `/StructParent` during initial translation; `merge_structure_and_metadata`
            // writes remapped `/StructParent` keys for surviving tagged annotations.
            if (is_annotation || is_field || is_widget) && key_bytes == b"StructParent" {
                continue;
            }

            // Handle /Parent on annotations and fields.
            if key_bytes == b"Parent" {
                if is_widget || is_field {
                    if let Some(pid) = value.as_reference()
                        && plan.copied_field_nums.contains(&pid.number)
                    {
                        let mapped = self.translate_merge_reference(edit, plan, pid, waiting);
                        out.insert(key.clone(), mapped);
                    }
                    continue;
                }
                if is_annotation {
                    if let Some(pid) = value.as_reference()
                        && plan.copied_annot_nums.contains(&pid.number)
                    {
                        let mapped = self.translate_merge_reference(edit, plan, pid, waiting);
                        out.insert(key.clone(), mapped);
                    }
                    continue;
                }
            }

            // Prune /Kids on copied AcroForm field dictionaries so uncopied sibling widgets or
            // subfields (and their uncopied pages) are never dragged in.
            if is_field && key_bytes == b"Kids" {
                let resolved_kids = self.source.resolve(value);
                if let Some(items) = resolved_kids.as_array() {
                    let kept: Vec<Object> = items
                        .iter()
                        .filter(|item| {
                            item.as_reference().is_some_and(|r| {
                                plan.copied_widget_nums.contains(&r.number)
                                    || plan.copied_field_nums.contains(&r.number)
                            })
                        })
                        .map(|item| {
                            self.translate_merge(edit, plan, current_page, item, waiting, depth + 1)
                        })
                        .collect();
                    if !kept.is_empty() || !dict.contains_key("Rect") {
                        out.insert(key.clone(), kept.into());
                    }
                }
                continue;
            }

            // Remap /P on widgets, fields, and annotations to the grafted page, stripping /P when
            // it points to an uncopied page.
            if (is_widget || is_field || is_annotation) && key_bytes == b"P" {
                if let Some(n) = src_num
                    && let Some(&target_page) = plan.widget_target_page.get(&n)
                {
                    out.insert(key.clone(), target_page.into());
                } else if let Some(p_ref) = value.as_reference()
                    && let Some(&mapped_page) = plan.copied_page_map.get(&p_ref.number)
                {
                    out.insert(key.clone(), mapped_page.into());
                } else if let Some(cur) = current_page {
                    out.insert(key.clone(), cur.into());
                }
                continue;
            }

            // Remap /Dest and /A on annotations so links to unselected pages or renamed named
            // destinations are handled cleanly.
            if is_annotation && key_bytes == b"Dest" {
                if let Some(remapped) =
                    self.remap_link_dest_value(edit, plan, value, waiting, depth + 1)
                {
                    out.insert(key.clone(), remapped);
                }
                continue;
            }
            if is_annotation && key_bytes == b"A" {
                if let Some(remapped) =
                    self.remap_action_value(edit, plan, value, waiting, depth + 1)
                {
                    out.insert(key.clone(), remapped);
                }
                continue;
            }

            let translated =
                self.translate_merge(edit, plan, current_page, value, waiting, depth + 1);
            out.insert(key.clone(), translated);
        }
        out
    }

    fn translate_merge_reference(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        id: ObjRef,
        waiting: &mut Vec<(ObjRef, Option<u32>, Object)>,
    ) -> Object {
        if let Some(&mapped_page) = plan.copied_page_map.get(&id.number) {
            return Object::Reference(mapped_page);
        }
        if plan.all_source_page_nums.contains(&id.number) {
            // Unselected page in source: do not allocate a dangling page reference.
            return Object::Null;
        }
        if let Some(&known) = self.map.get(&id.number) {
            return Object::Reference(known);
        }
        let object = self.source.object(id);
        let dict = object.as_dict();
        if object.is_null()
            || dict.is_some_and(|dict| dict.is_type("Pages") || dict.is_type("Page"))
        {
            return Object::Null;
        }
        let copy = edit.allocate();
        self.map.insert(id.number, copy);
        waiting.push((copy, Some(id.number), object));
        Object::Reference(copy)
    }

    fn remap_link_dest_value(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        value: &Object,
        waiting: &mut Vec<(ObjRef, Option<u32>, Object)>,
        depth: usize,
    ) -> Option<Object> {
        let resolved = self.source.resolve(value);
        match &resolved {
            Object::String(s) => {
                if !plan.valid_src_named_dests.contains(s.as_bytes()) {
                    return None;
                }
                let mapped_name = plan
                    .dest_rename_map
                    .get(s.as_bytes())
                    .cloned()
                    .unwrap_or_else(|| s.clone());
                Some(Object::String(mapped_name))
            }
            Object::Name(n) => {
                if !plan.valid_src_named_dests.contains(n.as_bytes()) {
                    return None;
                }
                if let Some(renamed) = plan.dest_rename_map.get(n.as_bytes()) {
                    Some(Object::String(renamed.clone()))
                } else {
                    Some(Object::Name(n.clone()))
                }
            }
            Object::Array(items) => {
                let new_page = resolve_dest_page_target(&self.source, items.first()?, plan)?;
                let mut out = Vec::with_capacity(items.len());
                out.push(Object::Reference(new_page));
                for rest in items.iter().skip(1) {
                    out.push(self.translate_merge(edit, plan, None, rest, waiting, depth + 1));
                }
                Some(out.into())
            }
            Object::Dict(d) if d.contains_key("D") => {
                let inner = d.get("D")?;
                let mapped_inner =
                    self.remap_link_dest_value(edit, plan, inner, waiting, depth + 1)?;
                let mut copy =
                    self.translate_merge_dict(edit, plan, None, None, d, waiting, depth + 1);
                copy.set("D", mapped_inner);
                Some(copy.into())
            }
            _ => None,
        }
    }

    fn remap_action_value(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        value: &Object,
        waiting: &mut Vec<(ObjRef, Option<u32>, Object)>,
        depth: usize,
    ) -> Option<Object> {
        let resolved = self.source.resolve(value);
        let dict = resolved.as_dict()?;
        let kind = self.source.get(dict, "S");
        if kind.as_name().is_some_and(|n| *n == "GoTo") {
            let d_val = dict.get("D")?;
            let mapped_d = self.remap_link_dest_value(edit, plan, d_val, waiting, depth + 1)?;
            let mut out =
                self.translate_merge_dict(edit, plan, None, None, dict, waiting, depth + 1);
            out.set("D", mapped_d);
            return Some(out.into());
        }
        Some(self.translate_merge(edit, plan, None, value, waiting, depth + 1))
    }

    fn remap_dest_object(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        dest_obj: &Object,
    ) -> Option<Object> {
        let mut waiting = Vec::new();
        let remapped = self.remap_link_dest_value(edit, plan, dest_obj, &mut waiting, 0)?;
        self.finish_merge(edit, plan, waiting);
        Some(remapped)
    }

    fn merge_acroform(&mut self, edit: &mut Edit, plan: &MergePlan, copied_all_pages: bool) {
        let src_acro = self.source.get(&self.source.root(), "AcroForm");
        let Some(src_form) = src_acro.as_dict() else {
            return;
        };

        let src_fields_obj = self.source.get(src_form, "Fields");
        let src_fields = src_fields_obj.as_array().unwrap_or_default();

        let mut waiting = Vec::new();
        let mut incoming_roots: Vec<Object> = Vec::new();
        let mut seen_src_roots = HashSet::new();
        for item in src_fields {
            if let Some(r) = item.as_reference() {
                if !plan.copied_field_nums.contains(&r.number) || !seen_src_roots.insert(r.number) {
                    continue;
                }
                let mapped = self.translate_merge_reference(edit, plan, r, &mut waiting);
                if !mapped.is_null() {
                    incoming_roots.push(mapped);
                }
            } else if copied_all_pages {
                let mapped = self.translate_merge(edit, plan, None, item, &mut waiting, 0);
                if !mapped.is_null() {
                    incoming_roots.push(mapped);
                }
            }
        }
        self.finish_merge(edit, plan, waiting);

        if incoming_roots.is_empty() && !edit.file().root().contains_key("AcroForm") {
            return;
        }

        // Collect existing target root field /T names so collisions from another source file are
        // disambiguated while keeping shared parent groups within this source intact.
        let target_snapshot = edit.file().clone();
        let target_root = target_snapshot.root();
        let existing_form_ref = target_root.get("AcroForm").and_then(Object::as_reference);
        let mut target_form = target_snapshot
            .get(&target_root, "AcroForm")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        let mut target_fields: Vec<Object> = target_snapshot
            .get(&target_form, "Fields")
            .as_array()
            .unwrap_or_default()
            .to_vec();

        let mut existing_root_names: HashSet<String> = HashSet::new();
        let mut existing_root_nums: HashSet<u32> = HashSet::new();
        for item in &target_fields {
            if let Some(r) = item.as_reference() {
                existing_root_nums.insert(r.number);
            }
            if let Some(d) = target_snapshot.resolve(item).as_dict()
                && let Some(t) = target_snapshot.get(d, "T").as_string()
            {
                let name = t.to_text();
                if !name.is_empty() {
                    existing_root_names.insert(name);
                }
            }
        }

        let mut added_field_refs: Vec<ObjRef> = Vec::new();
        for incoming in incoming_roots {
            if let Some(fid) = incoming.as_reference() {
                if !existing_root_nums.insert(fid.number) {
                    continue;
                }
                added_field_refs.push(fid);
                let current_obj = edit.file().object(fid);
                if let Some(d) = current_obj.as_dict()
                    && let Some(t_str) = edit.file().get(d, "T").as_string()
                {
                    let base = t_str.to_text();
                    if !base.is_empty() {
                        if existing_root_names.contains(&base) {
                            let mut n = 2_usize;
                            let disambiguated = loop {
                                let candidate = format!("{base}_{n}");
                                if !existing_root_names.contains(&candidate) {
                                    break candidate;
                                }
                                n += 1;
                            };
                            existing_root_names.insert(disambiguated.clone());
                            let _ = edit.update_dict(fid, |fd| {
                                fd.set("T", PdfString::from_text(&disambiguated));
                            });
                        } else {
                            existing_root_names.insert(base);
                        }
                    }
                }
            }
            target_fields.push(incoming);
        }
        target_form.set("Fields", target_fields);

        // Merge /DR default resources dictionary, disambiguating colliding /Font names and
        // rewriting affected /DA strings on incoming fields so neither document's font is lost.
        let mut font_renames: Vec<(String, String)> = Vec::new();
        if let Some(src_dr) = self.source.get(src_form, "DR").as_dict() {
            let mut dr_waiting = Vec::new();
            let grafted_dr =
                self.translate_merge_dict(edit, plan, None, None, src_dr, &mut dr_waiting, 0);
            self.finish_merge(edit, plan, dr_waiting);

            let mut target_dr = edit
                .file()
                .get(&target_form, "DR")
                .as_dict()
                .cloned()
                .unwrap_or_default();
            for (sub_key, sub_val) in grafted_dr.iter() {
                if let Some(src_sub) = edit.file().resolve(sub_val).as_dict() {
                    let mut dst_sub = target_dr
                        .get_bytes(sub_key.as_bytes())
                        .and_then(|v| edit.file().resolve(v).as_dict().cloned())
                        .unwrap_or_default();
                    let is_font_sub = *sub_key == "Font";
                    for (rk, rv) in src_sub.iter() {
                        if dst_sub.get_bytes(rk.as_bytes()).is_none() {
                            dst_sub.insert(rk.clone(), rv.clone());
                        } else if is_font_sub {
                            let existing_val = dst_sub.get_bytes(rk.as_bytes());
                            if existing_val != Some(rv) {
                                let orig = rk.to_text().into_owned();
                                let mut suffix = 2_usize;
                                let unique = loop {
                                    let candidate = format!("{orig}_{suffix}");
                                    if dst_sub.get(&candidate).is_none()
                                        && src_sub.get(&candidate).is_none()
                                    {
                                        break candidate;
                                    }
                                    suffix += 1;
                                };
                                dst_sub.insert(Name::new(&unique), rv.clone());
                                font_renames.push((orig, unique));
                            }
                        }
                    }
                    target_dr.insert(sub_key.clone(), dst_sub.into());
                } else if target_dr.get_bytes(sub_key.as_bytes()).is_none() {
                    target_dr.insert(sub_key.clone(), sub_val.clone());
                }
            }
            if !target_dr.is_empty() {
                target_form.set("DR", target_dr);
            }
        }

        let src_form_da = self
            .source
            .get(src_form, "DA")
            .as_string()
            .map(PdfString::to_text);
        if !font_renames.is_empty() {
            rewrite_incoming_fields_da(
                edit,
                &added_field_refs,
                &font_renames,
                src_form_da.as_deref(),
            );
        }

        // Merge /DA and /Q when absent on target.
        if !target_form.contains_key("DA")
            && let Some(da) = src_form.get("DA")
        {
            let mut w = Vec::new();
            let mut v = self.translate_merge(edit, plan, None, da, &mut w, 0);
            self.finish_merge(edit, plan, w);
            if !font_renames.is_empty()
                && let Some(da_str) = v.as_string().map(PdfString::to_text)
                && let Some(rewritten) = rewrite_da_font_names(&da_str, &font_renames)
            {
                v = PdfString::from_text(&rewritten).into();
            }
            target_form.set("DA", v);
        }
        if !target_form.contains_key("Q")
            && let Some(q) = src_form.get("Q")
        {
            let mut w = Vec::new();
            let v = self.translate_merge(edit, plan, None, q, &mut w, 0);
            self.finish_merge(edit, plan, w);
            target_form.set("Q", v);
        }

        // Merge /SigFlags (bitwise OR).
        let target_sig = edit
            .file()
            .get(&target_form, "SigFlags")
            .as_int()
            .unwrap_or(0);
        let src_sig = self.source.get(src_form, "SigFlags").as_int().unwrap_or(0);
        if (target_sig | src_sig) != 0 {
            target_form.set("SigFlags", target_sig | src_sig);
        }

        // Merge /NeedAppearances (logical OR).
        if self.source.get(src_form, "NeedAppearances").as_bool() == Some(true) {
            target_form.set("NeedAppearances", true);
        }

        // Merge /CO calculation order for copied fields.
        if let Some(src_co) = self.source.get(src_form, "CO").as_array() {
            let mut target_co: Vec<Object> = edit
                .file()
                .get(&target_form, "CO")
                .as_array()
                .unwrap_or_default()
                .to_vec();
            let mut seen_co: HashSet<u32> = target_co
                .iter()
                .filter_map(|o| o.as_reference().map(|r| r.number))
                .collect();
            for item in src_co {
                if let Some(r) = item.as_reference()
                    && (plan.copied_field_nums.contains(&r.number)
                        || plan.copied_widget_nums.contains(&r.number))
                    && let Some(&mapped) = self.map.get(&r.number)
                    && seen_co.insert(mapped.number)
                {
                    target_co.push(mapped.into());
                }
            }
            if !target_co.is_empty() {
                target_form.set("CO", target_co);
            }
        }

        match existing_form_ref {
            Some(form_ref) if edit.file().object(form_ref).as_dict().is_some() => {
                edit.set(form_ref, target_form);
            }
            _ => {
                let form_ref = edit.add(target_form);
                edit.update_root(|root| root.set("AcroForm", form_ref));
            }
        }
    }

    fn merge_oc_properties(&mut self, edit: &mut Edit, plan: &MergePlan) {
        let src_ocp = self.source.get(&self.source.root(), "OCProperties");
        let Some(src_ocp_dict) = src_ocp.as_dict() else {
            return;
        };

        let mut waiting = Vec::new();
        let grafted_ocp =
            self.translate_merge_dict(edit, plan, None, None, src_ocp_dict, &mut waiting, 0);
        self.finish_merge(edit, plan, waiting);

        let snap = edit.file().clone();
        let root = snap.root();
        let existing_ref = root.get("OCProperties").and_then(Object::as_reference);
        let Some(mut target_ocp) = snap.get(&root, "OCProperties").as_dict().cloned() else {
            let ocp_ref = edit.add(grafted_ocp);
            edit.update_root(|r| r.set("OCProperties", ocp_ref));
            return;
        };

        let target_ocgs = snap
            .get(&target_ocp, "OCGs")
            .as_array()
            .unwrap_or_default()
            .to_vec();
        let grafted_ocgs = edit
            .file()
            .get(&grafted_ocp, "OCGs")
            .as_array()
            .unwrap_or_default()
            .to_vec();
        let merged_ocgs = merge_unique_ref_arrays(&target_ocgs, &grafted_ocgs);
        target_ocp.set("OCGs", merged_ocgs);

        let target_d_orig = snap
            .get(&target_ocp, "D")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        let grafted_d_opt = edit.file().get(&grafted_ocp, "D").as_dict().cloned();
        if let Some(grafted_d) = grafted_d_opt {
            // Never copy /BaseState from one document onto the other's layers; materialize every
            // layer's effective visibility into explicit /ON and /OFF arrays instead.
            let (target_on, target_off) =
                effective_ocg_visibility(&snap, &target_ocgs, &target_d_orig);
            let (grafted_on, grafted_off) =
                effective_ocg_visibility(edit.file(), &grafted_ocgs, &grafted_d);

            let merged_on = merge_unique_ref_arrays(&target_on, &grafted_on);
            let merged_off = merge_unique_ref_arrays(&target_off, &grafted_off);

            let mut target_d = target_d_orig.clone();
            target_d.set("BaseState", Object::name("ON"));
            if merged_on.is_empty() {
                target_d.remove("ON");
            } else {
                target_d.set("ON", merged_on);
            }
            if merged_off.is_empty() {
                target_d.remove("OFF");
            } else {
                target_d.set("OFF", merged_off);
            }

            let order_a = snap.get(&target_d_orig, "Order");
            let order_b = edit.file().get(&grafted_d, "Order");
            if order_a.as_array().is_some() || order_b.as_array().is_some() {
                let merged_order = merge_unique_ref_arrays(
                    order_a.as_array().unwrap_or_default(),
                    order_b.as_array().unwrap_or_default(),
                );
                if !merged_order.is_empty() {
                    target_d.set("Order", merged_order);
                }
            }
            for key in ["RBGroups", "AS"] {
                let mut combined: Vec<Object> = snap
                    .get(&target_d_orig, key)
                    .as_array()
                    .unwrap_or_default()
                    .to_vec();
                combined.extend_from_slice(
                    edit.file()
                        .get(&grafted_d, key)
                        .as_array()
                        .unwrap_or_default(),
                );
                if !combined.is_empty() {
                    target_d.set(key, combined);
                }
            }
            target_ocp.set("D", target_d);
        }

        match existing_ref {
            Some(r) if edit.file().object(r).as_dict().is_some() => {
                edit.set(r, target_ocp);
            }
            _ => {
                let r = edit.add(target_ocp);
                edit.update_root(|cat| cat.set("OCProperties", r));
            }
        }
    }

    fn merge_outlines(&mut self, edit: &mut Edit, plan: &MergePlan) {
        let src_outlines = self.source.get(&self.source.root(), "Outlines");
        let Some(src_root) = src_outlines.as_dict() else {
            return;
        };
        let Some(first) = src_root.get("First") else {
            return;
        };

        let mut visited = HashSet::new();
        let top_nodes = self.collect_outline_siblings(edit, plan, first, &mut visited, 0);
        if top_nodes.is_empty() {
            return;
        }

        let snap = edit.file().clone();
        let root = snap.root();
        let outlines_id = match root.get("Outlines").and_then(Object::as_reference) {
            Some(id) if snap.object(id).as_dict().is_some() => id,
            _ => {
                let mut fresh = Dict::new();
                fresh.set("Type", Object::name("Outlines"));
                let id = edit.add(fresh);
                edit.update_root(|cat| cat.set("Outlines", id));
                id
            }
        };

        let existing_outlines = edit
            .file()
            .object(outlines_id)
            .as_dict()
            .cloned()
            .unwrap_or_default();
        let old_first = existing_outlines
            .get("First")
            .and_then(Object::as_reference);
        let old_last = existing_outlines.get("Last").and_then(Object::as_reference);
        let old_count = edit
            .file()
            .get(&existing_outlines, "Count")
            .as_int()
            .unwrap_or(0)
            .max(0);

        let (Some(new_first), Some(new_last), added_visible) =
            write_grafted_outline_siblings(edit, &top_nodes, outlines_id, old_last)
        else {
            return;
        };

        if let Some(prev_last) = old_last {
            let _ = edit.update_dict(prev_last, |d| d.set("Next", new_first));
        }

        let mut updated_root = existing_outlines;
        updated_root.set("Type", Object::name("Outlines"));
        if old_first.is_none() {
            updated_root.set("First", new_first);
        }
        updated_root.set("Last", new_last);
        updated_root.set("Count", old_count + added_visible);
        edit.set(outlines_id, updated_root);
    }

    fn collect_outline_siblings(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        first_obj: &Object,
        visited: &mut HashSet<u32>,
        depth: usize,
    ) -> Vec<GraftedOutline> {
        if depth > 64 {
            return Vec::new();
        }
        let mut nodes = Vec::new();
        let mut current = Some(first_obj.clone());
        let mut steps = 0_usize;
        while let Some(item_obj) = current {
            if steps >= 100_000 {
                break;
            }
            steps += 1;
            if let Some(id) = item_obj.as_reference()
                && !visited.insert(id.number)
            {
                break;
            }
            let resolved = self.source.resolve(&item_obj);
            let Some(dict) = resolved.as_dict() else {
                break;
            };
            current = dict.get("Next").cloned();

            let children = match dict.get("First") {
                Some(child_first) => {
                    self.collect_outline_siblings(edit, plan, child_first, visited, depth + 1)
                }
                None => Vec::new(),
            };

            let link = self.remap_outline_target(edit, plan, dict);
            if matches!(link, OutlineTarget::UnselectedPage) && children.is_empty() {
                // Leaf bookmark pointing solely to an unselected page: omit.
                continue;
            }

            let title = self
                .source
                .get(dict, "Title")
                .as_string()
                .cloned()
                .unwrap_or_else(|| PdfString::from_text(""));
            let is_open = self.source.get(dict, "Count").as_int().unwrap_or(0) >= 0;
            let flags = self.source.get(dict, "F").as_int().filter(|&f| f != 0);
            let color = dict.get("C").map(|c| {
                let mut w = Vec::new();
                let v = self.translate_merge(edit, plan, None, c, &mut w, 0);
                self.finish_merge(edit, plan, w);
                v
            });

            nodes.push(GraftedOutline {
                title,
                is_open,
                flags,
                color,
                target: link,
                children,
            });
        }
        nodes
    }

    fn remap_outline_target(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        dict: &Dict,
    ) -> OutlineTarget {
        if let Some(dest) = dict.get("Dest") {
            let mut waiting = Vec::new();
            let mapped = self.remap_link_dest_value(edit, plan, dest, &mut waiting, 0);
            self.finish_merge(edit, plan, waiting);
            return match mapped {
                Some(d) => OutlineTarget::Dest(d),
                None => OutlineTarget::UnselectedPage,
            };
        }
        if let Some(action) = dict.get("A") {
            let resolved = self.source.resolve(action);
            if let Some(adict) = resolved.as_dict()
                && self
                    .source
                    .get(adict, "S")
                    .as_name()
                    .is_some_and(|n| *n == "GoTo")
            {
                let mut waiting = Vec::new();
                let mapped = self.remap_action_value(edit, plan, action, &mut waiting, 0);
                self.finish_merge(edit, plan, waiting);
                return match mapped {
                    Some(a) => OutlineTarget::Action(a),
                    None => OutlineTarget::UnselectedPage,
                };
            }
            let mut waiting = Vec::new();
            let mapped = self.translate_merge(edit, plan, None, action, &mut waiting, 0);
            self.finish_merge(edit, plan, waiting);
            return OutlineTarget::Action(mapped);
        }
        OutlineTarget::None
    }

    fn merge_page_labels(
        &self,
        edit: &mut Edit,
        pages: &[usize],
        at: usize,
        before_count: usize,
        target_had_page_labels: bool,
        before_labels: &[LabelRange],
    ) {
        let src_had_page_labels = !self.source.get(&self.source.root(), "PageLabels").is_null();
        if !target_had_page_labels && !src_had_page_labels {
            return;
        }
        let src_labels = self.source.page_labels();

        let total_pages = before_count + pages.len();
        let to_num = |n: usize| 1_u32.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
        let mut specs: Vec<(Option<LabelStyle>, String, u32)> = Vec::with_capacity(total_pages);

        for p in 0..at {
            specs.push(if target_had_page_labels {
                label_spec_at(before_labels, p)
            } else {
                (Some(LabelStyle::Decimal), String::new(), to_num(p))
            });
        }
        for (i, &src_p) in pages.iter().enumerate() {
            specs.push(if src_had_page_labels {
                label_spec_at(&src_labels, src_p)
            } else {
                (Some(LabelStyle::Decimal), String::new(), to_num(i))
            });
        }
        for p in at..before_count {
            specs.push(if target_had_page_labels {
                label_spec_at(before_labels, p)
            } else {
                (Some(LabelStyle::Decimal), String::new(), to_num(p))
            });
        }

        let mut merged_ranges: Vec<LabelRange> = Vec::new();
        for (idx, (style, prefix, num)) in specs.into_iter().enumerate() {
            let continues = merged_ranges.last().is_some_and(|last: &LabelRange| {
                let delta = u32::try_from(idx - last.first_page).unwrap_or(u32::MAX);
                last.style == style
                    && last.prefix == prefix
                    && (style.is_none() || num == last.start.saturating_add(delta))
            });
            if !continues {
                merged_ranges.push(LabelRange {
                    first_page: idx,
                    style,
                    prefix,
                    start: if style.is_some() { num.max(1) } else { 1 },
                });
            }
        }
        edit.set_page_labels(&merged_ranges);
    }

    fn merge_structure_and_metadata(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        copied_pages: &[(Option<u32>, ObjRef, Option<i64>)],
    ) {
        let src_root = self.source.root();
        let src_sr_opt = self
            .source
            .get(&src_root, "StructTreeRoot")
            .as_dict()
            .cloned();
        let src_is_marked = self
            .source
            .get(&src_root, "MarkInfo")
            .as_dict()
            .and_then(|d| self.source.get(d, "Marked").as_bool())
            == Some(true);

        // Preserve document-level accessibility metadata (/Lang, /ViewerPreferences, XMP /Metadata,
        // /Info, PDF 2.0 /Version) when present on tagged inputs.
        if src_sr_opt.is_some() || src_is_marked {
            self.merge_catalog_accessibility_metadata(edit, plan, &src_root);
        }

        let Some(src_sr) = src_sr_opt else {
            // Strip any stale /StructParents from copied Form XObjects when source has no structure.
            self.strip_stale_form_struct_parents(edit);
            return;
        };

        // Read source /IDTree so elements whose IDs appear in /IDTree are tracked.
        let mut src_id_tree: HashMap<u32, Vec<PdfString>> = HashMap::new();
        if let Some(id_tree_obj) = src_sr.get("IDTree") {
            for (id_key, val) in read_name_tree(&self.source, id_tree_obj) {
                if let Some(r) = val.as_reference() {
                    src_id_tree.entry(r.number).or_default().push(id_key);
                }
            }
        }

        // Read source /ParentTree for page/annotation/form remapping.
        let mut src_parent_tree: HashMap<i64, Object> = HashMap::new();
        if let Some(pt_obj) = src_sr.get("ParentTree") {
            for (k, v) in read_number_tree(&self.source, pt_obj) {
                src_parent_tree.insert(k, v);
            }
        }

        // Prune source /StructTreeRoot /K to only items belonging to the copied pages.
        let mut visited = HashSet::new();
        let mut pruned_roots: Vec<PrunedStructElem> = Vec::new();
        if let Some(src_k) = src_sr.get("K") {
            let kids = self.prune_struct_k(src_k, None, plan, &mut visited, 0);
            for kid in kids {
                if let PrunedStructKid::Elem(elem) = kid {
                    pruned_roots.push(elem);
                }
            }
        }

        if pruned_roots.is_empty() {
            self.strip_stale_form_struct_parents(edit);
            return;
        }

        // Inspect existing target /StructTreeRoot state.
        let snap = edit.file().clone();
        let target_root = snap.root();
        let existing_sr_ref = target_root
            .get("StructTreeRoot")
            .and_then(Object::as_reference);
        let existing_sr = snap.get(&target_root, "StructTreeRoot").as_dict().cloned();

        let mut existing_id_tree: Vec<(PdfString, Object)> = Vec::new();
        let mut used_ids: HashSet<Vec<u8>> = HashSet::new();
        if let Some(sr) = &existing_sr {
            if let Some(id_tree_obj) = sr.get("IDTree") {
                for (k, v) in read_name_tree(&snap, id_tree_obj) {
                    used_ids.insert(k.as_bytes().to_vec());
                    existing_id_tree.push((k, v));
                }
            }
            collect_existing_struct_ids(&snap, sr, &mut used_ids);
        }

        let mut all_parent_tree: Vec<(i64, Object)> = Vec::new();
        let mut next_parent_key = existing_sr
            .as_ref()
            .and_then(|d| snap.get(d, "ParentTreeNextKey").as_int())
            .unwrap_or(0)
            .max(0);
        if let Some(sr) = &existing_sr
            && let Some(pt_obj) = sr.get("ParentTree")
        {
            for (k, v) in read_number_tree(&snap, pt_obj) {
                if k >= next_parent_key {
                    next_parent_key = k.saturating_add(1);
                }
                all_parent_tree.push((k, v));
            }
        }

        // Disambiguate colliding /ID strings deterministically (e.g. `id` -> `doc2_id`).
        let mut seen_in_source: HashSet<Vec<u8>> = HashSet::new();
        let mut id_rename_map: HashMap<Vec<u8>, PdfString> = HashMap::new();
        for root_elem in &pruned_roots {
            plan_struct_id_renames(
                &self.source,
                root_elem,
                &src_id_tree,
                &mut used_ids,
                &mut seen_in_source,
                &mut id_rename_map,
            );
        }

        // Merge /RoleMap.
        let mut merged_role_map = existing_sr
            .as_ref()
            .and_then(|sr| snap.get(sr, "RoleMap").as_dict().cloned())
            .unwrap_or_default();
        if let Some(src_rm) = self.source.get(&src_sr, "RoleMap").as_dict() {
            for (k, v) in src_rm.iter() {
                if merged_role_map.get_bytes(k.as_bytes()).is_none() {
                    merged_role_map.insert(k.clone(), self.source.resolve(v));
                }
            }
        }

        // Merge /ClassMap, disambiguating colliding class names with differing definitions.
        let mut merged_class_map = existing_sr
            .as_ref()
            .and_then(|sr| snap.get(sr, "ClassMap").as_dict().cloned())
            .unwrap_or_default();
        let mut class_rename_map: HashMap<Name, Name> = HashMap::new();
        if let Some(src_cm) = self.source.get(&src_sr, "ClassMap").as_dict() {
            for (k, v) in src_cm.iter() {
                let mut waiting = Vec::new();
                let mut translated = self.translate_merge(edit, plan, None, v, &mut waiting, 0);
                self.finish_merge(edit, plan, waiting);
                if !id_rename_map.is_empty() {
                    translated = rewrite_headers_in_object(edit, &translated, &id_rename_map, 0);
                }
                if merged_class_map.get_bytes(k.as_bytes()).is_none() {
                    merged_class_map.insert(k.clone(), translated);
                } else if merged_class_map.get_bytes(k.as_bytes()) != Some(&translated) {
                    let orig = k.to_text();
                    let mut n = 2_usize;
                    let unique = loop {
                        let cand = Name::new(format!("doc{n}_{orig}"));
                        if merged_class_map.get_bytes(cand.as_bytes()).is_none() {
                            break cand;
                        }
                        n += 1;
                    };
                    merged_class_map.insert(unique.clone(), translated);
                    class_rename_map.insert(k.clone(), unique);
                }
            }
        }

        // Merge /Namespaces (PDF 2.0 / PDF/UA-2).
        let mut merged_namespaces: Vec<Object> = existing_sr
            .as_ref()
            .and_then(|sr| {
                snap.get(sr, "Namespaces")
                    .as_array()
                    .map(<[Object]>::to_vec)
            })
            .unwrap_or_default();
        let mut existing_ns_uris: HashMap<Vec<u8>, ObjRef> = HashMap::new();
        for item in &merged_namespaces {
            if let Some(ns_ref) = item.as_reference()
                && let Some(ns_dict) = snap.object(ns_ref).as_dict()
                && let Some(uri) = snap.get(ns_dict, "NS").as_string()
            {
                existing_ns_uris.insert(uri.as_bytes().to_vec(), ns_ref);
            }
        }
        let mut src_ns_remap: HashMap<u32, ObjRef> = HashMap::new();
        if let Some(src_ns_arr) = self.source.get(&src_sr, "Namespaces").as_array() {
            for item in src_ns_arr {
                let src_ns_ref = item.as_reference();
                let resolved = self.source.resolve(item);
                let Some(ns_dict) = resolved.as_dict() else {
                    continue;
                };
                if let Some(uri) = self.source.get(ns_dict, "NS").as_string()
                    && let Some(&existing_ref) = existing_ns_uris.get(uri.as_bytes())
                {
                    if let Some(r) = src_ns_ref {
                        src_ns_remap.insert(r.number, existing_ref);
                    }
                    continue;
                }
                let mut waiting = Vec::new();
                let translated =
                    self.translate_merge_dict(edit, plan, None, None, ns_dict, &mut waiting, 0);
                self.finish_merge(edit, plan, waiting);
                let new_ref = edit.add(translated);
                if let Some(uri) = self.source.get(ns_dict, "NS").as_string() {
                    existing_ns_uris.insert(uri.as_bytes().to_vec(), new_ref);
                }
                if let Some(r) = src_ns_ref {
                    src_ns_remap.insert(r.number, new_ref);
                }
                merged_namespaces.push(Object::Reference(new_ref));
            }
        }

        let struct_root_ref = match existing_sr_ref {
            Some(r) if snap.object(r).as_dict().is_some() => r,
            _ => edit.allocate(),
        };

        let mut emit_ctx = StructEmitCtx {
            plan,
            src_id_tree: &src_id_tree,
            id_rename_map: &id_rename_map,
            class_rename_map: &class_rename_map,
            src_ns_remap: &src_ns_remap,
            src_elem_to_dst_ref: HashMap::new(),
            page_mcid_parents: BTreeMap::new(),
            objr_annot_parents: HashMap::new(),
            new_id_tree_entries: Vec::new(),
        };

        let target_catalog_lang = snap
            .get(&target_root, "Lang")
            .as_string()
            .map(|s| s.to_text().trim().to_owned())
            .filter(|s| !s.is_empty());

        let final_root_k: Object = if let Some(sr_dict) = &existing_sr {
            // Merge into existing target /StructTreeRoot /K without creating illegal nested or
            // duplicate sibling Document elements.
            let existing_k = sr_dict.get("K").cloned();
            let single_doc_ref = existing_k
                .as_ref()
                .and_then(Object::as_reference)
                .filter(|&r| {
                    snap.object(r).as_dict().is_some_and(|d| {
                        snap.get(d, "S").as_name().is_some_and(|n| *n == "Document")
                    })
                });

            if let Some(doc_ref) = single_doc_ref {
                let mut added_children: Vec<ObjRef> = Vec::new();
                for mut root_elem in pruned_roots {
                    let is_doc = self
                        .source
                        .get(&root_elem.dict, "S")
                        .as_name()
                        .is_some_and(|n| *n == "Document");
                    let has_distinct_meta = root_elem.dict.contains_key("ID")
                        || root_elem.dict.contains_key("T")
                        || self
                            .source
                            .get(&root_elem.dict, "Lang")
                            .as_string()
                            .map(|s| s.to_text().trim().to_owned())
                            .filter(|s| !s.is_empty())
                            .is_some_and(|l| target_catalog_lang.as_deref() != Some(l.as_str()));
                    if is_doc && !has_distinct_meta {
                        for kid in root_elem.kids {
                            if let PrunedStructKid::Elem(child) = kid {
                                let child_ref = self.emit_pruned_struct_elem(
                                    edit,
                                    &child,
                                    doc_ref,
                                    root_elem.pg,
                                    &mut emit_ctx,
                                );
                                added_children.push(child_ref);
                            }
                        }
                    } else {
                        if is_doc {
                            root_elem.dict.set("S", Object::name("Part"));
                        }
                        let elem_ref = self.emit_pruned_struct_elem(
                            edit,
                            &root_elem,
                            doc_ref,
                            None,
                            &mut emit_ctx,
                        );
                        added_children.push(elem_ref);
                    }
                }
                if !added_children.is_empty() {
                    let mut doc_kids: Vec<Object> = match snap
                        .object(doc_ref)
                        .as_dict()
                        .and_then(|d| d.get("K").cloned())
                    {
                        Some(Object::Array(arr)) => Vec::clone(&arr),
                        Some(single) => vec![single],
                        None => Vec::new(),
                    };
                    for child_ref in added_children {
                        doc_kids.push(Object::Reference(child_ref));
                    }
                    let _ = edit.update_dict(doc_ref, |d| {
                        if doc_kids.len() == 1 {
                            d.set("K", doc_kids.remove(0));
                        } else {
                            d.set("K", doc_kids);
                        }
                    });
                }
                Object::Reference(doc_ref)
            } else {
                let mut combined_roots: Vec<Object> = match existing_k {
                    Some(Object::Array(arr)) => Vec::clone(&arr),
                    Some(single) => vec![single],
                    None => Vec::new(),
                };
                let target_has_doc = combined_roots.iter().any(|item| {
                    snap.resolve(item).as_dict().is_some_and(|d| {
                        snap.get(d, "S").as_name().is_some_and(|n| *n == "Document")
                    })
                });
                for mut root_elem in pruned_roots {
                    if target_has_doc
                        && self
                            .source
                            .get(&root_elem.dict, "S")
                            .as_name()
                            .is_some_and(|n| *n == "Document")
                    {
                        root_elem.dict.set("S", Object::name("Part"));
                    }
                    let elem_ref = self.emit_pruned_struct_elem(
                        edit,
                        &root_elem,
                        struct_root_ref,
                        None,
                        &mut emit_ctx,
                    );
                    combined_roots.push(Object::Reference(elem_ref));
                }
                if combined_roots.len() == 1 {
                    combined_roots.remove(0)
                } else {
                    combined_roots.into()
                }
            }
        } else {
            let mut root_refs: Vec<Object> = Vec::with_capacity(pruned_roots.len());
            for root_elem in pruned_roots {
                let elem_ref = self.emit_pruned_struct_elem(
                    edit,
                    &root_elem,
                    struct_root_ref,
                    None,
                    &mut emit_ctx,
                );
                root_refs.push(Object::Reference(elem_ref));
            }
            if root_refs.len() == 1 {
                root_refs.remove(0)
            } else {
                root_refs.into()
            }
        };

        // Build per-page /ParentTree entries and write /StructParents onto each copied page.
        let mut seen_dst_pages = HashSet::new();
        for &(_, dst_page_ref, src_sp_opt) in copied_pages {
            if !seen_dst_pages.insert(dst_page_ref.number) {
                continue;
            }
            let mut mcid_slots: BTreeMap<i64, ObjRef> = BTreeMap::new();
            if let Some(old_sp) = src_sp_opt
                && let Some(pt_val) = src_parent_tree.get(&old_sp)
                && let Some(arr) = self.source.resolve(pt_val).as_array()
            {
                for (slot_idx, item) in arr.iter().enumerate() {
                    if let Some(r) = item.as_reference()
                        && let Some(&dst_elem) = emit_ctx.src_elem_to_dst_ref.get(&r.number)
                        && let Ok(mcid) = i64::try_from(slot_idx)
                    {
                        mcid_slots.insert(mcid, dst_elem);
                    }
                }
            }
            if let Some(from_elems) = emit_ctx.page_mcid_parents.get(&dst_page_ref.number) {
                for (&mcid, &dst_elem) in from_elems {
                    mcid_slots.insert(mcid, dst_elem);
                }
            }
            if !mcid_slots.is_empty() {
                let max_mcid = mcid_slots
                    .keys()
                    .copied()
                    .filter(|&m| m >= 0)
                    .max()
                    .unwrap_or(-1);
                let slot_count = usize::try_from(max_mcid + 1).unwrap_or(0);
                let mut arr = vec![Object::Null; slot_count];
                for (mcid, elem_ref) in mcid_slots {
                    if let Ok(slot) = usize::try_from(mcid)
                        && slot < arr.len()
                    {
                        arr[slot] = Object::Reference(elem_ref);
                    }
                }
                let new_sp = next_parent_key;
                next_parent_key = next_parent_key.saturating_add(1);
                let arr_ref = edit.add(arr);
                all_parent_tree.push((new_sp, Object::Reference(arr_ref)));
                let _ = edit.update_dict(dst_page_ref, |d| {
                    d.set("StructParents", new_sp);
                    if !d.contains_key("Tabs") {
                        d.set("Tabs", Object::name("S"));
                    }
                });
            }
        }

        // Remap annotation /StructParent entries and add them to /ParentTree.
        let mut sorted_annots: Vec<u32> = plan.copied_annot_nums.iter().copied().collect();
        sorted_annots.sort_unstable();
        for src_annot_num in sorted_annots {
            let Some(&dst_annot_ref) = self.map.get(&src_annot_num) else {
                continue;
            };
            let target_elem = emit_ctx
                .objr_annot_parents
                .get(&dst_annot_ref.number)
                .copied()
                .or_else(|| {
                    let old_sp = plan.copied_annot_struct_parents.get(&src_annot_num)?;
                    let pt_val = src_parent_tree.get(old_sp)?;
                    let src_elem = pt_val.as_reference()?;
                    emit_ctx.src_elem_to_dst_ref.get(&src_elem.number).copied()
                });
            if let Some(elem_ref) = target_elem {
                let new_sp = next_parent_key;
                next_parent_key = next_parent_key.saturating_add(1);
                all_parent_tree.push((new_sp, Object::Reference(elem_ref)));
                let _ = edit.update_dict(dst_annot_ref, |d| {
                    d.set("StructParent", new_sp);
                });
            }
        }

        // Remap or strip /StructParents on copied Form XObjects.
        let mut form_entries: Vec<(u32, ObjRef)> = self.map.iter().map(|(&k, &v)| (k, v)).collect();
        form_entries.sort_unstable_by_key(|(k, _)| *k);
        for (src_num, dst_ref) in form_entries {
            let Object::Stream(src_stm) = self.source.object(ObjRef::new(src_num, 0)) else {
                continue;
            };
            if !self
                .source
                .get(&src_stm.dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Form")
            {
                continue;
            }
            let Some(old_sp) = self.source.get(&src_stm.dict, "StructParents").as_int() else {
                continue;
            };
            let mapped_slots: Option<Vec<Object>> = src_parent_tree
                .get(&old_sp)
                .and_then(|v| self.source.resolve(v).as_array().map(<[Object]>::to_vec))
                .map(|arr| {
                    arr.into_iter()
                        .map(|item| {
                            item.as_reference()
                                .and_then(|r| emit_ctx.src_elem_to_dst_ref.get(&r.number).copied())
                                .map_or(Object::Null, Object::Reference)
                        })
                        .collect::<Vec<_>>()
                })
                .filter(|arr| arr.iter().any(|o| !o.is_null()));
            if let Some(arr) = mapped_slots {
                let new_sp = next_parent_key;
                next_parent_key = next_parent_key.saturating_add(1);
                let arr_ref = edit.add(arr);
                all_parent_tree.push((new_sp, Object::Reference(arr_ref)));
                let _ = edit.update_dict(dst_ref, |d| d.set("StructParents", new_sp));
            } else {
                let _ = edit.update_dict(dst_ref, |d| {
                    d.remove("StructParents");
                });
            }
        }

        // Write updated /ParentTree, /IDTree, and /StructTreeRoot.
        let pt_obj = write_number_tree(edit, all_parent_tree);
        let pt_ref = match pt_obj {
            Object::Reference(r) => r,
            other => edit.add(other),
        };

        let mut sr = existing_sr.unwrap_or_default();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", final_root_k);
        sr.set("ParentTree", pt_ref);
        sr.set("ParentTreeNextKey", next_parent_key);
        if !merged_role_map.is_empty() {
            sr.set("RoleMap", merged_role_map);
        }
        if !merged_class_map.is_empty() {
            sr.set("ClassMap", merged_class_map);
        }
        if !merged_namespaces.is_empty() {
            sr.set("Namespaces", merged_namespaces);
        }
        existing_id_tree.extend(emit_ctx.new_id_tree_entries);
        if !existing_id_tree.is_empty() {
            let id_tree_obj = write_name_tree(edit, existing_id_tree);
            let id_tree_ref = match id_tree_obj {
                Object::Reference(r) => r,
                other => edit.add(other),
            };
            sr.set("IDTree", id_tree_ref);
        }
        edit.set(struct_root_ref, sr);

        let mut mark_info = edit
            .file()
            .get(&edit.file().root(), "MarkInfo")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        mark_info.set("Marked", true);
        mark_info.remove("Suspects");
        edit.update_root(|root| {
            root.set("StructTreeRoot", struct_root_ref);
            root.set("MarkInfo", mark_info);
        });
    }

    fn strip_stale_form_struct_parents(&self, edit: &mut Edit) {
        for (&src_num, &dst_ref) in &self.map {
            if let Object::Stream(src_stm) = self.source.object(ObjRef::new(src_num, 0))
                && src_stm.dict.contains_key("StructParents")
            {
                let _ = edit.update_dict(dst_ref, |d| {
                    d.remove("StructParents");
                });
            }
        }
    }

    fn merge_catalog_accessibility_metadata(
        &mut self,
        edit: &mut Edit,
        plan: &MergePlan,
        src_root: &Dict,
    ) {
        let snap = edit.file().clone();
        let target_root = snap.root();

        // /Lang
        if !target_root.contains_key("Lang")
            && let Some(lang) = self.source.get(src_root, "Lang").as_string().cloned()
        {
            edit.update_root(|r| r.set("Lang", lang));
        }

        // /ViewerPreferences (/DisplayDocTitle)
        if let Some(src_vp) = self.source.get(src_root, "ViewerPreferences").as_dict()
            && self.source.get(src_vp, "DisplayDocTitle").as_bool() == Some(true)
        {
            let mut vp = edit
                .file()
                .get(&edit.file().root(), "ViewerPreferences")
                .as_dict()
                .cloned()
                .unwrap_or_default();
            vp.set("DisplayDocTitle", true);
            edit.update_root(|r| r.set("ViewerPreferences", vp));
        }

        // XMP /Metadata (preserves pdfuaid / dc:title across merge and split).
        if !edit.file().root().contains_key("Metadata")
            && let Some(meta_obj) = src_root.get("Metadata")
        {
            let mut waiting = Vec::new();
            let translated = self.translate_merge(edit, plan, None, meta_obj, &mut waiting, 0);
            self.finish_merge(edit, plan, waiting);
            if !translated.is_null() {
                let meta_ref = match translated {
                    Object::Reference(r) => r,
                    other => edit.add(other),
                };
                edit.update_root(|r| r.set("Metadata", meta_ref));
            }
        }

        // Trailer /Info (preserves /Title etc. when starting from File::empty()).
        if !edit.file().trailer().contains_key("Info")
            && let Some(info_obj) = self.source.trailer().get("Info").cloned()
        {
            let mut waiting = Vec::new();
            let translated = self.translate_merge(edit, plan, None, &info_obj, &mut waiting, 0);
            self.finish_merge(edit, plan, waiting);
            if !translated.is_null() {
                let info_ref = match translated {
                    Object::Reference(r) => r,
                    other => edit.add(other),
                };
                edit.set_trailer_entry("Info", Some(Object::Reference(info_ref)));
            }
        }

        // Preserve PDF 2.0 /Version for PDF/UA-2 files.
        if !edit.file().root().contains_key("Version")
            && self.source.version() >= PdfVersion::new(2, 0)
        {
            edit.update_root(|r| r.set("Version", Object::name("2.0")));
        }
    }

    fn prune_struct_k(
        &self,
        item: &Object,
        inherited_src_pg: Option<u32>,
        plan: &MergePlan,
        visited: &mut HashSet<u32>,
        depth: usize,
    ) -> Vec<PrunedStructKid> {
        if depth >= MAX_STRUCT_DEPTH {
            return Vec::new();
        }
        let item_ref = item.as_reference();
        if let Some(r) = item_ref
            && !visited.insert(r.number)
        {
            return Vec::new();
        }

        match self.source.resolve(item) {
            Object::Int(mcid) => {
                if inherited_src_pg.is_some_and(|pg| plan.copied_page_map.contains_key(&pg)) {
                    vec![PrunedStructKid::Mcid(mcid)]
                } else {
                    Vec::new()
                }
            }
            Object::Array(items) => {
                let mut out = Vec::new();
                for kid in items.iter() {
                    out.extend(self.prune_struct_k(
                        kid,
                        inherited_src_pg,
                        plan,
                        visited,
                        depth + 1,
                    ));
                }
                out
            }
            Object::Dict(dict) => {
                let obj_type = self.source.get(&dict, "Type");
                let type_name = obj_type.as_name();
                if type_name.is_some_and(|n| *n == "MCR") {
                    let Some(mcid) = self.source.get(&dict, "MCID").as_int() else {
                        return Vec::new();
                    };
                    let mcr_src_pg = dict
                        .get("Pg")
                        .and_then(Object::as_reference)
                        .map(|r| r.number)
                        .or(inherited_src_pg);
                    let Some(dst_pg) =
                        mcr_src_pg.and_then(|n| plan.copied_page_map.get(&n).copied())
                    else {
                        return Vec::new();
                    };
                    let stm = if let Some(stm_obj) = dict.get("Stm") {
                        let Some(stm_ref) = stm_obj.as_reference() else {
                            return Vec::new();
                        };
                        let Some(&mapped_stm) = self.map.get(&stm_ref.number) else {
                            return Vec::new();
                        };
                        Some(mapped_stm)
                    } else {
                        None
                    };
                    return vec![PrunedStructKid::Mcr {
                        mcid,
                        pg: Some(dst_pg),
                        stm,
                    }];
                }
                if type_name.is_some_and(|n| *n == "OBJR") {
                    let Some(obj_ref) = dict.get("Obj").and_then(Object::as_reference) else {
                        return Vec::new();
                    };
                    let Some(&dst_obj) = self.map.get(&obj_ref.number) else {
                        return Vec::new();
                    };
                    let dst_pg = if let Some(pg_ref) = dict.get("Pg").and_then(Object::as_reference)
                    {
                        let Some(&mapped_pg) = plan.copied_page_map.get(&pg_ref.number) else {
                            return Vec::new();
                        };
                        Some(mapped_pg)
                    } else if let Some(inh_pg) = inherited_src_pg {
                        if plan.all_source_page_nums.contains(&inh_pg)
                            && !plan.copied_page_map.contains_key(&inh_pg)
                        {
                            return Vec::new();
                        }
                        plan.copied_page_map.get(&inh_pg).copied()
                    } else {
                        None
                    };
                    return vec![PrunedStructKid::Objr {
                        obj: dst_obj,
                        pg: dst_pg,
                    }];
                }
                if !dict.contains_key("S") {
                    return Vec::new();
                }

                let elem_src_pg = dict
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .map(|r| r.number);
                let own_dst_pg = elem_src_pg.and_then(|n| plan.copied_page_map.get(&n).copied());
                let child_inherited = elem_src_pg.or(inherited_src_pg);

                let had_k = dict.contains_key("K");
                let kept_kids = match dict.get("K") {
                    Some(k) => self.prune_struct_k(k, child_inherited, plan, visited, depth + 1),
                    None => Vec::new(),
                };

                // Keep element if it retained any descendants, or was an intentionally empty leaf
                // directly on a copied page (such as an empty table cell).
                let keep_empty_leaf = !had_k && own_dst_pg.is_some();
                if kept_kids.is_empty() && !keep_empty_leaf {
                    return Vec::new();
                }

                vec![PrunedStructKid::Elem(PrunedStructElem {
                    src_num: item_ref.map(|r| r.number),
                    dict: Dict::clone(&dict),
                    pg: own_dst_pg,
                    kids: kept_kids,
                })]
            }
            _ => Vec::new(),
        }
    }

    fn emit_pruned_struct_elem(
        &mut self,
        edit: &mut Edit,
        elem: &PrunedStructElem,
        parent_ref: ObjRef,
        inherited_dst_pg: Option<ObjRef>,
        ctx: &mut StructEmitCtx<'_>,
    ) -> ObjRef {
        let elem_ref = edit.allocate();
        if let Some(src_num) = elem.src_num {
            ctx.src_elem_to_dst_ref.insert(src_num, elem_ref);
        }

        let effective_pg = elem.pg.or(inherited_dst_pg);
        let mut dict = Dict::new();
        dict.set("Type", Object::name("StructElem"));
        dict.set("P", parent_ref);
        if let Some(pg) = elem.pg {
            dict.set("Pg", pg);
        }

        for (key, value) in elem.dict.iter() {
            match key.as_bytes() {
                b"Type" | b"P" | b"Pg" | b"K" => continue,
                b"ID" => {
                    if let Some(orig_id) = self.source.resolve(value).as_string().cloned() {
                        let final_id = ctx
                            .id_rename_map
                            .get(orig_id.as_bytes())
                            .cloned()
                            .unwrap_or(orig_id);
                        dict.set("ID", final_id.clone());
                        ctx.new_id_tree_entries
                            .push((final_id, Object::Reference(elem_ref)));
                    }
                }
                b"A" => {
                    let mut waiting = Vec::new();
                    let mut translated =
                        self.translate_merge(edit, ctx.plan, None, value, &mut waiting, 0);
                    self.finish_merge(edit, ctx.plan, waiting);
                    if !ctx.id_rename_map.is_empty() {
                        translated =
                            rewrite_headers_in_object(edit, &translated, ctx.id_rename_map, 0);
                    }
                    dict.insert(key.clone(), translated);
                }
                b"C" => {
                    let mut waiting = Vec::new();
                    let mut translated =
                        self.translate_merge(edit, ctx.plan, None, value, &mut waiting, 0);
                    self.finish_merge(edit, ctx.plan, waiting);
                    if !ctx.class_rename_map.is_empty() {
                        translated = remap_class_names(&translated, ctx.class_rename_map);
                    }
                    dict.insert(key.clone(), translated);
                }
                b"NS" => {
                    if let Some(ns_ref) = value.as_reference()
                        && let Some(&mapped_ns) = ctx.src_ns_remap.get(&ns_ref.number)
                    {
                        dict.set("NS", mapped_ns);
                    } else {
                        let mut waiting = Vec::new();
                        let translated =
                            self.translate_merge(edit, ctx.plan, None, value, &mut waiting, 0);
                        self.finish_merge(edit, ctx.plan, waiting);
                        dict.insert(key.clone(), translated);
                    }
                }
                _ => {
                    let mut waiting = Vec::new();
                    let translated =
                        self.translate_merge(edit, ctx.plan, None, value, &mut waiting, 0);
                    self.finish_merge(edit, ctx.plan, waiting);
                    dict.insert(key.clone(), translated);
                }
            }
        }

        // Also register any /IDTree keys for this element that weren't stored directly in /ID.
        if let Some(src_num) = elem.src_num
            && let Some(tree_ids) = ctx.src_id_tree.get(&src_num)
        {
            for orig_id in tree_ids {
                let final_id = ctx
                    .id_rename_map
                    .get(orig_id.as_bytes())
                    .cloned()
                    .unwrap_or_else(|| orig_id.clone());
                let already = ctx
                    .new_id_tree_entries
                    .iter()
                    .any(|(k, _)| k.as_bytes() == final_id.as_bytes());
                if !already {
                    ctx.new_id_tree_entries
                        .push((final_id, Object::Reference(elem_ref)));
                }
            }
        }

        let mut emitted_kids: Vec<Object> = Vec::with_capacity(elem.kids.len());
        for kid in &elem.kids {
            match kid {
                PrunedStructKid::Elem(child) => {
                    let child_ref =
                        self.emit_pruned_struct_elem(edit, child, elem_ref, effective_pg, ctx);
                    emitted_kids.push(Object::Reference(child_ref));
                }
                PrunedStructKid::Mcid(mcid) => {
                    if let Some(pg) = effective_pg {
                        ctx.page_mcid_parents
                            .entry(pg.number)
                            .or_default()
                            .insert(*mcid, elem_ref);
                    }
                    emitted_kids.push(Object::Int(*mcid));
                }
                PrunedStructKid::Mcr { mcid, pg, stm } => {
                    if let Some(pg_ref) = *pg
                        && stm.is_none()
                    {
                        ctx.page_mcid_parents
                            .entry(pg_ref.number)
                            .or_default()
                            .insert(*mcid, elem_ref);
                    }
                    let mut mcr = Dict::new();
                    mcr.set("Type", Object::name("MCR"));
                    if let Some(pg_ref) = *pg {
                        mcr.set("Pg", pg_ref);
                    }
                    if let Some(stm_ref) = *stm {
                        mcr.set("Stm", stm_ref);
                    }
                    mcr.set("MCID", *mcid);
                    emitted_kids.push(Object::Dict(Arc::new(mcr)));
                }
                PrunedStructKid::Objr { obj, pg } => {
                    ctx.objr_annot_parents.insert(obj.number, elem_ref);
                    let mut objr = Dict::new();
                    objr.set("Type", Object::name("OBJR"));
                    if let Some(pg_ref) = *pg {
                        objr.set("Pg", pg_ref);
                    }
                    objr.set("Obj", *obj);
                    emitted_kids.push(Object::Dict(Arc::new(objr)));
                }
            }
        }

        if emitted_kids.len() == 1 {
            dict.set("K", emitted_kids.remove(0));
        } else if !emitted_kids.is_empty() {
            dict.set("K", emitted_kids);
        }

        edit.set(elem_ref, dict);
        elem_ref
    }
}

/// Merges selected page slices from multiple `(source, pages)` pairs into a new [`File`],
/// preserving `/AcroForm` fields, `/OCProperties` layers, `/Outlines` bookmarks, `/PageLabels`,
/// named destinations, `/StructTreeRoot` logical structure, and accessibility metadata.
///
/// # Errors
///
/// Returns [`SyntaxError::PageOutOfRange`] if any requested page index is out of range for its
/// source file, or [`SyntaxError::MissingData`] if a source file is partly loaded.
pub fn merge_files(sources: &[(&File, &[usize])]) -> Result<File, SyntaxError> {
    let mut edit = Edit::new(&File::empty());
    for &(source, pages) in sources {
        let at = edit.file().page_index()?.entries.len();
        let mut graft = Graft::new(source);
        graft.merge_pages(&mut edit, pages, at)?;
    }
    Ok(edit.commit())
}

struct MergePlan {
    copied_page_map: HashMap<u32, ObjRef>,
    page_index_to_new_ref: HashMap<usize, ObjRef>,
    all_source_page_nums: HashSet<u32>,
    copied_annot_nums: HashSet<u32>,
    copied_annot_struct_parents: HashMap<u32, i64>,
    copied_widget_nums: HashSet<u32>,
    copied_field_nums: HashSet<u32>,
    widget_target_page: HashMap<u32, ObjRef>,
    valid_src_named_dests: HashSet<Vec<u8>>,
    dest_rename_map: HashMap<Vec<u8>, PdfString>,
}

struct PrunedStructElem {
    src_num: Option<u32>,
    dict: Dict,
    pg: Option<ObjRef>,
    kids: Vec<PrunedStructKid>,
}

enum PrunedStructKid {
    Elem(PrunedStructElem),
    Mcid(i64),
    Mcr {
        mcid: i64,
        pg: Option<ObjRef>,
        stm: Option<ObjRef>,
    },
    Objr {
        obj: ObjRef,
        pg: Option<ObjRef>,
    },
}

struct StructEmitCtx<'a> {
    plan: &'a MergePlan,
    src_id_tree: &'a HashMap<u32, Vec<PdfString>>,
    id_rename_map: &'a HashMap<Vec<u8>, PdfString>,
    class_rename_map: &'a HashMap<Name, Name>,
    src_ns_remap: &'a HashMap<u32, ObjRef>,
    src_elem_to_dst_ref: HashMap<u32, ObjRef>,
    page_mcid_parents: BTreeMap<u32, BTreeMap<i64, ObjRef>>,
    objr_annot_parents: HashMap<u32, ObjRef>,
    new_id_tree_entries: Vec<(PdfString, Object)>,
}

fn collect_existing_struct_ids(file: &File, struct_root: &Dict, used_ids: &mut HashSet<Vec<u8>>) {
    let mut visited = HashSet::new();
    let mut stack: Vec<(Object, usize)> = Vec::new();
    if let Some(k) = struct_root.get("K") {
        stack.push((k.clone(), 0));
    }
    while let Some((item, depth)) = stack.pop() {
        if depth >= MAX_STRUCT_DEPTH {
            continue;
        }
        if let Some(r) = item.as_reference()
            && !visited.insert(r.number)
        {
            continue;
        }
        match file.resolve(&item) {
            Object::Array(items) => {
                for child in items.iter() {
                    stack.push((child.clone(), depth + 1));
                }
            }
            Object::Dict(dict) => {
                if let Some(id_str) = file.get(&dict, "ID").as_string() {
                    used_ids.insert(id_str.as_bytes().to_vec());
                }
                if let Some(k) = dict.get("K") {
                    stack.push((k.clone(), depth + 1));
                }
            }
            _ => {}
        }
    }
}

fn plan_struct_id_renames(
    source: &File,
    elem: &PrunedStructElem,
    src_id_tree: &HashMap<u32, Vec<PdfString>>,
    used_ids: &mut HashSet<Vec<u8>>,
    seen_in_source: &mut HashSet<Vec<u8>>,
    rename_map: &mut HashMap<Vec<u8>, PdfString>,
) {
    let mut register = |orig_id: &PdfString| {
        let orig_bytes = orig_id.as_bytes().to_vec();
        if !seen_in_source.insert(orig_bytes.clone()) || rename_map.contains_key(&orig_bytes) {
            return;
        }
        if used_ids.contains(&orig_bytes) {
            let orig_text = orig_id.to_text();
            let mut n = 2_usize;
            let disambiguated = loop {
                let candidate = format!("doc{n}_{orig_text}");
                let pdf_str = PdfString::from_text(&candidate);
                if !used_ids.contains(pdf_str.as_bytes()) {
                    break pdf_str;
                }
                n += 1;
            };
            used_ids.insert(disambiguated.as_bytes().to_vec());
            rename_map.insert(orig_bytes, disambiguated);
        } else {
            used_ids.insert(orig_bytes);
        }
    };

    if let Some(id_str) = source.get(&elem.dict, "ID").as_string() {
        register(id_str);
    }
    if let Some(src_num) = elem.src_num
        && let Some(tree_ids) = src_id_tree.get(&src_num)
    {
        for id_str in tree_ids {
            register(id_str);
        }
    }
    for kid in &elem.kids {
        if let PrunedStructKid::Elem(child) = kid {
            plan_struct_id_renames(
                source,
                child,
                src_id_tree,
                used_ids,
                seen_in_source,
                rename_map,
            );
        }
    }
}

fn rewrite_headers_in_object(
    edit: &mut Edit,
    obj: &Object,
    rename_map: &HashMap<Vec<u8>, PdfString>,
    depth: usize,
) -> Object {
    if depth >= 16 || rename_map.is_empty() {
        return obj.clone();
    }
    match obj {
        Object::Reference(r) => {
            let resolved = edit.file().object(*r);
            match resolved {
                Object::Dict(dict) => {
                    if let Some(updated) = rewrite_headers_in_dict(edit, &dict, rename_map) {
                        Object::Reference(edit.add(updated))
                    } else {
                        Object::Reference(*r)
                    }
                }
                Object::Array(items) => {
                    let mut changed = false;
                    let mut out = Vec::with_capacity(items.len());
                    for item in items.iter() {
                        let mapped = rewrite_headers_in_object(edit, item, rename_map, depth + 1);
                        if mapped != *item {
                            changed = true;
                        }
                        out.push(mapped);
                    }
                    if changed {
                        Object::Reference(edit.add(out))
                    } else {
                        Object::Reference(*r)
                    }
                }
                _ => Object::Reference(*r),
            }
        }
        Object::Dict(dict) => rewrite_headers_in_dict(edit, dict, rename_map)
            .map_or_else(|| obj.clone(), Object::from),
        Object::Array(items) => {
            let mut changed = false;
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                let mapped = rewrite_headers_in_object(edit, item, rename_map, depth + 1);
                if mapped != *item {
                    changed = true;
                }
                out.push(mapped);
            }
            if changed { out.into() } else { obj.clone() }
        }
        _ => obj.clone(),
    }
}

fn rewrite_headers_in_dict(
    edit: &Edit,
    dict: &Dict,
    rename_map: &HashMap<Vec<u8>, PdfString>,
) -> Option<Dict> {
    let headers_obj = dict.get("Headers")?;
    let resolved = edit.file().resolve(headers_obj);
    let items = resolved.as_array()?;
    let mut changed = false;
    let mut new_headers: Vec<Object> = Vec::with_capacity(items.len());
    for item in items {
        if let Some(s) = edit.file().resolve(item).as_string()
            && let Some(renamed) = rename_map.get(s.as_bytes())
        {
            new_headers.push(Object::String(renamed.clone()));
            changed = true;
        } else {
            new_headers.push(item.clone());
        }
    }
    if !changed {
        return None;
    }
    let mut updated = dict.clone();
    updated.set("Headers", new_headers);
    Some(updated)
}

fn remap_class_names(obj: &Object, rename_map: &HashMap<Name, Name>) -> Object {
    match obj {
        Object::Name(n) => rename_map
            .get(n)
            .cloned()
            .map_or_else(|| obj.clone(), Object::Name),
        Object::Array(items) => items
            .iter()
            .map(|item| remap_class_names(item, rename_map))
            .collect::<Vec<_>>()
            .into(),
        _ => obj.clone(),
    }
}

enum OutlineTarget {
    Dest(Object),
    Action(Object),
    UnselectedPage,
    None,
}

/// Computes the explicit `(ON, OFF)` OCG lists representing each layer's effective initial
/// visibility under `d_dict` (`/BaseState`, `/ON`, `/OFF`) so merging never copies `/BaseState`
/// across documents.
fn effective_ocg_visibility(
    file: &File,
    ocgs: &[Object],
    d_dict: &Dict,
) -> (Vec<Object>, Vec<Object>) {
    let base_is_off = file
        .get(d_dict, "BaseState")
        .as_name()
        .is_some_and(|n| *n == "OFF");
    let explicit_on: HashSet<u32> = file
        .get(d_dict, "ON")
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|o| o.as_reference().map(|r| r.number))
        .collect();
    let explicit_off: HashSet<u32> = file
        .get(d_dict, "OFF")
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|o| o.as_reference().map(|r| r.number))
        .collect();

    let mut on = Vec::new();
    let mut off = Vec::new();
    let mut seen = HashSet::new();
    for ocg in ocgs {
        let Some(r) = ocg.as_reference() else {
            continue;
        };
        if !seen.insert(r.number) {
            continue;
        }
        let visible = if base_is_off {
            explicit_on.contains(&r.number) && !explicit_off.contains(&r.number)
        } else {
            !explicit_off.contains(&r.number)
        };
        if visible {
            on.push(Object::Reference(r));
        } else {
            off.push(Object::Reference(r));
        }
    }
    // Preserve any OCGs mentioned only in /ON or /OFF that were omitted from /OCGs.
    for item in file.get(d_dict, "ON").as_array().unwrap_or_default() {
        if let Some(r) = item.as_reference()
            && seen.insert(r.number)
            && !explicit_off.contains(&r.number)
        {
            on.push(Object::Reference(r));
        }
    }
    for item in file.get(d_dict, "OFF").as_array().unwrap_or_default() {
        if let Some(r) = item.as_reference()
            && seen.insert(r.number)
        {
            off.push(Object::Reference(r));
        }
    }
    (on, off)
}

/// Rewrites font resource names inside a PDF default appearance (`/DA`) string.
fn rewrite_da_font_names(da: &str, renames: &[(String, String)]) -> Option<String> {
    let bytes = da.as_bytes();
    let mut out = String::with_capacity(da.len() + 16);
    let mut changed = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'/' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len()
                && !matches!(
                    bytes[end],
                    b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'[' | b']' | b'(' | b')' | b'<' | b'>'
                )
            {
                end += 1;
            }
            let name = &da[start..end];
            if let Some((_, new_name)) = renames.iter().find(|(old, _)| old == name) {
                out.push('/');
                out.push_str(new_name);
                changed = true;
            } else {
                out.push_str(&da[i..end]);
            }
            i = end;
        } else {
            let ch = da[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    changed.then_some(out)
}

/// Updates `/DA` on newly grafted incoming fields and their `/Kids` widgets when `/DR /Font`
/// names collided during merging.
fn rewrite_incoming_fields_da(
    edit: &mut Edit,
    roots: &[ObjRef],
    renames: &[(String, String)],
    inherited_src_da: Option<&str>,
) {
    let rewritten_inherited = inherited_src_da.and_then(|da| rewrite_da_font_names(da, renames));
    let mut stack: Vec<(ObjRef, bool)> = roots.iter().map(|&r| (r, true)).collect();
    let mut visited: HashSet<u32> = HashSet::new();
    while let Some((id, is_root)) = stack.pop() {
        if !visited.insert(id.number) {
            continue;
        }
        let snap = edit.file().clone();
        let Object::Dict(dict) = snap.object(id) else {
            continue;
        };
        if let Some(da_str) = snap.get(&dict, "DA").as_string().map(PdfString::to_text) {
            if let Some(new_da) = rewrite_da_font_names(&da_str, renames) {
                let _ = edit.update_dict(id, |d| {
                    d.set("DA", PdfString::from_text(&new_da));
                });
            }
        } else if is_root && let Some(ref fallback_da) = rewritten_inherited {
            let _ = edit.update_dict(id, |d| {
                d.set("DA", PdfString::from_text(fallback_da));
            });
        }
        if let Some(kids) = snap.get(&dict, "Kids").as_array() {
            for kid in kids {
                if let Some(kid_ref) = kid.as_reference() {
                    stack.push((kid_ref, false));
                }
            }
        }
    }
}

struct GraftedOutline {
    title: PdfString,
    is_open: bool,
    flags: Option<i64>,
    color: Option<Object>,
    target: OutlineTarget,
    children: Vec<Self>,
}

fn write_grafted_outline_siblings(
    edit: &mut Edit,
    nodes: &[GraftedOutline],
    parent: ObjRef,
    prev_before_first: Option<ObjRef>,
) -> (Option<ObjRef>, Option<ObjRef>, i64) {
    if nodes.is_empty() {
        return (None, None, 0);
    }
    let ids: Vec<ObjRef> = (0..nodes.len()).map(|_| edit.allocate()).collect();
    let mut total_visible = 0_i64;

    for (idx, node) in nodes.iter().enumerate() {
        let id = ids[idx];
        let (child_first, child_last, child_visible) =
            write_grafted_outline_siblings(edit, &node.children, id, None);
        let mut dict = Dict::new();
        dict.set("Title", node.title.clone());
        dict.set("Parent", parent);
        if idx > 0 {
            dict.set("Prev", ids[idx - 1]);
        } else if let Some(prev) = prev_before_first {
            dict.set("Prev", prev);
        }
        if idx + 1 < ids.len() {
            dict.set("Next", ids[idx + 1]);
        }
        if let (Some(cf), Some(cl)) = (child_first, child_last) {
            dict.set("First", cf);
            dict.set("Last", cl);
            let count = if node.is_open {
                child_visible
            } else {
                -child_visible
            };
            dict.set("Count", count);
        }
        match &node.target {
            OutlineTarget::Dest(d) => dict.set("Dest", d.clone()),
            OutlineTarget::Action(a) => dict.set("A", a.clone()),
            OutlineTarget::UnselectedPage | OutlineTarget::None => {}
        }
        if let Some(flags) = node.flags {
            dict.set("F", flags);
        }
        if let Some(color) = &node.color {
            dict.set("C", color.clone());
        }
        edit.set(id, dict);

        total_visible += 1;
        if node.is_open {
            total_visible += child_visible;
        }
    }

    (ids.first().copied(), ids.last().copied(), total_visible)
}

fn collect_named_destinations(file: &File) -> BTreeMap<Vec<u8>, (PdfString, Object)> {
    let mut map = BTreeMap::new();
    let root = file.root();
    if let Some(legacy) = file.get(&root, "Dests").as_dict() {
        for (name, val) in legacy.iter() {
            let key = PdfString::new(name.as_bytes());
            map.insert(name.as_bytes().to_vec(), (key, val.clone()));
        }
    }
    if let Some(names) = file.get(&root, "Names").as_dict()
        && let Some(dests_tree) = names.get("Dests")
    {
        for (key, val) in read_name_tree(file, dests_tree) {
            map.insert(key.as_bytes().to_vec(), (key, val));
        }
    }
    map
}

fn dest_targets_selected_page(
    source: &File,
    dest_obj: &Object,
    copied_page_map: &HashMap<u32, ObjRef>,
    page_index_to_new_ref: &HashMap<usize, ObjRef>,
) -> bool {
    let resolved = source.resolve(dest_obj);
    let array_obj = match &resolved {
        Object::Array(_) => resolved,
        Object::Dict(d) => source.get(d, "D"),
        _ => return false,
    };
    let Some(first) = array_obj.as_array().and_then(<[Object]>::first) else {
        return false;
    };
    match first {
        Object::Reference(r) => copied_page_map.contains_key(&r.number),
        other => source
            .resolve(other)
            .as_int()
            .and_then(|n| usize::try_from(n).ok())
            .is_some_and(|idx| page_index_to_new_ref.contains_key(&idx)),
    }
}

fn resolve_dest_page_target(source: &File, target: &Object, plan: &MergePlan) -> Option<ObjRef> {
    match target {
        Object::Reference(r) => plan.copied_page_map.get(&r.number).copied(),
        other => {
            let idx = usize::try_from(source.resolve(other).as_int()?).ok()?;
            plan.page_index_to_new_ref.get(&idx).copied()
        }
    }
}

fn merge_unique_ref_arrays(existing: &[Object], incoming: &[Object]) -> Vec<Object> {
    let mut out = existing.to_vec();
    let mut seen: HashSet<u32> = out
        .iter()
        .filter_map(|o| o.as_reference().map(|r| r.number))
        .collect();
    for item in incoming {
        match item.as_reference() {
            Some(r) => {
                if seen.insert(r.number) {
                    out.push(item.clone());
                }
            }
            None => out.push(item.clone()),
        }
    }
    out
}

fn label_spec_at(ranges: &[LabelRange], page: usize) -> (Option<LabelStyle>, String, u32) {
    let found = ranges.iter().rfind(|r| r.first_page <= page);
    match found {
        Some(r) => {
            let offset = u32::try_from(page - r.first_page).unwrap_or(u32::MAX);
            (r.style, r.prefix.clone(), r.start.saturating_add(offset))
        }
        None => (
            Some(LabelStyle::Decimal),
            String::new(),
            1_u32.saturating_add(u32::try_from(page).unwrap_or(u32::MAX)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::object::Name;

    /// Two pages that share a font; page 1 links to page 2, and the font to itself.
    fn source() -> File {
        let mut edit = Edit::new(&File::empty());
        let font = edit.allocate();
        let mut dict = Dict::new();
        dict.set("Self", font);
        edit.set(font, dict);
        let mut page = Dict::new();
        page.set("Font", font);
        let first = edit.insert_page(0, page.clone()).expect("inserts");
        let second = edit.insert_page(1, page).expect("inserts");
        edit.update_dict(first, |dict| dict.set("Next", second))
            .expect("a page");
        edit.commit()
    }

    fn reference(file: &File, page: usize, key: &str) -> Option<ObjRef> {
        file.page(page).ok()?.dict().get(key)?.as_reference()
    }

    #[test]
    fn shared_objects_are_copied_once() {
        let source = source();
        let mut edit = Edit::new(&File::empty());
        let mut graft = Graft::new(&source);
        graft.pages(&mut edit, &[0], 0).expect("copies");
        let half = edit.file().clone();
        // The link waits for its page.
        let next = reference(&half, 0, "Next").expect("a link");
        assert!(half.object(next).is_null());
        graft.pages(&mut edit, &[1], 1).expect("copies");
        let file = edit.commit();
        assert_eq!(file.page_count(), 2);
        assert_eq!(file.page(1).expect("page 2").id(), Some(next));
        assert_eq!(reference(&file, 0, "Font"), reference(&file, 1, "Font"));
        let font = reference(&file, 0, "Font").expect("a font");
        let object = file.object(font);
        assert_eq!(
            object.as_dict().and_then(|d| d.get("Self")),
            Some(&font.into())
        );
    }

    #[test]
    fn a_page_copied_twice_becomes_two_pages() {
        let source = source();
        let mut edit = Edit::new(&File::empty());
        let mut graft = Graft::new(&source);
        let ids = graft.pages(&mut edit, &[0, 1, 0], 0).expect("copies");
        assert_eq!(ids.len(), 3);
        assert_ne!(ids[0], ids[2]);
        let many = graft.pages(&mut edit, &[1; 40], 1).expect("copies");
        let all: Vec<_> = (0..43)
            .map(|at| edit.file().page(at).ok().and_then(|page| page.id()))
            .collect();
        assert_eq!(all[0], Some(ids[0]));
        assert_eq!(all[1..41], many.into_iter().map(Some).collect::<Vec<_>>());
        assert_eq!(all[41..], [Some(ids[1]), Some(ids[2])]);
        assert!(graft.pages(&mut edit, &[7], 0).is_err());
        assert!(graft.pages(&mut edit, &[0], 99).is_err());
        assert_eq!(edit.commit().page_count(), 43);
    }

    #[test]
    fn direct_objects_copy_with_their_references() {
        let source = source();
        let font = reference(&source, 0, "Font").expect("a font");
        let mut edit = Edit::new(&File::empty());
        let object = Object::from(vec![Object::Name(Name::new("X")), font.into()]);
        let copied = Graft::new(&source).object(&mut edit, &object);
        let id = copied.as_array().and_then(|items| items[1].as_reference());
        assert!(
            edit.file()
                .object(id.expect("a reference"))
                .as_dict()
                .is_some()
        );
    }

    #[test]
    fn merge_files_preserves_acroform_ocgs_outlines_page_labels_and_named_dests() {
        // Build source A: 2 pages, Roman page labels, AcroForm parent field "shared" with
        // widgets on page 0 and page 1 (only page 0 will be selected!), an OCG layer, an outline
        // with one selected child and one unselected leaf, and a named destination "sec".
        let file_a = {
            let mut e = Edit::new(&File::empty());
            let p0 = e.insert_page(0, Dict::new()).expect("p0");
            let p1 = e.insert_page(1, Dict::new()).expect("p1");

            let parent_field = e.allocate();
            let mut w0 = Dict::new();
            w0.set("Type", Object::name("Annot"));
            w0.set("Subtype", Object::name("Widget"));
            w0.set(
                "Rect",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(50),
                    Object::Int(20),
                ],
            );
            w0.set("T", PdfString::from_text("first"));
            w0.set("Parent", parent_field);
            w0.set("P", p0);
            let w0_id = e.add(w0);

            let mut w1 = Dict::new();
            w1.set("Type", Object::name("Annot"));
            w1.set("Subtype", Object::name("Widget"));
            w1.set(
                "Rect",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(50),
                    Object::Int(20),
                ],
            );
            w1.set("T", PdfString::from_text("uncopied"));
            w1.set("Parent", parent_field);
            w1.set("P", p1);
            let w1_id = e.add(w1);

            let mut pf = Dict::new();
            pf.set("FT", Object::name("Tx"));
            pf.set("T", PdfString::from_text("shared"));
            pf.set("Kids", vec![Object::from(w0_id), Object::from(w1_id)]);
            e.set(parent_field, pf);

            e.update_dict(p0, |d| d.set("Annots", vec![Object::from(w0_id)]))
                .expect("annots p0");
            e.update_dict(p1, |d| d.set("Annots", vec![Object::from(w1_id)]))
                .expect("annots p1");

            let mut acro = Dict::new();
            acro.set("Fields", vec![Object::from(parent_field)]);
            acro.set("DA", PdfString::from_text("/Helv 12 Tf 0 g"));
            let acro_id = e.add(acro);

            let mut ocg = Dict::new();
            ocg.set("Type", Object::name("OCG"));
            ocg.set("Name", PdfString::from_text("LayerA"));
            let ocg_id = e.add(ocg);
            let mut ocp_d = Dict::new();
            ocp_d.set("ON", vec![Object::from(ocg_id)]);
            ocp_d.set("Order", vec![Object::from(ocg_id)]);
            let mut ocp = Dict::new();
            ocp.set("OCGs", vec![Object::from(ocg_id)]);
            ocp.set("D", ocp_d);

            // Outlines: item1 -> p0 (kept), item2 -> p1 (unselected leaf, omitted).
            let out_root = e.allocate();
            let item1 = e.allocate();
            let item2 = e.allocate();
            let mut d1 = Dict::new();
            d1.set("Title", PdfString::from_text("Intro"));
            d1.set("Parent", out_root);
            d1.set("Next", item2);
            d1.set("Dest", vec![Object::from(p0), Object::name("Fit")]);
            e.set(item1, d1);
            let mut d2 = Dict::new();
            d2.set("Title", PdfString::from_text("Skipped"));
            d2.set("Parent", out_root);
            d2.set("Prev", item1);
            d2.set("Dest", vec![Object::from(p1), Object::name("Fit")]);
            e.set(item2, d2);
            let mut oroot = Dict::new();
            oroot.set("Type", Object::name("Outlines"));
            oroot.set("First", item1);
            oroot.set("Last", item2);
            oroot.set("Count", 2);
            e.set(out_root, oroot);

            let dests_tree = write_name_tree(
                &mut e,
                vec![
                    (
                        PdfString::from_text("sec"),
                        vec![Object::from(p0), Object::name("Fit")].into(),
                    ),
                    (
                        PdfString::from_text("dead"),
                        vec![Object::from(p1), Object::name("Fit")].into(),
                    ),
                ],
            );
            let mut names = Dict::new();
            names.set("Dests", dests_tree);

            e.set_page_labels(&[LabelRange {
                first_page: 0,
                style: Some(LabelStyle::LowerRoman),
                prefix: String::new(),
                start: 1,
            }]);

            e.update_root(|r| {
                r.set("AcroForm", acro_id);
                r.set("OCProperties", ocp);
                r.set("Outlines", out_root);
                r.set("Names", names);
            });
            e.commit()
        };

        // Build source B: 2 pages, NO /PageLabels (must not inherit Roman!), colliding AcroForm
        // root field "shared", an OCG "LayerB", an outline, and colliding named dest "sec".
        let file_b = {
            let mut e = Edit::new(&File::empty());
            let p0 = e.insert_page(0, Dict::new()).expect("b0");
            let _p1 = e.insert_page(1, Dict::new()).expect("b1");

            let mut wf = Dict::new();
            wf.set("Type", Object::name("Annot"));
            wf.set("Subtype", Object::name("Widget"));
            wf.set("FT", Object::name("Tx"));
            wf.set("T", PdfString::from_text("shared"));
            wf.set(
                "Rect",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(60),
                    Object::Int(20),
                ],
            );
            wf.set("P", p0);
            let wf_id = e.add(wf);
            e.update_dict(p0, |d| d.set("Annots", vec![Object::from(wf_id)]))
                .expect("annots b0");

            let mut acro = Dict::new();
            acro.set("Fields", vec![Object::from(wf_id)]);
            acro.set("NeedAppearances", true);
            let acro_id = e.add(acro);

            let mut ocg = Dict::new();
            ocg.set("Type", Object::name("OCG"));
            ocg.set("Name", PdfString::from_text("LayerB"));
            let ocg_id = e.add(ocg);
            let mut ocp_d = Dict::new();
            ocp_d.set("ON", vec![Object::from(ocg_id)]);
            ocp_d.set("Order", vec![Object::from(ocg_id)]);
            let mut ocp = Dict::new();
            ocp.set("OCGs", vec![Object::from(ocg_id)]);
            ocp.set("D", ocp_d);

            let out_root = e.allocate();
            let item = e.allocate();
            let mut go_to = Dict::new();
            go_to.set("S", Object::name("GoTo"));
            go_to.set("D", vec![Object::from(p0), Object::name("Fit")]);
            let mut di = Dict::new();
            di.set("Title", PdfString::from_text("Part B"));
            di.set("Parent", out_root);
            di.set("A", go_to);
            e.set(item, di);
            let mut oroot = Dict::new();
            oroot.set("Type", Object::name("Outlines"));
            oroot.set("First", item);
            oroot.set("Last", item);
            oroot.set("Count", 1);
            e.set(out_root, oroot);

            let mut legacy_dests = Dict::new();
            legacy_dests.set("sec", vec![Object::from(p0), Object::name("Fit")]);

            e.update_root(|r| {
                r.set("AcroForm", acro_id);
                r.set("OCProperties", ocp);
                r.set("Outlines", out_root);
                r.set("Dests", legacy_dests);
            });
            e.commit()
        };

        let merged = merge_files(&[(&file_a, &[0]), (&file_b, &[0, 1])]).expect("merges");
        assert_eq!(merged.page_count(), 3);

        // Page labels: page 0 is "i", pages 1..=2 reset to decimal "1", "2" (no Roman bleed!).
        assert_eq!(merged.page_label(0), "i");
        assert_eq!(merged.page_label(1), "1");
        assert_eq!(merged.page_label(2), "2");

        // AcroForm: 2 root fields ("shared" with 1 pruned kid, and disambiguated "shared_2").
        let root = merged.root();
        let acro = merged
            .get(&root, "AcroForm")
            .as_dict()
            .cloned()
            .expect("AcroForm");
        assert_eq!(merged.get(&acro, "NeedAppearances").as_bool(), Some(true));
        let fields = merged
            .get(&acro, "Fields")
            .as_array()
            .expect("Fields")
            .to_vec();
        assert_eq!(fields.len(), 2);
        let f0 = merged.resolve(&fields[0]).as_dict().cloned().expect("f0");
        let f1 = merged.resolve(&fields[1]).as_dict().cloned().expect("f1");
        assert_eq!(
            merged.get(&f0, "T").as_string().map(PdfString::to_text),
            Some("shared".to_owned())
        );
        let f0_kids = merged
            .get(&f0, "Kids")
            .as_array()
            .expect("f0 kids")
            .to_vec();
        assert_eq!(f0_kids.len(), 1, "uncopied sibling widget must be pruned");
        let w0_merged = merged.resolve(&f0_kids[0]).as_dict().cloned().expect("w0");
        assert_eq!(w0_merged.get("Parent"), Some(&fields[0]));
        assert_eq!(
            w0_merged.get("P"),
            merged.page(0).expect("mp0").id().map(Object::from).as_ref()
        );
        assert_eq!(
            merged.get(&f1, "T").as_string().map(PdfString::to_text),
            Some("shared_2".to_owned())
        );

        // OCProperties: 2 OCGs merged.
        let ocp = merged
            .get(&root, "OCProperties")
            .as_dict()
            .cloned()
            .expect("OCProperties");
        assert_eq!(
            merged.get(&ocp, "OCGs").as_array().map(<[Object]>::len),
            Some(2)
        );

        // Outlines: 2 surviving top-level items ("Intro" -> page 0, "Part B" -> page 1).
        let outlines = merged
            .get(&root, "Outlines")
            .as_dict()
            .cloned()
            .expect("Outlines");
        assert_eq!(merged.get(&outlines, "Count").as_int(), Some(2));
        let first_out = merged
            .get(&outlines, "First")
            .as_dict()
            .cloned()
            .expect("first outline");
        assert_eq!(
            merged
                .get(&first_out, "Title")
                .as_string()
                .map(PdfString::to_text),
            Some("Intro".to_owned())
        );
        let second_out = merged
            .get(&first_out, "Next")
            .as_dict()
            .cloned()
            .expect("second outline");
        assert_eq!(
            merged
                .get(&second_out, "Title")
                .as_string()
                .map(PdfString::to_text),
            Some("Part B".to_owned())
        );

        // Named destinations: "sec" and disambiguated "sec_2" present, "dead" omitted.
        let names = merged
            .get(&root, "Names")
            .as_dict()
            .cloned()
            .expect("Names");
        let dest_entries = read_name_tree(&merged, names.get("Dests").expect("Dests"));
        let dest_keys: Vec<String> = dest_entries.iter().map(|(k, _)| k.to_text()).collect();
        assert_eq!(dest_keys, vec!["sec".to_owned(), "sec_2".to_owned()]);
    }

    #[test]
    fn merge_oc_properties_materializes_base_state_without_hiding_target_layers() {
        // File A: layer L1 visible by default (no /BaseState, not in /OFF).
        let file_a = {
            let mut e = Edit::new(&File::empty());
            let _ = e.insert_page(0, Dict::new()).expect("p0");
            let mut ocg_a = Dict::new();
            ocg_a.set("Type", Object::name("OCG"));
            ocg_a.set("Name", PdfString::from_text("LayerA"));
            let ocg_a_id = e.add(ocg_a);
            let mut d = Dict::new();
            d.set("Order", vec![Object::from(ocg_a_id)]);
            let mut ocp = Dict::new();
            ocp.set("OCGs", vec![Object::from(ocg_a_id)]);
            ocp.set("D", d);
            e.update_root(|r| r.set("OCProperties", ocp));
            e.commit()
        };

        // File B: /BaseState /OFF with L2 hidden and L3 explicitly in /ON.
        let file_b = {
            let mut e = Edit::new(&File::empty());
            let _ = e.insert_page(0, Dict::new()).expect("p0");
            let mut ocg_b_hidden = Dict::new();
            ocg_b_hidden.set("Type", Object::name("OCG"));
            ocg_b_hidden.set("Name", PdfString::from_text("HiddenB"));
            let b_hidden_id = e.add(ocg_b_hidden);

            let mut ocg_b_vis = Dict::new();
            ocg_b_vis.set("Type", Object::name("OCG"));
            ocg_b_vis.set("Name", PdfString::from_text("VisibleB"));
            let b_vis_id = e.add(ocg_b_vis);

            let mut d = Dict::new();
            d.set("BaseState", Object::name("OFF"));
            d.set("ON", vec![Object::from(b_vis_id)]);
            let mut ocp = Dict::new();
            ocp.set(
                "OCGs",
                vec![Object::from(b_hidden_id), Object::from(b_vis_id)],
            );
            ocp.set("D", d);
            e.update_root(|r| r.set("OCProperties", ocp));
            e.commit()
        };

        let merged = merge_files(&[(&file_a, &[0]), (&file_b, &[0])]).expect("merges");
        let root = merged.root();
        let ocp = merged
            .get(&root, "OCProperties")
            .as_dict()
            .cloned()
            .expect("OCProperties");
        let d = merged.get(&ocp, "D").as_dict().cloned().expect("D");
        let names_in = |key: &str| -> Vec<String> {
            merged
                .get(&d, key)
                .as_array()
                .unwrap_or_default()
                .iter()
                .filter_map(|o| {
                    let dict = merged.resolve(o).as_dict()?.clone();
                    merged
                        .get(&dict, "Name")
                        .as_string()
                        .map(PdfString::to_text)
                })
                .collect()
        };
        let on_names = names_in("ON");
        let off_names = names_in("OFF");
        assert!(on_names.contains(&"LayerA".to_owned()), "ON: {on_names:?}");
        assert!(
            on_names.contains(&"VisibleB".to_owned()),
            "ON: {on_names:?}"
        );
        assert_eq!(off_names, vec!["HiddenB".to_owned()]);
    }

    fn make_tagged_test_file(
        page_count: usize,
        role_custom: (&str, &str),
        header_id: &str,
        lang: &str,
    ) -> File {
        let mut e = Edit::new(&File::empty());
        let mut page_refs = Vec::with_capacity(page_count);
        for i in 0..page_count {
            let mut p = Dict::new();
            p.set(
                "MediaBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(612),
                    Object::Int(792),
                ],
            );
            p.set("Tabs", Object::name("S"));
            p.set("StructParents", i as i64);
            let content = format!(
                "/TH <</MCID 0>> BDC BT (Hdr{i}) Tj ET EMC /TD <</MCID 1>> BDC BT (Cell{i}) Tj ET EMC"
            );
            let stm = e.add(Stream::new(Dict::new(), content.into_bytes()));
            p.set("Contents", stm);
            page_refs.push(e.insert_page(i, p).expect("inserts page"));
        }

        let sr_ref = e.allocate();
        let doc_ref = e.allocate();
        let mut doc_kids = Vec::new();
        let mut pt_entries = Vec::new();
        let mut id_entries = Vec::new();

        for (i, &pg_ref) in page_refs.iter().enumerate() {
            let table_ref = e.allocate();
            let tr_ref = e.allocate();
            let th_ref = e.allocate();
            let td_ref = e.allocate();

            let elem_id = if i == 0 {
                header_id.to_owned()
            } else {
                format!("{header_id}_p{i}")
            };

            let mut th_attr = Dict::new();
            th_attr.set("O", Object::name("Table"));
            th_attr.set("Scope", Object::name("Column"));

            let mut th = Dict::new();
            th.set("Type", Object::name("StructElem"));
            th.set("S", Object::name("TH"));
            th.set("P", tr_ref);
            th.set("Pg", pg_ref);
            th.set("ID", PdfString::from_text(&elem_id));
            th.set("A", th_attr);
            th.set("K", 0_i64);
            e.set(th_ref, th);

            let mut td_attr = Dict::new();
            td_attr.set("O", Object::name("Table"));
            td_attr.set(
                "Headers",
                vec![Object::String(PdfString::from_text(&elem_id))],
            );

            let mut td = Dict::new();
            td.set("Type", Object::name("StructElem"));
            td.set("S", Object::name("TD"));
            td.set("P", tr_ref);
            td.set("Pg", pg_ref);
            td.set("A", td_attr);
            td.set("K", 1_i64);
            e.set(td_ref, td);

            let mut tr = Dict::new();
            tr.set("Type", Object::name("StructElem"));
            tr.set("S", Object::name("TR"));
            tr.set("P", table_ref);
            tr.set(
                "K",
                vec![Object::Reference(th_ref), Object::Reference(td_ref)],
            );
            e.set(tr_ref, tr);

            let mut table = Dict::new();
            table.set("Type", Object::name("StructElem"));
            table.set("S", Object::name("Table"));
            table.set("P", doc_ref);
            table.set("K", tr_ref);
            e.set(table_ref, table);

            doc_kids.push(Object::Reference(table_ref));
            let arr_ref = e.add(vec![Object::Reference(th_ref), Object::Reference(td_ref)]);
            pt_entries.push((i as i64, Object::Reference(arr_ref)));
            id_entries.push((PdfString::from_text(&elem_id), Object::Reference(th_ref)));
        }

        let mut doc_dict = Dict::new();
        doc_dict.set("Type", Object::name("StructElem"));
        doc_dict.set("S", Object::name("Document"));
        doc_dict.set("P", sr_ref);
        doc_dict.set("K", doc_kids);
        e.set(doc_ref, doc_dict);

        let pt_obj = write_number_tree(&mut e, pt_entries);
        let pt_ref = e.add(pt_obj);
        let id_obj = write_name_tree(&mut e, id_entries);
        let id_ref = e.add(id_obj);

        let mut rm = Dict::new();
        rm.set(role_custom.0, Object::name(role_custom.1));

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        sr.set("ParentTree", pt_ref);
        sr.set("ParentTreeNextKey", page_count as i64);
        sr.set("RoleMap", rm);
        sr.set("IDTree", id_ref);
        e.set(sr_ref, sr);

        let xmp_bytes = b"<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
            <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
            <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
            <rdf:Description xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\" \
            xmlns:dc=\"http://purl.org/dc/elements/1.1/\" rdf:about=\"\">\
            <pdfuaid:part>1</pdfuaid:part>\
            <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Tagged Doc</rdf:li></rdf:Alt></dc:title>\
            </rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";
        let mut meta_dict = Dict::new();
        meta_dict.set("Type", Object::name("Metadata"));
        meta_dict.set("Subtype", Object::name("XML"));
        let meta_ref = e.add(Stream::new(meta_dict, xmp_bytes.to_vec()));

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        let mut vp = Dict::new();
        vp.set("DisplayDocTitle", true);

        e.update_root(|r| {
            r.set("StructTreeRoot", sr_ref);
            r.set("MarkInfo", mark_info);
            r.set("Lang", PdfString::from_text(lang));
            r.set("ViewerPreferences", vp);
            r.set("Metadata", meta_ref);
        });
        e.commit()
    }

    #[test]
    fn merge_files_preserves_struct_tree_rolemap_idtree_disambiguation_headers_and_metadata() {
        let doc_a = make_tagged_test_file(1, ("CustomA", "P"), "col_hdr", "en-US");
        let doc_b = make_tagged_test_file(2, ("CustomB", "Span"), "col_hdr", "en-US");

        // 1. Single-file merge preserves all tags and metadata intact.
        let single = merge_files(&[(&doc_a, &[0])]).expect("single merge");
        let s_root = single.root();
        assert!(single.get(&s_root, "StructTreeRoot").as_dict().is_some());
        assert_eq!(
            single
                .get(&s_root, "MarkInfo")
                .as_dict()
                .and_then(|d| single.get(d, "Marked").as_bool()),
            Some(true)
        );
        assert_eq!(
            single
                .get(&s_root, "Lang")
                .as_string()
                .map(PdfString::to_text),
            Some("en-US".to_owned())
        );
        assert_eq!(
            single
                .get(&s_root, "ViewerPreferences")
                .as_dict()
                .and_then(|d| single.get(d, "DisplayDocTitle").as_bool()),
            Some(true)
        );
        assert!(single.get(&s_root, "Metadata").as_stream().is_some());

        // 2. Two-file merge disambiguates colliding "col_hdr" -> "doc2_col_hdr" and updates
        // /Headers references while merging /RoleMap, /ParentTree, and /IDTree.
        let merged = merge_files(&[(&doc_a, &[0]), (&doc_b, &[0])]).expect("two-file merge");
        assert_eq!(merged.page_count(), 2);
        let root = merged.root();
        let sr = merged
            .get(&root, "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("StructTreeRoot");
        let rm = merged
            .get(&sr, "RoleMap")
            .as_dict()
            .cloned()
            .expect("RoleMap");
        assert!(rm.contains_key("CustomA"));
        assert!(rm.contains_key("CustomB"));

        let id_entries = read_name_tree(&merged, sr.get("IDTree").expect("IDTree"));
        let ids: Vec<String> = id_entries.iter().map(|(k, _)| k.to_text()).collect();
        assert!(ids.contains(&"col_hdr".to_owned()), "ids: {ids:?}");
        assert!(ids.contains(&"doc2_col_hdr".to_owned()), "ids: {ids:?}");
        // Page 1 of doc_b was NOT copied, so its ID must be pruned!
        assert!(
            !ids.contains(&"col_hdr_p1".to_owned()),
            "uncopied page ID must be pruned: {ids:?}"
        );

        // Verify both pages have distinct valid /StructParents present in /ParentTree.
        let sp0 = merged
            .get(merged.page(0).expect("p0").dict(), "StructParents")
            .as_int()
            .expect("p0 StructParents");
        let sp1 = merged
            .get(merged.page(1).expect("p1").dict(), "StructParents")
            .as_int()
            .expect("p1 StructParents");
        assert_ne!(sp0, sp1);
        let pt = read_number_tree(&merged, sr.get("ParentTree").expect("ParentTree"));
        assert!(pt.iter().any(|(k, _)| *k == sp0));
        assert!(pt.iter().any(|(k, _)| *k == sp1));
        assert!(
            merged
                .get(&sr, "ParentTreeNextKey")
                .as_int()
                .is_some_and(|n| n > sp0.max(sp1))
        );

        // Verify page 1's TD /A /Headers was updated to ["doc2_col_hdr"]!
        let p1_arr_obj = pt
            .iter()
            .find(|(k, _)| *k == sp1)
            .map(|(_, v)| merged.resolve(v))
            .expect("p1 ParentTree entry");
        let p1_arr = p1_arr_obj.as_array().expect("p1 MCID array");
        let td_ref = p1_arr[1].as_reference().expect("TD ref");
        let td_dict = merged.object(td_ref).as_dict().cloned().expect("TD dict");
        let td_attr = merged.get(&td_dict, "A").as_dict().cloned().expect("TD /A");
        let headers = merged
            .get(&td_attr, "Headers")
            .as_array()
            .expect("TD /Headers")
            .iter()
            .filter_map(|o| merged.resolve(o).as_string().map(PdfString::to_text))
            .collect::<Vec<_>>();
        assert_eq!(headers, vec!["doc2_col_hdr".to_owned()]);

        // 3. Split subset (page 1 only of 2-page doc_b): page 0's tags are pruned, page 1's kept.
        let split_p1 = merge_files(&[(&doc_b, &[1])]).expect("split page 1");
        assert_eq!(split_p1.page_count(), 1);
        let s_sr = split_p1
            .get(&split_p1.root(), "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("split StructTreeRoot");
        let split_ids: Vec<String> = read_name_tree(&split_p1, s_sr.get("IDTree").expect("IDTree"))
            .into_iter()
            .map(|(k, _)| k.to_text())
            .collect();
        assert_eq!(split_ids, vec!["col_hdr_p1".to_owned()]);
    }
}
