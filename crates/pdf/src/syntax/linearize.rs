//! Linearized files (ISO 32000-2, annex F): writing them, and reading their page hints.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use rayon::prelude::{IntoParallelRefIterator, ParallelIterator};
use rupdf_core::BitReader;

use super::edit::Edit;
use super::error::SyntaxError;
use super::file::{File, check_cancel};
use super::object::{Dict, ObjRef, Object, Stream, int};
use super::serialize::write_dict;
use super::write::{BodyWriter, plain_body, table_line};

/// Trailer keys handled explicitly by the linearization layout rather than as general document
/// users.
const TRAILER_LAYOUT_KEYS: [&str; 5] = ["Root", "Size", "Prev", "XRefStm", "ID"];

/// Objects counted over all pages. Pages that share very many objects make the hints huge.
const MAX_USES: usize = 50_000_000;

/// The bytes before the first item of the page hints that has one entry per page.
const PAGE_HINT_HEADER: usize = 36;

/// Linearization part priority (ISO 32000-2, annex F.3). Earlier variants take precedence when an
/// object is reachable from more than one category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ObjCategory {
    Root,
    OpenDocument,
    FirstPageShared,
    FirstPagePrivate,
    OtherPageShared,
    OtherPagePrivate,
    ThumbnailShared,
    ThumbnailPrivate,
    OutlinesObj,
    Outlines,
    PagesObj,
    Other,
}

#[derive(Debug, Clone, Copy)]
struct CategoryEntry {
    category: ObjCategory,
    page: Option<usize>,
}

impl CategoryEntry {
    fn update(&mut self, other_cat: ObjCategory, other_page: Option<usize>) {
        let old_page = self.page;
        self.page = match (self.page, other_page) {
            (Some(a), Some(b)) if a > 0 && b > 0 => Some(a.min(b)),
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let min_cat = self.category.min(other_cat);
        let max_cat = self.category.max(other_cat);
        if min_cat <= ObjCategory::FirstPageShared {
            self.category = min_cat;
        } else if min_cat == ObjCategory::FirstPagePrivate {
            if matches!(
                max_cat,
                ObjCategory::OtherPagePrivate | ObjCategory::OtherPageShared
            ) {
                self.category = ObjCategory::FirstPageShared;
            } else {
                self.category = ObjCategory::FirstPagePrivate;
            }
        } else if min_cat == ObjCategory::OtherPageShared {
            self.category = ObjCategory::OtherPageShared;
        } else if min_cat == ObjCategory::OtherPagePrivate {
            if max_cat == ObjCategory::OtherPagePrivate && old_page != other_page {
                self.category = ObjCategory::OtherPageShared;
            } else {
                self.category = ObjCategory::OtherPagePrivate;
            }
        } else if min_cat == ObjCategory::ThumbnailShared {
            self.category = ObjCategory::ThumbnailShared;
        } else if min_cat == ObjCategory::ThumbnailPrivate {
            if max_cat == ObjCategory::ThumbnailPrivate && old_page != other_page {
                self.category = ObjCategory::ThumbnailShared;
            } else {
                self.category = ObjCategory::ThumbnailPrivate;
            }
        } else {
            self.category = min_cat;
        }
    }
}

/// Location of the contiguous outline hierarchy objects in a linearized layout.
#[derive(Debug, Clone, Copy)]
struct OutlineSpan {
    in_first_page: bool,
    start_index: usize,
    count: usize,
}

/// Rebuilds the page tree so that every page is an object that inherits nothing, and ensures any
/// direct catalog `/Outlines` dictionary is stored as an indirect object (ISO 32000-2, F.3.9).
pub(crate) fn flatten_pages(file: &File) -> Result<File, SyntaxError> {
    let count = file.page_count();
    if count == 0 {
        return Err(SyntaxError::InvalidOption(
            "a file without pages cannot be linearized",
        ));
    }
    let mut edit = Edit::new(file);
    let order: Vec<usize> = (0..count).collect();
    edit.rearrange_pages(&order)?;
    if let Some(Object::Dict(outlines_dict)) = edit.file().root().get("Outlines").cloned() {
        let outlines_ref = edit.add(Dict::clone(&outlines_dict));
        edit.update_root(|root| {
            root.set("Outlines", outlines_ref);
        });
    }
    Ok(edit.commit())
}

/// The objects of a file by their place in a linearized one. All numbers are the old ones.
pub(crate) struct Arrangement {
    /// The catalog and what a reader needs before the first page (part 4).
    document: Vec<u32>,
    /// The first page and everything it uses, plus outlines when `/PageMode /UseOutlines` (part 6).
    first_page: Vec<u32>,
    /// For each later page, the page and what only it uses (part 7).
    pages: Vec<Vec<u32>>,
    /// What several later pages use (part 8).
    shared: Vec<u32>,
    /// Everything else (part 9).
    other: Vec<u32>,
    /// For each later page, the positions of its shared objects in `first_page`, counting on
    /// into `shared`.
    uses: Vec<Vec<u32>>,
    /// Position of contiguous outline hierarchy objects for the `/O` outline hint table.
    outlines: Option<OutlineSpan>,
}

/// Read-only inputs for [`walk_user`], covariant in `'a` so callers can pass references with
/// shorter local lifetimes alongside the document object map.
#[derive(Clone, Copy)]
struct WalkInputs<'a> {
    objects: &'a BTreeMap<u32, Object>,
    aliases: &'a HashMap<u32, u32>,
    page_set: &'a HashSet<u32>,
}

impl WalkInputs<'_> {
    fn real(self, number: u32) -> u32 {
        self.aliases.get(&number).copied().unwrap_or(number)
    }
}

/// Mutable classification tables threaded through [`walk_user`].
struct WalkState {
    categories: BTreeMap<u32, CategoryEntry>,
    page_objs: Vec<Vec<u32>>,
    thumb_objs: Vec<Option<u32>>,
}

impl WalkState {
    fn record(&mut self, num: u32, cat: ObjCategory, page: Option<usize>) {
        self.categories
            .entry(num)
            .and_modify(|entry| entry.update(cat, page))
            .or_insert(CategoryEntry {
                category: cat,
                page,
            });
    }
}

