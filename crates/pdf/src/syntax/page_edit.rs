//! Inserting, deleting, and rearranging pages.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::edit::Edit;
use super::error::SyntaxError;
use super::file::File;
use super::object::{Dict, ObjRef, Object, int};
use super::pages::{DEFAULT_MEDIA_BOX, INHERITABLE, PageIndex, TreeNode};
use super::trees::{read_name_tree, read_number_tree, write_name_tree, write_number_tree};

/// Children of one node in a tree this crate builds.
const FANOUT: usize = 64;

/// Maximum nesting depth when pruning `/StructTreeRoot`.
const MAX_STRUCT_PRUNE_DEPTH: usize = 256;

impl Edit {
    /// Inserts a new page before page `at`, or after the last page when `at` is the page count.
    ///
    /// The page takes nothing from its new neighbors: attributes it lacks get their defaults.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::PageOutOfRange`] if `at` is greater than the page count, and
    /// [`SyntaxError::MissingData`] if the file is partly loaded.
    pub fn insert_page(&mut self, at: usize, page: Dict) -> Result<ObjRef, SyntaxError> {
        let id = self.allocate();
        self.insert_page_as(at, id, page)?;
        Ok(id)
    }

    /// Inserts a page as the object `id`.
    pub(crate) fn insert_page_as(
        &mut self,
        at: usize,
        id: ObjRef,
        mut page: Dict,
    ) -> Result<(), SyntaxError> {
        let index = Arc::clone(self.file().page_index()?);
        let count = index.entries.len();
        if at > count {
            return Err(SyntaxError::PageOutOfRange { index: at, count });
        }
        set_required_entries(&mut page);
        // Take the place of page `at`, or the one after the last page.
        let (neighbor, offset) = match index.entries.get(at) {
            Some(neighbor) => (Some(neighbor), 0),
            None => (index.entries.last(), 1),
        };
        let place = neighbor.and_then(|neighbor| {
            let parent = neighbor.parent.as_ref()?;
            let ancestors = ancestors(parent)?;
            Some((neighbor, ancestors))
        });
        let Some((neighbor, ancestors)) = place else {
            page.remove("Parent");
            self.set(id, page);
            let mut pages = self.detached_pages(&index)?;
            pages.insert(at, id);
            return self.rebuild_page_tree(&pages);
        };

        for key in INHERITABLE {
            if page.contains_key(key) || !neighbor.inherited.contains_key(key) {
                continue;
            }
            let default = match key {
                "Rotate" => Object::Int(0),
                "Resources" => Dict::new().into(),
                _ => page.get("MediaBox").cloned().unwrap_or_default(),
            };
            page.set(key, default);
        }
        let parent = ancestors[0];
        page.set("Parent", parent);
        self.set(id, page);
        let position = neighbor.position + offset;
        self.change_kids(parent, |kids| {
            kids.insert(position.min(kids.len()), id.into());
        })?;
        for ancestor in ancestors {
            self.set_count(ancestor, count_under(&index, ancestor) + 1)?;
        }
        Ok(())
    }

    /// Inserts several pages before page `at`, each as the object named beside it.
    pub(crate) fn insert_pages_as(
        &mut self,
        at: usize,
        pages: Vec<(ObjRef, Dict)>,
    ) -> Result<(), SyntaxError> {
        /// Up to this many pages, only the nodes above them change. Beyond, building a new tree
        /// once is faster than updating the old one for every page.
        const MAX_SINGLE_INSERTS: usize = 16;
        if pages.len() <= MAX_SINGLE_INSERTS {
            for (offset, (id, page)) in pages.into_iter().enumerate() {
                self.insert_page_as(at + offset, id, page)?;
            }
            return Ok(());
        }
        let index = Arc::clone(self.file().page_index()?);
        let count = index.entries.len();
        if at > count {
            return Err(SyntaxError::PageOutOfRange { index: at, count });
        }
        let mut all = self.detached_pages(&index)?;
        all.splice(at..at, pages.iter().map(|(id, _)| *id));
        for (id, mut page) in pages {
            set_required_entries(&mut page);
            self.set(id, page);
        }
        self.rebuild_page_tree(&all)
    }

