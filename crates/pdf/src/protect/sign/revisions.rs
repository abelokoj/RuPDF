//! Listing, extracting, and comparing incremental revisions of a PDF file.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use rupdf_core::{Matrix, Point, Rect};

use crate::content::{Operation, OperationParser, TextItem};
use crate::protect::ProtectError;
use crate::protect::fields::{Field, read_fields};
use crate::protect::read;
use crate::syntax::{Dict, File, ObjRef, Object, OpenOptions, Page};

/// Maximum incremental revisions recognized in one file.
const MAX_REVISIONS: usize = 10_000;

/// Maximum object graph recursion depth when comparing dictionaries, arrays, and streams.
const MAX_COMPARE_DEPTH: usize = 64;

/// Maximum object pairs visited in one deep semantic equality check.
const MAX_COMPARE_PAIRS: usize = 50_000;

/// Maximum indirect objects visited when checking full trailer reachability.
const MAX_REACHABLE_WALK_OBJECTS: usize = 200_000;

/// Maximum nesting depth visited when collecting direct/indirect references in an object.
const MAX_REACHABLE_WALK_DEPTH: usize = 128;

/// One saved revision in a PDF file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RevisionInfo {
    /// Zero-based revision index, oldest first.
    pub index: usize,
    /// Byte span in [`File::source`] covered by this revision (`0..end`).
    pub byte_range: Range<usize>,
    /// Names of signature fields whose `/ByteRange` ends at this revision.
    pub signed_by: Vec<String>,
}

/// One semantic change observed between two revisions of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RevisionChange {
    /// Document security store (`/DSS`) or validation-related info (`/VRI`) was added or extended.
    DssAndVri,
    /// A signature field was signed or added.
    SignatureAdded {
        /// Fully qualified field name.
        field: String,
    },
    /// A document time stamp (`/DocTimeStamp`) was added.
    DocumentTimestampAdded {
        /// Fully qualified field name, if stored in a field.
        field: String,
    },
    /// A form field value or dictionary changed.
    FormFieldChanged {
        /// Fully qualified field name.
        field: String,
    },
    /// Annotations on a page changed.
    AnnotationChanged {
        /// Zero-based page index.
        page: usize,
    },
    /// Page content or resources on a page changed.
    PageContentChanged {
        /// Zero-based page index.
        page: usize,
    },
    /// Pages were added or removed.
    PageCountChanged {
        /// Page count in the older revision.
        before: usize,
        /// Page count in the newer revision.
        after: usize,
    },
    /// Document metadata (`/Info` or `/Metadata`) changed.
    MetadataChanged,
    /// Another catalog entry changed.
    CatalogEntryChanged {
        /// Dictionary key name.
        key: String,
    },
    /// An indirect object changed that is not classified above.
    OtherObjectChanged {
        /// Indirect object number.
        number: u32,
    },
    /// A newly added indirect object is completely unreferenced from the document trailer graph
    /// and was not referenced by the older revision.
    UnusedObjectAdded {
        /// Indirect object number.
        number: u32,
    },
}

/// Summary of differences between an earlier revision and a newer one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct RevisionDiff {
    /// Semantic changes between the two revisions.
    pub changes: Vec<RevisionChange>,
    /// Indirect object numbers whose resolved value differs between the two revisions.
    pub changed_objects: Vec<u32>,
}

/// Lists every incremental revision found in `file.source()`.
///
/// For a file created in memory without source bytes, returns an empty list.
#[must_use]
pub fn revisions(file: &File) -> Vec<RevisionInfo> {
    let source = file.source();
    if source.is_empty() {
        return Vec::new();
    }
    let mut ends = find_revision_ends(source);
    let sig_ends = signature_revision_ends(file);
    for (_, end) in &sig_ends {
        if *end > 0 && *end <= source.len() && !ends.contains(end) {
            ends.push(*end);
        }
    }
    ends.sort_unstable();
    ends.dedup();
    if ends.is_empty() {
        ends.push(source.len());
    }
    ends.into_iter()
        .enumerate()
        .map(|(index, end)| {
            let signed_by = sig_ends
                .iter()
                .filter(|(_, sig_end)| *sig_end == end)
                .map(|(name, _)| name.clone())
                .collect();
            RevisionInfo {
                index,
                byte_range: 0..end,
                signed_by,
            }
        })
        .collect()
}

/// Returns the raw bytes of revision `index` (zero-based, oldest first).
///
/// # Errors
///
/// Returns [`ProtectError::NotFound`] if `index` is out of range.
pub fn extract_revision(file: &File, index: usize) -> Result<Vec<u8>, ProtectError> {
    let list = revisions(file);
    let info = list
        .get(index)
        .ok_or_else(|| ProtectError::NotFound(format!("revision {index}")))?;
    let slice = file
        .source()
        .get(info.byte_range.clone())
        .ok_or(ProtectError::InvalidInput("revision range exceeds file"))?;
    Ok(slice.to_vec())
}

/// Opens revision `index` as an independent [`File`] snapshot.
///
/// # Errors
///
/// Fails if the revision does not exist or cannot be opened with `options`.
pub fn open_revision(
    file: &File,
    index: usize,
    options: &OpenOptions,
) -> Result<File, ProtectError> {
    let bytes = extract_revision(file, index)?;
    Ok(File::open(Arc::from(bytes), options)?)
}