/// Walks every object reachable from one linearization user (`page`, `trailer` key, or `catalog`
/// key), stopping at page boundaries and skipping stream `/Length` entries.
fn walk_user<'a>(
    inputs: WalkInputs<'a>,
    state: &mut WalkState,
    start: &'a Object,
    start_cat: ObjCategory,
    start_page: Option<usize>,
) {
    let mut visited: HashSet<u32> = HashSet::new();
    let mut pending: Vec<(&'a Object, ObjCategory, Option<usize>, bool)> =
        vec![(start, start_cat, start_page, true)];
    let is_page_walk = matches!(
        start_cat,
        ObjCategory::FirstPagePrivate | ObjCategory::OtherPagePrivate
    );

    while let Some((obj, cat, page, top)) = pending.pop() {
        let mut is_page_node = false;
        let resolved_obj: &'a Object = if let Object::Reference(id) = obj {
            let num = inputs.real(id.number);
            if !visited.insert(num) {
                continue;
            }
            let Some(target) = inputs.objects.get(&num) else {
                continue;
            };
            if !matches!(target, Object::Stream(_))
                && let Some(dict) = target.as_dict()
            {
                if dict.is_type("Page") || inputs.page_set.contains(&num) {
                    is_page_node = true;
                    if !top {
                        continue;
                    }
                } else if is_page_walk && dict.is_type("Pages") {
                    continue;
                }
            }
            let effective_cat = if top && cat == ObjCategory::Outlines {
                ObjCategory::OutlinesObj
            } else {
                cat
            };
            state.record(num, effective_cat, page);
            if matches!(
                cat,
                ObjCategory::FirstPagePrivate | ObjCategory::OtherPagePrivate
            ) && let Some(pidx) = page
            {
                state.page_objs[pidx].push(num);
            }
            target
        } else {
            obj
        };

        match resolved_obj {
            Object::Array(items) => {
                for item in items.iter().rev() {
                    pending.push((item, cat, page, false));
                }
            }
            Object::Dict(dict) => {
                for (key, value) in dict.iter() {
                    if value.is_null() {
                        continue;
                    }
                    if is_page_node && *key == "Thumb" {
                        if let Some(pidx) = page
                            && let Some(tid) = value.as_reference()
                        {
                            state.thumb_objs[pidx] = Some(inputs.real(tid.number));
                        }
                        pending.push((value, ObjCategory::ThumbnailPrivate, page, false));
                    } else if is_page_node && *key == "Parent" {
                        continue;
                    } else {
                        pending.push((value, cat, page, false));
                    }
                }
            }
            Object::Stream(stream) => {
                for (key, value) in stream.dict.iter() {
                    if value.is_null() || *key == "Length" {
                        continue;
                    }
                    pending.push((value, cat, page, false));
                }
            }
            _ => {}
        }
    }
}