    /// Deletes page `at`. Links to the page then lead nowhere.
    ///
    /// When the document has a `/StructTreeRoot`, structure elements and `/ParentTree` entries
    /// pointing solely to the removed page are pruned so remaining pages stay structurally valid.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::PageOutOfRange`] past the last page, and
    /// [`SyntaxError::MissingData`] if the file is partly loaded.
    pub fn delete_page(&mut self, at: usize) -> Result<(), SyntaxError> {
        let index = Arc::clone(self.file().page_index()?);
        let count = index.entries.len();
        let entry = index
            .entries
            .get(at)
            .ok_or(SyntaxError::PageOutOfRange { index: at, count })?;
        let Some(ancestors) = entry.parent.as_ref().and_then(ancestors) else {
            let mut pages = self.detached_pages(&index)?;
            let removed = pages.remove(at);
            if !pages.contains(&removed) {
                self.delete(removed);
            }
            self.rebuild_page_tree(&pages)?;
            if self.file().root().contains_key("StructTreeRoot") {
                let live: HashSet<u32> = pages.iter().map(|id| id.number).collect();
                prune_struct_tree_to_live_pages(self, &live);
            }
            return Ok(());
        };
        self.change_kids(ancestors[0], |kids| {
            if entry.position < kids.len() {
                kids.remove(entry.position);
            }
        })?;
        let mut emptied = None;
        for (level, ancestor) in ancestors.iter().enumerate() {
            if let Some(child) = emptied.take() {
                let child = Object::Reference(child);
                self.change_kids(*ancestor, |kids| kids.retain(|kid| *kid != child))?;
            }
            let left = count_under(&index, *ancestor) - 1;
            if left == 0 && level + 1 < ancestors.len() {
                emptied = Some(*ancestor);
            } else {
                self.set_count(*ancestor, left)?;
            }
        }
        let mut deleted_page_ref = None;
        if let Some(id) = entry.kid.as_reference() {
            let others = index.entries.iter().filter(|other| {
                other
                    .kid
                    .as_reference()
                    .is_some_and(|other| other.number == id.number)
            });
            if others.count() == 1 {
                self.delete(id);
                deleted_page_ref = Some(id.number);
            }
        }
        if deleted_page_ref.is_some() && self.file().root().contains_key("StructTreeRoot") {
            let live: HashSet<u32> = self
                .file()
                .page_index()?
                .entries
                .iter()
                .filter_map(|e| e.kid.as_reference().map(|id| id.number))
                .collect();
            prune_struct_tree_to_live_pages(self, &live);
        }
        Ok(())
    }

    /// Keeps the pages listed in `order`, in that order, and deletes the others.
    ///
    /// A page listed more than once is copied (stripping colliding `/StructParents` on duplicate
    /// copies). When pages are removed from a tagged document, `/StructTreeRoot`, `/ParentTree`,
    /// and `/IDTree` are pruned to the surviving pages while preserving `/RoleMap` and `/MarkInfo`.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::PageOutOfRange`] if an index is past the last page, and
    /// [`SyntaxError::MissingData`] if the file is partly loaded.
    pub fn rearrange_pages(&mut self, order: &[usize]) -> Result<(), SyntaxError> {
        let index = Arc::clone(self.file().page_index()?);
        let count = index.entries.len();
        if let Some(&index) = order.iter().find(|at| **at >= count) {
            return Err(SyntaxError::PageOutOfRange { index, count });
        }
        let pages = self.detached_pages(&index)?;
        let mut used = HashSet::new();
        let mut arranged = Vec::with_capacity(order.len());
        let mut any_deleted = false;
        for &at in order {
            let id = pages[at];
            if used.insert(id) {
                arranged.push(id);
            } else {
                let mut copy = self.file().object(id);
                if let Object::Dict(ref mut dict) = copy {
                    Arc::make_mut(dict).remove("StructParents");
                }
                arranged.push(self.add(copy));
            }
        }
        for id in pages {
            if used.insert(id) {
                any_deleted = true;
                self.delete(id);
            }
        }
        self.rebuild_page_tree(&arranged)?;
        if any_deleted && self.file().root().contains_key("StructTreeRoot") {
            let live: HashSet<u32> = arranged.iter().map(|id| id.number).collect();
            prune_struct_tree_to_live_pages(self, &live);
        }
        Ok(())
    }