/// Compares an earlier revision `older` against a later revision `newer`.
#[must_use]
pub fn diff_revisions(older: &File, newer: &File) -> RevisionDiff {
    let mut changes = Vec::new();
    let mut classified_objects: BTreeSet<(u32, u16)> = BTreeSet::new();
    let mut flagged_pages: BTreeSet<usize> = BTreeSet::new();
    let cmp = CompareCtx::new(older, newer);

    let old_fields_list = read_fields(older);
    let new_fields_list = read_fields(newer);
    let old_acro_widgets = collect_field_widget_ids(&old_fields_list);
    let new_acro_widgets = collect_field_widget_ids(&new_fields_list);
    let old_widget_pages = map_widgets_to_pages(older);
    let new_widget_pages = map_widgets_to_pages(newer);

    // 1. Page count and per-page content/resource/box/rotation/annotation changes.
    let old_pages = older.page_count();
    let new_pages = newer.page_count();
    if old_pages != new_pages {
        changes.push(RevisionChange::PageCountChanged {
            before: old_pages,
            after: new_pages,
        });
    }
    for index in 0..old_pages.min(new_pages) {
        if let (Ok(old_page), Ok(new_page)) = (older.page(index), newer.page(index)) {
            if let Some(id) = new_page.id() {
                classified_objects.insert((id.number, id.generation));
            }
            let unowned_widget_changed = unowned_widgets_differ(
                &cmp,
                &old_page,
                &old_acro_widgets,
                &new_page,
                &new_acro_widgets,
            );
            if page_content_differs(&cmp, &old_page, &new_page) || unowned_widget_changed {
                flagged_pages.insert(index);
            }
            if annotations_differ(&cmp, &old_page, &new_page) {
                changes.push(RevisionChange::AnnotationChanged { page: index });
                if new_annotations_overlap_existing(&cmp, index, &old_page, &new_page) {
                    flagged_pages.insert(index);
                }
                classify_non_widget_annotations(newer, &new_page, &mut classified_objects);
            } else {
                classify_non_widget_annotations(newer, &new_page, &mut classified_objects);
            }
        }
    }

    // 2. Form fields, widget visual integrity, and signatures (compared by ObjRef, never by name).
    let old_fields = field_map_by_id(&old_fields_list);
    let new_fields = field_map_by_id(&new_fields_list);
    let mut old_name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for field in &old_fields_list {
        if !field.name.is_empty() {
            *old_name_counts.entry(field.name.as_str()).or_insert(0) += 1;
        }
    }
    let mut new_name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for field in &new_fields_list {
        if !field.name.is_empty() {
            *new_name_counts.entry(field.name.as_str()).or_insert(0) += 1;
        }
    }
    let mut duplicate_names: BTreeSet<String> = BTreeSet::new();
    for (&name, &new_count) in &new_name_counts {
        let old_count = old_name_counts.get(name).copied().unwrap_or(0);
        if new_count > 1 && new_count > old_count {
            duplicate_names.insert(name.to_owned());
            changes.push(RevisionChange::CatalogEntryChanged {
                key: format!("AcroForm.DuplicateField({name})"),
            });
        }
    }

    let mut any_legit_ap_update = false;

    for (key, new_field) in &new_fields {
        let name = &new_field.name;
        if let Some(id) = new_field.id {
            classified_objects.insert((id.number, id.generation));
        }
        if let Some(v_ref) = new_field.value.as_reference() {
            classified_objects.insert((v_ref.number, v_ref.generation));
        }
        for (widget_id, _) in &new_field.widgets {
            if let Some(id) = widget_id {
                classified_objects.insert((id.number, id.generation));
            }
        }

        if duplicate_names.contains(name.as_str()) {
            flag_field_pages(
                None,
                Some(new_field),
                &old_widget_pages,
                &new_widget_pages,
                &mut flagged_pages,
            );
        }

        let old_field = old_fields.get(key).copied();
        if new_field.is("Sig") {
            let old_has_sig = old_field.is_some_and(|field| has_signature_value(older, field));
            let new_has_sig = has_signature_value(newer, new_field);
            if new_has_sig && !old_has_sig {
                // Signing an unsigned field or adding a new signature field. Verify that an
                // existing widget's /Rect was not moved/stretched and that a newly added signature
                // widget does not overlap existing page content or signed widgets.
                let rect_tampered = old_field.is_some_and(|of| {
                    existing_sig_widget_rect_changed(older, of, newer, new_field)
                });
                let new_widget_overlaps = old_field.is_none()
                    && field_widgets_overlap_existing(older, newer, new_field, &new_widget_pages);
                if rect_tampered || new_widget_overlaps {
                    flag_field_pages(
                        old_field,
                        Some(new_field),
                        &old_widget_pages,
                        &new_widget_pages,
                        &mut flagged_pages,
                    );
                } else {
                    collect_referenced_objects(
                        newer,
                        Some(&new_field.value),
                        &mut classified_objects,
                        0,
                    );
                    classify_field_appearances(newer, new_field, &mut classified_objects);
                    any_legit_ap_update = true;
                }
                if is_doc_timestamp(newer, new_field) {
                    changes.push(RevisionChange::DocumentTimestampAdded {
                        field: name.clone(),
                    });
                } else {
                    changes.push(RevisionChange::SignatureAdded {
                        field: name.clone(),
                    });
                }
                continue;
            }
            if old_has_sig && !new_has_sig {
                changes.push(RevisionChange::FormFieldChanged {
                    field: name.clone(),
                });
                if let Some(of) = old_field
                    && widgets_geometry_or_flags_differ(&cmp, of, new_field)
                {
                    flag_field_pages(
                        Some(of),
                        Some(new_field),
                        &old_widget_pages,
                        &new_widget_pages,
                        &mut flagged_pages,
                    );
                }
                continue;
            }
            if old_has_sig
                && new_has_sig
                && let Some(of) = old_field
            {
                let sig_val_changed = !cmp.is_equal(&of.value, &new_field.value);
                let widget_changed = widgets_visually_differ(&cmp, of, new_field);
                if sig_val_changed || widget_changed {
                    changes.push(RevisionChange::FormFieldChanged {
                        field: name.clone(),
                    });
                    flag_field_pages(
                        Some(of),
                        Some(new_field),
                        &old_widget_pages,
                        &new_widget_pages,
                        &mut flagged_pages,
                    );
                } else {
                    collect_referenced_objects(
                        newer,
                        Some(&new_field.value),
                        &mut classified_objects,
                        0,
                    );
                    classify_field_appearances(newer, new_field, &mut classified_objects);
                }
                continue;
            }
        }

        match old_field {
            None => {
                // Any newly added non-signature (or unsigned) field object is disallowed.
                changes.push(RevisionChange::FormFieldChanged {
                    field: name.clone(),
                });
                changes.push(RevisionChange::CatalogEntryChanged {
                    key: format!("AcroForm.AddedField({name})"),
                });
                flag_field_pages(
                    None,
                    Some(new_field),
                    &old_widget_pages,
                    &new_widget_pages,
                    &mut flagged_pages,
                );
            }
            Some(of) => {
                let name_changed = of.name != new_field.name;
                let val_changed = !cmp.is_equal(&of.value, &new_field.value);
                let geom_or_flags_changed = widgets_geometry_or_flags_differ(&cmp, of, new_field);
                let ap_or_as_changed = widgets_appearance_or_state_differ(&cmp, of, new_field);
                let meta_changed = field_non_value_entries_differ(&cmp, of, new_field);

                if name_changed
                    || val_changed
                    || geom_or_flags_changed
                    || ap_or_as_changed
                    || meta_changed
                {
                    changes.push(RevisionChange::FormFieldChanged {
                        field: name.clone(),
                    });
                }
                if name_changed
                    || geom_or_flags_changed
                    || meta_changed
                    || (!val_changed && ap_or_as_changed)
                {
                    // Unauthorized visual or field-definition tampering: widget /Rect, /F, /MK,
                    // /BS, /A, /AA changed, field /T renamed, field metadata (/FT, /Ff, /DA, /Opt,
                    // /DV, /RV, etc.) altered, or /AP / /AS changed without a field value update.
                    flag_field_pages(
                        Some(of),
                        Some(new_field),
                        &old_widget_pages,
                        &new_widget_pages,
                        &mut flagged_pages,
                    );
                } else {
                    if val_changed {
                        any_legit_ap_update = true;
                    }
                    classify_field_appearances(newer, new_field, &mut classified_objects);
                }
            }
        }
    }
    for (key, of) in &old_fields {
        if !new_fields.contains_key(key) {
            changes.push(RevisionChange::FormFieldChanged {
                field: of.name.clone(),
            });
            flag_field_pages(
                Some(of),
                None,
                &old_widget_pages,
                &new_widget_pages,
                &mut flagged_pages,
            );
        }
    }

    for page in flagged_pages {
        changes.push(RevisionChange::PageContentChanged { page });
    }

    // 3. Catalog entries: DSS, Metadata, AcroForm, Perms, Outlines, Names, Dests, StructTreeRoot, etc.
    let old_root = older.root();
    let new_root = newer.root();
    if let Some(id) = newer.trailer().get("Root").and_then(Object::as_reference) {
        classified_objects.insert((id.number, id.generation));
    }
    let old_dss = older.get(&old_root, "DSS");
    let new_dss = newer.get(&new_root, "DSS");
    if !cmp.is_equal(&old_dss, &new_dss) {
        changes.push(RevisionChange::DssAndVri);
        collect_referenced_objects(newer, new_root.get("DSS"), &mut classified_objects, 0);
    }
    let info_differs = !cmp.is_equal(
        older.trailer().get("Info").unwrap_or(&Object::Null),
        newer.trailer().get("Info").unwrap_or(&Object::Null),
    );
    let xmp_differs = !streams_equal(
        older,
        &older.get(&old_root, "Metadata"),
        newer,
        &newer.get(&new_root, "Metadata"),
    );
    if info_differs || xmp_differs {
        changes.push(RevisionChange::MetadataChanged);
        if let Some(id) = newer.trailer().get("Info").and_then(Object::as_reference) {
            classified_objects.insert((id.number, id.generation));
        }
        if let Some(id) = new_root.get("Metadata").and_then(Object::as_reference) {
            classified_objects.insert((id.number, id.generation));
        }
    }

    // Classify AcroForm container and field group containers without hiding /XFA, /NeedAppearances,
    // /DA, or /DR tampering.
    classify_acroform(
        &cmp,
        &old_root,
        &new_root,
        any_legit_ap_update,
        &mut classified_objects,
        &mut changes,
    );

    // Explicitly diff /Root /Perms instead of silencing arbitrary /Perms-reachable objects.
    match cmp.compare(
        old_root.get("Perms").unwrap_or(&Object::Null),
        new_root.get("Perms").unwrap_or(&Object::Null),
    ) {
        CompareOutcome::Equal => {
            if let Some(id) = new_root.get("Perms").and_then(Object::as_reference) {
                classified_objects.insert((id.number, id.generation));
            }
        }
        CompareOutcome::Different => {
            changes.push(RevisionChange::CatalogEntryChanged {
                key: "Perms".into(),
            });
        }
        CompareOutcome::BudgetExceeded => {
            changes.push(RevisionChange::CatalogEntryChanged {
                key: "Perms (comparison limit exceeded)".into(),
            });
        }
    }

    let known_catalog_keys = ["DSS", "Metadata", "AcroForm", "Perms", "Pages"];
    let mut catalog_keys: BTreeSet<String> = old_root
        .iter()
        .chain(new_root.iter())
        .map(|(k, _)| k.to_text().into_owned())
        .collect();
    for key in known_catalog_keys {
        catalog_keys.remove(key);
    }
    for key in catalog_keys {
        match cmp.compare(
            old_root.get(&key).unwrap_or(&Object::Null),
            new_root.get(&key).unwrap_or(&Object::Null),
        ) {
            CompareOutcome::Equal => {}
            CompareOutcome::Different => {
                changes.push(RevisionChange::CatalogEntryChanged { key });
            }
            CompareOutcome::BudgetExceeded => {
                changes.push(RevisionChange::CatalogEntryChanged {
                    key: format!("{key} (comparison limit exceeded)"),
                });
            }
        }
    }

    // 4. Raw object-level diff comparing (number, generation) across xref tables.
    let old_gens: BTreeMap<u32, u16> = older
        .object_ids()
        .into_iter()
        .map(|id| (id.number, id.generation))
        .collect();
    let new_gens: BTreeMap<u32, u16> = newer
        .object_ids()
        .into_iter()
        .map(|id| (id.number, id.generation))
        .collect();
    let mut all_numbers: BTreeSet<u32> = old_gens.keys().chain(new_gens.keys()).copied().collect();
    // Skip XRef and ObjStm infrastructure objects when comparing semantics.
    all_numbers.retain(|&num| {
        let probe = if let Some(&g) = new_gens.get(&num) {
            newer.object(ObjRef::new(num, g))
        } else if let Some(&g) = old_gens.get(&num) {
            older.object(ObjRef::new(num, g))
        } else {
            Object::Null
        };
        !probe
            .as_dict()
            .is_some_and(|dict| dict.is_type("XRef") || dict.is_type("ObjStm"))
    });
    struct TrailerRefs {
        newer: Option<BTreeSet<u32>>,
        older: Option<BTreeSet<u32>>,
    }

    let mut changed_objects = Vec::new();
    let mut trailer_refs: Option<TrailerRefs> = None;
    for number in all_numbers {
        let old_gen = old_gens.get(&number).copied();
        let new_gen = new_gens.get(&number).copied();
        let a = old_gen.map_or(Object::Null, |g| older.object(ObjRef::new(number, g)));
        let b = new_gen.map_or(Object::Null, |g| newer.object(ObjRef::new(number, g)));
        let gen_changed = old_gen != new_gen;
        if gen_changed || !objects_equal(older, &a, newer, &b) {
            changed_objects.push(number);
            let is_classified =
                !gen_changed && new_gen.is_some_and(|g| classified_objects.contains(&(number, g)));
            let is_newly_classified_added = old_gen.is_none()
                && new_gen.is_some_and(|g| classified_objects.contains(&(number, g)));
            if !is_classified && !is_newly_classified_added {
                // Only report OtherObjectChanged if not already covered by a page/field/DSS/etc.
                let is_page_tree = b.as_dict().is_some_and(|dict| dict.is_type("Pages"));
                if !is_page_tree {
                    if old_gen.is_none() && new_gen.is_some() {
                        let refs = trailer_refs.get_or_insert_with(|| TrailerRefs {
                            newer: collect_all_trailer_referenced_numbers(newer),
                            older: collect_all_trailer_referenced_numbers(older),
                        });
                        let is_strictly_unused = refs
                            .newer
                            .as_ref()
                            .is_some_and(|set| !set.contains(&number))
                            && refs
                                .older
                                .as_ref()
                                .is_some_and(|set| !set.contains(&number));
                        if is_strictly_unused {
                            changes.push(RevisionChange::UnusedObjectAdded { number });
                            continue;
                        }
                    }
                    changes.push(RevisionChange::OtherObjectChanged { number });
                }
            }
        }
    }

    RevisionDiff {
        changes,
        changed_objects,
    }
}