/// Sorts objects into the parts of a linearized file.
pub(crate) fn arrange(
    file: &File,
    objects: &BTreeMap<u32, Object>,
    aliases: &HashMap<u32, u32>,
) -> Result<Arrangement, SyntaxError> {
    let index = file.page_index()?;
    let real = |number: u32| aliases.get(&number).copied().unwrap_or(number);
    let page_numbers: Vec<u32> = index
        .entries
        .iter()
        .filter_map(|entry| entry.kid.as_reference())
        .map(|id| real(id.number))
        .collect();
    let page_set: HashSet<u32> = page_numbers.iter().copied().collect();
    let npages = page_numbers.len();

    let inputs = WalkInputs {
        objects,
        aliases,
        page_set: &page_set,
    };
    let mut state = WalkState {
        categories: BTreeMap::new(),
        page_objs: vec![Vec::new(); npages],
        thumb_objs: vec![None; npages],
    };

    // 1. Traverse every page in order.
    for (page_idx, &page_num) in page_numbers.iter().enumerate() {
        check_cancel(file.cancel_token())?;
        let page_ref = Object::Reference(ObjRef::new(page_num, 0));
        let cat = if page_idx == 0 {
            ObjCategory::FirstPagePrivate
        } else {
            ObjCategory::OtherPagePrivate
        };
        walk_user(inputs, &mut state, &page_ref, cat, Some(page_idx));
    }

    if state.page_objs.iter().map(Vec::len).sum::<usize>() > MAX_USES {
        return Err(SyntaxError::LimitExceeded(
            "the pages share too many objects to linearize the file",
        ));
    }

    // 2. Traverse non-layout trailer entries (`/Encrypt` -> part 4; others such as `/Info` -> part 9).
    for (key, value) in file.trailer().iter() {
        if value.is_null() || TRAILER_LAYOUT_KEYS.iter().any(|&skipped| *key == skipped) {
            continue;
        }
        let cat = if *key == "Encrypt" {
            ObjCategory::OpenDocument
        } else {
            ObjCategory::Other
        };
        walk_user(inputs, &mut state, value, cat, None);
    }

    // 3. Traverse catalog entries (ISO 32000-2, F.3.4 / F.3.9).
    let root = file.root();
    for (key, value) in root.iter() {
        if value.is_null() {
            continue;
        }
        let cat = if *key == "ViewerPreferences"
            || *key == "PageMode"
            || *key == "Threads"
            || *key == "OpenAction"
            || *key == "AcroForm"
        {
            ObjCategory::OpenDocument
        } else if *key == "Outlines" {
            ObjCategory::Outlines
        } else if *key == "Pages" {
            ObjCategory::PagesObj
        } else {
            ObjCategory::Other
        };
        walk_user(inputs, &mut state, value, cat, None);
    }

    // 4. Mark catalog itself as Root (part 4).
    if let Some(root_id) = file.trailer().get("Root").and_then(Object::as_reference) {
        let root_num = real(root_id.number);
        if objects.contains_key(&root_num) {
            state.record(root_num, ObjCategory::Root, None);
        }
    }

    let WalkState {
        categories,
        mut page_objs,
        thumb_objs,
    } = state;

    // Keep the `/Pages` ancestor chain of page 0 in part 4 so progressive loading of page 0 can
    // inspect inherited attributes using only the front of the file without disturbing part 6–8
    // hint tables.
    let mut first_page_parents: HashSet<u32> = HashSet::new();
    let mut node = index
        .entries
        .first()
        .and_then(|entry| entry.parent.as_deref());
    while let Some(found) = node {
        if let Some(id) = found.id {
            first_page_parents.insert(real(id.number));
        }
        node = found.parent.as_deref();
    }

    for objs in &mut page_objs {
        objs.sort_unstable();
        objs.dedup();
    }

    let outlines_in_first_page = file
        .get(&root, "PageMode")
        .as_name()
        .is_some_and(|name| *name == "UseOutlines")
        && root.contains_key("Outlines");

    let mut part4_root: Vec<u32> = Vec::new();
    let mut part4_open_doc: Vec<u32> = Vec::new();
    let mut part4_first_parents: Vec<u32> = Vec::new();
    let mut part6_page0: Vec<u32> = Vec::new();
    let mut part6_private: Vec<u32> = Vec::new();
    let mut part6_shared: Vec<u32> = Vec::new();
    let mut part7_pages: Vec<Vec<u32>> = vec![Vec::new(); npages];
    let mut part7_private: Vec<Vec<u32>> = vec![Vec::new(); npages];
    let mut part8_shared: Vec<u32> = Vec::new();
    let mut part9_pages_obj: Vec<u32> = Vec::new();
    let mut part9_thumb_obj: Vec<Vec<u32>> = vec![Vec::new(); npages];
    let mut part9_thumb_private: Vec<Vec<u32>> = vec![Vec::new(); npages];
    let mut part9_thumb_shared: Vec<u32> = Vec::new();
    let mut part_outlines_obj: Vec<u32> = Vec::new();
    let mut part_outlines: Vec<u32> = Vec::new();
    let mut part9_other: Vec<u32> = Vec::new();
    let mut shared_set: HashSet<u32> = HashSet::new();

    for (&num, entry) in &categories {
        match entry.category {
            ObjCategory::Root => part4_root.push(num),
            ObjCategory::OpenDocument => part4_open_doc.push(num),
            ObjCategory::FirstPageShared => {
                shared_set.insert(num);
                part6_shared.push(num);
            }
            ObjCategory::FirstPagePrivate => {
                if page_numbers.first() == Some(&num) {
                    part6_page0.push(num);
                } else {
                    part6_private.push(num);
                }
            }
            ObjCategory::OtherPageShared => {
                shared_set.insert(num);
                part8_shared.push(num);
            }
            ObjCategory::OtherPagePrivate => {
                if let Some(pidx) = entry.page
                    && pidx < npages
                {
                    if page_numbers.get(pidx) == Some(&num) {
                        part7_pages[pidx].push(num);
                    } else {
                        part7_private[pidx].push(num);
                    }
                } else {
                    part9_other.push(num);
                }
            }
            ObjCategory::ThumbnailPrivate => {
                if let Some(pidx) = entry.page
                    && pidx < npages
                {
                    if thumb_objs[pidx] == Some(num) {
                        part9_thumb_obj[pidx].push(num);
                    } else {
                        part9_thumb_private[pidx].push(num);
                    }
                } else {
                    part9_other.push(num);
                }
            }
            ObjCategory::ThumbnailShared => part9_thumb_shared.push(num),
            ObjCategory::OutlinesObj => part_outlines_obj.push(num),
            ObjCategory::Outlines => part_outlines.push(num),
            ObjCategory::PagesObj => {
                if first_page_parents.contains(&num) {
                    part4_first_parents.push(num);
                } else {
                    part9_pages_obj.push(num);
                }
            }
            ObjCategory::Other => part9_other.push(num),
        }
    }

    // Assemble Part 4 (document-level objects).
    let mut document = part4_root;
    document.extend(part4_open_doc);
    document.extend(part4_first_parents);

    // Assemble Part 6 (first-page section).
    let mut first_page = part6_page0;
    first_page.extend(part6_private);
    first_page.extend(part6_shared);
    let outline_count = part_outlines_obj.len() + part_outlines.len();
    let mut outlines_span = None;
    if outlines_in_first_page && outline_count > 0 {
        let start_index = first_page.len();
        first_page.extend(&part_outlines_obj);
        first_page.extend(&part_outlines);
        outlines_span = Some(OutlineSpan {
            in_first_page: true,
            start_index,
            count: outline_count,
        });
    }

    // Assemble Part 7 (later pages' private objects).
    let mut pages = Vec::with_capacity(npages.saturating_sub(1));
    for (mut own, privs) in part7_pages.into_iter().zip(part7_private).skip(1) {
        own.extend(privs);
        pages.push(own);
    }

    // Assemble Part 8 (shared objects referenced by multiple later pages).
    let shared = part8_shared;

    // Shared-object hint table indices cover all Part 6 objects followed by all Part 8 objects.
    let mut shared_index: HashMap<u32, u32> =
        HashMap::with_capacity(first_page.len() + shared.len());
    for (idx, &num) in first_page.iter().chain(&shared).enumerate() {
        shared_index.insert(num, u32::try_from(idx).unwrap_or(u32::MAX));
    }

    // Per-page shared identifier lists for later pages (only objects in `shared_set`).
    let mut uses = Vec::with_capacity(npages.saturating_sub(1));
    for objs in page_objs.iter().skip(1) {
        let page_uses: Vec<u32> = objs
            .iter()
            .filter(|num| shared_set.contains(num))
            .filter_map(|num| shared_index.get(num).copied())
            .collect();
        uses.push(page_uses);
    }

    // Assemble Part 9 (remaining pages tree, thumbnails, outlines if not in Part 6, other, and any
    // unreferenced objects remaining when garbage collection is disabled).
    let mut other = part9_pages_obj;
    for (thumb_obj, thumb_privs) in part9_thumb_obj.into_iter().zip(part9_thumb_private) {
        other.extend(thumb_obj);
        other.extend(thumb_privs);
    }
    other.extend(part9_thumb_shared);
    if !outlines_in_first_page && outline_count > 0 {
        let start_index = other.len();
        other.extend(&part_outlines_obj);
        other.extend(&part_outlines);
        outlines_span = Some(OutlineSpan {
            in_first_page: false,
            start_index,
            count: outline_count,
        });
    }
    other.extend(part9_other);
    for &num in objects.keys() {
        if !categories.contains_key(&num) {
            other.push(num);
        }
    }

    Ok(Arrangement {
        document,
        first_page,
        pages,
        shared,
        other,
        uses,
        outlines: outlines_span,
    })
}