    /// Makes every page an object of its own that inherits nothing, and returns them in order.
    fn detached_pages(&mut self, index: &PageIndex) -> Result<Vec<ObjRef>, SyntaxError> {
        let mut pages = Vec::with_capacity(index.entries.len());
        for (at, entry) in index.entries.iter().enumerate() {
            let inherits_nothing = INHERITABLE
                .iter()
                .all(|key| !entry.inherited.contains_key(key));
            let id = match entry.kid.as_reference() {
                Some(id) if inherits_nothing => id,
                kid => {
                    // The tree is still whole here, so the page can be read from it.
                    let page = index.page(self.file(), at)?.to_standalone_dict();
                    let id = kid.unwrap_or_else(|| self.allocate());
                    self.set(id, page);
                    id
                }
            };
            pages.push(id);
        }
        Ok(pages)
    }

    /// Hangs `pages`, which must inherit nothing, in a new balanced tree.
    pub(crate) fn rebuild_page_tree(&mut self, pages: &[ObjRef]) -> Result<(), SyntaxError> {
        let old_top = self
            .file()
            .root()
            .get("Pages")
            .and_then(Object::as_reference)
            .filter(|id| !pages.contains(id));
        let top = old_top.unwrap_or_else(|| self.allocate());
        let mut level: Vec<(ObjRef, usize)> = pages.iter().map(|page| (*page, 1)).collect();
        while level.len() > FANOUT {
            let mut above = Vec::with_capacity(level.len().div_ceil(FANOUT));
            for group in level.chunks(FANOUT) {
                let node = self.allocate();
                above.push((node, self.set_node(node, group)?));
            }
            level = above;
        }
        self.set_node(top, &level)?;
        self.update_root(|root| root.set("Pages", top));
        Ok(())
    }

    /// Writes a page tree node over `kids`, and returns the number of pages under it.
    fn set_node(&mut self, id: ObjRef, kids: &[(ObjRef, usize)]) -> Result<usize, SyntaxError> {
        for (kid, _) in kids {
            self.update_dict(*kid, |dict| dict.set("Parent", id))?;
        }
        let count = kids.iter().map(|(_, count)| *count).sum();
        let kids: Vec<Object> = kids.iter().map(|(kid, _)| (*kid).into()).collect();
        let mut node = Dict::new();
        node.set("Type", Object::name("Pages"));
        node.set("Kids", kids);
        node.set("Count", int(count));
        self.set(id, node);
        Ok(count)
    }

    fn change_kids(
        &mut self,
        node: ObjRef,
        change: impl FnOnce(&mut Vec<Object>),
    ) -> Result<(), SyntaxError> {
        let object = self.file().object(node);
        let kids = object
            .as_dict()
            .map_or(Object::Null, |dict| self.file().get(dict, "Kids"));
        let mut kids = kids.as_array().unwrap_or_default().to_vec();
        change(&mut kids);
        self.update_dict(node, |dict| dict.set("Kids", kids))
    }

    fn set_count(&mut self, node: ObjRef, count: usize) -> Result<(), SyntaxError> {
        self.update_dict(node, |dict| dict.set("Count", int(count)))
    }
}

/// Adds the entries without which a dictionary is no page.
fn set_required_entries(page: &mut Dict) {
    page.set("Type", Object::name("Page"));
    if !page.contains_key("MediaBox") {
        let sides = [
            DEFAULT_MEDIA_BOX.x0,
            DEFAULT_MEDIA_BOX.y0,
            DEFAULT_MEDIA_BOX.x1,
            DEFAULT_MEDIA_BOX.y1,
        ];
        let sides: Vec<Object> = sides.iter().map(|side| Object::Int(*side as i64)).collect();
        page.set("MediaBox", sides);
    }
}