/// Collects every object number referenced transitively from `file.trailer()` (including dangling
/// references). Returns `None` if safety caps are exceeded so callers fail closed.
fn collect_all_trailer_referenced_numbers(file: &File) -> Option<BTreeSet<u32>> {
    let mut referenced = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut queue = Vec::new();
    for (_, value) in file.trailer().iter() {
        collect_direct_ref_numbers(value, 0, &mut referenced, &mut queue)?;
    }
    while let Some(id) = queue.pop() {
        if !visited.insert((id.number, id.generation)) {
            continue;
        }
        if visited.len() > MAX_REACHABLE_WALK_OBJECTS {
            return None;
        }
        let object = file.object(id);
        collect_direct_ref_numbers(&object, 0, &mut referenced, &mut queue)?;
    }
    Some(referenced)
}

fn collect_direct_ref_numbers(
    object: &Object,
    depth: usize,
    referenced: &mut BTreeSet<u32>,
    queue: &mut Vec<ObjRef>,
) -> Option<()> {
    if depth > MAX_REACHABLE_WALK_DEPTH {
        return None;
    }
    match object {
        Object::Reference(id) => {
            referenced.insert(id.number);
            if referenced.len() > MAX_REACHABLE_WALK_OBJECTS {
                return None;
            }
            queue.push(*id);
        }
        Object::Array(items) => {
            for item in items.iter() {
                collect_direct_ref_numbers(item, depth + 1, referenced, queue)?;
            }
        }
        Object::Dict(dict) => {
            for (_, value) in dict.iter() {
                collect_direct_ref_numbers(value, depth + 1, referenced, queue)?;
            }
        }
        Object::Stream(stream) => {
            for (_, value) in stream.dict.iter() {
                collect_direct_ref_numbers(value, depth + 1, referenced, queue)?;
            }
        }
        _ => {}
    }
    Some(())
}

/// Finds the byte end of every `startxref ... %%EOF` section in `source`.
pub(super) fn find_revision_ends(source: &[u8]) -> Vec<usize> {
    const MARK: &[u8] = b"%%EOF";
    let mut ends = Vec::new();
    let mut pos = 0;
    while pos + MARK.len() <= source.len() && ends.len() < MAX_REVISIONS {
        let Some(rel) = source[pos..].windows(MARK.len()).position(|w| w == MARK) else {
            break;
        };
        let mark_start = pos + rel;
        let mark_end = mark_start + MARK.len();
        if precedes_valid_startxref(source, mark_start) {
            // Include immediate trailing line endings (\r\n or \n or \r).
            let mut end = mark_end;
            if source.get(end) == Some(&b'\r') {
                end += 1;
            }
            if source.get(end) == Some(&b'\n') {
                end += 1;
            }
            ends.push(end);
        }
        pos = mark_end;
    }
    ends
}

/// Checks whether a `startxref <offset>` precedes `eof_pos` within 128 bytes.
fn precedes_valid_startxref(source: &[u8], eof_pos: usize) -> bool {
    const KEY: &[u8] = b"startxref";
    let window_start = eof_pos.saturating_sub(128);
    let window = &source[window_start..eof_pos];
    let Some(rel) = window.windows(KEY.len()).rposition(|w| w == KEY) else {
        return false;
    };
    let after = &window[rel + KEY.len()..];
    let trimmed = trim_pdf_ws(after);
    if trimmed.is_empty() || !trimmed.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let Ok(text) = std::str::from_utf8(trimmed) else {
        return false;
    };
    let Ok(offset) = text.parse::<usize>() else {
        return false;
    };
    // Offset 0 is used in synthetic test PDFs without an xref table; otherwise check bounds.
    offset == 0 || offset < eof_pos
}