impl Arrangement {
    /// Lists the objects after the first page, in the order written.
    fn rest(&self) -> impl Iterator<Item = &u32> {
        self.pages
            .iter()
            .flatten()
            .chain(&self.shared)
            .chain(&self.other)
    }

    /// Gives every object its new number, and returns the first number that is left.
    ///
    /// The objects after the first page come first, because the table for them does.
    pub(crate) fn number(&self, is_encrypted: bool, map: &mut HashMap<u32, ObjRef>) -> u32 {
        fn assign<'n>(
            map: &mut HashMap<u32, ObjRef>,
            numbers: impl Iterator<Item = &'n u32>,
            mut next: u32,
        ) -> u32 {
            for number in numbers {
                map.insert(*number, ObjRef::new(next, 0));
                next = next.saturating_add(1);
            }
            next
        }
        let next = assign(map, self.rest(), 1);
        // One number is for the linearization dictionary.
        let next = assign(map, self.document.iter(), next.saturating_add(1));
        // The encryption dictionary and the hint stream come next.
        let next = next.saturating_add(u32::from(is_encrypted) + 1);
        assign(map, self.first_page.iter(), next)
    }

    /// Writes the file after its header, which `out` already holds.
    pub(crate) fn lay_out(
        &self,
        writer: &BodyWriter<'_>,
        objects: &BTreeMap<u32, Object>,
        mut trailer: Dict,
        encryption: Option<&Dict>,
        mut out: Vec<u8>,
    ) -> Result<Vec<u8>, SyntaxError> {
        let bodies = |numbers: &[&u32]| -> Result<Vec<Vec<u8>>, SyntaxError> {
            numbers
                .par_iter()
                .map(|&number| {
                    let found = writer.map.get(number).zip(objects.get(number));
                    // Every number placed is both mapped and present.
                    let (id, object) =
                        found.ok_or(SyntaxError::Damaged("an object went missing"))?;
                    writer.body(*id, object)
                })
                .collect()
        };
        let rest = bodies(&self.rest().collect::<Vec<_>>())?;
        let mut document = bodies(&self.document.iter().collect::<Vec<_>>())?;
        let first_page = bodies(&self.first_page.iter().collect::<Vec<_>>())?;

        let main_size = number_after(rest.len())?;
        let dict_id = ObjRef::new(main_size, 0);
        if let Some(dict) = encryption {
            let id = ObjRef::new(number_after(rest.len() + document.len() + 1)?, 0);
            document.push(plain_body(id, &dict.clone().into(), &writer.style()));
            trailer.set("Encrypt", id);
        }
        let hint_id = ObjRef::new(number_after(rest.len() + document.len() + 1)?, 0);
        let first_page_number = hint_id.number + 1;
        let size = number_after(rest.len() + document.len() + first_page.len() + 2)?;
        trailer.set("Size", size);

        // Everything before the hint stream has a fixed length, whatever the values in it.
        let dict_at = out.len();
        let first_table_at = dict_at + parameters(dict_id, [0; 7]).len();
        let first_count = document.len() + first_page.len() + 2;
        let first_table_len =
            first_section(&trailer, main_size, &vec![0; first_count], 0, writer)?.len();
        let document_at = first_table_at + first_table_len;
        let hints_at = document_at + total(&document);

        let hints = self.hints(hints_at, first_page_number, &first_page, &rest)?;
        let mut dict = Dict::new();
        dict.set("S", int(hints.shared_at));
        if let Some(outlines_at) = hints.outlines_at {
            dict.set("O", int(outlines_at));
        }
        let (dict, data) = writer.pack(dict, hints.data);
        let hint_stream = writer.body(hint_id, &Stream::new(dict, data).into())?;

        let first_page_at = hints_at + hint_stream.len();
        let rest_at = first_page_at + total(&first_page);
        let main_table_at = rest_at + total(&rest);
        let mut offsets = vec![dict_at];
        offsets.extend(starts(document_at, &document));
        offsets.push(hints_at);
        offsets.extend(starts(first_page_at, &first_page));

        let table_head = format!("xref\n0 {main_size}");
        let mut main_table = format!("{table_head}\n").into_bytes();
        main_table.extend(table_line(0, u16::MAX, false)?);
        for offset in starts(rest_at, &rest) {
            main_table.extend(table_line(offset as u64, 0, true)?);
        }
        main_table.extend(
            format!("trailer\n<</Size {main_size}>>\nstartxref\n{first_table_at}\n%%EOF\n").bytes(),
        );

        let length = main_table_at + main_table.len();
        if length as u64 > 9_999_999_999 {
            return Err(SyntaxError::LimitExceeded("linearized files end at 10 GB"));
        }
        out.extend(parameters(
            dict_id,
            [
                length,
                hints_at,
                hint_stream.len(),
                first_page_number as usize,
                rest_at,
                self.pages.len() + 1,
                // The white space before the first entry.
                main_table_at + table_head.len(),
            ],
        ));
        out.extend(first_section(
            &trailer,
            main_size,
            &offsets,
            main_table_at,
            writer,
        )?);
        for body in document
            .iter()
            .chain([&hint_stream])
            .chain(&first_page)
            .chain(&rest)
        {
            out.extend_from_slice(body);
        }
        out.extend(main_table);
        Ok(out)
    }

    /// Builds the hint tables (annex F.4). Offsets in them do not count the hint stream itself.
    fn hints(
        &self,
        first_page_at: usize,
        first_page_number: u32,
        first_page: &[Vec<u8>],
        rest: &[Vec<u8>],
    ) -> Result<Hints, SyntaxError> {
        // For each page, the number of its objects and their length together.
        let mut rest_lens = rest.iter().map(Vec::len);
        let mut counts = vec![first_page.len()];
        let mut lengths = vec![total(first_page)];
        for page in &self.pages {
            counts.push(page.len());
            lengths.push(rest_lens.by_ref().take(page.len()).sum());
        }
        let shared_at = first_page_at + lengths.iter().sum::<usize>();
        let shared_lengths: Vec<usize> = first_page
            .iter()
            .map(Vec::len)
            .chain(rest_lens.take(self.shared.len()))
            .collect();

        let mut bits = BitWriter::default();
        let (least_count, count_bits) = spread(&counts);
        let (least_length, length_bits) = spread(&lengths);
        let most_uses = self.uses.iter().map(Vec::len).max().unwrap_or(0);
        let use_bits = bits_for(most_uses);
        let greatest_use = self.uses.iter().flatten().max().copied().unwrap_or(0);
        let position_bits = bits_for(greatest_use as usize);
        bits.put_32(least_count)?;
        bits.put_32(first_page_at)?;
        bits.put(u64::from(count_bits), 16);
        bits.put_32(least_length)?;
        bits.put(u64::from(length_bits), 16);
        // Items 6–9 (content stream offset and length) are obsolete in ISO 32000-2 Table F.3 and
        // must be zero so Table F.4 items 6–7 carry 0 bits per page.
        bits.put_32(0)?;
        bits.put(0, 16);
        bits.put_32(0)?;
        bits.put(0, 16);
        bits.put(u64::from(use_bits), 16);
        bits.put(u64::from(position_bits), 16);
        // Where in the page's contents each shared object is needed is not recorded: the
        // numerators take no bits, and the denominator only must not be 0.
        bits.put(0, 16);
        bits.put(1, 16);
        bits.put_column(counts.iter().map(|count| count - least_count), count_bits);
        bits.put_column(
            lengths.iter().map(|length| length - least_length),
            length_bits,
        );
        // The first page's section already holds all that it shares.
        let use_counts = [0].into_iter().chain(self.uses.iter().map(Vec::len));
        bits.put_column(use_counts, use_bits);
        bits.put_column(
            self.uses.iter().flatten().map(|at| *at as usize),
            position_bits,
        );

        let shared_table = bits.bytes.len();
        let first_shared = self.pages.iter().map(Vec::len).sum::<usize>();
        let (least_length, length_bits) = spread(&shared_lengths);
        if self.shared.is_empty() {
            bits.put_32(0)?;
            bits.put_32(0)?;
        } else {
            bits.put_32(first_shared + 1)?;
            bits.put_32(shared_at)?;
        }
        bits.put_32(first_page.len())?;
        bits.put_32(shared_lengths.len())?;
        // Every group is one object, so the number of objects takes no bits.
        bits.put(0, 16);
        bits.put_32(least_length)?;
        bits.put(u64::from(length_bits), 16);
        bits.put_column(
            shared_lengths.iter().map(|length| length - least_length),
            length_bits,
        );
        // No group has a signature.
        bits.put_column(shared_lengths.iter().map(|_| 0), 1);

        // Outline hint table (ISO 32000-2, Table F.7 — Generic Hint Table).
        let outlines_at = if let Some(span) = self.outlines {
            let offset_in_hints = bits.bytes.len();
            let (first_obj, first_offset, group_length) = if span.in_first_page {
                let end = span.start_index + span.count;
                (
                    first_page_number as usize + span.start_index,
                    first_page_at + total(&first_page[..span.start_index]),
                    total(&first_page[span.start_index..end]),
                )
            } else {
                let rest_start = first_shared + self.shared.len() + span.start_index;
                let rest_end = rest_start + span.count;
                (
                    1 + rest_start,
                    first_page_at + total(first_page) + total(&rest[..rest_start]),
                    total(&rest[rest_start..rest_end]),
                )
            };
            bits.put_32(first_obj)?;
            bits.put_32(first_offset)?;
            bits.put_32(span.count)?;
            bits.put_32(group_length)?;
            Some(offset_in_hints)
        } else {
            None
        };

        Ok(Hints {
            data: bits.bytes,
            shared_at: shared_table,
            outlines_at,
        })
    }
}