/// Lists a node and those above it, or `None` if one of them is not an object of its own.
fn ancestors(node: &Arc<TreeNode>) -> Option<Vec<ObjRef>> {
    let mut found = Vec::new();
    let mut next = Some(node);
    while let Some(node) = next {
        found.push(node.id?);
        next = node.parent.as_ref();
    }
    Some(found)
}

/// Counts the pages under `node`, which mends a wrong `/Count` on the way.
fn count_under(index: &PageIndex, node: ObjRef) -> usize {
    index
        .entries
        .iter()
        .filter(|entry| {
            let mut next = entry.parent.as_ref();
            while let Some(found) = next {
                if found.id == Some(node) {
                    return true;
                }
                next = found.parent.as_ref();
            }
            false
        })
        .count()
}

struct StructPruneState {
    live_pages: HashSet<u32>,
    live_annots: HashSet<u32>,
    visited: HashSet<u32>,
    kept_elems: HashSet<u32>,
}

/// Prunes `/StructTreeRoot`, `/ParentTree`, and `/IDTree` after pages are deleted so surviving
/// pages retain valid structure references without dangling pointers to removed pages.
fn prune_struct_tree_to_live_pages(edit: &mut Edit, live_pages: &HashSet<u32>) {
    let snap = edit.file().clone();
    let root = snap.root();
    let sr_ref = root.get("StructTreeRoot").and_then(Object::as_reference);
    let Some(mut sr_dict) = snap.get(&root, "StructTreeRoot").as_dict().cloned() else {
        return;
    };

    let mut live_annots = HashSet::new();
    let mut live_page_sps = HashSet::new();
    for &pg_num in live_pages {
        if let Some(pg_dict) = snap.object(ObjRef::new(pg_num, 0)).as_dict() {
            if let Some(sp) = snap.get(pg_dict, "StructParents").as_int() {
                live_page_sps.insert(sp);
            }
            if let Some(annots) = snap.get(pg_dict, "Annots").as_array() {
                for item in annots {
                    if let Some(r) = item.as_reference() {
                        live_annots.insert(r.number);
                    }
                }
            }
        }
    }

    let mut state = StructPruneState {
        live_pages: live_pages.clone(),
        live_annots,
        visited: HashSet::new(),
        kept_elems: HashSet::new(),
    };

    let mut updated_elems: HashMap<ObjRef, Dict> = HashMap::new();
    if let Some(k_obj) = sr_dict.get("K").cloned() {
        let kept_k = prune_k_entry(&snap, &k_obj, None, &mut state, &mut updated_elems, 0);
        match kept_k.len() {
            0 => {
                sr_dict.remove("K");
            }
            1 => {
                sr_dict.set("K", kept_k[0].clone());
            }
            _ => {
                sr_dict.set("K", kept_k);
            }
        }
    }

    for (elem_ref, elem_dict) in updated_elems {
        edit.set(elem_ref, elem_dict);
    }

    if let Some(pt_obj) = sr_dict.get("ParentTree").cloned() {
        let mut kept_pt = Vec::new();
        for (key, val) in read_number_tree(&snap, &pt_obj) {
            if let Some(r) = val.as_reference() {
                if state.kept_elems.contains(&r.number) {
                    kept_pt.push((key, val));
                    continue;
                }
                if let Object::Array(arr) = snap.object(r) {
                    let mapped: Vec<Object> = arr
                        .iter()
                        .map(|item| match item.as_reference() {
                            Some(er) if state.kept_elems.contains(&er.number) => item.clone(),
                            _ => Object::Null,
                        })
                        .collect();
                    if live_page_sps.contains(&key) || mapped.iter().any(|o| !o.is_null()) {
                        let arr_ref = edit.add(mapped);
                        kept_pt.push((key, Object::Reference(arr_ref)));
                    }
                }
            } else if let Object::Array(arr) = val {
                let mapped: Vec<Object> = arr
                    .iter()
                    .map(|item| match item.as_reference() {
                        Some(er) if state.kept_elems.contains(&er.number) => item.clone(),
                        _ => Object::Null,
                    })
                    .collect();
                if live_page_sps.contains(&key) || mapped.iter().any(|o| !o.is_null()) {
                    kept_pt.push((key, mapped.into()));
                }
            }
        }
        let new_pt = write_number_tree(edit, kept_pt);
        let new_pt_ref = match new_pt {
            Object::Reference(r) => r,
            other => edit.add(other),
        };
        sr_dict.set("ParentTree", new_pt_ref);
    }

    if let Some(id_tree_obj) = sr_dict.get("IDTree").cloned() {
        let kept_ids: Vec<_> = read_name_tree(&snap, &id_tree_obj)
            .into_iter()
            .filter(|(_, v)| {
                v.as_reference()
                    .is_some_and(|r| state.kept_elems.contains(&r.number))
            })
            .collect();
        if kept_ids.is_empty() {
            sr_dict.remove("IDTree");
        } else {
            let new_id_tree = write_name_tree(edit, kept_ids);
            let new_id_ref = match new_id_tree {
                Object::Reference(r) => r,
                other => edit.add(other),
            };
            sr_dict.set("IDTree", new_id_ref);
        }
    }

    match sr_ref {
        Some(id) => edit.set(id, sr_dict),
        None => edit.update_root(|r| r.set("StructTreeRoot", sr_dict)),
    }
}