fn trim_pdf_ws(mut bytes: &[u8]) -> &[u8] {
    let is_ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00);
    while let Some((first, rest)) = bytes.split_first() {
        if is_ws(first) {
            bytes = rest;
        } else {
            break;
        }
    }
    while let Some((last, rest)) = bytes.split_last() {
        if is_ws(last) {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

/// Returns `(field_name, byte_range_end)` for every signature in `file`.
fn signature_revision_ends(file: &File) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for field in read_fields(file) {
        if !field.is("Sig") {
            continue;
        }
        let value = file.resolve(&field.value);
        let Some(dict) = value.as_dict() else {
            continue;
        };
        if let Some([_, _, o1, l1]) = read_byte_range(file, dict)
            && let Some(end) = o1.checked_add(l1)
        {
            out.push((field.name, end));
        }
    }
    out
}

/// Reads `/ByteRange [o0 l0 o1 l1]` as four non-negative `usize` values.
pub(super) fn read_byte_range(file: &File, dict: &Dict) -> Option<[usize; 4]> {
    let arr = file.get(dict, "ByteRange");
    let items = arr.as_array()?;
    if items.len() != 4 {
        return None;
    }
    let mut values = [0_usize; 4];
    for (slot, item) in values.iter_mut().zip(items.iter()) {
        let n = file.resolve(item).as_int()?;
        *slot = usize::try_from(n).ok()?;
    }
    Some(values)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FieldKey {
    Ref(u32),
    Inline(usize),
}

fn field_map_by_id(fields: &[Field]) -> BTreeMap<FieldKey, &Field> {
    fields
        .iter()
        .enumerate()
        .map(|(idx, field)| {
            let key = match field.id {
                Some(id) => FieldKey::Ref(id.number),
                None => FieldKey::Inline(idx),
            };
            (key, field)
        })
        .collect()
}

fn has_signature_value(file: &File, field: &Field) -> bool {
    let value = file.resolve(&field.value);
    value
        .as_dict()
        .is_some_and(|dict| dict.contains_key("Contents") && dict.contains_key("ByteRange"))
}

fn is_doc_timestamp(file: &File, field: &Field) -> bool {
    let value = file.resolve(&field.value);
    let Some(dict) = value.as_dict() else {
        return false;
    };
    read::name(file, dict, "Type").as_deref() == Some("DocTimeStamp")
        || read::name(file, dict, "SubFilter").as_deref() == Some("ETSI.RFC3161")
}

fn page_content_differs(cmp: &CompareCtx<'_>, old_page: &Page, new_page: &Page) -> bool {
    let older = cmp.older;
    let newer = cmp.newer;
    let old_content = read::page_content(older, old_page).ok();
    let new_content = read::page_content(newer, new_page).ok();
    if old_content != new_content {
        return true;
    }
    if old_page.media_box(older) != new_page.media_box(newer) {
        return true;
    }
    if old_page.crop_box(older) != new_page.crop_box(newer) {
        return true;
    }
    let old_geom = old_page.geometry(older);
    let new_geom = new_page.geometry(newer);
    if old_geom.rotation() != new_geom.rotation()
        || (old_geom.user_unit() - new_geom.user_unit()).abs() > 1e-6
    {
        return true;
    }

    // Compare direct and inherited `/Resources` deeply (fonts, XObjects, ExtGStates, patterns,
    // shadings, color spaces, property lists) to defeat resource-swapping shadow attacks.
    let old_res = Object::Dict(read::page_resources(older, old_page));
    let new_res = Object::Dict(read::page_resources(newer, new_page));
    if !cmp.is_equal(&old_res, &new_res) {
        return true;
    }

    // Compare `/Rotate`, `/UserUnit`, `/BleedBox`, `/TrimBox`, `/ArtBox`, `/Group`, and any other
    // visual/action page attribute (direct or inherited).
    for key in [
        "Rotate", "UserUnit", "BleedBox", "TrimBox", "ArtBox", "Group", "AA", "B", "Trans", "Dur",
        "PZ", "VP",
    ] {
        let a = old_page.attribute(key).unwrap_or(&Object::Null);
        let b = new_page.attribute(key).unwrap_or(&Object::Null);
        if !cmp.is_equal(a, b) {
            return true;
        }
    }

    // Check any remaining keys on the page dictionary itself (excluding keys handled separately).
    const HANDLED_PAGE_KEYS: [&str; 18] = [
        "Type",
        "Parent",
        "Contents",
        "Resources",
        "MediaBox",
        "CropBox",
        "BleedBox",
        "TrimBox",
        "ArtBox",
        "Rotate",
        "UserUnit",
        "Group",
        "AA",
        "B",
        "Trans",
        "Dur",
        "PZ",
        "VP",
    ];
    let mut extra_keys: BTreeSet<String> = old_page
        .dict()
        .iter()
        .chain(new_page.dict().iter())
        .map(|(k, _)| k.to_text().into_owned())
        .collect();
    for k in HANDLED_PAGE_KEYS {
        extra_keys.remove(k);
    }
    extra_keys.remove("Annots");
    for key in extra_keys {
        let a = old_page.dict().get(&key).unwrap_or(&Object::Null);
        let b = new_page.dict().get(&key).unwrap_or(&Object::Null);
        if !cmp.is_equal(a, b) {
            return true;
        }
    }
    false
}

fn annotations_differ(cmp: &CompareCtx<'_>, old_page: &Page, new_page: &Page) -> bool {
    let extract = |file: &File, page: &Page| -> Vec<Dict> {
        read::array(file, page.dict(), "Annots")
            .into_iter()
            .filter_map(|item| {
                let mut dict = file.resolve(&item).as_dict()?.clone();
                // Widgets are tracked under form fields / signatures (or unowned_widgets_differ).
                if read::name(file, &dict, "Subtype").as_deref() == Some("Widget") {
                    return None;
                }
                dict.remove("P");
                Some(dict)
            })
            .collect()
    };
    let old_annots = extract(cmp.older, old_page);
    let new_annots = extract(cmp.newer, new_page);
    if old_annots.len() != new_annots.len() {
        return true;
    }
    old_annots
        .into_iter()
        .zip(new_annots)
        .any(|(a, b)| !cmp.is_equal(&Object::Dict(Arc::new(a)), &Object::Dict(Arc::new(b))))
}

fn new_annotations_overlap_existing(
    cmp: &CompareCtx<'_>,
    page_index: usize,
    old_page: &Page,
    new_page: &Page,
) -> bool {
    let old_annots: Vec<Dict> = read::array(cmp.older, old_page.dict(), "Annots")
        .into_iter()
        .filter_map(|item| {
            let mut dict = cmp.older.resolve(&item).as_dict()?.clone();
            if read::name(cmp.older, &dict, "Subtype").as_deref() == Some("Widget") {
                return None;
            }
            dict.remove("P");
            Some(dict)
        })
        .collect();

    for item in read::array(cmp.newer, new_page.dict(), "Annots") {
        let Some(dict) = cmp.newer.resolve(&item).as_dict().cloned() else {
            continue;
        };
        if read::name(cmp.newer, &dict, "Subtype").as_deref() == Some("Widget") {
            continue;
        }
        let mut stripped = dict.clone();
        stripped.remove("P");
        let unchanged = old_annots.iter().any(|old_d| {
            cmp.is_equal(
                &Object::Dict(Arc::new(old_d.clone())),
                &Object::Dict(Arc::new(stripped.clone())),
            )
        });
        if unchanged {
            continue;
        }
        if let Some(rect) = read::rect(cmp.newer, &dict, "Rect")
            && !rect.is_empty()
            && rect_overlaps_existing_content_or_widgets(cmp.older, page_index, rect)
        {
            return true;
        }
    }
    false
}

fn field_widgets_overlap_existing(
    older: &File,
    newer: &File,
    field: &Field,
    new_widget_pages: &BTreeMap<u32, Vec<usize>>,
) -> bool {
    for (wid, wdict) in &field.widgets {
        let Some(rect) = read::rect(newer, wdict, "Rect") else {
            continue;
        };
        if rect.is_empty() {
            continue;
        }
        let pages: Vec<usize> = wid
            .and_then(|id| new_widget_pages.get(&id.number).cloned())
            .or_else(|| {
                field
                    .id
                    .and_then(|id| new_widget_pages.get(&id.number).cloned())
            })
            .unwrap_or_else(|| vec![0]);
        for page_index in pages {
            if rect_overlaps_existing_content_or_widgets(older, page_index, rect) {
                return true;
            }
        }
    }
    false
}

/// Checks whether a newly added widget or annotation rectangle (in PDF page user space) overlaps
/// existing page content (text, painted paths, images, forms) or existing widgets on `page_index`.
fn rect_overlaps_existing_content_or_widgets(
    older: &File,
    page_index: usize,
    new_rect: Rect,
) -> bool {
    if new_rect.is_empty() {
        return false;
    }
    let Ok(page) = older.page(page_index) else {
        return false;
    };
    // 1. Check overlap with any existing annotation / signed widget on the page.
    for item in read::array(older, page.dict(), "Annots") {
        if let Some(dict) = older.resolve(&item).as_dict()
            && let Some(existing_rect) = read::rect(older, dict, "Rect")
            && !existing_rect.is_empty()
            && !existing_rect.intersect(new_rect).is_empty()
        {
            return true;
        }
    }
    // 2. Check overlap with painted content in the page's content stream (in PDF user space).
    let Ok(bytes) = read::page_content(older, &page) else {
        return false;
    };
    if bytes.is_empty() {
        return false;
    }
    let resources = read::page_resources(older, &page);
    let xobjects = read::dict(older, &resources, "XObject");
    let mut ctm = Matrix::IDENTITY;
    let mut ctm_stack: Vec<Matrix> = Vec::new();
    let mut text_mat = Matrix::IDENTITY;
    let mut line_mat = Matrix::IDENTITY;
    let mut font_size = 12.0_f32;
    let mut leading = 0.0_f32;
    let mut path_bounds: Option<Rect> = None;

    let include_pt = |bounds: &mut Option<Rect>, pt: Point| {
        let r = Rect::new(pt.x, pt.y, pt.x, pt.y);
        *bounds = Some(match *bounds {
            Some(prev) => prev.enclose(r),
            None => r,
        });
    };

    for op in OperationParser::new(&bytes, older.limits().max_depth).take(50_000) {
        match op {
            Operation::Save => ctm_stack.push(ctm),
            Operation::Restore => {
                if let Some(prev) = ctm_stack.pop() {
                    ctm = prev;
                }
            }
            Operation::Concat(m) => {
                ctm = m.concat(ctm);
            }
            Operation::MoveTo(p) | Operation::LineTo(p) => include_pt(&mut path_bounds, p),
            Operation::CurveTo(p1, p2, p3) => {
                include_pt(&mut path_bounds, p1);
                include_pt(&mut path_bounds, p2);
                include_pt(&mut path_bounds, p3);
            }
            Operation::CurveFromCurrent(p2, p3) | Operation::CurveToFinal(p2, p3) => {
                include_pt(&mut path_bounds, p2);
                include_pt(&mut path_bounds, p3);
            }
            Operation::Rectangle {
                origin,
                width,
                height,
            } => {
                let r = Rect::new(origin.x, origin.y, origin.x + width, origin.y + height);
                path_bounds = Some(match path_bounds {
                    Some(prev) => prev.enclose(r),
                    None => r,
                });
            }
            Operation::PaintPath(painting) => {
                if let Some(pb) = path_bounds.take()
                    && painting != crate::content::PathPainting::Discard
                {
                    let user_rect = ctm.transform_rect(pb);
                    if !user_rect.is_empty() && !user_rect.intersect(new_rect).is_empty() {
                        return true;
                    }
                }
            }
            Operation::BeginText => {
                text_mat = Matrix::IDENTITY;
                line_mat = Matrix::IDENTITY;
            }
            Operation::TextMatrix(m) => {
                text_mat = m;
                line_mat = m;
            }
            Operation::MoveText(pt) => {
                line_mat = Matrix::translate(pt.x, pt.y).concat(line_mat);
                text_mat = line_mat;
            }
            Operation::MoveTextSetLeading(pt) => {
                leading = -pt.y;
                line_mat = Matrix::translate(pt.x, pt.y).concat(line_mat);
                text_mat = line_mat;
            }
            Operation::Leading(l) => leading = l,
            Operation::NextLine => {
                line_mat = Matrix::translate(0.0, -leading).concat(line_mat);
                text_mat = line_mat;
            }
            Operation::Font { size, .. } => {
                font_size = size.abs().max(1.0);
            }
            Operation::ShowText(s) => {
                let n = s.as_bytes().len().max(1) as f32;
                let w = n * 0.5 * font_size;
                let rect = text_mat.concat(ctm).transform_rect(Rect::new(
                    0.0,
                    -0.25 * font_size,
                    w,
                    0.9 * font_size,
                ));
                if !rect.is_empty() && !rect.intersect(new_rect).is_empty() {
                    return true;
                }
                text_mat = Matrix::translate(w, 0.0).concat(text_mat);
            }
            Operation::ShowAdjusted(items) => {
                let mut byte_count = 0usize;
                for item in items.iter() {
                    if let TextItem::Text(s) = item {
                        byte_count += s.as_bytes().len();
                    }
                }
                if byte_count > 0 {
                    let w = (byte_count as f32) * 0.5 * font_size;
                    let rect = text_mat.concat(ctm).transform_rect(Rect::new(
                        0.0,
                        -0.25 * font_size,
                        w,
                        0.9 * font_size,
                    ));
                    if !rect.is_empty() && !rect.intersect(new_rect).is_empty() {
                        return true;
                    }
                    text_mat = Matrix::translate(w, 0.0).concat(text_mat);
                }
            }
            Operation::NextLineShow(s) | Operation::NextLineShowSpaced { text: s, .. } => {
                line_mat = Matrix::translate(0.0, -leading).concat(line_mat);
                text_mat = line_mat;
                let n = s.as_bytes().len().max(1) as f32;
                let w = n * 0.5 * font_size;
                let rect = text_mat.concat(ctm).transform_rect(Rect::new(
                    0.0,
                    -0.25 * font_size,
                    w,
                    0.9 * font_size,
                ));
                if !rect.is_empty() && !rect.intersect(new_rect).is_empty() {
                    return true;
                }
                text_mat = Matrix::translate(w, 0.0).concat(text_mat);
            }
            Operation::XObject(name) => {
                let local_rect = xobjects
                    .get_bytes(name.as_bytes())
                    .and_then(|obj| {
                        let Object::Stream(stream) = older.resolve(obj) else {
                            return None;
                        };
                        if read::name(older, &stream.dict, "Subtype").as_deref() == Some("Form") {
                            let bbox = read::rect(older, &stream.dict, "BBox")?;
                            let mat = read::matrix(older, &stream.dict, "Matrix");
                            Some(mat.transform_rect(bbox))
                        } else {
                            Some(Rect::new(0.0, 0.0, 1.0, 1.0))
                        }
                    })
                    .unwrap_or_else(|| Rect::new(0.0, 0.0, 1.0, 1.0));
                let user_rect = ctm.transform_rect(local_rect);
                if !user_rect.is_empty() && !user_rect.intersect(new_rect).is_empty() {
                    return true;
                }
            }
            Operation::InlineImage(_) => {
                let user_rect = ctm.transform_rect(Rect::new(0.0, 0.0, 1.0, 1.0));
                if !user_rect.is_empty() && !user_rect.intersect(new_rect).is_empty() {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn classify_non_widget_annotations(file: &File, page: &Page, seen: &mut BTreeSet<(u32, u16)>) {
    for item in read::array(file, page.dict(), "Annots") {
        let Some(dict) = file.resolve(&item).as_dict().cloned() else {
            continue;
        };
        if read::name(file, &dict, "Subtype").as_deref() == Some("Widget") {
            continue;
        }
        if let Some(id) = item.as_reference() {
            seen.insert((id.number, id.generation));
        }
        collect_referenced_objects(file, dict.get("AP"), seen, 0);
        if let Some(popup_id) = dict.get("Popup").and_then(Object::as_reference) {
            seen.insert((popup_id.number, popup_id.generation));
        }
    }
}

fn collect_field_widget_ids(fields: &[Field]) -> BTreeSet<u32> {
    let mut ids = BTreeSet::new();
    for field in fields {
        if let Some(id) = field.id {
            ids.insert(id.number);
        }
        for (wid, _) in &field.widgets {
            if let Some(id) = wid {
                ids.insert(id.number);
            }
        }
    }
    ids
}

fn map_widgets_to_pages(file: &File) -> BTreeMap<u32, Vec<usize>> {
    let mut map: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for page_index in 0..file.page_count() {
        let Ok(page) = file.page(page_index) else {
            continue;
        };
        for item in read::array(file, page.dict(), "Annots") {
            if let Some(id) = item.as_reference() {
                let pages = map.entry(id.number).or_default();
                if !pages.contains(&page_index) {
                    pages.push(page_index);
                }
            }
        }
    }
    map
}

fn unowned_widgets_differ(
    cmp: &CompareCtx<'_>,
    old_page: &Page,
    old_acro_widgets: &BTreeSet<u32>,
    new_page: &Page,
    new_acro_widgets: &BTreeSet<u32>,
) -> bool {
    let collect_unowned = |file: &File, page: &Page, owned: &BTreeSet<u32>| -> Vec<Dict> {
        read::array(file, page.dict(), "Annots")
            .into_iter()
            .filter_map(|item| {
                if let Some(id) = item.as_reference()
                    && owned.contains(&id.number)
                {
                    return None;
                }
                let mut dict = file.resolve(&item).as_dict()?.clone();
                if read::name(file, &dict, "Subtype").as_deref() != Some("Widget") {
                    return None;
                }
                dict.remove("P");
                Some(dict)
            })
            .collect()
    };
    let a = collect_unowned(cmp.older, old_page, old_acro_widgets);
    let b = collect_unowned(cmp.newer, new_page, new_acro_widgets);
    if a.len() != b.len() {
        return true;
    }
    a.into_iter()
        .zip(b)
        .any(|(da, db)| !cmp.is_equal(&Object::Dict(Arc::new(da)), &Object::Dict(Arc::new(db))))
}

fn existing_sig_widget_rect_changed(
    older: &File,
    old_field: &Field,
    newer: &File,
    new_field: &Field,
) -> bool {
    if old_field.widgets.len() != new_field.widgets.len() {
        return true;
    }
    for ((old_id, old_w), (new_id, new_w)) in old_field.widgets.iter().zip(&new_field.widgets) {
        if old_id.map(|i| i.number) != new_id.map(|i| i.number) {
            return true;
        }
        if read::rect(older, old_w, "Rect") != read::rect(newer, new_w, "Rect") {
            return true;
        }
    }
    false
}

fn widgets_geometry_or_flags_differ(
    cmp: &CompareCtx<'_>,
    old_field: &Field,
    new_field: &Field,
) -> bool {
    if old_field.widgets.len() != new_field.widgets.len() {
        return true;
    }
    for ((old_id, old_w), (new_id, new_w)) in old_field.widgets.iter().zip(&new_field.widgets) {
        if old_id.map(|i| i.number) != new_id.map(|i| i.number) {
            return true;
        }
        if read::rect(cmp.older, old_w, "Rect") != read::rect(cmp.newer, new_w, "Rect") {
            return true;
        }
        if read::int(cmp.older, old_w, "F").unwrap_or(0)
            != read::int(cmp.newer, new_w, "F").unwrap_or(0)
        {
            return true;
        }
        for key in ["MK", "BS", "Border", "C", "A", "AA", "OC"] {
            let a = old_w.get(key).unwrap_or(&Object::Null);
            let b = new_w.get(key).unwrap_or(&Object::Null);
            if !cmp.is_equal(a, b) {
                return true;
            }
        }
    }
    false
}

fn widgets_appearance_or_state_differ(
    cmp: &CompareCtx<'_>,
    old_field: &Field,
    new_field: &Field,
) -> bool {
    if old_field.widgets.len() != new_field.widgets.len() {
        return true;
    }
    for ((_, old_w), (_, new_w)) in old_field.widgets.iter().zip(&new_field.widgets) {
        for key in ["AP", "AS"] {
            let a = old_w.get(key).unwrap_or(&Object::Null);
            let b = new_w.get(key).unwrap_or(&Object::Null);
            if !cmp.is_equal(a, b) {
                return true;
            }
        }
    }
    false
}

fn widgets_visually_differ(cmp: &CompareCtx<'_>, old_field: &Field, new_field: &Field) -> bool {
    widgets_geometry_or_flags_differ(cmp, old_field, new_field)
        || widgets_appearance_or_state_differ(cmp, old_field, new_field)
}

fn field_non_value_entries_differ(
    cmp: &CompareCtx<'_>,
    old_field: &Field,
    new_field: &Field,
) -> bool {
    for key in ["FT", "Ff", "DV", "Opt", "MaxLen", "DA", "Q", "DS", "RV"] {
        let a = old_field.dict.get(key).unwrap_or(&Object::Null);
        let b = new_field.dict.get(key).unwrap_or(&Object::Null);
        if !cmp.is_equal(a, b) {
            return true;
        }
    }
    false
}

fn classify_field_appearances(file: &File, field: &Field, seen: &mut BTreeSet<(u32, u16)>) {
    collect_referenced_objects(file, field.dict.get("AP"), seen, 0);
    for (_, w) in &field.widgets {
        collect_referenced_objects(file, w.get("AP"), seen, 0);
    }
}

fn flag_field_pages(
    old_field: Option<&Field>,
    new_field: Option<&Field>,
    old_widget_pages: &BTreeMap<u32, Vec<usize>>,
    new_widget_pages: &BTreeMap<u32, Vec<usize>>,
    flagged: &mut BTreeSet<usize>,
) {
    let mut any = false;
    let mut record = |file_pages: &BTreeMap<u32, Vec<usize>>, field: &Field| {
        if let Some(fid) = field.id
            && let Some(pages) = file_pages.get(&fid.number)
        {
            for &p in pages {
                flagged.insert(p);
                any = true;
            }
        }
        for (wid, _) in &field.widgets {
            if let Some(id) = wid
                && let Some(pages) = file_pages.get(&id.number)
            {
                for &p in pages {
                    flagged.insert(p);
                    any = true;
                }
            }
        }
    };
    if let Some(of) = old_field {
        record(old_widget_pages, of);
    }
    if let Some(nf) = new_field {
        record(new_widget_pages, nf);
    }
    if !any {
        flagged.insert(0);
    }
}

fn classify_acroform(
    cmp: &CompareCtx<'_>,
    old_root: &Dict,
    new_root: &Dict,
    allow_dr_growth: bool,
    classified: &mut BTreeSet<(u32, u16)>,
    changes: &mut Vec<RevisionChange>,
) {
    let older = cmp.older;
    let newer = cmp.newer;
    if let Some(id) = new_root.get("AcroForm").and_then(Object::as_reference) {
        classified.insert((id.number, id.generation));
    }
    let old_acro = older
        .get(old_root, "AcroForm")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    let new_acro = newer
        .get(new_root, "AcroForm")
        .as_dict()
        .cloned()
        .unwrap_or_default();

    // Detect any tampering with `/AcroForm /XFA`, `/NeedAppearances`, `/DA`, or `/Q`.
    for (key, label) in [
        ("XFA", "AcroForm.XFA"),
        ("NeedAppearances", "AcroForm.NeedAppearances"),
        ("DA", "AcroForm.DA"),
        ("Q", "AcroForm.Q"),
    ] {
        if !cmp.is_equal(
            old_acro.get(key).unwrap_or(&Object::Null),
            new_acro.get(key).unwrap_or(&Object::Null),
        ) {
            changes.push(RevisionChange::CatalogEntryChanged { key: label.into() });
        } else if key == "XFA" {
            collect_referenced_objects(newer, new_acro.get("XFA"), classified, 0);
        }
    }

    // Check `/DR` (both inline and indirect). Allow purely additive resource additions only when
    // legitimate appearance updates happened; otherwise report `/AcroForm /DR` tampering.
    let old_dr = old_acro.get("DR").unwrap_or(&Object::Null);
    let new_dr = new_acro.get("DR").unwrap_or(&Object::Null);
    let dr_unchanged = cmp.is_equal(old_dr, new_dr);
    if dr_unchanged || (allow_dr_growth && dr_grew_additively(cmp, old_dr, new_dr)) {
        collect_referenced_objects(newer, new_acro.get("DR"), classified, 0);
    } else {
        changes.push(RevisionChange::CatalogEntryChanged {
            key: "AcroForm.DR".into(),
        });
    }

    // Classify intermediate field group nodes along `/Fields` -> `/Kids`.
    if let Some(fields_arr) = newer.get(&new_acro, "Fields").as_array() {
        let mut stack: Vec<(Object, usize)> =
            fields_arr.iter().map(|o| (o.clone(), 0_usize)).collect();
        let mut visited = BTreeSet::new();
        while let Some((obj, depth)) = stack.pop() {
            if depth > 64 {
                continue;
            }
            if let Some(id) = obj.as_reference() {
                if !visited.insert((id.number, id.generation)) {
                    continue;
                }
                classified.insert((id.number, id.generation));
            }
            if let Object::Dict(dict) = newer.resolve(&obj)
                && let Object::Array(kids) = newer.get(&dict, "Kids")
            {
                for kid in kids.iter() {
                    stack.push((kid.clone(), depth + 1));
                }
            }
        }
    }
}

/// Returns `true` when every resource entry present in `old_dr` still exists with an equal value
/// in `new_dr` (so `/DR` only gained new entries for regenerated appearances).
fn dr_grew_additively(cmp: &CompareCtx<'_>, old_dr: &Object, new_dr: &Object) -> bool {
    let old_res = cmp.older.resolve(old_dr);
    if matches!(old_res, Object::Null) {
        return true;
    }
    let Some(old_dict) = old_res.as_dict() else {
        return false;
    };
    let Some(new_dict) = cmp.newer.resolve(new_dr).as_dict().cloned() else {
        return false;
    };
    for (cat_key, old_val) in old_dict.iter() {
        let Some(new_val) = new_dict.get_bytes(cat_key.as_bytes()) else {
            return false;
        };
        if let (Some(old_sub), Some(new_sub)) = (
            cmp.older.resolve(old_val).as_dict(),
            cmp.newer.resolve(new_val).as_dict(),
        ) {
            for (k, v) in old_sub.iter() {
                let Some(nv) = new_sub.get_bytes(k.as_bytes()) else {
                    return false;
                };
                if !cmp.is_equal(v, nv) {
                    return false;
                }
            }
        } else if !cmp.is_equal(old_val, new_val) {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompareOutcome {
    Equal,
    Different,
    BudgetExceeded,
}

struct CompareCtx<'a> {
    older: &'a File,
    newer: &'a File,
    old_pages: BTreeMap<u32, usize>,
    new_pages: BTreeMap<u32, usize>,
}

impl<'a> CompareCtx<'a> {
    fn new(older: &'a File, newer: &'a File) -> Self {
        let index_pages = |file: &File| -> BTreeMap<u32, usize> {
            let mut map = BTreeMap::new();
            for i in 0..file.page_count() {
                if let Ok(page) = file.page(i)
                    && let Some(id) = page.id()
                {
                    map.insert(id.number, i);
                }
            }
            map
        };
        Self {
            older,
            newer,
            old_pages: index_pages(older),
            new_pages: index_pages(newer),
        }
    }

    fn is_equal(&self, a: &Object, b: &Object) -> bool {
        self.compare(a, b) == CompareOutcome::Equal
    }

    /// Compares two PDF objects iteratively. References to `/Type /Page` objects are compared by
    /// page object number and page index without recursing into `/Page -> /Annots`, `/Next`
    /// sibling chains do not increase recursion depth, and hitting the traversal cap fails closed
    /// with [`CompareOutcome::BudgetExceeded`].
    fn compare(&self, a: &Object, b: &Object) -> CompareOutcome {
        let mut seen: BTreeSet<((u32, u16), (u32, u16))> = BTreeSet::new();
        let mut budget = MAX_COMPARE_PAIRS;
        let mut stack: Vec<(Object, Object, usize)> = vec![(a.clone(), b.clone(), 0)];

        while let Some((cur_a, cur_b, depth)) = stack.pop() {
            if budget == 0 || depth > MAX_COMPARE_DEPTH {
                return CompareOutcome::BudgetExceeded;
            }
            budget -= 1;

            if let (Object::Reference(ia), Object::Reference(ib)) = (&cur_a, &cur_b) {
                let pa = self.old_pages.get(&ia.number);
                let pb = self.new_pages.get(&ib.number);
                if pa.is_some() || pb.is_some() {
                    if ia.number == ib.number && pa == pb {
                        continue;
                    }
                    return CompareOutcome::Different;
                }
                if !seen.insert(((ia.number, ia.generation), (ib.number, ib.generation))) {
                    continue;
                }
                let oa = self.older.object(*ia);
                let ob = self.newer.object(*ib);
                stack.push((oa, ob, depth));
                continue;
            }

            // If only one side is a reference to a `/Type /Page`, they cannot match.
            if let Object::Reference(ia) = &cur_a
                && self.old_pages.contains_key(&ia.number)
            {
                return CompareOutcome::Different;
            }
            if let Object::Reference(ib) = &cur_b
                && self.new_pages.contains_key(&ib.number)
            {
                return CompareOutcome::Different;
            }

            let ra = self.older.resolve(&cur_a);
            let rb = self.newer.resolve(&cur_b);
            match (&ra, &rb) {
                (Object::Null, Object::Null) => {}
                (Object::Bool(x), Object::Bool(y)) if x == y => {}
                (Object::Int(x), Object::Int(y)) if x == y => {}
                (Object::Real(x), Object::Real(y)) if x == y => {}
                (Object::Int(x), Object::Real(y)) if (*x as f64) == y.value() => {}
                (Object::Real(x), Object::Int(y)) if x.value() == (*y as f64) => {}
                (Object::Name(x), Object::Name(y)) if x == y => {}
                (Object::String(x), Object::String(y)) if x == y => {}
                (Object::Array(xa), Object::Array(xb)) => {
                    if xa.len() != xb.len() {
                        return CompareOutcome::Different;
                    }
                    for (va, vb) in xa.iter().zip(xb.iter()).rev() {
                        stack.push((va.clone(), vb.clone(), depth + 1));
                    }
                }
                (Object::Dict(da), Object::Dict(db)) => {
                    enqueue_dict_pairs(da, db, &[], depth, &mut stack);
                }
                (Object::Stream(sa), Object::Stream(sb)) => {
                    let da = self.older.stream_bytes(sa);
                    let db = self.newer.stream_bytes(sb);
                    let bytes_match = if da.error.is_none() && db.error.is_none() {
                        da.data == db.data
                    } else {
                        self.older.stream_raw(sa) == self.newer.stream_raw(sb)
                    };
                    if !bytes_match {
                        return CompareOutcome::Different;
                    }
                    enqueue_dict_pairs(
                        &sa.dict,
                        &sb.dict,
                        &["Length", "Filter", "DecodeParms"],
                        depth,
                        &mut stack,
                    );
                }
                _ => return CompareOutcome::Different,
            }
        }
        CompareOutcome::Equal
    }
}

fn enqueue_dict_pairs(
    da: &Dict,
    db: &Dict,
    skip_keys: &[&str],
    depth: usize,
    stack: &mut Vec<(Object, Object, usize)>,
) {
    let mut keys: BTreeSet<&[u8]> = BTreeSet::new();
    for (k, _) in da.iter() {
        if !skip_keys.iter().any(|s| s.as_bytes() == k.as_bytes()) {
            keys.insert(k.as_bytes());
        }
    }
    for (k, _) in db.iter() {
        if !skip_keys.iter().any(|s| s.as_bytes() == k.as_bytes()) {
            keys.insert(k.as_bytes());
        }
    }
    for key in keys {
        let va = da.get_bytes(key).cloned().unwrap_or(Object::Null);
        let vb = db.get_bytes(key).cloned().unwrap_or(Object::Null);
        // Sibling `/Next`/`/Prev` links (such as outline items) traverse iteratively without consuming depth.
        let next_depth = if key == b"Next" || key == b"Prev" {
            depth
        } else {
            depth + 1
        };
        stack.push((va, vb, next_depth));
    }
}

fn streams_equal(older: &File, a: &Object, newer: &File, b: &Object) -> bool {
    match (a, b) {
        (Object::Null, Object::Null) => true,
        (Object::Stream(sa), Object::Stream(sb)) => {
            older.stream_bytes(sa).data == newer.stream_bytes(sb).data
        }
        _ => a == b,
    }
}

fn objects_equal(older: &File, a: &Object, newer: &File, b: &Object) -> bool {
    match (a, b) {
        (Object::Stream(sa), Object::Stream(sb)) => {
            sa.dict == sb.dict && older.stream_raw(sa) == newer.stream_raw(sb)
        }
        _ => a == b,
    }
}

fn collect_referenced_objects(
    file: &File,
    object: Option<&Object>,
    seen: &mut BTreeSet<(u32, u16)>,
    depth: usize,
) {
    const MAX_DEPTH: usize = 16;
    if depth >= MAX_DEPTH {
        return;
    }
    let Some(object) = object else {
        return;
    };
    match object {
        Object::Reference(id) => {
            if seen.insert((id.number, id.generation)) {
                let resolved = file.object(*id);
                collect_referenced_objects(file, Some(&resolved), seen, depth + 1);
            }
        }
        Object::Array(items) => {
            for item in items.iter() {
                collect_referenced_objects(file, Some(item), seen, depth + 1);
            }
        }
        Object::Dict(dict) => {
            for (_, value) in dict.iter() {
                collect_referenced_objects(file, Some(value), seen, depth + 1);
            }
        }
        Object::Stream(stream) => {
            for (_, value) in stream.dict.iter() {
                collect_referenced_objects(file, Some(value), seen, depth + 1);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protect::testing::page_file;
    use crate::syntax::write::{WriteMode, WriteOptions, write};
    use crate::syntax::{Edit, PdfString};

    #[test]
    fn lists_and_extracts_incremental_revisions() {
        let base = page_file("", "BT ET", "");
        let v1_bytes = write(&base, &WriteOptions::default()).expect("writes v1");
        let v1 = File::open(Arc::from(v1_bytes.clone()), &OpenOptions::default()).expect("opens");

        let mut edit = Edit::new(&v1);
        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Updated"));
        let info_id = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_id.into()));
        let v2_bytes = write(
            &edit.commit(),
            &WriteOptions {
                mode: WriteMode::Incremental,
                ..WriteOptions::default()
            },
        )
        .expect("writes v2");
        let v2 = File::open(Arc::from(v2_bytes), &OpenOptions::default()).expect("opens v2");

        let list = revisions(&v2);
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(list[0].byte_range, 0..v1_bytes.len());
        let extracted = extract_revision(&v2, 0).expect("rev 0");
        assert_eq!(extracted, v1_bytes);

        let reopened = open_revision(&v2, 0, &OpenOptions::default()).expect("opens rev 0");
        let diff = diff_revisions(&reopened, &v2);
        assert!(diff.changes.contains(&RevisionChange::MetadataChanged));
    }

    #[test]
    fn detects_shadow_attacks_on_resources_inherited_pages_boxes_rotation_and_widgets() {
        use crate::protect::testing::{open_text, page_file_with, stream};
        use crate::syntax::Stream;

        let inc_save = |file: &File| -> File {
            let bytes = write(
                file,
                &WriteOptions {
                    mode: WriteMode::Incremental,
                    ..WriteOptions::default()
                },
            )
            .expect("incremental write");
            File::open(Arc::from(bytes), &OpenOptions::default()).expect("reopens")
        };

        // 1. Resource-swap shadow attack: two images pre-exist before signing; incremental update
        // swaps page /Resources /XObject /Im1 from 6 0 R to 7 0 R without touching /Contents!
        let im_orig = stream(
            "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray",
            "\x10",
        );
        let im_shadow = stream(
            "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray",
            "\x70",
        );
        let base_raw = format!(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Resources<</XObject<</Im1 6 0 R>>>>/Contents 5 0 R>>endobj \
             5 0 obj{}endobj \
             6 0 obj{im_orig}endobj \
             7 0 obj{im_shadow}endobj",
            stream("", "q 100 0 0 100 0 0 cm /Im1 Do Q")
        );
        let v1_bytes = write(&open_text(&base_raw), &WriteOptions::default()).expect("v1");
        let v1 = File::open(Arc::from(v1_bytes), &OpenOptions::default()).expect("opens v1");

        let mut edit = Edit::new(&v1);
        let page_id = v1.page(0).expect("page").id().expect("page id");
        let mut xobjs = Dict::new();
        xobjs.set("Im1", ObjRef::new(7, 0));
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        edit.update_dict(page_id, |d| d.set("Resources", res))
            .expect("swaps resource");
        let v2_res = inc_save(&edit.commit());
        let diff_res = diff_revisions(&v1, &v2_res);
        assert!(
            diff_res
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 }),
            "expected PageContentChanged for /Resources swap, got {diff_res:?}"
        );

        // 2. Inherited /Pages /Resources modification & /Rotate / /UserUnit / /TrimBox changes.
        let mut edit_tree = Edit::new(&v1);
        edit_tree
            .update_dict(ObjRef::new(2, 0), |d| d.set("Rotate", 90))
            .expect("rotates parent Pages node");
        let v2_rot = inc_save(&edit_tree.commit());
        assert!(
            diff_revisions(&v1, &v2_rot)
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 })
        );

        let mut edit_box = Edit::new(&v1);
        edit_box
            .update_dict(page_id, |d| {
                d.set("UserUnit", 2);
                d.set(
                    "TrimBox",
                    vec![
                        Object::Int(5),
                        Object::Int(5),
                        Object::Int(95),
                        Object::Int(95),
                    ],
                );
            })
            .expect("updates UserUnit & TrimBox");
        let v2_box = inc_save(&edit_box.commit());
        assert!(
            diff_revisions(&v1, &v2_box)
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 })
        );

        // 3. Widget appearance/rect tampering without value update vs legitimate value update.
        let ap_v1 = stream("/Type/XObject/Subtype/Form/BBox[0 0 80 20]", "0 g");
        let field_doc = page_file_with(
            "/AcroForm<</Fields[6 0 R]>>",
            "/Annots[6 0 R]",
            "BT ET",
            &format!(
                "5 0 obj{ap_v1}endobj \
                 6 0 obj<</Type/Annot/Subtype/Widget/FT/Tx/T(amount)/V($90)/Rect[10 10 90 30]/F 4/AP<</N 5 0 R>>>>endobj"
            ),
        );
        let fv1_bytes = write(&field_doc, &WriteOptions::default()).expect("fv1");
        let fv1 = File::open(Arc::from(fv1_bytes), &OpenOptions::default()).expect("opens fv1");

        // Tamper with widget /AP while leaving /V ($90) unchanged -> must report PageContentChanged!
        let mut tamper_ap = Edit::new(&fv1);
        let mut fake_form = Dict::new();
        fake_form.set("Type", Object::name("XObject"));
        fake_form.set("Subtype", Object::name("Form"));
        fake_form.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(80),
                Object::Int(20),
            ],
        );
        let fake_ap = tamper_ap.add(Stream::new(fake_form, b"1 0 0 rg 0 0 80 20 re f".to_vec()));
        tamper_ap
            .update_dict(ObjRef::new(6, 0), |d| {
                let mut ap = Dict::new();
                ap.set("N", fake_ap);
                d.set("AP", ap);
            })
            .expect("tampers AP");
        let fv2_tampered = inc_save(&tamper_ap.commit());
        let diff_tamper = diff_revisions(&fv1, &fv2_tampered);
        assert!(
            diff_tamper
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 }),
            "non-value widget /AP spoof must report PageContentChanged: {diff_tamper:?}"
        );

        // Legitimate form fill: /V changes to ($120) and /AP updates while /Rect and /F stay intact.
        let mut legit_fill = Edit::new(&fv1);
        let mut new_form = Dict::new();
        new_form.set("Type", Object::name("XObject"));
        new_form.set("Subtype", Object::name("Form"));
        new_form.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(80),
                Object::Int(20),
            ],
        );
        let new_ap = legit_fill.add(Stream::new(new_form, b"0.2 g".to_vec()));
        legit_fill
            .update_dict(ObjRef::new(6, 0), |d| {
                d.set("V", PdfString::from_text("$120"));
                let mut ap = Dict::new();
                ap.set("N", new_ap);
                d.set("AP", ap);
            })
            .expect("fills field");
        let fv2_legit = inc_save(&legit_fill.commit());
        let diff_legit = diff_revisions(&fv1, &fv2_legit);
        assert_eq!(
            diff_legit.changes,
            vec![RevisionChange::FormFieldChanged {
                field: "amount".into()
            }],
            "legitimate form fill with regenerated AP must only report FormFieldChanged: {diff_legit:?}"
        );
    }

    #[test]
    fn detects_duplicate_field_name_spoof_and_allows_second_sig_with_long_outlines() {
        use crate::protect::testing::{open_text, page_file_with};

        let inc_save = |file: &File| -> File {
            let bytes = write(
                file,
                &WriteOptions {
                    mode: WriteMode::Incremental,
                    ..WriteOptions::default()
                },
            )
            .expect("incremental write");
            File::open(Arc::from(bytes), &OpenOptions::default()).expect("reopens")
        };

        // 1. N-04: adding a second field with the same `/T` name ("amount") placed FIRST in
        // `/AcroForm /Fields` must be caught as a disallowed modification.
        let field_doc = page_file_with(
            "/AcroForm<</Fields[5 0 R]>>",
            "/Annots[5 0 R]",
            "BT ET",
            "5 0 obj<</Type/Annot/Subtype/Widget/FT/Tx/T(amount)/V($90)/Rect[10 10 90 30]>>endobj",
        );
        let fv1_bytes = write(&field_doc, &WriteOptions::default()).expect("fv1");
        let fv1 = File::open(Arc::from(fv1_bytes), &OpenOptions::default()).expect("opens fv1");

        let mut spoof = Edit::new(&fv1);
        let mut fake_widget = Dict::new();
        fake_widget.set("Type", Object::name("Annot"));
        fake_widget.set("Subtype", Object::name("Widget"));
        fake_widget.set("FT", Object::name("Tx"));
        fake_widget.set("T", PdfString::from_text("amount"));
        fake_widget.set("V", PdfString::from_text("$99999"));
        fake_widget.set(
            "Rect",
            vec![
                Object::Int(10),
                Object::Int(40),
                Object::Int(90),
                Object::Int(60),
            ],
        );
        let fake_id = spoof.add(fake_widget);
        let page_id = fv1.page(0).expect("p0").id().expect("p0 id");
        spoof
            .update_dict(page_id, |d| {
                d.set(
                    "Annots",
                    vec![Object::from(fake_id), ObjRef::new(5, 0).into()],
                );
            })
            .expect("updates annots");
        spoof.update_root(|r| {
            let mut acro = Dict::new();
            acro.set(
                "Fields",
                vec![Object::from(fake_id), ObjRef::new(5, 0).into()],
            );
            r.set("AcroForm", acro);
        });
        let fv2 = inc_save(&spoof.commit());
        let diff_spoof = diff_revisions(&fv1, &fv2);
        assert!(
            diff_spoof
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 }),
            "duplicate-name field spoof must flag PageContentChanged: {diff_spoof:?}"
        );
        assert!(
            diff_spoof.changes.iter().any(|c| matches!(
                c,
                RevisionChange::CatalogEntryChanged { key } if key.contains("DuplicateField(amount)")
            )),
            "expected DuplicateField(amount), got: {diff_spoof:?}"
        );

        // 2. N-14: long outline chain (>70 siblings referencing page 3 0 R) must NOT fail when a
        // new signature widget is appended to page 0 `/Annots`.
        let mut objects_str = String::from(
            "1 0 obj<</Type/Catalog/Pages 2 0 R/Outlines 10 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 200]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Contents 4 0 R>>endobj \
             4 0 obj<</Length 5>>stream\nBT ET\nendstream endobj \
             10 0 obj<</Type/Outlines/First 11 0 R/Last 85 0 R/Count 75>>endobj ",
        );
        for num in 11_u32..=85 {
            let next_part = if num < 85 {
                format!("/Next {} 0 R", num + 1)
            } else {
                String::new()
            };
            objects_str.push_str(&format!(
                "{num} 0 obj<</Title(Bookmark {num})/Parent 10 0 R{next_part}/Dest[3 0 R/Fit]>>endobj "
            ));
        }
        let base_outlined = open_text(&objects_str);
        let ov1_bytes = write(&base_outlined, &WriteOptions::default()).expect("ov1");
        let ov1 = File::open(Arc::from(ov1_bytes), &OpenOptions::default()).expect("opens ov1");

        let mut add_sig = Edit::new(&ov1);
        let mut sig_val = Dict::new();
        sig_val.set("Type", Object::name("Sig"));
        sig_val.set("ByteRange", vec![0.into(), 10.into(), 20.into(), 30.into()]);
        sig_val.set("Contents", PdfString::new_hex([0xAB_u8; 8]));
        let sig_val_ref = add_sig.add(sig_val);

        let mut sig_widget = Dict::new();
        sig_widget.set("Type", Object::name("Annot"));
        sig_widget.set("Subtype", Object::name("Widget"));
        sig_widget.set("FT", Object::name("Sig"));
        sig_widget.set("T", PdfString::from_text("Sig2"));
        sig_widget.set("V", sig_val_ref);
        sig_widget.set("Rect", vec![0.into(), 0.into(), 0.into(), 0.into()]);
        let sig_widget_ref = add_sig.add(sig_widget);

        let op0 = ov1.page(0).expect("p0").id().expect("p0 id");
        add_sig
            .update_dict(op0, |d| d.set("Annots", vec![Object::from(sig_widget_ref)]))
            .expect("adds sig widget to page");
        add_sig.update_root(|r| {
            let mut acro = Dict::new();
            acro.set("Fields", vec![Object::from(sig_widget_ref)]);
            r.set("AcroForm", acro);
        });
        let ov2 = inc_save(&add_sig.commit());
        let diff_outlines = diff_revisions(&ov1, &ov2);
        assert!(
            !diff_outlines.changes.iter().any(|c| matches!(
                c,
                RevisionChange::CatalogEntryChanged { key } if key.starts_with("Outlines")
            )),
            "adding signature must not flag Outlines as changed: {diff_outlines:?}"
        );
        assert!(
            diff_outlines
                .changes
                .contains(&RevisionChange::SignatureAdded {
                    field: "Sig2".into()
                }),
            "expected SignatureAdded, got: {diff_outlines:?}"
        );
    }

    #[test]
    fn detects_perms_tampering_form_metadata_tampering_and_nonzero_generation_changes() {
        use crate::protect::testing::{open_text, page_file_with};

        let inc_save = |file: &File| -> File {
            let bytes = write(
                file,
                &WriteOptions {
                    mode: WriteMode::Incremental,
                    ..WriteOptions::default()
                },
            )
            .expect("incremental write");
            File::open(Arc::from(bytes), &OpenOptions::default()).expect("reopens")
        };

        // 1. /Root /Perms addition + smuggled modified object under /Perms must NOT be silenced.
        let base = page_file_with(
            "/AcroForm<</Fields[5 0 R]>>",
            "/Annots[5 0 R]",
            "BT ET",
            "5 0 obj<</Type/Annot/Subtype/Widget/FT/Tx/T(note)/Ff 1/V(locked)/Rect[10 10 90 30]>>endobj \
             6 0 obj<</Payload(clean)>>endobj",
        );
        let v1_bytes = write(&base, &WriteOptions::default()).expect("v1");
        let v1 = File::open(Arc::from(v1_bytes), &OpenOptions::default()).expect("opens v1");

        let mut perms_tamper = Edit::new(&v1);
        perms_tamper
            .update_dict(ObjRef::new(6, 0), |d| {
                d.set("Payload", PdfString::from_text("smuggled"));
            })
            .expect("mutates obj 6");
        perms_tamper.update_root(|r| {
            let mut perms = Dict::new();
            perms.set("Smuggled", ObjRef::new(6, 0));
            r.set("Perms", perms);
        });
        let v2_perms = inc_save(&perms_tamper.commit());
        let diff_perms = diff_revisions(&v1, &v2_perms);
        assert!(
            diff_perms
                .changes
                .contains(&RevisionChange::CatalogEntryChanged {
                    key: "Perms".into()
                }),
            "expected CatalogEntryChanged(Perms), got {diff_perms:?}"
        );
        assert!(
            diff_perms
                .changes
                .contains(&RevisionChange::OtherObjectChanged { number: 6 }),
            "smuggled object under /Perms must still emit OtherObjectChanged: {diff_perms:?}"
        );

        // 2. Clearing ReadOnly /Ff (form metadata tampering) must emit PageContentChanged.
        let mut meta_tamper = Edit::new(&v1);
        meta_tamper
            .update_dict(ObjRef::new(5, 0), |d| {
                d.set("Ff", 0);
                d.set("V", PdfString::from_text("unlocked"));
            })
            .expect("clears Ff");
        let v2_meta = inc_save(&meta_tamper.commit());
        let diff_meta = diff_revisions(&v1, &v2_meta);
        assert!(
            diff_meta
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 }),
            "clearing /Ff must flag PageContentChanged: {diff_meta:?}"
        );

        // 3. Object with non-zero generation modified in later revision is detected.
        let gen_v1 = open_text(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R>>endobj \
             5 2 obj<</Secret(old)>>endobj",
        );
        let gen_v2 = open_text(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R>>endobj \
             5 2 obj<</Secret(new)>>endobj",
        );
        let diff_gen = diff_revisions(&gen_v1, &gen_v2);
        assert!(
            diff_gen.changed_objects.contains(&5),
            "expected generation-2 object 5 in changed_objects: {diff_gen:?}"
        );
        assert!(
            diff_gen
                .changes
                .contains(&RevisionChange::OtherObjectChanged { number: 5 }),
            "expected OtherObjectChanged(5) for generation-2 object: {diff_gen:?}"
        );
    }

    #[test]
    fn distinguishes_unused_added_object_from_dangling_ref_shadow_attack() {
        use crate::protect::testing::open_text;
        use crate::syntax::Stream;

        let inc_save = |file: &File| -> File {
            let bytes = write(
                file,
                &WriteOptions {
                    mode: WriteMode::Incremental,
                    ..WriteOptions::default()
                },
            )
            .expect("writes incremental");
            File::open(Arc::from(bytes), &OpenOptions::default()).expect("opens")
        };

        // 1. Adding a strictly new unreferenced object emits UnusedObjectAdded, not OtherObjectChanged.
        let base = open_text(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R>>endobj",
        );
        let v1_bytes = write(&base, &WriteOptions::default()).expect("v1");
        let v1 = File::open(Arc::from(v1_bytes), &OpenOptions::default()).expect("opens v1");
        let mut add_unused = Edit::new(&v1);
        let unused_ref = add_unused.add({
            let mut d = Dict::new();
            d.set("Note", PdfString::from_text("unused trailing object"));
            d
        });
        let v2 = inc_save(&add_unused.commit());
        let diff = diff_revisions(&v1, &v2);
        assert_eq!(
            diff.changes,
            vec![RevisionChange::UnusedObjectAdded {
                number: unused_ref.number
            }],
            "expected only UnusedObjectAdded, got {diff:?}"
        );
        assert!(diff.changed_objects.contains(&unused_ref.number));

        // 2. Filling a previously dangling reference in a reachable page is NOT unused and must
        // remain flagged as tampering (PageContentChanged / OtherObjectChanged). Build raw bytes
        // with an explicit xref table so `/Contents 9 0 R` is preserved verbatim (rather than
        // rewritten to `null` by a full save).
        let build_raw_pdf = |objects: &[(u32, &str)], root: u32| -> Vec<u8> {
            let mut out = b"%PDF-1.7\n".to_vec();
            let max_num = objects.iter().map(|(n, _)| *n).max().unwrap_or(0);
            let mut offsets = vec![None; (max_num as usize) + 1];
            for &(num, body) in objects {
                offsets[num as usize] = Some(out.len());
                out.extend_from_slice(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
            }
            let xref_at = out.len();
            out.extend_from_slice(format!("xref\n0 {}\n", max_num + 1).as_bytes());
            out.extend_from_slice(b"0000000000 65535 f \n");
            for offset in offsets.iter().skip(1) {
                match offset {
                    Some(off) => out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes()),
                    None => out.extend_from_slice(b"0000000000 65535 f \n"),
                }
            }
            out.extend_from_slice(
                format!(
                    "trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                    max_num + 1
                )
                .as_bytes(),
            );
            out
        };
        let d1_bytes = build_raw_pdf(
            &[
                (1, "<< /Type /Catalog /Pages 2 0 R >>"),
                (
                    2,
                    "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 100 100] >>",
                ),
                (3, "<< /Type /Page /Parent 2 0 R /Contents 9 0 R >>"),
            ],
            1,
        );
        let d1 = File::open(Arc::from(d1_bytes), &OpenOptions::default()).expect("opens d1");
        let mut fill_dangling = Edit::new(&d1);
        fill_dangling.set(
            ObjRef::new(9, 0),
            Stream::new(Dict::new(), b"q 1 0 0 rg 0 0 100 100 re f Q".to_vec()),
        );
        let d2 = inc_save(&fill_dangling.commit());
        let diff_dangling = diff_revisions(&d1, &d2);
        assert!(
            !diff_dangling
                .changes
                .iter()
                .any(|c| matches!(c, RevisionChange::UnusedObjectAdded { .. })),
            "dangling-ref fill must never be classified as UnusedObjectAdded: {diff_dangling:?}"
        );
        assert!(
            diff_dangling
                .changes
                .contains(&RevisionChange::PageContentChanged { page: 0 }),
            "dangling-ref fill must flag PageContentChanged: {diff_dangling:?}"
        );
    }
}