struct Hints {
    data: Vec<u8>,
    /// Where in `data` the shared object table starts.
    shared_at: usize,
    /// Where in `data` the outline hint table starts, when outlines are present.
    outlines_at: Option<usize>,
}

/// Returns the object number `count` places after 0, plus one.
fn number_after(count: usize) -> Result<u32, SyntaxError> {
    u32::try_from(count)
        .ok()
        .and_then(|count| count.checked_add(1))
        .ok_or(SyntaxError::LimitExceeded("too many objects"))
}

fn total(bodies: &[Vec<u8>]) -> usize {
    bodies.iter().map(Vec::len).sum()
}

/// Returns where each body starts when the first one is at `start`.
fn starts(start: usize, bodies: &[Vec<u8>]) -> impl Iterator<Item = usize> {
    bodies.iter().scan(start, |next, body| {
        let at = *next;
        *next += body.len();
        Some(at)
    })
}

/// Writes the linearization dictionary, always at the same length.
fn parameters(id: ObjRef, values: [usize; 7]) -> Vec<u8> {
    let [length, hints, hints_len, page, page_end, count, table] = values;
    format!(
        "{} 0 obj\n<</Linearized 1/L {length:<10}/H[{hints:<10} {hints_len:<10}]/O {page:<10}\
         /E {page_end:<10}/N {count:<10}/T {table:<10}>>\nendobj\n",
        id.number
    )
    .into_bytes()
}

/// Writes the cross-reference table for the front of the file, always at the same length.
fn first_section(
    trailer: &Dict,
    first: u32,
    offsets: &[usize],
    previous: usize,
    writer: &BodyWriter<'_>,
) -> Result<Vec<u8>, SyntaxError> {
    let mut out = format!("xref\n{first} {}\n", offsets.len()).into_bytes();
    for offset in offsets {
        out.extend(table_line(*offset as u64, 0, true)?);
    }
    out.extend_from_slice(b"trailer\n");
    write_dict(&mut out, trailer, &writer.style());
    // Reopen the dictionary for an entry whose length does not depend on its value.
    out.truncate(out.len() - b">>".len());
    out.extend(format!("/Prev {previous:<10}>>\nstartxref\n0\n%%EOF\n").bytes());
    Ok(out)
}