fn prune_k_entry(
    file: &File,
    item: &Object,
    inherited_pg: Option<u32>,
    state: &mut StructPruneState,
    updates: &mut HashMap<ObjRef, Dict>,
    depth: usize,
) -> Vec<Object> {
    if depth >= MAX_STRUCT_PRUNE_DEPTH {
        return Vec::new();
    }
    let item_ref = item.as_reference();
    if let Some(r) = item_ref
        && !state.visited.insert(r.number)
    {
        return if state.kept_elems.contains(&r.number) {
            vec![Object::Reference(r)]
        } else {
            Vec::new()
        };
    }

    match file.resolve(item) {
        Object::Int(mcid) => {
            if inherited_pg.is_some_and(|pg| state.live_pages.contains(&pg)) {
                vec![Object::Int(mcid)]
            } else {
                Vec::new()
            }
        }
        Object::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for child in items.iter() {
                out.extend(prune_k_entry(
                    file,
                    child,
                    inherited_pg,
                    state,
                    updates,
                    depth + 1,
                ));
            }
            out
        }
        Object::Dict(dict) => {
            let obj_type = file.get(&dict, "Type");
            let type_name = obj_type.as_name();
            if type_name.is_some_and(|n| *n == "MCR") {
                let pg = dict
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .map(|r| r.number)
                    .or(inherited_pg);
                return if pg.is_some_and(|n| state.live_pages.contains(&n)) {
                    vec![item.clone()]
                } else {
                    Vec::new()
                };
            }
            if type_name.is_some_and(|n| *n == "OBJR") {
                let pg = dict
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .map(|r| r.number);
                let obj_ok = dict
                    .get("Obj")
                    .and_then(Object::as_reference)
                    .is_some_and(|r| {
                        state.live_annots.contains(&r.number) || !file.object(r).is_null()
                    });
                let pg_ok = pg
                    .or(inherited_pg)
                    .is_none_or(|n| state.live_pages.contains(&n));
                return if obj_ok && pg_ok {
                    vec![item.clone()]
                } else {
                    Vec::new()
                };
            }
            if !dict.contains_key("S") {
                return Vec::new();
            }

            let elem_pg = dict
                .get("Pg")
                .and_then(Object::as_reference)
                .map(|r| r.number);
            let pg_is_live = elem_pg.is_some_and(|n| state.live_pages.contains(&n));
            let child_pg = elem_pg.or(inherited_pg);
            let had_k = dict.contains_key("K");
            let kept_kids = match dict.get("K") {
                Some(k) => prune_k_entry(file, k, child_pg, state, updates, depth + 1),
                None => Vec::new(),
            };

            let keep_empty_leaf = !had_k && pg_is_live;
            if kept_kids.is_empty() && !keep_empty_leaf {
                return Vec::new();
            }

            let mut updated = Dict::clone(&dict);
            if elem_pg.is_some() && !pg_is_live {
                updated.remove("Pg");
            }
            if had_k {
                match kept_kids.len() {
                    0 => {
                        updated.remove("K");
                    }
                    1 => {
                        updated.set("K", kept_kids[0].clone());
                    }
                    _ => {
                        updated.set("K", kept_kids);
                    }
                }
            }

            if let Some(r) = item_ref {
                state.kept_elems.insert(r.number);
                if updated != *dict {
                    updates.insert(r, updated);
                }
                vec![Object::Reference(r)]
            } else {
                vec![Object::from(updated)]
            }
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::file::File;

    fn page(number: usize) -> Dict {
        let mut dict = Dict::new();
        dict.set("N", int(number));
        dict
    }

    fn numbers(file: &File) -> Vec<i64> {
        (0..file.page_count())
            .filter_map(|at| file.page(at).ok()?.dict().get("N")?.as_int())
            .collect()
    }

    fn document(count: usize) -> File {
        let mut edit = Edit::new(&File::empty());
        for number in 0..count {
            edit.insert_page(number, page(number)).expect("inserts");
        }
        edit.commit()
    }

    /// Checks every `/Count` and `/Parent` of the tree.
    fn assert_sound(file: &File) {
        let index = file.page_index().expect("reads");
        assert!(index.problems.is_empty(), "{:?}", index.problems);
        for entry in &index.entries {
            let object = file.resolve(&entry.kid);
            let parent = object
                .as_dict()
                .and_then(|d| d.get("Parent")?.as_reference());
            assert_eq!(parent, entry.parent.as_ref().and_then(|node| node.id));
            for id in entry.parent.as_ref().and_then(ancestors).expect("objects") {
                let object = file.object(id);
                let count = object.as_dict().and_then(|d| d.get("Count")?.as_int());
                assert_eq!(count, int(count_under(index, id)).as_int());
            }
        }
    }

    #[test]
    fn insert_and_delete_anywhere() {
        let mut edit = Edit::new(&document(3));
        edit.insert_page(1, page(10)).expect("inserts");
        edit.delete_page(3).expect("deletes");
        edit.delete_page(0).expect("deletes");
        assert!(edit.insert_page(9, page(0)).is_err());
        assert!(edit.delete_page(2).is_err());
        let file = edit.commit();
        assert_eq!(numbers(&file), [10, 1]);
        assert_sound(&file);
        let mut edit = Edit::new(&file);
        edit.delete_page(0).expect("deletes");
        edit.delete_page(0).expect("deletes");
        assert_eq!(edit.commit().page_count(), 0);
    }

    #[test]
    fn rearranging_a_large_document() {
        let mut order: Vec<usize> = (0..200).rev().collect();
        order.push(5);
        let mut edit = Edit::new(&document(300));
        edit.rearrange_pages(&order).expect("rearranges");
        let file = edit.commit();
        let want: Vec<i64> = (0..200).rev().chain([5]).collect();
        assert_eq!(numbers(&file), want);
        assert_sound(&file);
        // Emptied nodes disappear as pages go.
        let mut edit = Edit::new(&file);
        for _ in 0..100 {
            edit.delete_page(0).expect("deletes");
        }
        let file = edit.commit();
        assert_eq!(numbers(&file), want[100..]);
        assert_sound(&file);
    }

    #[test]
    fn new_pages_do_not_inherit_from_their_neighbors() {
        let file = document(1);
        let mut edit = Edit::new(&file);
        let top = file.root().get("Pages").and_then(Object::as_reference);
        edit.update_dict(top.expect("a tree"), |dict| dict.set("Rotate", 90))
            .expect("a node");
        edit.insert_page(1, page(1)).expect("inserts");
        let file = edit.commit();
        let rotate = |at| {
            file.page(at)
                .ok()
                .and_then(|p| p.attribute("Rotate").cloned())
        };
        assert_eq!(rotate(0), Some(Object::Int(90)));
        assert_eq!(rotate(1), Some(Object::Int(0)));
    }

    #[test]
    fn rearrange_and_delete_pages_preserve_struct_tree_and_prune_deleted_pages() {
        use super::super::PdfString;

        let mut edit = Edit::new(&File::empty());
        let mut p0_dict = page(0);
        p0_dict.set("StructParents", 0_i64);
        let mut p1_dict = page(1);
        p1_dict.set("StructParents", 1_i64);
        let p0 = edit.insert_page(0, p0_dict).expect("p0");
        let p1 = edit.insert_page(1, p1_dict).expect("p1");

        let sr_ref = edit.allocate();
        let doc_ref = edit.allocate();
        let e0_ref = edit.allocate();
        let e1_ref = edit.allocate();

        let mut e0 = Dict::new();
        e0.set("Type", Object::name("StructElem"));
        e0.set("S", Object::name("P"));
        e0.set("P", doc_ref);
        e0.set("Pg", p0);
        e0.set("ID", PdfString::from_text("id_p0"));
        e0.set("K", 0_i64);
        edit.set(e0_ref, e0);

        let mut e1 = Dict::new();
        e1.set("Type", Object::name("StructElem"));
        e1.set("S", Object::name("P"));
        e1.set("P", doc_ref);
        e1.set("Pg", p1);
        e1.set("ID", PdfString::from_text("id_p1"));
        e1.set("K", 0_i64);
        edit.set(e1_ref, e1);

        let mut doc = Dict::new();
        doc.set("Type", Object::name("StructElem"));
        doc.set("S", Object::name("Document"));
        doc.set("P", sr_ref);
        doc.set(
            "K",
            vec![Object::Reference(e0_ref), Object::Reference(e1_ref)],
        );
        edit.set(doc_ref, doc);

        let arr0 = edit.add(vec![Object::Reference(e0_ref)]);
        let arr1 = edit.add(vec![Object::Reference(e1_ref)]);
        let pt = write_number_tree(
            &mut edit,
            vec![(0, Object::Reference(arr0)), (1, Object::Reference(arr1))],
        );
        let pt_ref = edit.add(pt);
        let id_tree = write_name_tree(
            &mut edit,
            vec![
                (PdfString::from_text("id_p0"), Object::Reference(e0_ref)),
                (PdfString::from_text("id_p1"), Object::Reference(e1_ref)),
            ],
        );
        let id_ref = edit.add(id_tree);

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        sr.set("ParentTree", pt_ref);
        sr.set("IDTree", id_ref);
        edit.set(sr_ref, sr);

        let mut mark = Dict::new();
        mark.set("Marked", true);
        edit.update_root(|r| {
            r.set("StructTreeRoot", sr_ref);
            r.set("MarkInfo", mark);
        });
        let base = edit.commit();

        // 1. Reorder [1, 0]: keeps both pages' tags intact.
        let mut reorder_edit = Edit::new(&base);
        reorder_edit.rearrange_pages(&[1, 0]).expect("reorders");
        let reordered = reorder_edit.commit();
        let r_sr = reordered
            .get(&reordered.root(), "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("StructTreeRoot");
        let r_ids: Vec<String> = read_name_tree(&reordered, r_sr.get("IDTree").expect("IDTree"))
            .into_iter()
            .map(|(k, _)| k.to_text())
            .collect();
        assert_eq!(r_ids, vec!["id_p0", "id_p1"]);

        // 2. Delete page 0: prunes id_p0 and ParentTree key 0 while keeping id_p1 and key 1.
        let mut del_edit = Edit::new(&base);
        del_edit.delete_page(0).expect("deletes page 0");
        let after_del = del_edit.commit();
        assert_eq!(after_del.page_count(), 1);
        let d_sr = after_del
            .get(&after_del.root(), "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("StructTreeRoot");
        let d_ids: Vec<String> = read_name_tree(&after_del, d_sr.get("IDTree").expect("IDTree"))
            .into_iter()
            .map(|(k, _)| k.to_text())
            .collect();
        assert_eq!(d_ids, vec!["id_p1"]);
        let d_pt = read_number_tree(&after_del, d_sr.get("ParentTree").expect("ParentTree"));
        assert_eq!(d_pt.len(), 1);
        assert_eq!(d_pt[0].0, 1);
    }
}