/// Returns the least value, and the bits needed for the difference to the greatest.
fn spread(values: &[usize]) -> (usize, u32) {
    let least = values.iter().min().copied().unwrap_or(0);
    let greatest = values.iter().max().copied().unwrap_or(0);
    (least, bits_for(greatest - least))
}

const fn bits_for(value: usize) -> u32 {
    usize::BITS - value.leading_zeros()
}

/// Packs numbers of any width, highest bit first.
#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    /// Bits still free in the last byte.
    free: u32,
}

impl BitWriter {
    fn put(&mut self, value: u64, bits: u32) {
        for at in (0..bits).rev() {
            if self.free == 0 {
                self.bytes.push(0);
                self.free = 8;
            }
            self.free -= 1;
            if let Some(last) = self.bytes.last_mut() {
                *last |= ((value >> at & 1) as u8) << self.free;
            }
        }
    }

    fn put_32(&mut self, value: usize) -> Result<(), SyntaxError> {
        let value = u32::try_from(value)
            .map_err(|_| SyntaxError::LimitExceeded("linearized files end at 4 GB"))?;
        self.put(u64::from(value), 32);
        Ok(())
    }

    /// Writes one item for every page or object, then fills up the last byte.
    fn put_column(&mut self, values: impl Iterator<Item = usize>, bits: u32) {
        for value in values {
            self.put(value as u64, bits);
        }
        self.free = 0;
    }
}

impl File {
    /// Returns where the objects of page `index` are in a linearized file, from its hints.
    ///
    /// Fetching these bytes first saves a program that shows a file while it downloads from
    /// asking for one object after another. Objects that several pages share may lie elsewhere.
    /// Returns `None` if the file has no usable hints.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::MissingData`] if the hints themselves have not arrived.
    pub fn page_byte_range(&self, index: usize) -> Result<Option<Range<usize>>, SyntaxError> {
        let Some(linearization) = self.linearization() else {
            return Ok(None);
        };
        // Hints for files that open at another page count pages in a different order.
        if linearization.first_page != 0 || index >= linearization.page_count {
            return Ok(None);
        }
        let hints = linearization.hints.clone();
        self.source_range(hints.clone())?;
        let object = self.object_at(hints.start)?;
        let Some(stream) = object.as_stream() else {
            return Ok(None);
        };
        let data = self.stream_bytes(stream).data;
        let range = read_page_range(
            &data,
            index,
            linearization.page_count,
            linearization.first_page_end,
            &hints,
        );
        Ok(range.filter(|range| range.end <= linearization.length))
    }
}

fn read_page_range(
    data: &[u8],
    index: usize,
    page_count: usize,
    first_page_end: usize,
    hints: &Range<usize>,
) -> Option<Range<usize>> {
    let mut bits = BitReader::new(data);
    bits.skip_bits(32)?;
    let mut first_page_at = usize::try_from(bits.read_bits(32)?).ok()?;
    let count_bits = usize::try_from(bits.read_bits(16)?).ok()?;
    let least_length = usize::try_from(bits.read_bits(32)?).ok()?;
    let length_bits = bits.read_bits(16)?;
    if first_page_at >= hints.start {
        first_page_at = first_page_at.checked_add(hints.len())?;
    }

    let mut bits = BitReader::new(data);
    let counts_len = page_count.checked_mul(count_bits)?.div_ceil(8);
    bits.skip_bits(counts_len.checked_add(PAGE_HINT_HEADER)?.checked_mul(8)?)?;
    let mut read_length =
        || least_length.checked_add(usize::try_from(bits.read_bits(length_bits)?).ok()?);
    let first_length = read_length()?;
    if index == 0 {
        return Some(first_page_at..first_page_at.checked_add(first_length)?);
    }
    let mut start = first_page_end;
    for _ in 1..index {
        start = start.checked_add(read_length()?)?;
    }
    Some(start..start.checked_add(read_length()?)?)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::syntax::write::{WriteOptions, write};
    use crate::syntax::{Available, EncryptionChange, EncryptionSettings, OpenOptions};

    /// Pages with contents of their own, a font on all pages, and one on the later pages.
    fn document(pages: usize) -> File {
        let mut edit = Edit::new(&File::empty());
        let font = edit.add(Object::name("Font1"));
        let later_font = edit.add(Object::name("Font2"));
        for number in 0..pages {
            let text = format!("contents of page {number}").repeat(number + 1);
            let contents = edit.add(Stream::new(Dict::new(), text.into_bytes()));
            let mut page = Dict::new();
            page.set("Contents", contents);
            page.set("Font", font);
            if number > 0 {
                page.set("Later", later_font);
            }
            edit.insert_page(number, page).expect("inserts");
        }
        edit.commit()
    }

    fn linearized(file: &File, encryption: EncryptionChange) -> Vec<u8> {
        let options = WriteOptions {
            linearize: true,
            encryption,
            ..WriteOptions::default()
        };
        write(file, &options).expect("writes")
    }

    fn contents(file: &File, page: usize) -> Result<Vec<u8>, SyntaxError> {
        let page = file.page(page)?;
        let contents = page.dict().get("Contents").cloned().unwrap_or_default();
        let contents = file.try_resolve(&contents)?;
        let stream = contents.as_stream().expect("a stream");
        Ok(file.stream_bytes(stream).data)
    }

    #[test]
    fn the_first_page_needs_only_the_front_of_the_file() {
        for encryption in [
            EncryptionChange::Keep,
            EncryptionChange::Set(EncryptionSettings::default()),
        ] {
            let bytes = linearized(&document(40), encryption);
            let whole = File::open(Arc::from(&bytes[..]), &OpenOptions::default()).expect("opens");
            assert!(!whole.was_repaired());
            assert_eq!(whole.page_count(), 40);
            let parameters = whole.linearization().expect("linearized").clone();
            assert_eq!(parameters.length, bytes.len());

            let options = OpenOptions {
                available: Some(Available::prefix(
                    parameters.first_page_end.max(2048),
                    bytes.len(),
                )),
                ..OpenOptions::default()
            };
            let front = File::open(Arc::from(&bytes[..]), &options).expect("opens");
            assert_eq!(front.page_count(), 40);
            assert_eq!(contents(&front, 0).expect("page 1"), b"contents of page 0");
            let missing = contents(&front, 39);
            assert!(matches!(missing, Err(SyntaxError::MissingData { .. })));
        }
    }

    #[test]
    fn hints_lead_to_every_page() {
        let bytes = linearized(&document(30), EncryptionChange::Keep);
        let file = File::open(Arc::from(&bytes[..]), &OpenOptions::default()).expect("opens");
        for index in 0..30 {
            let range = file
                .page_byte_range(index)
                .expect("the file is complete")
                .expect("hints");
            let part = &bytes[range];
            let id = file.page(index).expect("a page").id().expect("an object");
            assert!(part.starts_with(format!("{} 0 obj\n", id.number).as_bytes()));
            assert!(part.ends_with(b"endobj\n"));
            let text = format!("contents of page {index}");
            assert!(part.windows(text.len()).any(|word| word == text.as_bytes()));
        }
        assert_eq!(file.page_byte_range(30), Ok(None));
    }

    #[test]
    fn a_single_page_and_no_page() {
        let bytes = linearized(&document(1), EncryptionChange::Keep);
        let file = File::open(Arc::from(&bytes[..]), &OpenOptions::default()).expect("opens");
        assert_eq!(contents(&file, 0).expect("page 1"), b"contents of page 0");
        assert!(flatten_pages(&File::empty()).is_err());
    }

    #[test]
    fn damaged_hints_give_nothing() {
        assert_eq!(
            read_page_range(&[0xFF; 64], 3, usize::MAX, 9, &(0..5)),
            None
        );
        assert_eq!(read_page_range(&[], 0, 1, 9, &(0..5)), None);
    }

    #[test]
    fn bits_pack_from_the_top() {
        let mut bits = BitWriter::default();
        bits.put_column([1, 2, 3].into_iter(), 3);
        bits.put(0x8001, 16);
        assert_eq!(bits.bytes, [0b0010_1001, 0b1000_0000, 0x80, 0x01]);
        assert_eq!((bits_for(0), bits_for(1), bits_for(256)), (0, 1, 9));
    }

    /// Parses page-offset hint counts from a linearized PDF's primary hint stream.
    fn parsed_page_object_counts(file: &File) -> Vec<usize> {
        let lin = file.linearization().expect("linearized");
        let stream_obj = file.object_at(lin.hints.start).expect("hint stream obj");
        let stream = stream_obj.as_stream().expect("hint stream");
        let data = file.stream_bytes(stream).data;
        let mut bits = BitReader::new(&data);
        let least_count = usize::try_from(bits.read_bits(32).expect("item 1")).expect("usize");
        let _first_page_at = bits.read_bits(32).expect("item 2");
        let count_bits = bits.read_bits(16).expect("item 3");
        let _least_length = bits.read_bits(32).expect("item 4");
        let _length_bits = bits.read_bits(16).expect("item 5");
        // Obsolete items 6–9 must be zero per ISO 32000-2 Table F.3.
        assert_eq!(bits.read_bits(32), Some(0), "item 6");
        assert_eq!(bits.read_bits(16), Some(0), "item 7");
        assert_eq!(bits.read_bits(32), Some(0), "item 8");
        assert_eq!(bits.read_bits(16), Some(0), "item 9");
        let _use_bits = bits.read_bits(16).expect("item 10");
        let _pos_bits = bits.read_bits(16).expect("item 11");
        let _num_bits = bits.read_bits(16).expect("item 12");
        let denom = bits.read_bits(16).expect("item 13");
        assert!(denom > 0, "item 13 denominator must be non-zero");
        (0..lin.page_count)
            .map(|_| {
                least_count
                    + usize::try_from(bits.read_bits(count_bits).expect("delta")).expect("usize")
            })
            .collect()
    }

    #[test]
    fn indirect_stream_lengths_and_filters_do_not_inflate_page_object_counts() {
        // Reproduces the 800627.pdf failure mode: streams carrying indirect `/Length N 0 R` and
        // `/Filter M 0 R` objects when linearized without garbage collection (`clean -l`).
        let mut edit = Edit::new(&File::empty());
        for page_idx in 0..2 {
            let text = format!("BT /F1 12 Tf (page {page_idx}) Tj ET");
            let len_ref = edit.add(int(text.len()));
            let filter_ref = edit.add(Vec::<Object>::new());
            let mut stream_dict = Dict::new();
            stream_dict.set("Length", len_ref);
            stream_dict.set("Filter", filter_ref);
            let contents = edit.add(Stream::new(stream_dict, text.into_bytes()));
            let mut page = Dict::new();
            page.set("Contents", contents);
            edit.insert_page(page_idx, page).expect("inserts page");
        }
        let doc = edit.commit();
        let bytes = linearized(&doc, EncryptionChange::Keep);
        let opened = File::open(Arc::from(&bytes[..]), &OpenOptions::default()).expect("opens");
        // Each page consists of exactly 2 objects (the page dict and its content stream); the
        // indirect `/Length` and `/Filter` objects must not be counted inside page sections.
        assert_eq!(parsed_page_object_counts(&opened), vec![2, 2]);
        for idx in 0..2 {
            let range = opened
                .page_byte_range(idx)
                .expect("complete")
                .expect("hints");
            let slice = &bytes[range];
            let obj_count = slice
                .windows(b" endobj".len())
                .filter(|w| *w == b" endobj")
                .count()
                + slice
                    .windows(b"\nendobj".len())
                    .filter(|w| *w == b"\nendobj")
                    .count();
            assert_eq!(obj_count, 2, "page {idx} physical object count");
        }
    }

    #[test]
    fn acroform_fields_belong_in_part4_and_thumbnails_stay_out_of_page_sections() {
        // Reproduces `acroform_calculation_order.pdf` & `form_two_pages.pdf`: transitive
        // `/AcroForm` fields/widgets belong in part 4 (open document), thumbnails belong in
        // part 9, and page 1 objects used only by page 1 + non-page catalog entries stay in
        // page 1 rather than creating a spurious part 8 entry.
        let mut edit = Edit::new(&File::empty());
        let shared_ocg = edit.add({
            let mut d = Dict::new();
            d.set("Type", Object::name("OCG"));
            d
        });
        let thumb_0 = edit.add(Stream::new(Dict::new(), vec![0_u8; 4]));
        let thumb_1 = edit.add(Stream::new(Dict::new(), vec![1_u8; 4]));
        let parent_field = edit.add({
            let mut d = Dict::new();
            d.set("FT", Object::name("Tx"));
            d
        });
        let widget_0 = edit.add({
            let mut d = Dict::new();
            d.set("Type", Object::name("Annot"));
            d.set("Subtype", Object::name("Widget"));
            d.set("Parent", parent_field);
            d
        });
        let acroform = edit.add({
            let mut d = Dict::new();
            d.set("Fields", vec![Object::Reference(parent_field)]);
            d
        });
        edit.update_dict(parent_field, |d| {
            d.set("Kids", vec![Object::Reference(widget_0)]);
        })
        .expect("sets kids");

        let c0 = edit.add(Stream::new(Dict::new(), b"q Q".to_vec()));
        let mut p0 = Dict::new();
        p0.set("Contents", c0);
        p0.set("Thumb", thumb_0);
        p0.set("Annots", vec![Object::Reference(widget_0)]);
        edit.insert_page(0, p0).expect("page 0");

        let c1 = edit.add(Stream::new(Dict::new(), b"q Q".to_vec()));
        let mut p1 = Dict::new();
        p1.set("Contents", c1);
        p1.set("Thumb", thumb_1);
        p1.set("Properties", Object::Reference(shared_ocg));
        edit.insert_page(1, p1).expect("page 1");

        let mut oc_props = Dict::new();
        oc_props.set("OCGs", vec![Object::Reference(shared_ocg)]);
        let oc_ref = edit.add(oc_props);
        edit.update_root(|root| {
            root.set("AcroForm", acroform);
            root.set("OCProperties", oc_ref);
        });

        let doc = edit.commit();
        let bytes = linearized(&doc, EncryptionChange::Keep);
        let opened = File::open(Arc::from(&bytes[..]), &OpenOptions::default()).expect("opens");
        // Page 0 owns: page0 + c0 = 2 objects (widget_0 & parent_field moved to part 4 via
        // `/AcroForm`; thumb_0 moved to part 9).
        // Page 1 owns: page1 + c1 + shared_ocg = 3 objects (thumb_1 moved to part 9).
        assert_eq!(parsed_page_object_counts(&opened), vec![2, 3]);
    }

    #[test]
    fn outlines_emit_o_hint_table_and_join_part6_when_page_mode_is_use_outlines() {
        for use_outlines in [false, true] {
            let mut edit = Edit::new(&File::empty());
            let c0 = edit.add(Stream::new(Dict::new(), b"q Q".to_vec()));
            let mut p0 = Dict::new();
            p0.set("Contents", c0);
            edit.insert_page(0, p0).expect("page 0");

            let c1 = edit.add(Stream::new(Dict::new(), b"q Q".to_vec()));
            let mut p1 = Dict::new();
            p1.set("Contents", c1);
            edit.insert_page(1, p1).expect("page 1");

            let item = edit.add({
                let mut d = Dict::new();
                d.set("Title", crate::syntax::PdfString::from_text("Chapter 1"));
                d
            });
            let outlines = edit.add({
                let mut d = Dict::new();
                d.set("Type", Object::name("Outlines"));
                d.set("First", item);
                d.set("Last", item);
                d.set("Count", 1);
                d
            });
            edit.update_dict(item, |d| d.set("Parent", outlines))
                .expect("sets outline parent");
            edit.update_root(|root| {
                root.set("Outlines", outlines);
                if use_outlines {
                    root.set("PageMode", Object::name("UseOutlines"));
                }
            });

            let doc = edit.commit();
            let bytes = linearized(&doc, EncryptionChange::Keep);
            let opened = File::open(Arc::from(&bytes[..]), &OpenOptions::default()).expect("opens");
            let lin = opened.linearization().expect("linearized");
            let hint_obj = opened.object_at(lin.hints.start).expect("hint obj");
            let hint_stream = hint_obj.as_stream().expect("hint stream");
            let o_offset = hint_stream
                .dict
                .get("O")
                .and_then(Object::as_int)
                .expect("outline hint /O offset") as usize;
            let data = opened.stream_bytes(hint_stream).data;
            let mut bits = BitReader::new(&data[o_offset..]);
            let first_obj = bits.read_bits(32).expect("first_obj") as u32;
            let first_off = bits.read_bits(32).expect("first_off") as usize;
            let nobjects = bits.read_bits(32).expect("nobjects") as usize;
            let group_len = bits.read_bits(32).expect("group_len") as usize;
            assert_eq!(nobjects, 2, "outlines dict + 1 item");
            assert!(group_len > 0);

            let adjusted = if first_off >= lin.hints.start {
                first_off + lin.hints.len()
            } else {
                first_off
            };
            let outlines_ref = opened
                .root()
                .get("Outlines")
                .and_then(Object::as_reference)
                .expect("indirect /Outlines");
            assert_eq!(first_obj, outlines_ref.number);
            if use_outlines {
                // Outlines placed at end of part 6 (counted in page 0 nobjects and before /E).
                assert_eq!(parsed_page_object_counts(&opened), vec![4, 2]);
                assert_eq!(adjusted + group_len, lin.first_page_end);
            } else {
                // Outlines placed in part 9 (after /E; page 0 has only page0 + c0).
                assert_eq!(parsed_page_object_counts(&opened), vec![2, 2]);
                assert!(adjusted >= lin.first_page_end);
            }
        }
    }
}
