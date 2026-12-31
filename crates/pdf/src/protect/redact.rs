//! True PDF redaction: permanently removes text (glyph by glyph without shifting remaining
//! text), images (by pixels on cloned streams or whole), vector paths, form `XObject`s,
//! annotations, links, structure text (`ActualText`/`Alt`), metadata, and attachments, followed
//! by a full rewrite without earlier revisions and a post-redaction verification pass.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use rupdf_codec::crypto::sha256;
use rupdf_codec::encode_flate;
use rupdf_color::{ColorSpace, ColorSpaceKind, Converter, ExtraChannels};
use rupdf_core::number::format_real_f32;
use rupdf_core::text::fold_for_search;
use rupdf_core::{CancelToken, Matrix, Path, Point, Quad, Rect};
use rupdf_display::{FillRule, Image, ImageKind, ImageRequest, RasterSamples};
use rupdf_font::cmap::write_to_unicode;
use rupdf_font::encoding::{BaseEncoding, Encoding};
use rupdf_font::subset::{
    CffContainer, CffKeying, CmapPolicy, EmbedOptions, FontFileKind, font_file,
};
use rupdf_font::{FontLibrary, GlyphId, WritingMode};

use super::ProtectError;
use super::fields::read_fields;
use super::metadata::{read_metadata, set_metadata};
use super::read;
use crate::content::{
    ContentError, ContentFilter, FilterContext, GlyphPainting, Operation, OperationParser,
    PaintTarget, PathPainting, Properties, ResourceKind, Step, StreamKind, TextItem, TextState,
    rewrite_pages_tracking, write_operations,
};
use crate::resource::{Loader, LoaderOptions, PdfFont};
use crate::syntax::write::{Garbage, WriteMode, WriteOptions, write};
use crate::syntax::{
    Dict, Edit, File, FileSpec, Lexer, Name, ObjRef, Object, OpenOptions, Page, PdfString, Stream,
    SyntaxError, Token, decode_pdf_doc, read_name_tree, read_number_tree, write_name_tree,
    write_number_tree,
};
use crate::writer::XmpPacket;

const FLATE_LEVEL: u8 = 6;
const MAX_STRUCT_DEPTH: usize = 256;

static BUNDLED_REDACT_FONTS: LazyLock<FontLibrary> = LazyLock::new(FontLibrary::bundled);

/// How redaction handles text inside a redacted area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RedactTextMode {
    /// Remove every glyph overlapping the area while preserving positions of remaining glyphs.
    #[default]
    Remove,
    /// Leave all text untouched.
    Keep,
    /// Remove only invisible glyphs (`Tr 3` / `Tr 7`, such as OCR layers).
    RemoveInvisibleOnly,
}

/// How redaction handles images overlapping a redacted area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RedactImageMode {
    /// Blank only the pixels covered by the redacted area on a fresh copy of the image so
    /// other pages sharing the original image stay unchanged.
    #[default]
    BlankPixels,
    /// Remove the entire image draw operation when it overlaps the area.
    Remove,
    /// Remove the image unless it is fully transparent (`ca == 0`).
    RemoveUnlessInvisible,
    /// Leave all images untouched.
    Keep,
}

/// How redaction handles vector paths (line art) overlapping a redacted area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RedactGraphicsMode {
    /// Remove any path whose painted bounds intersect the redacted area.
    #[default]
    RemoveIfTouched,
    /// Remove a path only when its painted bounds lie completely inside the redacted area.
    RemoveIfCovered,
    /// Leave all vector paths untouched.
    Keep,
}

/// How redaction handles annotations and links overlapping a redacted area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RedactAnnotations {
    /// Remove annotations and links whose rectangle overlaps the redacted area.
    #[default]
    RemoveOverlapping,
    /// Leave non-redact annotations untouched.
    Keep,
}

/// Whether [`verify_text_absent`] also scans embedded attachments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AttachmentCheck {
    /// Do not scan embedded file attachments.
    #[default]
    Skip,
    /// Scan embedded file names and UTF-8 / text content.
    Include,
}

/// Visual overlay box drawn over a redacted region after content removal.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RedactOverlay {
    /// RGB fill color of the box (each channel in `0.0..=1.0`).
    pub fill_color: [f32; 3],
    /// Optional overlay text drawn inside the box.
    pub text: Option<String>,
    /// RGB color of the overlay text (each channel in `0.0..=1.0`).
    pub text_color: [f32; 3],
    /// Optional explicit font size in points. Automatically fitted when `None`.
    pub font_size: Option<f32>,
    /// Optional RGB border color.
    pub border_color: Option<[f32; 3]>,
    /// Horizontal alignment of [`Self::text`] (`/Q`).
    pub align: crate::interactive::TextAlign,
    /// Repeat [`Self::text`] to fill the redaction box (`/Repeat`).
    pub repeat: bool,
}

impl RedactOverlay {
    /// Solid black redaction box with no text.
    #[must_use]
    pub const fn black() -> Self {
        Self {
            fill_color: [0.0, 0.0, 0.0],
            text: None,
            text_color: [1.0, 1.0, 1.0],
            font_size: None,
            border_color: None,
            align: crate::interactive::TextAlign::Center,
            repeat: false,
        }
    }

    /// Solid box with custom fill color and centered label text.
    #[must_use]
    pub fn with_text(fill_color: [f32; 3], text: impl Into<String>, text_color: [f32; 3]) -> Self {
        Self {
            fill_color,
            text: Some(text.into()),
            text_color,
            font_size: None,
            border_color: None,
            align: crate::interactive::TextAlign::Center,
            repeat: false,
        }
    }
}

impl Default for RedactOverlay {
    fn default() -> Self {
        Self::black()
    }
}

/// One region to redact on a page.
///
/// Coordinates are in **page space** (origin at top-left of the visible page, y pointing down,
/// in points), matching `rupdf_core::page_space::PageGeometry`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RedactionArea {
    /// Zero-based page index.
    pub page: usize,
    /// Quadrilaterals to redact on `page`, in page space.
    pub quads: Vec<Quad>,
    /// Optional overlay box overriding [`RedactOptions::default_overlay`] for this area.
    pub overlay: Option<RedactOverlay>,
}

impl RedactionArea {
    /// Creates a rectangular redaction area on `page` (in page space).
    #[must_use]
    pub fn rect(page: usize, rect: Rect) -> Self {
        Self {
            page,
            quads: vec![Quad::from_rect(rect)],
            overlay: None,
        }
    }

    /// Creates a redaction area from one or more quadrilaterals on `page` (in page space).
    #[must_use]
    pub fn quads(page: usize, quads: Vec<Quad>) -> Self {
        Self {
            page,
            quads,
            overlay: None,
        }
    }

    /// Sets a custom overlay box for this area.
    #[must_use]
    pub fn with_overlay(mut self, overlay: RedactOverlay) -> Self {
        self.overlay = Some(overlay);
        self
    }
}

/// Options controlling [`redact`] and [`apply_redact_annotations`].
///
/// The default chooses the safe settings: remove text, blank covered image pixels, remove touched
/// line art, remove overlapping annotations, draw black boxes, scrub matching text from structure
/// and metadata, rewrite without old revisions, and verify the removed text is absent.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RedactOptions {
    /// How to redact text.
    pub text: RedactTextMode,
    /// How to redact images.
    pub images: RedactImageMode,
    /// How to redact line art / vector paths.
    pub graphics: RedactGraphicsMode,
    /// How to redact annotations and links.
    pub annotations: RedactAnnotations,
    /// Default overlay drawn over areas that do not specify their own. `None` draws no overlay.
    pub default_overlay: Option<RedactOverlay>,
    /// Scrub redacted text from structure tree (`ActualText`, `Alt`, `E`, `T`) and `BDC` properties.
    pub scrub_structure: bool,
    /// Scrub redacted text from `/Info`, XMP `/Metadata`, `/Outlines`, and form values.
    pub scrub_metadata: bool,
    /// Remove all embedded attachments (`/Names /EmbeddedFiles`, `/AF`, `/FileAttachment`
    /// annotations, and `/EF` streams) regardless of payload type (text, Office, archives, PDFs,
    /// images, or other binary files).
    pub scrub_attachments: bool,
    /// Extra literal terms to scrub from structure/metadata/attachments and verify absent.
    pub extra_terms: Vec<String>,
    /// Verify that no removed text remains in the rewritten file; return
    /// [`ProtectError::TextRemains`] if any is found.
    pub verify_removed: bool,
    /// Password used to reopen an encrypted document after full rewrite.
    pub password: Option<String>,
}

impl Default for RedactOptions {
    fn default() -> Self {
        Self {
            text: RedactTextMode::Remove,
            images: RedactImageMode::BlankPixels,
            graphics: RedactGraphicsMode::RemoveIfTouched,
            annotations: RedactAnnotations::RemoveOverlapping,
            default_overlay: Some(RedactOverlay::black()),
            scrub_structure: true,
            scrub_metadata: true,
            scrub_attachments: false,
            extra_terms: Vec::new(),
            verify_removed: true,
            password: None,
        }
    }
}

/// Summary of what a redaction removed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct RedactionReport {
    /// Number of glyphs permanently removed.
    pub removed_glyphs: usize,
    /// Distinct non-empty text fragments removed from page contents.
    pub removed_text: Vec<String>,
    /// Images whose covered pixels were blanked on cloned streams.
    pub blanked_images: usize,
    /// Images removed whole.
    pub removed_images: usize,
    /// Vector path paint operations removed.
    pub removed_paths: usize,
    /// Annotations and links removed.
    pub removed_annotations: usize,
    /// Structure tree / marked content text entries scrubbed.
    pub scrubbed_structure_entries: usize,
    /// Metadata, outline, or form entries scrubbed.
    pub scrubbed_metadata_entries: usize,
    /// Attachments removed when [`RedactOptions::scrub_attachments`] is enabled.
    pub removed_attachments: usize,
    /// Embedded files (`/Names /EmbeddedFiles`, `/AF` associated files on catalog/pages/objects,
    /// and `/FileAttachment` annotations) still present in the output (for example when
    /// `scrub_attachments` is disabled).
    pub uninspected_attachments: Vec<String>,
    /// Non-fatal warnings recorded during redaction (for example when an original image remains
    /// drawn by an unredacted page and therefore cannot be physically purged).
    pub warnings: Vec<String>,
}

/// Redacts all `areas` from `file`, performs a full rewrite without earlier revisions, and
/// optionally verifies that removed text cannot be found in the output.
///
/// # Errors
///
/// Fails if any page index is out of range, rewriting fails, `options.verify_removed` detects
/// remaining text ([`ProtectError::TextRemains`]), or `cancel` is cancelled.
pub fn redact(
    file: &File,
    loader: &Loader,
    areas: &[RedactionArea],
    options: &RedactOptions,
    cancel: &CancelToken,
) -> Result<(File, RedactionReport), ProtectError> {
    cancel.check()?;
    let page_count = file.page_count();
    let mut by_page: BTreeMap<usize, Vec<&RedactionArea>> = BTreeMap::new();
    for area in areas {
        if area.page >= page_count {
            return Err(SyntaxError::PageOutOfRange {
                index: area.page,
                count: page_count,
            }
            .into());
        }
        if !area.quads.is_empty() {
            by_page.entry(area.page).or_default().push(area);
        }
    }

    let mut report = RedactionReport::default();
    let mut edit = Edit::new(file);
    let mut unredacted_page_text = String::new();
    for page_index in 0..page_count {
        if !by_page.contains_key(&page_index)
            && let Ok(unredacted_page) = file.page(page_index)
        {
            let _ = extract_page_text(file, loader, &unredacted_page, &mut unredacted_page_text);
            unredacted_page_text.push(' ');
        }
    }

    // 1. Rewrite each affected page's content streams, forms, patterns, and appearances.
    let mut replaced_image_refs: HashSet<ObjRef> = HashSet::new();
    let mut replaced_form_refs: HashSet<ObjRef> = HashSet::new();
    let mut replaced_prop_refs: HashSet<ObjRef> = HashSet::new();
    let mut replaced_other_refs: HashSet<ObjRef> = HashSet::new();
    let mut redacted_mcids_by_page: HashMap<u32, HashSet<i64>> = HashMap::new();
    let mut empty_mcids_by_page: HashMap<u32, HashSet<i64>> = HashMap::new();
    for (&page_index, page_areas) in &by_page {
        cancel.check()?;
        let quads: Vec<Quad> = page_areas
            .iter()
            .flat_map(|area| area.quads.iter().copied())
            .filter(|q| !q.is_empty())
            .collect();
        if quads.is_empty() {
            continue;
        }
        let page_ref_num = edit
            .file()
            .page(page_index)
            .ok()
            .and_then(|p| p.id().map(|id| id.number));
        let page_bounds = edit
            .file()
            .page(page_index)
            .map(|p| p.geometry(edit.file()).bounds())
            .unwrap_or(Rect::new(0.0, 0.0, 612.0, 792.0));
        let mut filter = PageRedactor::new(quads, page_bounds, options);
        let replaced_streams =
            rewrite_pages_tracking(&mut edit, loader, &[page_index], &mut filter, cancel)?;
        for (orig_id, _new_id) in replaced_streams {
            replaced_form_refs.insert(orig_id);
        }
        replaced_image_refs.extend(filter.replaced_images.iter().copied());
        replaced_prop_refs.extend(filter.replaced_properties.iter().copied());
        replaced_other_refs.extend(filter.unused_resource_refs.iter().copied());
        if let Some(pg_num) = page_ref_num
            && !filter.redacted_mcids.is_empty()
        {
            redacted_mcids_by_page
                .entry(pg_num)
                .or_default()
                .extend(filter.redacted_mcids.iter().copied());
            let emptied =
                strip_empty_redacted_mcids_on_page(&mut edit, page_index, &filter.redacted_mcids)?;
            if !emptied.is_empty() {
                empty_mcids_by_page
                    .entry(pg_num)
                    .or_default()
                    .extend(emptied);
            }
        }
        filter.merge_into(&mut report, &mut unredacted_page_text);
    }

    // 2. Delete page thumbnails & `/PieceInfo`, remove overlapping annotations/links, & append
    // overlay rectangles in PDF user space.
    let mut removed_annot_terms: Vec<String> = Vec::new();
    let mut removed_annot_ids: HashSet<u32> = HashSet::new();
    for (&page_index, page_areas) in &by_page {
        cancel.check()?;
        let quads: Vec<Quad> = page_areas
            .iter()
            .flat_map(|area| area.quads.iter().copied())
            .filter(|q| !q.is_empty())
            .collect();
        scrub_redacted_page_artifacts(&mut edit, page_index)?;
        if options.annotations == RedactAnnotations::RemoveOverlapping {
            report.removed_annotations += remove_overlapping_annotations(
                &mut edit,
                page_index,
                &quads,
                &mut removed_annot_terms,
                &mut removed_annot_ids,
            )?;
        }
        draw_overlays(&mut edit, page_index, page_areas, options)?;
    }

    // 2b. Purge replaced/removed image, Form XObject, Pattern, ExtGState, Font, and /Properties
    // objects from any shared indirect /Resources or inherited /Pages /Resources when no page
    // still draws them.
    let mut purgeable_images: HashSet<ObjRef> = HashSet::new();
    let mut purgeable_all: HashSet<ObjRef> = HashSet::new();
    if !replaced_image_refs.is_empty()
        || !replaced_form_refs.is_empty()
        || !replaced_prop_refs.is_empty()
        || !replaced_other_refs.is_empty()
    {
        let (drawn_on_redacted, drawn_on_unredacted, unredacted_pages_by_ref) =
            collect_drawn_resource_refs(edit.file(), &by_page);
        let mut sorted_images: Vec<ObjRef> = replaced_image_refs.iter().copied().collect();
        sorted_images.sort_by_key(|id| (id.number, id.generation));
        for id in sorted_images {
            if drawn_on_unredacted.contains(&id) {
                let pages_desc = unredacted_pages_by_ref
                    .get(&id)
                    .filter(|pages| !pages.is_empty())
                    .map(|pages| {
                        let list: Vec<String> = pages.iter().map(|p| (p + 1).to_string()).collect();
                        format!("page(s) {}", list.join(", "))
                    })
                    .unwrap_or_else(|| "an unredacted page".to_owned());
                report.warnings.push(format!(
                    "shared raster image XObject {} is still drawn by unredacted {pages_desc} and remains in the file",
                    id.number
                ));
            } else if drawn_on_redacted.contains(&id) {
                report.warnings.push(format!(
                    "original image object {} is still drawn outside the redacted area and remains in the file",
                    id.number
                ));
            } else {
                purgeable_images.insert(id);
                purgeable_all.insert(id);
            }
        }
        for id in replaced_form_refs
            .iter()
            .chain(replaced_prop_refs.iter())
            .chain(replaced_other_refs.iter())
        {
            if !drawn_on_unredacted.contains(id) && !drawn_on_redacted.contains(id) {
                purgeable_all.insert(*id);
            }
        }
        if !purgeable_all.is_empty() {
            purge_unused_resource_refs(&mut edit, &purgeable_all);
        }
    }

    if !by_page.is_empty() {
        // Also strip catalog `/PieceInfo` so application private data cannot retain pre-redaction
        // page state.
        edit.update_root(|root| {
            root.remove("PieceInfo");
        });
    }

    // Collect terms to scrub from structure, metadata, outlines, form values, and attachments.
    // Avoid auto-collecting very short fragments (fewer than 4 characters, such as "in") that
    // would damage unrelated titles and bookmarks; always include caller-supplied extra_terms.
    let mut scrub_terms: Vec<String> = Vec::new();
    let mut strict_terms: Vec<String> = Vec::new();
    for term in &options.extra_terms {
        let trimmed = term.trim();
        if !trimmed.is_empty() {
            if !scrub_terms.iter().any(|t| t == trimmed) {
                scrub_terms.push(trimmed.to_owned());
            }
            if !strict_terms.iter().any(|t| t == trimmed) {
                strict_terms.push(trimmed.to_owned());
            }
        }
    }
    let folded_kept = fold_for_search(&unredacted_page_text);
    for run in report.removed_text.iter().chain(removed_annot_terms.iter()) {
        let trimmed = run.trim();
        if trimmed.chars().count() >= 4 && !scrub_terms.iter().any(|t| t == trimmed) {
            scrub_terms.push(trimmed.to_owned());
            let folded_run = fold_for_search(trimmed);
            let needle = folded_run.as_str().trim();
            if !needle.is_empty() && !folded_kept.as_str().contains(needle) {
                strict_terms.push(trimmed.to_owned());
            }
        }
    }

    // 3. Scrub structure tree ActualText / Alt / E / T (by term AND by redacted MCIDs) and prune
    // any structure elements whose MCIDs or annotations were completely removed.
    if options.scrub_structure && (!scrub_terms.is_empty() || !redacted_mcids_by_page.is_empty()) {
        report.scrubbed_structure_entries +=
            scrub_structure_tree(&mut edit, &scrub_terms, &redacted_mcids_by_page);
    }
    if options.scrub_structure && (!empty_mcids_by_page.is_empty() || !removed_annot_ids.is_empty())
    {
        prune_empty_struct_elements(&mut edit, &empty_mcids_by_page, &removed_annot_ids);
    }

    // 4. Scrub metadata (/Info, XMP, page/image /Metadata), JPEG image metadata markers,
    // outlines, destinations/actions, /URI /Base, OCG layer names, page labels, signature
    // metadata, article threads, collection schema/items, form fields, and JS.
    if options.scrub_metadata {
        let match_only_terms = if areas.is_empty() {
            Some(scrub_terms.as_slice())
        } else {
            None
        };
        report.scrubbed_metadata_entries +=
            sanitize_jpeg_image_metadata(&mut edit, match_only_terms);
        if !scrub_terms.is_empty() {
            report.scrubbed_metadata_entries +=
                scrub_metadata_and_navigation(&mut edit, &scrub_terms, &mut report.warnings);
        }
    }

    // 5. Remove ALL embedded attachments, associated files, and `/FileAttachment` annotations
    // when requested (text, Office, archives, PDFs, images, or any other payload).
    if options.scrub_attachments {
        report.removed_attachments += remove_all_attachments(&mut edit);
    }

    // 6. Full clean rewrite without any earlier incremental revisions or unreachable objects.
    let committed = edit.commit();
    if options.verify_removed && !purgeable_images.is_empty() {
        let reachable: HashSet<ObjRef> = reachable_object_ids(&committed).into_iter().collect();
        for id in &purgeable_images {
            if reachable.contains(id) {
                return Err(ProtectError::TextRemains(format!(
                    "original redacted image object {} remains reachable",
                    id.number
                )));
            }
        }
    }
    let rewritten_bytes = write(
        &committed,
        &WriteOptions {
            mode: WriteMode::Rewrite,
            garbage: Garbage::Compact,
            ..WriteOptions::default()
        },
    )?;
    let open_opts = OpenOptions {
        password: options.password.clone(),
        ..OpenOptions::default()
    };
    let clean =
        File::open_with_security(Arc::from(rewritten_bytes), &open_opts, committed.security())?;

    report.uninspected_attachments = collect_all_attachment_names(&clean);
    if !report.uninspected_attachments.is_empty() {
        let names = report.uninspected_attachments.join(", ");
        report.warnings.push(format!(
            "uninspected attachment(s) remain in the file ({names}); re-run with --scrub-attachments to remove all attachments, or remove individually with `rupdf attach --remove <name>`"
        ));
    }

    // 7. Post-redaction verification check.
    if options.verify_removed {
        let check_loader = loader.with_file(clean.clone());
        let att_check = if options.scrub_attachments {
            AttachmentCheck::Include
        } else {
            AttachmentCheck::Skip
        };
        // Verify geometrically that no non-overlay glyphs remain inside any redacted area (even
        // for fonts without `ToUnicode` or single-character redactions).
        if options.text != RedactTextMode::Keep {
            verify_areas_clear(&check_loader, &by_page, options.text, cancel)?;
        }
        if !strict_terms.is_empty() {
            verify_text_absent(&clean, &check_loader, &strict_terms, att_check, cancel)?;
        }
        // Even for terms that legitimately also exist on unredacted parts of the document, verify
        // they were scrubbed from metadata, bookmarks, and structure when scrubbing is enabled.
        if !scrub_terms.is_empty() {
            verify_non_page_places_absent(
                &clean,
                &scrub_terms,
                options.scrub_metadata,
                options.scrub_structure,
                att_check,
                cancel,
            )?;
        }
    }

    Ok((clean, report))
}

/// Finds all `/Subtype /Redact` annotations in `file`, applies them as true redactions, and
/// removes the redact annotations from the output.
///
/// # Errors
///
/// Returns the errors of [`redact`].
pub fn apply_redact_annotations(
    file: &File,
    loader: &Loader,
    options: &RedactOptions,
    cancel: &CancelToken,
) -> Result<(File, RedactionReport), ProtectError> {
    let mut areas = Vec::new();
    for page_index in 0..file.page_count() {
        cancel.check()?;
        let page = file.page(page_index)?;
        let to_page = page.geometry(file).to_page();
        for item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&item);
            let Some(dict) = resolved.as_dict() else {
                continue;
            };
            if read::name(file, dict, "Subtype").as_deref() != Some("Redact") {
                continue;
            }
            let quads = redact_annot_quads(file, dict, to_page);
            if quads.is_empty() {
                continue;
            }
            let overlay =
                redact_annot_overlay(file, dict).or_else(|| options.default_overlay.clone());
            areas.push(RedactionArea {
                page: page_index,
                quads,
                overlay,
            });
        }
    }
    if areas.is_empty() {
        // Still strip any degenerate /Redact annotations if present and return cleanly.
        return redact(file, loader, &[], options, cancel);
    }
    // Ensure /Redact annotations themselves are always removed even if options.annotations == Keep.
    let (mut result, mut report) = redact(file, loader, &areas, options, cancel)?;
    if options.annotations == RedactAnnotations::Keep {
        let mut edit = Edit::new(&result);
        let mut removed = 0;
        for page_index in 0..result.page_count() {
            let page = result.page(page_index)?;
            let Some(page_id) = page.id() else {
                continue;
            };
            let annots = read::array(&result, page.dict(), "Annots");
            let kept: Vec<Object> = annots
                .into_iter()
                .filter(|item| {
                    let is_redact = result
                        .resolve(item)
                        .as_dict()
                        .and_then(|d| read::name(&result, d, "Subtype"))
                        .as_deref()
                        == Some("Redact");
                    if is_redact {
                        removed += 1;
                    }
                    !is_redact
                })
                .collect();
            if removed > 0 {
                edit.update_dict(page_id, |dict| {
                    if kept.is_empty() {
                        dict.remove("Annots");
                    } else {
                        dict.set("Annots", kept);
                    }
                })?;
            }
        }
        if removed > 0 {
            let committed_annots = edit.commit();
            let bytes = write(
                &committed_annots,
                &WriteOptions {
                    mode: WriteMode::Rewrite,
                    garbage: Garbage::Compact,
                    ..WriteOptions::default()
                },
            )?;
            let open_opts = OpenOptions {
                password: options.password.clone(),
                ..OpenOptions::default()
            };
            result = File::open_with_security(
                Arc::from(bytes),
                &open_opts,
                committed_annots.security(),
            )?;
            report.removed_annotations += removed;
        }
    }
    Ok((result, report))
}

/// Checks that none of `terms` appear anywhere in `file`: decompressed page contents, Form
/// `XObject`s, annotations, form fields, outlines, structure tree, `/Info`, XMP `/Metadata`, raw
/// file bytes, and optionally embedded attachments.
///
/// # Errors
///
/// Returns [`ProtectError::TextRemains`] describing the first location where a term is found, or
/// [`ProtectError::Cancelled`] if cancelled.
pub fn verify_text_absent(
    file: &File,
    loader: &Loader,
    terms: &[String],
    attachments: AttachmentCheck,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let folded_terms: Vec<String> = terms
        .iter()
        .map(|term| fold_for_search(term).as_str().trim().to_owned())
        .filter(|term| !term.is_empty())
        .collect();
    if folded_terms.is_empty() {
        return Ok(());
    }

    let check_str = |place: &str, text: &str| -> Result<(), ProtectError> {
        let folded = fold_for_search(text);
        let haystack = folded.as_str();
        for term in &folded_terms {
            if haystack.contains(term.as_str()) {
                return Err(ProtectError::TextRemains(format!("{place} ({term})")));
            }
        }
        Ok(())
    };

    // 1. Decoded text shown on every page (via content extraction), plus unknown page keys,
    // resource names, and content-stream marked-content/resource names.
    for page_index in 0..file.page_count() {
        cancel.check()?;
        let page = file.page(page_index)?;
        let mut extracted = String::new();
        extract_page_text(file, loader, &page, &mut extracted)?;
        check_str(&format!("page {} content", page_index + 1), &extracted)?;
        if let Some(despaced) = collapse_spaced_single_chars(&extracted) {
            check_str(
                &format!("page {} wide-spaced content", page_index + 1),
                &despaced,
            )?;
        }

        // Unknown page dictionary keys (anything outside standard ISO 32000-2 Table 30 page keys).
        for (key, _) in page.dict().iter() {
            let key_text = decode_name_text(key);
            if !is_standard_page_key(&key_text) {
                check_str(
                    &format!("page {} dictionary key /{key_text}", page_index + 1),
                    &key_text,
                )?;
            }
        }

        // Page `/Resources` names (including custom `/XObject` image/form names) and content
        // stream names (including custom `BMC`/`BDC` marked-content tags).
        let resources = read::page_resources(file, &page);
        check_resources_names_absent(
            file,
            &resources,
            &format!("page {} /Resources", page_index + 1),
            &check_str,
        )?;
        if let Ok(content_bytes) = read::page_content(file, &page) {
            let mut visited_forms = HashSet::new();
            check_stream_names_absent(
                file,
                &content_bytes,
                &resources,
                &format!("page {} content", page_index + 1),
                &mut visited_forms,
                0,
                &check_str,
            )?;
        }

        // Annotations on this page.
        for item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&item);
            let Some(dict) = resolved.as_dict() else {
                continue;
            };
            for key in ["Contents", "T", "Subj", "RC", "OverlayText"] {
                if let Some(text) = read::text(file, dict, key) {
                    check_str(&format!("page {} annotation /{key}", page_index + 1), &text)?;
                }
            }
        }
    }

    // 2. Form fields (values, default values, rich values — including stream-valued /V, /DV,
    // /RV — and choice /Opt arrays).
    for field in read_fields(file) {
        cancel.check()?;
        if let Some(text) = field_value_text(file, &field.value) {
            check_str(&format!("form field {}", field.name), &text)?;
        }
        if let Some(text) = field_value_text(file, &file.get(&field.dict, "DV")) {
            check_str(&format!("form field {} default value", field.name), &text)?;
        }
        if let Some(text) = field_value_text(file, &file.get(&field.dict, "RV")) {
            check_str(&format!("form field {} rich value", field.name), &text)?;
        }
        for opt_text in choice_opt_texts(file, &field.dict) {
            check_str(&format!("form field {} /Opt", field.name), &opt_text)?;
        }
    }

    // 3. Info dictionary (including custom /Info keys and excluding CreationDate/ModDate values),
    // XMP metadata (parsed values), page/image /Metadata, and document JavaScript.
    if let Object::Dict(info) = file.get(file.trailer(), "Info") {
        for (key, value) in info.iter() {
            let key_text = decode_name_text(key);
            if !is_standard_info_key(&key_text) {
                check_str(&format!("/Info key /{key_text}"), &key_text)?;
            }
            if *key == "CreationDate" || *key == "ModDate" {
                continue;
            }
            let resolved = file.resolve(value);
            if let Some(text) = resolved.as_string().map(PdfString::to_text) {
                check_str(&format!("/Info /{key_text}"), &text)?;
            } else if let Some(name) = resolved.as_name() {
                let name_text = decode_name_text(name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(&format!("/Info /{key_text} name /{name_text}"), &name_text)?;
                }
            }
        }
    }
    if let Object::Stream(xmp) = file.get(&file.root(), "Metadata") {
        let data = file.stream_bytes(&xmp).data;
        let text = String::from_utf8_lossy(&data);
        check_str("XMP metadata", &extract_xmp_text_values(&text))?;
    }
    for page_index in 0..file.page_count() {
        if let Ok(page) = file.page(page_index)
            && let Object::Stream(xmp) = file.get(page.dict(), "Metadata")
        {
            let data = file.stream_bytes(&xmp).data;
            let text = String::from_utf8_lossy(&data);
            check_str(
                &format!("page {} /Metadata", page_index + 1),
                &extract_xmp_text_values(&text),
            )?;
        }
    }
    for (place, js_text) in collect_document_javascript(file) {
        check_str(&place, &js_text)?;
    }

    // 4. Outlines (bookmarks).
    let outlines = file.get(&file.root(), "Outlines");
    if let Some(dict) = outlines.as_dict() {
        let mut seen = HashSet::new();
        check_outline_nodes(file, dict, &mut seen, &check_str)?;
    }

    // 5. Structure tree ActualText / Alt / E / T, custom `/S` tag types, and `/RoleMap`.
    let struct_root = file.get(&file.root(), "StructTreeRoot");
    if let Some(dict) = struct_root.as_dict() {
        if let Object::Dict(role_map) = file.get(dict, "RoleMap") {
            for (key, val) in role_map.iter() {
                let k_text = decode_name_text(key);
                if !is_standard_struct_type(&k_text) {
                    check_str(&format!("structure /RoleMap key /{k_text}"), &k_text)?;
                }
                if let Some(v_name) = file.resolve(val).as_name() {
                    let v_text = decode_name_text(v_name);
                    if !is_standard_struct_type(&v_text) {
                        check_str(&format!("structure /RoleMap value /{v_text}"), &v_text)?;
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        check_struct_node(file, dict, &mut seen, 0, &check_str)?;
    }

    // 5b. Destinations, link targets, actions, /URI /Base, OCG layer names, page label prefixes,
    // signature metadata, article threads, and collection schema/items.
    check_destinations_and_actions_absent(file, &check_str, cancel)?;
    check_ocg_and_page_labels_absent(file, &check_str, cancel)?;
    check_signatures_absent(file, &check_str, cancel)?;
    check_article_threads_absent(file, &check_str, cancel)?;
    check_collection_absent(file, &check_str, cancel)?;

    // 6. Attachments (including `/Names /EmbeddedFiles`, `/Catalog /AF`, `/Page /AF`,
    // `/FileAttachment` annotations, and any other `/AF` / `/EF` embedded streams) if requested.
    let ef_stream_nums = collect_all_ef_stream_nums(file);
    let content_stream_nums = collect_content_stream_nums(file);
    if attachments == AttachmentCheck::Include {
        check_all_attachments_absent(file, &check_str, cancel)?;
    }

    // 7. Indirect object auxiliary text/XML/embedded streams, non-standard PDF Names across all
    // dictionaries/arrays, and raw image metadata/bytes. When `file` has uncommitted in-memory
    // edits (`file.is_changed()`), restrict to reachable objects so replaced orphan objects
    // waiting for garbage-collected compaction do not false-positive; on saved files, inspect
    // every object (including unreachable dead/orphaned streams).
    check_dict_names_absent(file.trailer(), "trailer", &check_str, 0)?;
    let ids_to_scan = if file.is_changed() {
        reachable_object_ids(file)
    } else {
        file.object_ids()
    };
    for id in ids_to_scan {
        cancel.check()?;
        let obj = file.object(id);
        match obj {
            Object::Stream(stream) => {
                let subtype = read::name(file, &stream.dict, "Subtype");
                let obj_type = read::name(file, &stream.dict, "Type");
                let is_embedded_file = obj_type.as_deref() == Some("EmbeddedFile")
                    || ef_stream_nums.contains(&id.number);
                if !(is_embedded_file && attachments == AttachmentCheck::Skip)
                    && !matches!(obj_type.as_deref(), Some("XRef" | "ObjStm"))
                {
                    check_dict_names_absent(
                        &stream.dict,
                        &format!("stream object {}", id.number),
                        &check_str,
                        0,
                    )?;
                }
                if subtype.as_deref() == Some("Image") {
                    if let Object::Stream(img_xmp) = file.get(&stream.dict, "Metadata") {
                        let data = file.stream_bytes(&img_xmp).data;
                        let text = String::from_utf8_lossy(&data);
                        check_str(
                            &format!("image {} /Metadata", id.number),
                            &extract_xmp_text_values(&text),
                        )?;
                    }
                    check_image_stream_raw_absent(file, id, &stream, &folded_terms, &check_str)?;
                    continue;
                }
                if matches!(obj_type.as_deref(), Some("XRef" | "ObjStm" | "Metadata"))
                    || matches!(
                        subtype.as_deref(),
                        Some("Type1C" | "CIDFontType0C" | "OpenType")
                    )
                    || stream.dict.contains_key("Length1")
                {
                    continue;
                }
                if is_embedded_file {
                    if attachments == AttachmentCheck::Skip {
                        continue;
                    }
                    let decoded = file.stream_bytes(&stream);
                    check_attachment_payload_absent(
                        &format!("embedded file stream object {}", id.number),
                        &decoded.data,
                        &check_str,
                    )?;
                    continue;
                }
                let decoded = file.stream_bytes(&stream);
                let place = format!("stream object {}", id.number);
                let trimmed_bytes = trim_ascii_ws(&decoded.data);
                if trimmed_bytes.starts_with(b"<")
                    && let Ok(xml_text) = std::str::from_utf8(&decoded.data)
                {
                    check_str(&place, &extract_xmp_text_values(xml_text))?;
                } else if content_stream_nums.contains(&id.number)
                    || subtype.as_deref() == Some("Form")
                {
                    scan_pdf_strings_in_bytes(&decoded.data, false, true, &place, &check_str)?;
                } else if !looks_like_binary_stream(&decoded.data) {
                    // Non-content auxiliary streams (such as stream-valued AcroForm /V, /DV, /RV,
                    // JavaScript streams, or custom text streams) are scanned as full UTF-8,
                    // UTF-16BE/LE, and Latin-1/Windows-1252 text as well as PDF string literals.
                    check_attachment_payload_absent(&place, &decoded.data, &check_str)?;
                    scan_pdf_strings_in_bytes(&decoded.data, false, true, &place, &check_str)?;
                }
            }
            Object::Dict(dict) => {
                let is_filespec = dict.is_type("Filespec") || dict.contains_key("EF");
                if !(is_filespec && attachments == AttachmentCheck::Skip) {
                    check_dict_names_absent(
                        &dict,
                        &format!("object {}", id.number),
                        &check_str,
                        0,
                    )?;
                }
                if attachments == AttachmentCheck::Include && is_filespec {
                    for key in ["UF", "F", "Unix", "DOS", "Mac", "Desc"] {
                        if let Some(text) = read::text(file, &dict, key) {
                            check_str(&format!("filespec object {} /{key}", id.number), &text)?;
                        }
                    }
                }
                if dict.contains_key("FT") {
                    for key in ["V", "DV", "RV", "TU"] {
                        if let Some(text) = field_value_text(file, &file.get(&dict, key)) {
                            check_str(&format!("field object {} /{key}", id.number), &text)?;
                        }
                    }
                }
                if dict.is_type("OCG")
                    && let Some(name) = read::text(file, &dict, "Name")
                {
                    check_str(&format!("OCG object {} /Name", id.number), &name)?;
                }
                check_dict_dest_and_action_absent(
                    file,
                    &dict,
                    &format!("object {}", id.number),
                    &check_str,
                    0,
                )?;
            }
            Object::Array(items) => {
                check_array_names_absent(
                    &items,
                    &format!("array object {}", id.number),
                    &check_str,
                    0,
                )?;
            }
            Object::Name(name) => {
                let name_text = decode_name_text(&name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(
                        &format!("name object {} /{name_text}", id.number),
                        &name_text,
                    )?;
                }
            }
            _ => {}
        }
    }

    // When `file` has uncommitted in-memory edits (`file.is_changed()`), `file.source()` still
    // holds the pre-edit buffer before garbage-collected serialization; materialize a compacted
    // rewrite so we check the actual output bytes rather than stale pre-edit bytes. When
    // `!file.is_changed()`, scan `file.source()` directly so leaked older incremental revisions or
    // unreferenced dead objects in a saved file are caught without false positives on PDF syntax
    // names/keywords like `/Page` or `/Font`.
    let owned_rewritten;
    let raw_bytes: &[u8] = if file.is_changed() {
        owned_rewritten = write(
            file,
            &WriteOptions {
                mode: WriteMode::Rewrite,
                garbage: Garbage::Compact,
                ..WriteOptions::default()
            },
        )?;
        &owned_rewritten
    } else {
        file.source()
    };
    if !raw_bytes.is_empty() {
        let excluded_att_streams = if attachments == AttachmentCheck::Skip {
            collect_embedded_file_stream_offsets(raw_bytes, file)
        } else {
            Vec::new()
        };
        let empty_plain = HashSet::new();
        let plain_text_streams = if attachments == AttachmentCheck::Include {
            &ef_stream_nums
        } else {
            &empty_plain
        };
        scan_raw_pdf_bytes(
            raw_bytes,
            &excluded_att_streams,
            plain_text_streams,
            &check_str,
            cancel,
        )?;
    }

    Ok(())
}

/// Re-opens serialized PDF bytes and verifies that none of `terms` survive anywhere in the
/// document: page contents, Form `XObject`s, annotations, form fields, outlines, structure tree,
/// `/Info`, `XMP` `/Metadata`, embedded attachments (`/Names /EmbeddedFiles`, `/AF`,
/// `/FileAttachment`, and `/EF` streams decoded as UTF-8, UTF-16BE/LE, and plain ASCII), and raw
/// file bytes.
///
/// # Errors
///
/// Returns [`ProtectError::TextRemains`] describing the first location where a redacted term
/// survives, or [`ProtectError::Syntax`] if `saved_pdf` cannot be parsed as a PDF.
pub fn verify_redacted_bytes(saved_pdf: &[u8], terms: &[String]) -> Result<(), ProtectError> {
    verify_redacted_bytes_with_options(
        saved_pdf,
        terms,
        AttachmentCheck::Include,
        None,
        &CancelToken::default(),
    )
}

/// Re-opens serialized PDF bytes and verifies that none of `terms` survive anywhere in the
/// document, with explicit attachment-scanning policy, optional decryption password, and
/// cancellation token.
///
/// # Errors
///
/// Returns [`ProtectError::TextRemains`] if any term survives, [`ProtectError::Cancelled`] if
/// cancelled, or [`ProtectError::Syntax`] if `saved_pdf` cannot be opened.
pub fn verify_redacted_bytes_with_options(
    saved_pdf: &[u8],
    terms: &[String],
    attachments: AttachmentCheck,
    password: Option<&str>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    cancel.check()?;
    let open_opts = OpenOptions {
        password: password.map(str::to_owned),
        ..OpenOptions::default()
    };
    let reopened = File::open(Arc::from(saved_pdf), &open_opts)?;
    let loader = Loader::new(reopened.clone(), LoaderOptions::default());
    verify_text_absent(&reopened, &loader, terms, attachments, cancel)
}

/// Lists display names of all embedded files attached to `file` via `/Names /EmbeddedFiles`,
/// `/Catalog /AF`, page `/AF` arrays, `/FileAttachment` annotations, and any other object `/AF`
/// arrays.
#[must_use]
pub fn collect_all_attachment_names(file: &File) -> Vec<String> {
    collect_attachment_names_impl(file)
}

fn verify_non_page_places_absent(
    file: &File,
    terms: &[String],
    check_meta: bool,
    check_struct: bool,
    attachments: AttachmentCheck,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let folded_terms: Vec<String> = terms
        .iter()
        .map(|term| fold_for_search(term).as_str().trim().to_owned())
        .filter(|term| !term.is_empty())
        .collect();
    if folded_terms.is_empty() {
        return Ok(());
    }
    let check_str = |place: &str, text: &str| -> Result<(), ProtectError> {
        let folded = fold_for_search(text);
        let haystack = folded.as_str();
        for term in &folded_terms {
            if haystack.contains(term.as_str()) {
                return Err(ProtectError::TextRemains(format!("{place} ({term})")));
            }
        }
        Ok(())
    };
    if check_meta {
        for field in read_fields(file) {
            cancel.check()?;
            if let Some(text) = field_value_text(file, &field.value) {
                check_str(&format!("form field {}", field.name), &text)?;
            }
            if let Some(text) = field_value_text(file, &file.get(&field.dict, "DV")) {
                check_str(&format!("form field {} default value", field.name), &text)?;
            }
            if let Some(text) = field_value_text(file, &file.get(&field.dict, "RV")) {
                check_str(&format!("form field {} rich value", field.name), &text)?;
            }
            for opt_text in choice_opt_texts(file, &field.dict) {
                check_str(&format!("form field {} /Opt", field.name), &opt_text)?;
            }
        }
        check_destinations_and_actions_absent(file, &check_str, cancel)?;
        check_ocg_and_page_labels_absent(file, &check_str, cancel)?;
        check_signatures_absent(file, &check_str, cancel)?;
        check_article_threads_absent(file, &check_str, cancel)?;
        check_collection_absent(file, &check_str, cancel)?;
        if let Object::Dict(info) = file.get(file.trailer(), "Info") {
            for (key, value) in info.iter() {
                let key_text = decode_name_text(key);
                if !is_standard_info_key(&key_text) {
                    check_str(&format!("/Info key /{key_text}"), &key_text)?;
                }
                if *key == "CreationDate" || *key == "ModDate" {
                    continue;
                }
                if let Some(text) = file.resolve(value).as_string().map(PdfString::to_text) {
                    check_str(&format!("/Info /{key_text}"), &text)?;
                }
            }
        }
        if let Object::Stream(xmp) = file.get(&file.root(), "Metadata") {
            let data = file.stream_bytes(&xmp).data;
            let text = String::from_utf8_lossy(&data);
            check_str("XMP metadata", &extract_xmp_text_values(&text))?;
        }
        for page_index in 0..file.page_count() {
            if let Ok(page) = file.page(page_index)
                && let Object::Stream(xmp) = file.get(page.dict(), "Metadata")
            {
                let data = file.stream_bytes(&xmp).data;
                let text = String::from_utf8_lossy(&data);
                check_str(
                    &format!("page {} /Metadata", page_index + 1),
                    &extract_xmp_text_values(&text),
                )?;
            }
        }
        for id in reachable_object_ids(file) {
            if let Object::Stream(stream) = file.object(id)
                && read::name(file, &stream.dict, "Subtype").as_deref() == Some("Image")
                && let Object::Stream(img_xmp) = file.get(&stream.dict, "Metadata")
            {
                let data = file.stream_bytes(&img_xmp).data;
                let text = String::from_utf8_lossy(&data);
                check_str(
                    &format!("image {} /Metadata", id.number),
                    &extract_xmp_text_values(&text),
                )?;
            }
        }
        for (place, js_text) in collect_document_javascript(file) {
            check_str(&place, &js_text)?;
        }
        let outlines = file.get(&file.root(), "Outlines");
        if let Some(dict) = outlines.as_dict() {
            let mut seen = HashSet::new();
            check_outline_nodes(file, dict, &mut seen, &check_str)?;
        }
    }
    if check_struct {
        let struct_root = file.get(&file.root(), "StructTreeRoot");
        if let Some(dict) = struct_root.as_dict() {
            let mut seen = HashSet::new();
            check_struct_node(file, dict, &mut seen, 0, &check_str)?;
        }
    }
    if attachments == AttachmentCheck::Include {
        check_all_attachments_absent(file, &check_str, cancel)?;
    }
    Ok(())
}

fn verify_areas_clear(
    loader: &Loader,
    by_page: &BTreeMap<usize, Vec<&RedactionArea>>,
    text_mode: RedactTextMode,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    struct AreaInspector {
        quads: Vec<Quad>,
        text_mode: RedactTextMode,
        leaked: Option<String>,
    }
    impl ContentFilter for AreaInspector {
        fn operation(
            &mut self,
            operation: &Operation,
            context: &mut FilterContext<'_>,
        ) -> Result<Step, ContentError> {
            if self.leaked.is_some() || !operation.shows_text() {
                return Ok(Step::Keep);
            }
            let state = context.state();
            // Skip our own redaction overlay label font.
            if let Some(font) = &state.text.font
                && font.name() == "Helvetica"
                && state
                    .text
                    .font_object
                    .as_dict()
                    .is_some_and(|d| !d.contains_key("Widths") && !d.contains_key("FontDescriptor"))
            {
                // Still check below unless it came from /RuRedactF; check font operator via name:
            }
            let mut text = state.text.clone();
            if self.text_mode == RedactTextMode::RemoveInvisibleOnly
                && text.mode.painting != GlyphPainting::Invisible
            {
                return Ok(Step::Keep);
            }
            // Ignore overlay labels drawn with /RuRedactF.
            if let Some(res_fonts) = context
                .resources()
                .get("Font")
                .and_then(|o| context.loader().file().resolve(o).as_dict().cloned())
                && let Some(overlay_font) = res_fonts.get("RuRedactF")
                && *overlay_font == text.font_object
            {
                return Ok(Step::Keep);
            }
            let ctm = state.ctm;
            if let Some(font) = text.font.clone() {
                let mode = font.writing_mode();
                text.show(operation, |code, glyph_mat| {
                    if self.leaked.is_some() {
                        return;
                    }
                    let advance = match (mode, &code.vertical) {
                        (WritingMode::Vertical, Some(v)) => v.advance,
                        _ => code.width,
                    };
                    let em_box = glyph_em_box(&font, code, mode, advance);
                    let full = glyph_mat.concat(ctm);
                    let page_box = full.transform_rect(em_box);
                    let origin = full.transform_point(Point::new(0.0, 0.0));
                    let end_pt = full.transform_point(match mode {
                        WritingMode::Horizontal => Point::new(advance, 0.0),
                        WritingMode::Vertical => Point::new(0.0, advance),
                    });
                    if glyph_intersects_quads(page_box, origin, end_pt, &self.quads) {
                        let label = if code.text.as_str().is_empty() {
                            format!("unmapped glyph code {:#x}", code.code)
                        } else {
                            code.text.as_str().to_owned()
                        };
                        self.leaked = Some(label);
                    }
                });
            }
            Ok(Step::Keep)
        }

        fn enters(&self, kind: StreamKind) -> bool {
            kind != StreamKind::Glyph
        }

        fn needs_position(&self) -> bool {
            true
        }
    }

    for (&page_index, page_areas) in by_page {
        cancel.check()?;
        let quads: Vec<Quad> = page_areas
            .iter()
            .flat_map(|a| a.quads.iter().copied())
            .filter(|q| !q.is_empty())
            .collect();
        if quads.is_empty() {
            continue;
        }
        let mut inspector = AreaInspector {
            quads,
            text_mode,
            leaked: None,
        };
        crate::content::inspect_page(loader, page_index, &mut inspector, cancel)?;
        if let Some(leaked) = inspector.leaked {
            return Err(ProtectError::TextRemains(format!(
                "page {} redacted area ({leaked})",
                page_index + 1
            )));
        }
    }
    Ok(())
}

fn trim_ascii_ws(mut bytes: &[u8]) -> &[u8] {
    while let Some((first, rest)) = bytes.split_first() {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

fn reachable_object_ids(file: &File) -> Vec<ObjRef> {
    let mut visited = HashSet::new();
    let mut queue = Vec::new();
    let mut order = Vec::new();

    let enqueue_from = |obj: &Object, queue: &mut Vec<Object>| {
        let mut stack = vec![obj.clone()];
        while let Some(cur) = stack.pop() {
            match cur {
                Object::Reference(id) => queue.push(Object::Reference(id)),
                Object::Array(items) => {
                    for item in items.iter() {
                        stack.push(item.clone());
                    }
                }
                Object::Dict(dict) => {
                    for (_, val) in dict.iter() {
                        stack.push(val.clone());
                    }
                }
                Object::Stream(stream) => {
                    for (_, val) in stream.dict.iter() {
                        stack.push(val.clone());
                    }
                }
                _ => {}
            }
        }
    };

    for (key, val) in file.trailer().iter() {
        if key != "Prev" && key != "Encrypt" {
            enqueue_from(val, &mut queue);
        }
    }
    while let Some(obj) = queue.pop() {
        if let Object::Reference(id) = obj
            && visited.insert(id.number)
        {
            order.push(id);
            let target = file.object(id);
            enqueue_from(&target, &mut queue);
        }
    }
    order
}

fn collect_all_ef_stream_nums(file: &File) -> HashSet<u32> {
    let mut nums = HashSet::new();
    for id in file.object_ids() {
        match file.object(id) {
            Object::Stream(s) => {
                if read::name(file, &s.dict, "Type").as_deref() == Some("EmbeddedFile") {
                    nums.insert(id.number);
                }
            }
            Object::Dict(dict) => {
                if let Object::Dict(ef) = file.get(&dict, "EF") {
                    for (_, val) in ef.iter() {
                        if let Some(ef_ref) = val.as_reference() {
                            nums.insert(ef_ref.number);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    nums
}

fn collect_embedded_file_stream_offsets(_raw: &[u8], file: &File) -> Vec<u32> {
    let mut ids: HashSet<u32> = collect_all_ef_stream_nums(file);
    for id in file.object_ids() {
        if let Object::Dict(d) = file.object(id)
            && (d.is_type("Filespec") || d.contains_key("EF"))
        {
            ids.insert(id.number);
        }
    }
    ids.into_iter().collect()
}

fn decode_raw_stream_filters(payload: &[u8], filters: &[String]) -> Option<Vec<u8>> {
    const STREAM_DECODE_LIMIT: usize = 4 * 1024 * 1024;
    if filters.is_empty() {
        return Some(payload.to_vec());
    }
    let mut current = payload.to_vec();
    for filter_name in filters {
        let filter = match filter_name.as_str() {
            "FlateDecode" | "Fl" => rupdf_codec::Filter::Flate(rupdf_codec::Predictor::default()),
            "LZWDecode" | "LZW" => rupdf_codec::Filter::Lzw {
                early_change: true,
                predictor: rupdf_codec::Predictor::default(),
            },
            "ASCII85Decode" | "A85" => rupdf_codec::Filter::Ascii85,
            "ASCIIHexDecode" | "AHx" => rupdf_codec::Filter::AsciiHex,
            "RunLengthDecode" | "RL" => rupdf_codec::Filter::RunLength,
            "BrotliDecode" => rupdf_codec::Filter::Brotli(rupdf_codec::Predictor::default()),
            _ => return None,
        };
        let decoded = rupdf_codec::decode(&current, &filter, STREAM_DECODE_LIMIT);
        if decoded.error.is_some() && decoded.data.is_empty() {
            return None;
        }
        current = decoded.data;
    }
    Some(current)
}

/// Standard `/Info` dictionary keys (ISO 32000-2 Table 349).
const STANDARD_INFO_KEYS: &[&str] = &[
    "Author",
    "CreationDate",
    "Creator",
    "Keywords",
    "ModDate",
    "Producer",
    "Subject",
    "Title",
    "Trapped",
];

/// Standard `/Page` dictionary keys (ISO 32000-2 Table 30).
const STANDARD_PAGE_KEYS: &[&str] = &[
    "AA",
    "AF",
    "Annots",
    "ArtBox",
    "B",
    "BleedBox",
    "BoxColorInfo",
    "Contents",
    "CropBox",
    "DPart",
    "Dur",
    "Group",
    "ID",
    "LastModified",
    "MediaBox",
    "Metadata",
    "PZ",
    "Parent",
    "PieceInfo",
    "PresSteps",
    "Resources",
    "Rotate",
    "SeparationInfo",
    "StructParents",
    "Tabs",
    "TemplateInstantiated",
    "Thumb",
    "Trans",
    "TrimBox",
    "Type",
    "UserUnit",
    "VP",
];

/// Standard structure element `/S` tag types (ISO 32000-1/2 §14.8.4).
const STANDARD_STRUCT_TYPES: &[&str] = &[
    "Annot",
    "Art",
    "Artifact",
    "Aside",
    "BibEntry",
    "BlockQuote",
    "Caption",
    "Code",
    "Div",
    "Document",
    "DocumentFragment",
    "Em",
    "FENote",
    "Figure",
    "Form",
    "Formula",
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "Index",
    "L",
    "LBody",
    "LI",
    "Lbl",
    "Link",
    "NonStruct",
    "Note",
    "P",
    "Part",
    "Private",
    "Quote",
    "RB",
    "RP",
    "RT",
    "Reference",
    "Ruby",
    "Sect",
    "Span",
    "Strong",
    "Sub",
    "TBody",
    "TD",
    "TFoot",
    "TH",
    "THead",
    "TOC",
    "TOCI",
    "TR",
    "Table",
    "Title",
    "WP",
    "WT",
    "Warichu",
];

/// Additional standard `BMC`/`BDC` marked-content tags beyond [`STANDARD_STRUCT_TYPES`].
const STANDARD_MARKED_CONTENT_TAGS: &[&str] = &[
    "Background",
    "Footer",
    "Header",
    "Layout",
    "OC",
    "Page",
    "Pagination",
    "ReversedChars",
    "Tx",
    "Watermark",
];

/// Standard `/XObject` resource names skipped during `XObject` name verification.
const STANDARD_XOBJECT_NAMES: &[&str] = &["Form", "Image", "XObject"];

/// Core ISO 32000-1/2 PDF specification keys, types, subtypes, encodings, filters, standard-14
/// font names, blend modes, rendering intents, and structure tags. Strictly ASCII-sorted.
const STANDARD_PDF_NAMES: &[&str] = &[
    "A",
    "A85",
    "AA",
    "AC",
    "AESV2",
    "AESV3",
    "AF",
    "AFRelationship",
    "AHx",
    "AP",
    "AS",
    "ASCII85Decode",
    "ASCIIHexDecode",
    "AbsoluteColorimetric",
    "AcroForm",
    "Action",
    "ActualText",
    "Adobe.PPKLite",
    "Adobe.PPKMS",
    "All",
    "AllOff",
    "AllOn",
    "Alpha",
    "Alt",
    "Alternate",
    "Alternates",
    "Alternative",
    "Annot",
    "Annots",
    "AntiAlias",
    "Application",
    "Art",
    "ArtBox",
    "Artifact",
    "Ascent",
    "Aside",
    "Author",
    "AvgWidth",
    "B",
    "BBox",
    "BC",
    "BE",
    "BG",
    "BG2",
    "BI",
    "BM",
    "BPC",
    "BS",
    "BT",
    "Background",
    "Base",
    "BaseEncoding",
    "BaseFont",
    "BaseState",
    "BaseVersion",
    "BibEntry",
    "BitsPerComponent",
    "BitsPerCoordinate",
    "BitsPerFlag",
    "BitsPerSample",
    "BlackIs1",
    "BlackPoint",
    "BleedBox",
    "BlockQuote",
    "Border",
    "Bounds",
    "BoxColorInfo",
    "BrotliDecode",
    "Btn",
    "ByteRange",
    "C",
    "C0",
    "C1",
    "CA",
    "CCF",
    "CCITTFaxDecode",
    "CF",
    "CFM",
    "CI",
    "CIDFontType0",
    "CIDFontType0C",
    "CIDFontType2",
    "CIDInit",
    "CIDSet",
    "CIDSystemInfo",
    "CIDToGIDMap",
    "CL",
    "CMYK",
    "CO",
    "CP",
    "CS",
    "CalGray",
    "CalRGB",
    "CapHeight",
    "Caption",
    "Caret",
    "Catalog",
    "Cert",
    "Ch",
    "CharProcs",
    "CharSet",
    "CheckSum",
    "Circle",
    "ClassMap",
    "Code",
    "Collection",
    "CollectionField",
    "CollectionItem",
    "CollectionSchema",
    "CollectionSort",
    "CollectionSubitem",
    "Color",
    "ColorBurn",
    "ColorDodge",
    "ColorSpace",
    "ColorTransform",
    "Colorants",
    "Colors",
    "Columns",
    "Compatible",
    "Components",
    "Configs",
    "ContactInfo",
    "Contents",
    "Coords",
    "Count",
    "Courier",
    "Courier-Bold",
    "Courier-BoldOblique",
    "Courier-Oblique",
    "CreationDate",
    "Creator",
    "CropBox",
    "Crypt",
    "D",
    "DA",
    "DB",
    "DC",
    "DCT",
    "DCTDecode",
    "DOS",
    "DP",
    "DPart",
    "DR",
    "DS",
    "DSS",
    "DV",
    "DW",
    "DW2",
    "DamagedRowsBeforeError",
    "Darken",
    "Data",
    "Decode",
    "DecodeParms",
    "Default",
    "DefaultCMYK",
    "DefaultGray",
    "DefaultRGB",
    "Desc",
    "DescendantFonts",
    "Descent",
    "Dest",
    "DestOutputProfile",
    "Dests",
    "DeviceCMYK",
    "DeviceGray",
    "DeviceN",
    "DeviceRGB",
    "Difference",
    "Differences",
    "DigestMethod",
    "Direction",
    "Div",
    "DocMDP",
    "DocTimeStamp",
    "Document",
    "DocumentFragment",
    "Domain",
    "Duplex",
    "Dur",
    "E",
    "EF",
    "EFF",
    "ETSI.CAdES.detached",
    "ETSI.RFC3161",
    "EarlyChange",
    "Em",
    "EmbeddedFile",
    "EmbeddedFiles",
    "Encode",
    "EncodedByteAlign",
    "Encoding",
    "Encrypt",
    "EncryptMetadata",
    "EncryptedPayload",
    "EndOfBlock",
    "EndOfLine",
    "Event",
    "Exclusion",
    "ExtGState",
    "Extend",
    "Extensions",
    "F",
    "FB",
    "FD",
    "FDecodeParms",
    "FENote",
    "FF",
    "FFilter",
    "FI",
    "FL",
    "FM",
    "FO",
    "FS",
    "FT",
    "False",
    "Fdf",
    "Ff",
    "FieldMDP",
    "Fields",
    "Figure",
    "FileAttachment",
    "Filespec",
    "Filter",
    "First",
    "FirstChar",
    "Fit",
    "FitB",
    "FitBH",
    "FitBV",
    "FitH",
    "FitR",
    "FitV",
    "Fl",
    "Flags",
    "FlateDecode",
    "Font",
    "FontBBox",
    "FontDescriptor",
    "FontFamily",
    "FontFile",
    "FontFile2",
    "FontFile3",
    "FontMatrix",
    "FontName",
    "FontStretch",
    "FontWeight",
    "Footer",
    "Form",
    "FormData",
    "FormType",
    "Formula",
    "FreeText",
    "FullScreen",
    "Function",
    "FunctionType",
    "Functions",
    "G",
    "GTS_PDFA1",
    "GTS_PDFX",
    "Gamma",
    "GoTo",
    "GoTo3DView",
    "GoToDp",
    "GoToE",
    "GoToR",
    "Group",
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "HT",
    "HardLight",
    "Header",
    "Height",
    "Helvetica",
    "Helvetica-Bold",
    "Helvetica-BoldOblique",
    "Helvetica-Oblique",
    "Hide",
    "Highlight",
    "Hue",
    "I",
    "IC",
    "ICCBased",
    "ID",
    "IDTree",
    "IF",
    "IM",
    "IRT",
    "IS",
    "ISO_PDFE1",
    "IT",
    "Identity",
    "Identity-H",
    "Identity-V",
    "Image",
    "ImageB",
    "ImageC",
    "ImageI",
    "ImageMask",
    "ImportData",
    "Index",
    "Indexed",
    "Info",
    "Ink",
    "InkList",
    "Intent",
    "Interpolate",
    "ItalicAngle",
    "JBIG2Decode",
    "JBIG2Globals",
    "JPXDecode",
    "JS",
    "JavaScript",
    "K",
    "KeyUsage",
    "Keywords",
    "Kids",
    "L",
    "L2R",
    "LBody",
    "LC",
    "LE",
    "LI",
    "LJ",
    "LL",
    "LLE",
    "LLO",
    "LW",
    "LZW",
    "LZWDecode",
    "Lab",
    "Lang",
    "Last",
    "LastChar",
    "LastModified",
    "Launch",
    "Layout",
    "Lbl",
    "Leading",
    "Legal",
    "Length",
    "Length1",
    "Length2",
    "Length3",
    "Lighten",
    "Limits",
    "Line",
    "Link",
    "ListMode",
    "Location",
    "Lock",
    "Luminosity",
    "M",
    "MCID",
    "MCR",
    "MK",
    "ML",
    "MMType1",
    "Mac",
    "MacExpertEncoding",
    "MacRomanEncoding",
    "MarkInfo",
    "Marked",
    "Mask",
    "Matrix",
    "Matte",
    "MaxLen",
    "MaxWidth",
    "MediaBox",
    "Metadata",
    "MissingWidth",
    "MixingHints",
    "ModDate",
    "Movie",
    "Multiply",
    "N",
    "NM",
    "Name",
    "Named",
    "Names",
    "NeedAppearances",
    "NeedsRendering",
    "NewWindow",
    "Next",
    "No",
    "NonFullScreenPageMode",
    "NonStruct",
    "None",
    "Normal",
    "Note",
    "Nums",
    "O",
    "OBJR",
    "OC",
    "OCG",
    "OCGs",
    "OCMD",
    "OCProperties",
    "OE",
    "OFF",
    "ON",
    "OP",
    "OPM",
    "Obj",
    "ObjStm",
    "Off",
    "On",
    "OneColumn",
    "Op",
    "Open",
    "OpenAction",
    "OpenType",
    "Opt",
    "Order",
    "Ordering",
    "Outlines",
    "OutputCondition",
    "OutputConditionIdentifier",
    "OutputIntent",
    "OutputIntents",
    "Overlay",
    "OverlayText",
    "P",
    "PA",
    "PDF",
    "PDFDocEncoding",
    "PI",
    "PO",
    "PV",
    "PZ",
    "Page",
    "PageLabel",
    "PageLabels",
    "PageLayout",
    "PageMode",
    "Pages",
    "Pagination",
    "PaintType",
    "Panose",
    "Params",
    "Parent",
    "ParentTree",
    "ParentTreeNextKey",
    "Part",
    "Pattern",
    "PatternType",
    "Perceptual",
    "Perms",
    "PieceInfo",
    "PolyLine",
    "Polygon",
    "Popup",
    "Predictor",
    "PresSteps",
    "Prev",
    "Print",
    "PrintArea",
    "PrintClip",
    "PrintScaling",
    "PrinterMark",
    "Private",
    "ProcSet",
    "Producer",
    "Projection",
    "Prop_Build",
    "Properties",
    "Q",
    "QuadPoints",
    "Quote",
    "R",
    "R2L",
    "RB",
    "RC",
    "RD",
    "RF",
    "RI",
    "RL",
    "RM",
    "RP",
    "RT",
    "RV",
    "Range",
    "Reason",
    "Rect",
    "Redact",
    "Ref",
    "Reference",
    "Registry",
    "RegistryName",
    "RelativeColorimetric",
    "Rendition",
    "Repeat",
    "ResetForm",
    "Resources",
    "ReversedChars",
    "RichMedia",
    "RichMediaExecute",
    "RoleMap",
    "Root",
    "Rotate",
    "Rows",
    "RuRedactF",
    "Ruby",
    "RunLengthDecode",
    "S",
    "SA",
    "SE",
    "SF",
    "SM",
    "SMask",
    "SMaskInData",
    "SV",
    "Saturation",
    "Schema",
    "Screen",
    "Sect",
    "Separation",
    "SeparationInfo",
    "SetOCGState",
    "Shading",
    "ShadingType",
    "Sig",
    "SigFlags",
    "SigRef",
    "SinglePage",
    "Size",
    "SoftLight",
    "Solidities",
    "Sort",
    "Sound",
    "Source",
    "Span",
    "Square",
    "Squiggly",
    "Stamp",
    "Standard",
    "StandardEncoding",
    "State",
    "StateModel",
    "StemH",
    "StemV",
    "Stm",
    "StmF",
    "StrF",
    "StrikeOut",
    "Strong",
    "StructElem",
    "StructParent",
    "StructParents",
    "StructTreeRoot",
    "Style",
    "Sub",
    "SubFilter",
    "Subj",
    "Subject",
    "SubmitForm",
    "Subtype",
    "Supplement",
    "Suspects",
    "Symbol",
    "T",
    "TBody",
    "TD",
    "TFoot",
    "TH",
    "THead",
    "TK",
    "TM",
    "TOC",
    "TOCI",
    "TR",
    "TU",
    "Table",
    "Tabs",
    "TemplateInstantiated",
    "Templates",
    "Text",
    "Thread",
    "Threads",
    "Thumb",
    "TilingType",
    "Times-Bold",
    "Times-BoldItalic",
    "Times-Italic",
    "Times-Roman",
    "Title",
    "ToUnicode",
    "Toggle",
    "Trans",
    "TransformMethod",
    "TransformParams",
    "Transparency",
    "TrapNet",
    "Trapped",
    "TrimBox",
    "True",
    "TrueType",
    "TwoColumnLeft",
    "TwoColumnRight",
    "TwoPageLeft",
    "TwoPageRight",
    "Tx",
    "Type",
    "Type0",
    "Type1",
    "Type1C",
    "Type3",
    "U",
    "UE",
    "UF",
    "URI",
    "URL",
    "Unchanged",
    "Underline",
    "Unix",
    "Unknown",
    "Unspecified",
    "Usage",
    "UseAttachments",
    "UseNone",
    "UseOC",
    "UseOutlines",
    "UseThumbs",
    "UserProperties",
    "UserUnit",
    "V",
    "V2",
    "VE",
    "VP",
    "VRI",
    "Version",
    "VerticesPerRow",
    "View",
    "ViewArea",
    "ViewClip",
    "ViewerPreferences",
    "W",
    "W2",
    "WC",
    "WP",
    "WT",
    "Warichu",
    "Watermark",
    "WhitePoint",
    "Widget",
    "Width",
    "Widths",
    "WinAnsiEncoding",
    "WritingMode",
    "X",
    "XFA",
    "XHeight",
    "XML",
    "XObject",
    "XRef",
    "XRefStm",
    "XStep",
    "XYZ",
    "YStep",
    "Yes",
    "ZapfDingbats",
    "adbe.pkcs7.detached",
    "adbe.pkcs7.sha1",
    "adbe.x509.rsa_sha1",
    "ca",
    "op",
];

fn decode_name_text(name: &Name) -> String {
    match std::str::from_utf8(name.as_bytes()) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_windows_1252(name.as_bytes()),
    }
}

fn is_standard_info_key(name: &str) -> bool {
    STANDARD_INFO_KEYS.binary_search(&name).is_ok()
}

fn is_standard_page_key(name: &str) -> bool {
    STANDARD_PAGE_KEYS.binary_search(&name).is_ok()
}

fn is_standard_struct_type(name: &str) -> bool {
    STANDARD_STRUCT_TYPES.binary_search(&name).is_ok()
}

fn is_standard_marked_content_tag(name: &str) -> bool {
    is_standard_struct_type(name) || STANDARD_MARKED_CONTENT_TAGS.binary_search(&name).is_ok()
}

fn is_standard_pdf_name(name: &str) -> bool {
    if STANDARD_PDF_NAMES.binary_search(&name).is_ok() {
        return true;
    }
    // Subsetted standard font names such as `ABCDEF+Helvetica`.
    if name.len() > 7
        && name.as_bytes()[6] == b'+'
        && name.as_bytes()[..6].iter().all(u8::is_ascii_uppercase)
    {
        return STANDARD_PDF_NAMES.binary_search(&&name[7..]).is_ok();
    }
    false
}

/// Collapses runs of 3+ consecutive single-character whitespace-separated tokens (such as
/// `S  E  C  R  E  T`) so post-redaction verification catches wide-spaced literal strings too.
fn collapse_spaced_single_chars(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() < 3 {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut any_joined = false;
    let mut i = 0_usize;
    while i < tokens.len() {
        if !out.is_empty() {
            out.push(' ');
        }
        if tokens[i].chars().count() == 1 {
            let mut j = i + 1;
            while j < tokens.len() && tokens[j].chars().count() == 1 {
                j += 1;
            }
            if j - i >= 3 {
                for tok in &tokens[i..j] {
                    out.push_str(tok);
                }
                any_joined = true;
                i = j;
                continue;
            }
        }
        out.push_str(tokens[i]);
        i += 1;
    }
    any_joined.then_some(out)
}

fn check_resources_names_absent(
    file: &File,
    resources: &Dict,
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    for (category, skip_all_standard) in [
        ("XObject", false),
        ("Font", true),
        ("Properties", true),
        ("Pattern", true),
        ("Shading", true),
        ("ExtGState", true),
        ("ColorSpace", true),
    ] {
        let sub = read::dict(file, resources, category);
        for (key, _) in sub.iter() {
            let key_text = decode_name_text(key);
            let is_std = if skip_all_standard {
                is_standard_pdf_name(&key_text)
            } else {
                STANDARD_XOBJECT_NAMES
                    .binary_search(&key_text.as_str())
                    .is_ok()
            };
            if !is_std {
                check_str(&format!("{place} /{category} /{key_text}"), &key_text)?;
            }
        }
    }
    Ok(())
}

fn check_stream_names_absent(
    file: &File,
    bytes: &[u8],
    resources: &Arc<Dict>,
    place: &str,
    visited_forms: &mut HashSet<u32>,
    depth: usize,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    if depth > 16 {
        return Ok(());
    }
    let fonts = read::dict(file, resources, "Font");
    let xobjects = read::dict(file, resources, "XObject");
    let patterns = read::dict(file, resources, "Pattern");
    let extgstates = read::dict(file, resources, "ExtGState");

    for op in OperationParser::new(bytes, file.limits().max_depth) {
        match op {
            Operation::BeginMarked { tag, properties }
            | Operation::MarkPoint { tag, properties } => {
                let tag_text = decode_name_text(&tag);
                if !is_standard_marked_content_tag(&tag_text) {
                    check_str(
                        &format!("{place} marked-content tag /{tag_text}"),
                        &tag_text,
                    )?;
                }
                match properties {
                    Some(Properties::Inline(dict)) => {
                        check_dict_names_absent(
                            &dict,
                            &format!("{place} marked-content properties"),
                            check_str,
                            0,
                        )?;
                    }
                    Some(Properties::Named(name)) => {
                        let name_text = decode_name_text(&name);
                        if !is_standard_pdf_name(&name_text) {
                            check_str(
                                &format!("{place} properties name /{name_text}"),
                                &name_text,
                            )?;
                        }
                    }
                    None => {}
                }
            }
            Operation::XObject(name) => {
                let name_text = decode_name_text(&name);
                if STANDARD_XOBJECT_NAMES
                    .binary_search(&name_text.as_str())
                    .is_err()
                {
                    check_str(&format!("{place} XObject /{name_text}"), &name_text)?;
                }
                if let Some(obj) = xobjects.get_bytes(name.as_bytes()) {
                    let ok = obj
                        .as_reference()
                        .is_none_or(|id| visited_forms.insert(id.number));
                    if ok
                        && let Object::Stream(stream) = file.resolve(obj)
                        && read::name(file, &stream.dict, "Subtype").as_deref() == Some("Form")
                    {
                        let form_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => {
                                check_resources_names_absent(
                                    file,
                                    &d,
                                    &format!("{place} form /{name_text} /Resources"),
                                    check_str,
                                )?;
                                d
                            }
                            _ => Arc::clone(resources),
                        };
                        let decoded = file.stream_bytes(&stream).data;
                        check_stream_names_absent(
                            file,
                            &decoded,
                            &form_res,
                            &format!("{place} form /{name_text}"),
                            visited_forms,
                            depth + 1,
                            check_str,
                        )?;
                    }
                }
            }
            Operation::Font { name, .. } => {
                let name_text = decode_name_text(&name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(&format!("{place} font /{name_text}"), &name_text)?;
                }
                if let Some(font_obj) = fonts.get_bytes(name.as_bytes())
                    && let Object::Dict(font_dict) = file.resolve(font_obj)
                    && read::name(file, &font_dict, "Subtype").as_deref() == Some("Type3")
                    && let Object::Dict(procs) = file.get(&font_dict, "CharProcs")
                {
                    let font_res = match file.get(&font_dict, "Resources") {
                        Object::Dict(d) => d,
                        _ => Arc::clone(resources),
                    };
                    for (_, proc_val) in procs.iter() {
                        let ok = proc_val
                            .as_reference()
                            .is_none_or(|id| visited_forms.insert(id.number));
                        if ok && let Object::Stream(stream) = file.resolve(proc_val) {
                            let decoded = file.stream_bytes(&stream).data;
                            check_stream_names_absent(
                                file,
                                &decoded,
                                &font_res,
                                &format!("{place} Type3 glyph"),
                                visited_forms,
                                depth + 1,
                                check_str,
                            )?;
                        }
                    }
                }
            }
            Operation::ExtGState(name) => {
                let name_text = decode_name_text(&name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(&format!("{place} ExtGState /{name_text}"), &name_text)?;
                }
                if let Some(obj) = extgstates.get_bytes(name.as_bytes())
                    && let Object::Dict(gs) = file.resolve(obj)
                    && let Object::Dict(smask) = file.get(&gs, "SMask")
                    && let Some(g_obj) = smask.get("G")
                {
                    let ok = g_obj
                        .as_reference()
                        .is_none_or(|id| visited_forms.insert(id.number));
                    if ok && let Object::Stream(stream) = file.resolve(g_obj) {
                        let g_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(resources),
                        };
                        let decoded = file.stream_bytes(&stream).data;
                        check_stream_names_absent(
                            file,
                            &decoded,
                            &g_res,
                            &format!("{place} SMask"),
                            visited_forms,
                            depth + 1,
                            check_str,
                        )?;
                    }
                }
            }
            Operation::Shading(name)
            | Operation::ColorSpace(_, name)
            | Operation::RenderingIntent(name) => {
                let name_text = decode_name_text(&name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(&format!("{place} name /{name_text}"), &name_text)?;
                }
            }
            Operation::Color {
                pattern: Some(name),
                ..
            } => {
                let name_text = decode_name_text(&name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(&format!("{place} pattern /{name_text}"), &name_text)?;
                }
                if let Some(obj) = patterns.get_bytes(name.as_bytes()) {
                    let ok = obj
                        .as_reference()
                        .is_none_or(|id| visited_forms.insert(id.number));
                    if ok && let Object::Stream(stream) = file.resolve(obj) {
                        let pat_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(resources),
                        };
                        let decoded = file.stream_bytes(&stream).data;
                        check_stream_names_absent(
                            file,
                            &decoded,
                            &pat_res,
                            &format!("{place} pattern /{name_text}"),
                            visited_forms,
                            depth + 1,
                            check_str,
                        )?;
                    }
                }
            }
            Operation::InlineImage(stream) => {
                check_dict_names_absent(
                    &stream.dict,
                    &format!("{place} inline image"),
                    check_str,
                    0,
                )?;
            }
            Operation::Other { operator, operands } => {
                let op_text = decode_name_text(&operator);
                if !is_standard_pdf_name(&op_text) {
                    check_str(&format!("{place} operator {op_text}"), &op_text)?;
                }
                check_array_names_absent(
                    &operands,
                    &format!("{place} operator operands"),
                    check_str,
                    0,
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_dict_names_absent(
    dict: &Dict,
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    depth: usize,
) -> Result<(), ProtectError> {
    if depth > 64 {
        return Ok(());
    }
    for (key, value) in dict.iter() {
        let key_text = decode_name_text(key);
        if !is_standard_pdf_name(&key_text) {
            check_str(&format!("{place} dictionary key /{key_text}"), &key_text)?;
        }
        match value {
            Object::Name(name) => {
                let name_text = decode_name_text(name);
                if matches!(key_text.as_str(), "Dest" | "D") || !is_standard_pdf_name(&name_text) {
                    check_str(&format!("{place} /{key_text} /{name_text}"), &name_text)?;
                }
            }
            Object::Dict(sub) => {
                check_dict_names_absent(
                    sub,
                    &format!("{place} /{key_text}"),
                    check_str,
                    depth + 1,
                )?;
            }
            Object::Array(items) => {
                check_array_names_absent(
                    items,
                    &format!("{place} /{key_text}"),
                    check_str,
                    depth + 1,
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_array_names_absent(
    items: &[Object],
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    depth: usize,
) -> Result<(), ProtectError> {
    if depth > 64 {
        return Ok(());
    }
    for item in items {
        match item {
            Object::Name(name) => {
                let name_text = decode_name_text(name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(&format!("{place} /{name_text}"), &name_text)?;
                }
            }
            Object::Dict(sub) => {
                check_dict_names_absent(sub, place, check_str, depth + 1)?;
            }
            Object::Array(nested) => {
                check_array_names_absent(nested, place, check_str, depth + 1)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn scan_raw_pdf_bytes(
    raw: &[u8],
    excluded_obj_nums: &[u32],
    plain_text_stream_nums: &HashSet<u32>,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let mut lexer = Lexer::new(raw, 0);
    let mut current_obj_num: Option<u32> = None;
    let mut prev_int1: Option<i64> = None;
    let mut prev_int2: Option<i64> = None;
    let mut last_dict_filters: Vec<String> = Vec::new();
    let mut last_dict_skip_stream_names = false;
    let mut in_dict_depth = 0_usize;
    let mut in_filter_array = false;
    let mut last_dict_key: Option<String> = None;
    let mut joined_strings = String::new();

    loop {
        cancel.check()?;
        let token = lexer.next_token();
        match token {
            Token::Eof => break,
            Token::Int(n) => {
                prev_int1 = prev_int2;
                prev_int2 = Some(n);
                last_dict_key = None;
            }
            Token::DictOpen => {
                if in_dict_depth == 0 {
                    last_dict_filters.clear();
                    last_dict_skip_stream_names = false;
                    in_filter_array = false;
                }
                in_dict_depth += 1;
                last_dict_key = None;
            }
            Token::DictClose => {
                in_dict_depth = in_dict_depth.saturating_sub(1);
                in_filter_array = false;
                last_dict_key = None;
            }
            Token::ArrayOpen => {
                if in_dict_depth == 1 && last_dict_key.as_deref() == Some("Filter") {
                    in_filter_array = true;
                }
                last_dict_key = None;
            }
            Token::ArrayClose => {
                in_filter_array = false;
                last_dict_key = None;
            }
            Token::Name(name) => {
                let name_text = decode_name_text(&name);
                let skip = current_obj_num.is_some_and(|n| excluded_obj_nums.contains(&n));
                if !skip {
                    if matches!(last_dict_key.as_deref(), Some("Dest" | "D")) {
                        check_str("raw file bytes destination name", &name_text)?;
                    } else if !is_standard_pdf_name(&name_text) {
                        check_str("raw file bytes PDF name", &name_text)?;
                    }
                }
                if in_dict_depth == 1 {
                    if in_filter_array {
                        last_dict_filters.push(name_text);
                    } else if last_dict_key.as_deref() == Some("Filter") {
                        last_dict_filters.push(name_text);
                        last_dict_key = None;
                    } else {
                        if (last_dict_key.as_deref() == Some("Subtype")
                            && matches!(
                                name_text.as_str(),
                                "Image" | "Type1C" | "CIDFontType0C" | "OpenType"
                            ))
                            || (last_dict_key.as_deref() == Some("Type") && name_text == "XRef")
                            || name_text == "Length1"
                        {
                            last_dict_skip_stream_names = true;
                        }
                        last_dict_key = Some(name_text);
                    }
                } else if in_dict_depth > 1 {
                    last_dict_key = Some(name_text);
                }
            }
            Token::String(s) => {
                prev_int1 = None;
                prev_int2 = None;
                let skip_date =
                    matches!(last_dict_key.as_deref(), Some("CreationDate" | "ModDate"));
                last_dict_key = None;
                let skip =
                    skip_date || current_obj_num.is_some_and(|n| excluded_obj_nums.contains(&n));
                if !skip {
                    let text = s.to_text();
                    check_str("raw file bytes", &text)?;
                    joined_strings.push_str(&text);
                }
            }
            Token::Keyword(kw) => {
                if kw == b"obj" {
                    current_obj_num = prev_int1.and_then(|n| u32::try_from(n).ok());
                    joined_strings.clear();
                } else if kw == b"endobj" {
                    if !joined_strings.is_empty() {
                        check_str("raw file bytes", &joined_strings)?;
                        joined_strings.clear();
                    }
                    current_obj_num = None;
                    last_dict_filters.clear();
                    last_dict_skip_stream_names = false;
                    in_filter_array = false;
                } else if matches!(kw, b"Tj" | b"TJ" | b"'" | b"\"") {
                    if !joined_strings.is_empty() {
                        check_str("raw file bytes", &joined_strings)?;
                        joined_strings.clear();
                    }
                } else if kw == b"stream" {
                    if !joined_strings.is_empty() {
                        check_str("raw file bytes", &joined_strings)?;
                        joined_strings.clear();
                    }
                    let mut stream_start = lexer.position();
                    if raw.get(stream_start) == Some(&b'\r') {
                        stream_start += 1;
                    }
                    if raw.get(stream_start) == Some(&b'\n') {
                        stream_start += 1;
                    }
                    let rest = raw.get(stream_start..).unwrap_or_default();
                    let rel_end = rest
                        .windows(9)
                        .position(|w| w == b"endstream")
                        .unwrap_or(rest.len());
                    let mut payload = &rest[..rel_end];
                    if payload.ends_with(b"\r\n") {
                        payload = &payload[..payload.len() - 2];
                    } else if payload.ends_with(b"\n") || payload.ends_with(b"\r") {
                        payload = &payload[..payload.len() - 1];
                    }
                    let skip = current_obj_num.is_some_and(|n| excluded_obj_nums.contains(&n));
                    if !skip
                        && let Some(decoded) =
                            decode_raw_stream_filters(payload, &last_dict_filters)
                        && !decoded.is_empty()
                    {
                        if current_obj_num.is_some_and(|n| plain_text_stream_nums.contains(&n)) {
                            check_attachment_payload_absent(
                                "raw embedded file stream",
                                &decoded,
                                check_str,
                            )?;
                        } else {
                            scan_pdf_strings_in_bytes(
                                &decoded,
                                true,
                                !last_dict_skip_stream_names,
                                "raw file bytes",
                                check_str,
                            )?;
                        }
                    }
                    let next_pos = (stream_start + rel_end + 9).min(raw.len());
                    lexer.seek(next_pos);
                    last_dict_filters.clear();
                    last_dict_skip_stream_names = false;
                    in_filter_array = false;
                }
                prev_int1 = None;
                prev_int2 = None;
            }
            _ => {
                prev_int1 = None;
                prev_int2 = None;
            }
        }
    }
    if !joined_strings.is_empty() {
        check_str("raw file bytes", &joined_strings)?;
    }
    Ok(())
}

fn scan_pdf_strings_in_bytes(
    data: &[u8],
    also_check_xml: bool,
    scan_names: bool,
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    let trimmed = trim_ascii_ws(data);
    if also_check_xml
        && trimmed.starts_with(b"<")
        && let Ok(xml) = std::str::from_utf8(data)
    {
        return check_str(place, &extract_xmp_text_values(xml));
    }
    // Only lex streams that look like printable ASCII / PDF content rather than binary font/image data.
    if data
        .iter()
        .take(256)
        .filter(|&&b| b < 0x09 || (b > 0x0D && b < 0x20))
        .count()
        > 8
    {
        return Ok(());
    }
    let mut sub = Lexer::new(data, 0);
    let mut run = String::new();
    loop {
        match sub.next_token() {
            Token::Eof => break,
            Token::Name(name) if scan_names => {
                let name_text = decode_name_text(&name);
                if !is_standard_pdf_name(&name_text) {
                    check_str(place, &name_text)?;
                }
            }
            Token::String(s) => {
                let t = s.to_text();
                check_str(place, &t)?;
                run.push_str(&t);
            }
            Token::Keyword(b"Tj" | b"TJ" | b"'" | b"\"" | b"ET") if !run.is_empty() => {
                check_str(place, &run)?;
                run.clear();
            }
            _ => {}
        }
    }
    if !run.is_empty() {
        check_str(place, &run)?;
    }
    Ok(())
}

// =========================================================================
// Page ContentFilter for redaction
// =========================================================================

/// Buffered vector path operation along with the geometric path constructed so far.
struct BufferedPath {
    operations: Vec<Operation>,
    path: Path,
    clip: Option<FillRule>,
}

impl BufferedPath {
    fn new() -> Self {
        Self {
            operations: Vec::new(),
            path: Path::new(),
            clip: None,
        }
    }

    fn is_empty(&self) -> bool {
        self.operations.is_empty() && self.clip.is_none()
    }

    fn push(&mut self, operation: &Operation) {
        self.operations.push(operation.clone());
        match *operation {
            Operation::MoveTo(pt) => {
                self.path.move_to(pt);
            }
            Operation::LineTo(pt) => {
                self.path.line_to(pt);
            }
            Operation::CurveTo(c1, c2, end) => {
                self.path.curve_to(c1, c2, end);
            }
            Operation::CurveFromCurrent(c2, end) => {
                let c1 = self.path.current_point().unwrap_or(c2);
                self.path.curve_to(c1, c2, end);
            }
            Operation::CurveToFinal(c1, end) => {
                self.path.curve_to(c1, end, end);
            }
            Operation::ClosePath => {
                self.path.close();
            }
            Operation::Rectangle {
                origin,
                width,
                height,
            } => {
                self.path.rect(Rect::new(
                    origin.x,
                    origin.y,
                    origin.x + width,
                    origin.y + height,
                ));
            }
            _ => {}
        }
    }
}

struct PageRedactor<'a> {
    quads: Vec<Quad>,
    page_bounds: Rect,
    options: &'a RedactOptions,
    /// Per-stream-depth buffered paths (since Form `XObject`s nest).
    paths: BTreeMap<usize, BufferedPath>,
    /// Per-stream-depth active clip rectangle and `q`/`Q` clip stack in page space.
    active_clips: BTreeMap<usize, Option<Rect>>,
    clip_stacks: BTreeMap<usize, Vec<Option<Rect>>>,
    /// Per-stream-depth marked-content `/MCID` stack so structure elements linked by redacted
    /// MCIDs are scrubbed even for short (`< 4` char) or image-only redactions.
    mcid_stacks: BTreeMap<usize, Vec<Option<i64>>>,
    redacted_mcids: HashSet<i64>,
    removed_glyphs: usize,
    removed_runs: Vec<String>,
    pending_removed_run: String,
    last_removed_end: Option<(Point, f32)>,
    kept_text: String,
    blanked_images: usize,
    removed_images: usize,
    removed_paths: usize,
    scrubbed_marked: usize,
    replaced_images: HashSet<ObjRef>,
    replaced_properties: HashSet<ObjRef>,
    unused_resource_refs: HashSet<ObjRef>,
}

impl<'a> PageRedactor<'a> {
    fn new(quads: Vec<Quad>, page_bounds: Rect, options: &'a RedactOptions) -> Self {
        Self {
            quads,
            page_bounds,
            options,
            paths: BTreeMap::new(),
            active_clips: BTreeMap::new(),
            clip_stacks: BTreeMap::new(),
            mcid_stacks: BTreeMap::new(),
            redacted_mcids: HashSet::new(),
            removed_glyphs: 0,
            removed_runs: Vec::new(),
            pending_removed_run: String::new(),
            last_removed_end: None,
            kept_text: String::new(),
            blanked_images: 0,
            removed_images: 0,
            removed_paths: 0,
            scrubbed_marked: 0,
            replaced_images: HashSet::new(),
            replaced_properties: HashSet::new(),
            unused_resource_refs: HashSet::new(),
        }
    }

    fn record_active_mcids(&mut self, depth: usize) {
        if let Some(stack) = self.mcid_stacks.get(&depth) {
            for mcid in stack.iter().flatten() {
                self.redacted_mcids.insert(*mcid);
            }
        }
    }

    fn flush_removed_run(&mut self) {
        if !self.pending_removed_run.is_empty() {
            let run = std::mem::take(&mut self.pending_removed_run);
            self.removed_runs.push(run);
        }
        self.last_removed_end = None;
    }

    fn push_removed_glyph_text(&mut self, piece: &str, origin: Point, end_pt: Point, em_px: f32) {
        if let Some((prev_end, prev_em)) = self.last_removed_end {
            let ref_em = prev_em.max(em_px).max(1.0);
            let dist = ((origin.x - prev_end.x).hypot(origin.y - prev_end.y)).abs();
            let dy = (origin.y - prev_end.y).abs();
            if dy <= ref_em * 0.65 && dist <= ref_em * 2.5 {
                if dist > ref_em * 0.22
                    && !self.pending_removed_run.is_empty()
                    && !self.pending_removed_run.ends_with(' ')
                    && !piece.starts_with(' ')
                {
                    self.pending_removed_run.push(' ');
                }
            } else {
                self.flush_removed_run();
            }
        }
        self.pending_removed_run.push_str(piece);
        self.last_removed_end = Some((end_pt, em_px));
    }

    fn merge_into(mut self, report: &mut RedactionReport, unredacted_page_text: &mut String) {
        self.flush_removed_run();
        if !self.kept_text.is_empty() {
            unredacted_page_text.push_str(&self.kept_text);
            unredacted_page_text.push(' ');
        }
        report.removed_glyphs += self.removed_glyphs;
        for run in self.removed_runs {
            let trimmed = run.trim();
            if !trimmed.is_empty() && !report.removed_text.iter().any(|r| r == trimmed) {
                report.removed_text.push(trimmed.to_owned());
            }
        }
        report.blanked_images += self.blanked_images;
        report.removed_images += self.removed_images;
        report.removed_paths += self.removed_paths;
        report.scrubbed_structure_entries += self.scrubbed_marked;
    }

    fn touches_area(&self, rect: Rect) -> bool {
        !rect.is_empty()
            && self
                .quads
                .iter()
                .any(|quad| rect_intersects_quad(rect, *quad))
    }

    fn covered_by_area(&self, rect: Rect) -> bool {
        rect.is_valid()
            && self
                .quads
                .iter()
                .any(|quad| quad.contains_quad(Quad::from_rect(rect)))
    }

    fn redact_text(&mut self, operation: &Operation, context: &FilterContext<'_>) -> Step {
        if self.options.text == RedactTextMode::Keep {
            return Step::Keep;
        }
        let state = context.state();
        let mut text = state.text.clone();
        if self.options.text == RedactTextMode::RemoveInvisibleOnly
            && text.mode.painting != GlyphPainting::Invisible
        {
            return Step::Keep;
        }
        let font = text.font.clone();
        let ctm = state.ctm;
        let mode = font
            .as_ref()
            .map_or(WritingMode::Horizontal, |f| f.writing_mode());

        let mut prefix_ops = Vec::new();
        let items: Vec<TextItem> = match operation {
            Operation::ShowText(s) => vec![TextItem::Text(s.clone())],
            Operation::ShowAdjusted(items) => items.to_vec(),
            Operation::NextLineShow(s) => {
                prefix_ops.push(Operation::NextLine);
                advance_line(&mut text);
                vec![TextItem::Text(s.clone())]
            }
            Operation::NextLineShowSpaced {
                word_spacing,
                char_spacing,
                text: s,
            } => {
                prefix_ops.push(Operation::WordSpacing(*word_spacing));
                prefix_ops.push(Operation::CharSpacing(*char_spacing));
                prefix_ops.push(Operation::NextLine);
                text.word_spacing = *word_spacing;
                text.char_spacing = *char_spacing;
                advance_line(&mut text);
                vec![TextItem::Text(s.clone())]
            }
            _ => return Step::Keep,
        };

        let mut any_removed = false;
        let mut out_items: Vec<TextItem> = Vec::new();
        let mut kept_bytes: Vec<u8> = Vec::new();
        let mut pending_skip_dist = 0.0_f32;

        let flush_kept = |kept: &mut Vec<u8>, out: &mut Vec<TextItem>| {
            if !kept.is_empty() {
                out.push(TextItem::Text(PdfString::new(std::mem::take(kept))));
            }
        };
        let flush_skip = |skip_dist: &mut f32, size: f32, out: &mut Vec<TextItem>| {
            if skip_dist.abs() > 1e-6 && size.abs() > 1e-6 {
                let adjust = -(*skip_dist / size) * 1000.0;
                if let Some(TextItem::Adjust(prev)) = out.last_mut() {
                    *prev += adjust;
                } else {
                    out.push(TextItem::Adjust(adjust));
                }
            }
            *skip_dist = 0.0;
        };

        for item in items {
            match item {
                TextItem::Adjust(by) => {
                    let dist = -by / 1000.0 * text.size;
                    advance_text(&mut text, dist, mode);
                    if pending_skip_dist.abs() > 1e-6 {
                        pending_skip_dist += dist;
                    } else {
                        flush_kept(&mut kept_bytes, &mut out_items);
                        out_items.push(TextItem::Adjust(by));
                    }
                }
                TextItem::Text(s) => {
                    let raw = s.as_bytes();
                    if let Some(font) = &font {
                        let mut offset = 0;
                        for code in font.decode(raw) {
                            let step = code.len.max(1).min(raw.len().saturating_sub(offset));
                            let slice = raw.get(offset..offset + step).unwrap_or_default();
                            offset += step;

                            let mut glyph_mat =
                                Matrix::scale(code.scale_x, 1.0).concat(text.glyph_matrix());
                            let mut advance = code.width;
                            if let (WritingMode::Vertical, Some(vertical)) = (mode, &code.vertical)
                            {
                                glyph_mat = Matrix::scale(code.scale_x, 1.0)
                                    .concat(Matrix::translate(
                                        -vertical.origin.x,
                                        -vertical.origin.y,
                                    ))
                                    .concat(text.glyph_matrix());
                                advance = vertical.advance;
                            }

                            let em_box = glyph_em_box(font, &code, mode, advance);
                            let full = glyph_mat.concat(ctm);
                            let page_box = full.transform_rect(em_box);
                            let origin = full.transform_point(Point::new(0.0, 0.0));
                            let end_pt = full.transform_point(match mode {
                                WritingMode::Horizontal => Point::new(advance, 0.0),
                                WritingMode::Vertical => Point::new(0.0, advance),
                            });
                            let em_px = full
                                .transform_vector(Point::new(0.0, 1.0))
                                .x
                                .hypot(full.transform_vector(Point::new(0.0, 1.0)).y)
                                .max(
                                    full.transform_vector(Point::new(1.0, 0.0))
                                        .x
                                        .hypot(full.transform_vector(Point::new(1.0, 0.0)).y),
                                );

                            let mut dist = advance * text.size + text.char_spacing;
                            if code.is_space {
                                dist += text.word_spacing;
                            }
                            advance_text(&mut text, dist, mode);

                            if glyph_intersects_quads(page_box, origin, end_pt, &self.quads) {
                                any_removed = true;
                                self.removed_glyphs += 1;
                                self.push_removed_glyph_text(
                                    code.text.as_str(),
                                    origin,
                                    end_pt,
                                    em_px,
                                );
                                flush_kept(&mut kept_bytes, &mut out_items);
                                pending_skip_dist += dist;
                            } else {
                                self.flush_removed_run();
                                self.kept_text.push_str(code.text.as_str());
                                flush_skip(&mut pending_skip_dist, text.size, &mut out_items);
                                kept_bytes.extend_from_slice(slice);
                            }
                        }
                    } else {
                        // Missing or damaged font resource: approximate 0.5 em advance per byte so
                        // text inside a redacted area is never left behind.
                        for &byte in raw {
                            let full = text.glyph_matrix().concat(ctm);
                            let advance = 0.5_f32;
                            let em_box = Rect::new(0.0, -0.22, advance, 0.85);
                            let page_box = full.transform_rect(em_box);
                            let origin = full.transform_point(Point::new(0.0, 0.0));
                            let end_pt = full.transform_point(Point::new(advance, 0.0));
                            let em_px = full
                                .transform_vector(Point::new(0.0, 1.0))
                                .x
                                .hypot(full.transform_vector(Point::new(0.0, 1.0)).y);
                            let piece = decode_pdf_doc(&[byte]);
                            let mut dist = advance * text.size + text.char_spacing;
                            if byte == b' ' {
                                dist += text.word_spacing;
                            }
                            advance_text(&mut text, dist, WritingMode::Horizontal);

                            if glyph_intersects_quads(page_box, origin, end_pt, &self.quads) {
                                any_removed = true;
                                self.removed_glyphs += 1;
                                self.push_removed_glyph_text(&piece, origin, end_pt, em_px);
                                flush_kept(&mut kept_bytes, &mut out_items);
                                pending_skip_dist += dist;
                            } else {
                                self.flush_removed_run();
                                self.kept_text.push_str(&piece);
                                flush_skip(&mut pending_skip_dist, text.size, &mut out_items);
                                kept_bytes.push(byte);
                            }
                        }
                    }
                }
            }
        }

        if !self.kept_text.ends_with(' ') && !self.kept_text.is_empty() {
            self.kept_text.push(' ');
        }
        if !any_removed {
            return Step::Keep;
        }
        self.record_active_mcids(context.depth());
        flush_kept(&mut kept_bytes, &mut out_items);
        flush_skip(&mut pending_skip_dist, text.size, &mut out_items);

        let mut ops = prefix_ops;
        if !out_items.is_empty() {
            ops.push(Operation::ShowAdjusted(out_items.into()));
        }
        if ops.is_empty() {
            Step::Drop
        } else {
            Step::Replace(ops)
        }
    }

    fn redact_image(
        &mut self,
        listed: Option<&Object>,
        stream: &Arc<Stream>,
        is_inline: bool,
        context: &mut FilterContext<'_>,
    ) -> Result<Step, ContentError> {
        if self.options.images == RedactImageMode::Keep {
            return Ok(Step::Keep);
        }
        let ctm = context.state().ctm;
        let img_bounds = ctm.transform_rect(Rect::new(0.0, 0.0, 1.0, 1.0));
        if !self.touches_area(img_bounds) {
            return Ok(Step::Keep);
        }

        match self.options.images {
            RedactImageMode::Keep => Ok(Step::Keep),
            RedactImageMode::Remove => {
                record_replaced_image_refs(&mut self.replaced_images, listed, &stream.dict);
                self.record_active_mcids(context.depth());
                self.removed_images += 1;
                Ok(Step::Drop)
            }
            RedactImageMode::RemoveUnlessInvisible => {
                if context.state().fill_alpha <= 0.0 {
                    Ok(Step::Keep)
                } else {
                    record_replaced_image_refs(&mut self.replaced_images, listed, &stream.dict);
                    self.record_active_mcids(context.depth());
                    self.removed_images += 1;
                    Ok(Step::Drop)
                }
            }
            RedactImageMode::BlankPixels => {
                // If completely covered by one redaction quad, simply drop the image draw call.
                if self.covered_by_area(img_bounds) {
                    record_replaced_image_refs(&mut self.replaced_images, listed, &stream.dict);
                    self.record_active_mcids(context.depth());
                    self.removed_images += 1;
                    return Ok(Step::Drop);
                }
                let Ok(image) = context.loader().image(stream, &context.resources()) else {
                    record_replaced_image_refs(&mut self.replaced_images, listed, &stream.dict);
                    self.record_active_mcids(context.depth());
                    self.removed_images += 1;
                    return Ok(Step::Drop);
                };
                match blank_image_pixels(stream, &image, ctm, &self.quads, context) {
                    Ok(Some(blanked)) => {
                        record_replaced_image_refs(&mut self.replaced_images, listed, &stream.dict);
                        self.record_active_mcids(context.depth());
                        self.blanked_images += 1;
                        if is_inline
                            && !blanked.dict.contains_key("SMask")
                            && !blanked.dict.contains_key("Mask")
                        {
                            Ok(Step::Replace(vec![Operation::InlineImage(Arc::new(
                                blanked,
                            ))]))
                        } else {
                            let obj = context.add_object(blanked);
                            let name = context.add_resource(ResourceKind::XObject, obj);
                            Ok(Step::Replace(vec![Operation::XObject(name)]))
                        }
                    }
                    Ok(None) => Ok(Step::Keep),
                    Err(ContentError::Cancelled) => Err(ContentError::Cancelled),
                    Err(_) => {
                        // Decoding a covered image failed; remove the image draw invocation
                        // rather than aborting the whole redaction.
                        record_replaced_image_refs(&mut self.replaced_images, listed, &stream.dict);
                        self.record_active_mcids(context.depth());
                        self.removed_images += 1;
                        Ok(Step::Drop)
                    }
                }
            }
        }
    }
}

impl ContentFilter for PageRedactor<'_> {
    fn enters(&self, kind: StreamKind) -> bool {
        // Type 3 glyph programs execute in glyph em space, not page space; text redaction already
        // removes covered Type 3 glyph invocations at the text-show operator level.
        kind != StreamKind::Glyph
    }

    fn operation(
        &mut self,
        operation: &Operation,
        context: &mut FilterContext<'_>,
    ) -> Result<Step, ContentError> {
        if context.kind() == StreamKind::Glyph {
            return Ok(Step::Keep);
        }
        let depth = context.depth();

        // Track q / Q graphics state stack for active clip bounds used by `sh` shading redaction.
        if matches!(operation, Operation::Save) {
            let cur = self.active_clips.get(&depth).copied().flatten();
            self.clip_stacks.entry(depth).or_default().push(cur);
        } else if matches!(operation, Operation::Restore) {
            let prev = self
                .clip_stacks
                .get_mut(&depth)
                .and_then(Vec::pop)
                .flatten();
            self.active_clips.insert(depth, prev);
        }

        // 1. Path construction & painting.
        if operation.builds_path() {
            if self.options.graphics == RedactGraphicsMode::Keep {
                return Ok(Step::Keep);
            }
            self.paths
                .entry(depth)
                .or_insert_with(BufferedPath::new)
                .push(operation);
            return Ok(Step::Drop);
        }
        if let Operation::Clip(rule) = operation {
            if self.options.graphics == RedactGraphicsMode::Keep {
                return Ok(Step::Keep);
            }
            self.paths
                .entry(depth)
                .or_insert_with(BufferedPath::new)
                .clip = Some(*rule);
            return Ok(Step::Drop);
        }
        if let Operation::PaintPath(painting) = operation {
            if self.options.graphics == RedactGraphicsMode::Keep {
                return Ok(Step::Keep);
            }
            let Some(buf) = self.paths.remove(&depth) else {
                return Ok(Step::Keep);
            };
            if buf.is_empty() {
                return Ok(Step::Keep);
            }
            let raw_clip_bounds = buf.path.transformed(context.state().ctm).bounds();
            let mut page_bounds = raw_clip_bounds;
            if buf.clip.is_some() && raw_clip_bounds.is_valid() {
                let next_clip = match self.active_clips.get(&depth).copied().flatten() {
                    Some(prev) => prev.intersect(raw_clip_bounds),
                    None => raw_clip_bounds,
                };
                self.active_clips.insert(depth, Some(next_clip));
            }
            if painting.strokes() && page_bounds.is_valid() {
                let half = (context.state().line.width * context.state().ctm.max_expansion()) * 0.5;
                page_bounds = page_bounds.inset(-half, -half);
            }
            let remove_paint = *painting != PathPainting::Discard
                && match self.options.graphics {
                    RedactGraphicsMode::Keep => false,
                    RedactGraphicsMode::RemoveIfTouched => self.touches_area(page_bounds),
                    RedactGraphicsMode::RemoveIfCovered => self.covered_by_area(page_bounds),
                };
            if remove_paint {
                self.record_active_mcids(depth);
                self.removed_paths += 1;
                if let Some(clip) = buf.clip {
                    // Keep the clip path so later content remains clipped accurately, but do not paint.
                    let mut ops = buf.operations;
                    ops.push(Operation::Clip(clip));
                    ops.push(Operation::PaintPath(PathPainting::Discard));
                    return Ok(Step::Replace(ops));
                }
                return Ok(Step::Drop);
            }
            let mut ops = buf.operations;
            if let Some(clip) = buf.clip {
                ops.push(Operation::Clip(clip));
            }
            ops.push(Operation::PaintPath(*painting));
            return Ok(Step::Replace(ops));
        }

        // 2. Text operators.
        if operation.shows_text() {
            return Ok(self.redact_text(operation, context));
        }

        // 3. Images (XObject and Inline).
        match operation {
            Operation::XObject(name) => {
                if let Some(listed) = context.resource(ResourceKind::XObject, name) {
                    let file = context.loader().file();
                    if let Object::Stream(stream) = file.resolve(&listed)
                        && read::name(file, &stream.dict, "Subtype").as_deref() == Some("Image")
                    {
                        return self.redact_image(Some(&listed), &stream, false, context);
                    }
                }
            }
            Operation::InlineImage(stream) => {
                return self.redact_image(None, stream, true, context);
            }
            Operation::Shading(name) if self.options.graphics != RedactGraphicsMode::Keep => {
                let ctm = context.state().ctm;
                let active_clip = self.active_clips.get(&depth).copied().flatten();
                let mut bounds = context
                    .resource(ResourceKind::Shading, name)
                    .and_then(|listed| {
                        let file = context.loader().file();
                        let resolved = file.resolve(&listed);
                        let dict = resolved.as_dict()?;
                        let bbox = read::rect(file, dict, "BBox")?;
                        Some(ctm.transform_rect(bbox))
                    })
                    .unwrap_or_else(|| active_clip.unwrap_or(self.page_bounds));
                if let Some(clip) = active_clip {
                    bounds = bounds.intersect(clip);
                }
                let remove_shading = match self.options.graphics {
                    RedactGraphicsMode::Keep => false,
                    RedactGraphicsMode::RemoveIfTouched => self.touches_area(bounds),
                    RedactGraphicsMode::RemoveIfCovered => self.covered_by_area(bounds),
                };
                if remove_shading {
                    self.record_active_mcids(depth);
                    self.removed_paths += 1;
                    return Ok(Step::Drop);
                }
            }
            Operation::EndMarked => {
                if let Some(stack) = self.mcid_stacks.get_mut(&depth) {
                    stack.pop();
                }
            }
            Operation::BeginMarked {
                tag,
                properties: None,
            } => {
                let _ = tag;
                self.mcid_stacks.entry(depth).or_default().push(None);
            }
            // Track active `/MCID` and strip `ActualText` / `Alt` / `E` from inline or named BDC
            // property dictionaries when scrubbing structure.
            Operation::BeginMarked {
                tag,
                properties: Some(Properties::Inline(dict)),
            } => {
                let mcid = read::int(context.loader().file(), dict, "MCID");
                self.mcid_stacks.entry(depth).or_default().push(mcid);
                if self.options.scrub_structure
                    && (dict.contains_key("ActualText")
                        || dict.contains_key("Alt")
                        || dict.contains_key("E"))
                {
                    let mut cleaned = Dict::clone(dict);
                    cleaned.remove("ActualText");
                    cleaned.remove("Alt");
                    cleaned.remove("E");
                    self.scrubbed_marked += 1;
                    return Ok(Step::Replace(vec![Operation::BeginMarked {
                        tag: tag.clone(),
                        properties: Some(Properties::Inline(Arc::new(cleaned))),
                    }]));
                }
            }
            Operation::BeginMarked {
                tag,
                properties: Some(Properties::Named(prop_name)),
            } => {
                let file = context.loader().file();
                let prop_obj = context.resource(ResourceKind::Properties, prop_name);
                let prop_dict = prop_obj
                    .as_ref()
                    .and_then(|o| file.resolve(o).as_dict().cloned());
                let mcid = prop_dict.as_ref().and_then(|d| read::int(file, d, "MCID"));
                self.mcid_stacks.entry(depth).or_default().push(mcid);
                if self.options.scrub_structure
                    && let Some(dict) = prop_dict
                    && (dict.contains_key("ActualText")
                        || dict.contains_key("Alt")
                        || dict.contains_key("E"))
                {
                    if let Some(prop_ref) = prop_obj.as_ref().and_then(Object::as_reference) {
                        self.replaced_properties.insert(prop_ref);
                    }
                    let mut cleaned = Dict::clone(&dict);
                    cleaned.remove("ActualText");
                    cleaned.remove("Alt");
                    cleaned.remove("E");
                    self.scrubbed_marked += 1;
                    return Ok(Step::Replace(vec![Operation::BeginMarked {
                        tag: tag.clone(),
                        properties: Some(Properties::Inline(Arc::new(cleaned))),
                    }]));
                }
            }
            _ => {}
        }

        Ok(Step::Keep)
    }

    fn finish(
        &mut self,
        operations: Vec<Operation>,
        context: &mut FilterContext<'_>,
    ) -> Result<Vec<Operation>, ContentError> {
        if context.kind() == StreamKind::Glyph {
            return Ok(operations);
        }
        // Only prune dead Pattern / ExtGState / Font selectors after redactions occurred in this
        // page pass so unredacted streams remain untouched.
        if self.removed_glyphs == 0
            && self.removed_paths == 0
            && self.removed_images == 0
            && self.blanked_images == 0
        {
            return Ok(operations);
        }

        #[derive(Clone, Default)]
        struct LiveState {
            font: Option<Name>,
            fill_pattern: Option<Name>,
            stroke_pattern: Option<Name>,
            ext_gstates: Vec<Name>,
        }

        let mut stack: Vec<LiveState> = Vec::new();
        let mut cur = LiveState::default();
        let mut live_fonts: HashSet<Name> = HashSet::new();
        let mut live_patterns: HashSet<Name> = HashSet::new();
        let mut live_extgs: HashSet<Name> = HashSet::new();

        for op in &operations {
            match op {
                Operation::Save => stack.push(cur.clone()),
                Operation::Restore => {
                    if let Some(prev) = stack.pop() {
                        cur = prev;
                    }
                }
                Operation::Font { name, .. } => cur.font = Some(name.clone()),
                Operation::Color {
                    target: PaintTarget::Fill,
                    pattern,
                    ..
                } => cur.fill_pattern = pattern.clone(),
                Operation::Color {
                    target: PaintTarget::Stroke,
                    pattern,
                    ..
                } => cur.stroke_pattern = pattern.clone(),
                Operation::ColorSpace(PaintTarget::Fill, _) => cur.fill_pattern = None,
                Operation::ColorSpace(PaintTarget::Stroke, _) => cur.stroke_pattern = None,
                Operation::ExtGState(name) => cur.ext_gstates.push(name.clone()),
                op if op.shows_text() => {
                    if let Some(f) = &cur.font {
                        live_fonts.insert(f.clone());
                    }
                    if let Some(p) = &cur.fill_pattern {
                        live_patterns.insert(p.clone());
                    }
                    if let Some(p) = &cur.stroke_pattern {
                        live_patterns.insert(p.clone());
                    }
                    live_extgs.extend(cur.ext_gstates.iter().cloned());
                }
                Operation::PaintPath(p) if *p != PathPainting::Discard => {
                    if p.fill().is_some()
                        && let Some(pat) = &cur.fill_pattern
                    {
                        live_patterns.insert(pat.clone());
                    }
                    if p.strokes()
                        && let Some(pat) = &cur.stroke_pattern
                    {
                        live_patterns.insert(pat.clone());
                    }
                    live_extgs.extend(cur.ext_gstates.iter().cloned());
                }
                Operation::Shading(_) | Operation::XObject(_) | Operation::InlineImage(_) => {
                    if let Some(f) = &cur.font {
                        live_fonts.insert(f.clone());
                    }
                    if let Some(p) = &cur.fill_pattern {
                        live_patterns.insert(p.clone());
                    }
                    if let Some(p) = &cur.stroke_pattern {
                        live_patterns.insert(p.clone());
                    }
                    live_extgs.extend(cur.ext_gstates.iter().cloned());
                }
                _ => {}
            }
        }

        let mut pruned = Vec::with_capacity(operations.len());
        for op in operations {
            match &op {
                Operation::Font { name, .. } if !live_fonts.contains(name) => {
                    if let Some(obj) = context.resource(ResourceKind::Font, name)
                        && let Some(id) = obj.as_reference()
                    {
                        self.unused_resource_refs.insert(id);
                    }
                }
                Operation::Color {
                    pattern: Some(name),
                    ..
                } if !live_patterns.contains(name) => {
                    if let Some(obj) = context.resource(ResourceKind::Pattern, name)
                        && let Some(id) = obj.as_reference()
                    {
                        self.unused_resource_refs.insert(id);
                    }
                }
                Operation::ExtGState(name) if !live_extgs.contains(name) => {
                    if let Some(obj) = context.resource(ResourceKind::ExtGState, name) {
                        if let Some(id) = obj.as_reference() {
                            self.unused_resource_refs.insert(id);
                        }
                        let file = context.loader().file();
                        if let Object::Dict(gs) = file.resolve(&obj)
                            && let Object::Dict(smask) = file.get(&gs, "SMask")
                            && let Some(g_id) = smask.get("G").and_then(Object::as_reference)
                        {
                            self.unused_resource_refs.insert(g_id);
                        }
                    }
                }
                _ => pruned.push(op),
            }
        }
        Ok(pruned)
    }

    fn needs_position(&self) -> bool {
        true
    }
}

fn advance_line(text: &mut TextState) {
    let moved = Matrix::translate(0.0, -text.leading).concat(text.line_matrix);
    if moved.is_finite() {
        text.line_matrix = moved;
        text.matrix = moved;
    }
}

fn advance_text(text: &mut TextState, distance: f32, mode: WritingMode) {
    let step = match mode {
        WritingMode::Horizontal => Matrix::translate(distance * text.horizontal_scale, 0.0),
        WritingMode::Vertical => Matrix::translate(0.0, distance),
    };
    let moved = step.concat(text.matrix);
    if moved.is_finite() {
        text.matrix = moved;
    }
}

fn glyph_em_box(
    font: &PdfFont,
    code: &crate::resource::CharCode,
    mode: WritingMode,
    advance: f32,
) -> Rect {
    let cell_box = match mode {
        WritingMode::Horizontal => {
            if let Some(t3_bounds) = font.type3().and_then(|t3| t3.bounds) {
                t3_bounds
            } else {
                let w = if code.width > 0.01 { code.width } else { 0.25 };
                Rect::new(0.0, -0.22, w, 0.85)
            }
        }
        WritingMode::Vertical => {
            let h = if advance < -0.01 { advance } else { -0.25 };
            Rect::new(-0.5, h, 0.5, 0.0)
        }
    };
    let outline_box = font
        .font()
        .and_then(|f| {
            code.glyph
                .filter(|g| *g != GlyphId::NOTDEF)
                .map(|g| f.glyph_bounds(g))
        })
        .filter(|r| !r.is_empty());
    match outline_box {
        Some(ob) => ob.enclose(cell_box),
        None => cell_box,
    }
}

fn glyph_intersects_quads(page_box: Rect, origin: Point, end_pt: Point, quads: &[Quad]) -> bool {
    if !page_box.is_empty()
        && quads
            .iter()
            .any(|quad| rect_intersects_quad(page_box, *quad))
    {
        return true;
    }
    // Handle zero-size or 1D collapsed matrices (hidden 0 pt text).
    quads.iter().any(|quad| {
        quad.contains(origin)
            || quad.contains(end_pt)
            || [
                (quad.ul, quad.ur),
                (quad.ur, quad.lr),
                (quad.lr, quad.ll),
                (quad.ll, quad.ul),
            ]
            .iter()
            .any(|&(q0, q1)| segments_intersect(origin, end_pt, q0, q1))
    })
}

fn pixel_bounds_for_quads(
    width: usize,
    height: usize,
    inv: Matrix,
    quads: &[Quad],
) -> Option<(usize, usize, usize, usize)> {
    let mut px_min = width;
    let mut px_max = 0_usize;
    let mut py_min = height;
    let mut py_max = 0_usize;
    for quad in quads {
        let img_rect = inv.transform_quad(*quad).bounds();
        if img_rect.is_empty() {
            continue;
        }
        let x0 = (img_rect.x0 * width as f32).floor().max(0.0) as usize;
        let x1 = (img_rect.x1 * width as f32).ceil().min(width as f32) as usize;
        let y0 = ((1.0 - img_rect.y1) * height as f32).floor().max(0.0) as usize;
        let y1 = ((1.0 - img_rect.y0) * height as f32)
            .ceil()
            .min(height as f32) as usize;
        px_min = px_min.min(x0);
        px_max = px_max.max(x1);
        py_min = py_min.min(y0);
        py_max = py_max.max(y1);
    }
    (px_min < px_max && py_min < py_max).then_some((px_min, px_max, py_min, py_max))
}

fn pixel_touches_quads(
    px: usize,
    py: usize,
    width: usize,
    height: usize,
    ctm: Matrix,
    quads: &[Quad],
) -> bool {
    let u = (px as f32 + 0.5) / width as f32;
    let v = 1.0 - (py as f32 + 0.5) / height as f32;
    let center = ctm.transform_point(Point::new(u, v));
    if quads.iter().any(|q| q.contains(center)) {
        return true;
    }
    // Also catch sub-pixel redaction boxes lying inside a coarse pixel without bleeding across
    // exact grid boundaries into adjacent pixels.
    let u0 = (px as f32 + 0.05) / width as f32;
    let u1 = (px as f32 + 0.95) / width as f32;
    let v0 = 1.0 - (py as f32 + 0.95) / height as f32;
    let v1 = 1.0 - (py as f32 + 0.05) / height as f32;
    let pixel_rect = ctm.transform_rect(Rect::new(u0, v0, u1, v1));
    !pixel_rect.is_empty() && quads.iter().any(|q| rect_intersects_quad(pixel_rect, *q))
}

fn pixel_covered_by_quads(
    px: usize,
    py: usize,
    width: usize,
    height: usize,
    ctm: Matrix,
    quads: &[Quad],
) -> bool {
    let u0 = (px as f32 + 0.05) / width as f32;
    let u1 = (px as f32 + 0.95) / width as f32;
    let v0 = 1.0 - (py as f32 + 0.95) / height as f32;
    let v1 = 1.0 - (py as f32 + 0.05) / height as f32;
    let corners = [
        ctm.transform_point(Point::new(u0, v0)),
        ctm.transform_point(Point::new(u1, v0)),
        ctm.transform_point(Point::new(u1, v1)),
        ctm.transform_point(Point::new(u0, v1)),
    ];
    corners
        .iter()
        .all(|&pt| quads.iter().any(|q| q.contains(pt)))
}

enum BlankedExternalMask {
    None,
    SoftMask {
        stream: Stream,
        changed: bool,
        dims: (usize, usize),
        matte: Option<Object>,
    },
    StencilMask {
        stream: Stream,
        changed: bool,
        dims: (usize, usize),
    },
}

fn blank_external_mask(
    orig_stream: &Stream,
    image: &Image,
    request: ImageRequest,
    ctm: Matrix,
    inv: Matrix,
    quads: &[Quad],
    context: &FilterContext<'_>,
) -> Result<Option<BlankedExternalMask>, ContentError> {
    let file = context.loader().file();
    let orig_smask = file.get(&orig_stream.dict, "SMask");
    let orig_mask = file.get(&orig_stream.dict, "Mask");
    let is_smask_stream = matches!(orig_smask, Object::Stream(_));
    let is_explicit_mask_stream = !is_smask_stream && matches!(orig_mask, Object::Stream(_));
    let has_non_none_smask = orig_stream.dict.contains_key("SMask")
        && !matches!(orig_smask, Object::Null)
        && orig_smask.as_name().is_none_or(|n| n != "None");

    if !is_smask_stream && !is_explicit_mask_stream {
        if has_non_none_smask {
            // Unreadable or damaged /SMask entry: signal caller not to copy it untouched.
            return Ok(None);
        }
        return Ok(Some(BlankedExternalMask::None));
    }

    let Some(mask_img) = image.soft_mask() else {
        // Damaged external mask stream: never leave the image or its mask unredacted.
        return Ok(None);
    };
    let mask_raster = mask_img.decode(request, context.cancel_token())?;
    let mw = mask_raster.width as usize;
    let mh = mask_raster.height as usize;
    if mw == 0 || mh == 0 {
        return Ok(None);
    }
    let mask_ch = usize::from(mask_raster.components) + usize::from(mask_raster.has_alpha);
    let mut mask_changed = false;

    if is_explicit_mask_stream {
        let mut samples_u8 = Vec::with_capacity(mw * mh);
        match &mask_raster.samples {
            RasterSamples::Eight(s) => {
                for px in s.chunks_exact(mask_ch.max(1)) {
                    samples_u8.push(px[0]);
                }
            }
            RasterSamples::Sixteen(s) => {
                for px in s.chunks_exact(mask_ch.max(1)) {
                    samples_u8.push((px[0] >> 8) as u8);
                }
            }
        }
        if let Some((mx0, mx1, my0, my1)) = pixel_bounds_for_quads(mw, mh, inv, quads) {
            for my in my0..my1 {
                for mx in mx0..mx1 {
                    if pixel_touches_quads(mx, my, mw, mh, ctm, quads)
                        && let Some(slot) = samples_u8.get_mut(my * mw + mx)
                        && *slot != 0
                    {
                        *slot = 0;
                        mask_changed = true;
                    }
                }
            }
        }
        let row_bytes = mw.div_ceil(8);
        let mut packed = vec![0_u8; row_bytes * mh];
        for my in 0..mh {
            for mx in 0..mw {
                if samples_u8.get(my * mw + mx).copied().unwrap_or(0) >= 128 {
                    packed[my * row_bytes + mx / 8] |= 0x80_u8 >> (mx % 8);
                }
            }
        }
        let mut mdict = Dict::new();
        mdict.set("Type", Object::name("XObject"));
        mdict.set("Subtype", Object::name("Image"));
        mdict.set("Width", mask_raster.width);
        mdict.set("Height", mask_raster.height);
        mdict.set("BitsPerComponent", 1);
        mdict.set("ImageMask", true);
        mdict.set("Decode", vec![Object::Int(1), Object::Int(0)]);
        mdict.set("Filter", Object::name("FlateDecode"));
        return Ok(Some(BlankedExternalMask::StencilMask {
            stream: Stream::new(mdict, encode_flate(&packed, FLATE_LEVEL)),
            changed: mask_changed,
            dims: (mw, mh),
        }));
    }

    // Soft mask stream (`/SMask`): blank covered opacity samples to 0 (transparent).
    let matte = match &orig_smask {
        Object::Stream(s) => s.dict.get("Matte").cloned(),
        _ => None,
    };
    let (mask_bits, mask_bytes) = match &mask_raster.samples {
        RasterSamples::Eight(s) => {
            let mut gray: Vec<u8> = s.chunks_exact(mask_ch.max(1)).map(|px| px[0]).collect();
            if let Some((mx0, mx1, my0, my1)) = pixel_bounds_for_quads(mw, mh, inv, quads) {
                for my in my0..my1 {
                    for mx in mx0..mx1 {
                        if pixel_touches_quads(mx, my, mw, mh, ctm, quads)
                            && let Some(slot) = gray.get_mut(my * mw + mx)
                        {
                            *slot = 0;
                            mask_changed = true;
                        }
                    }
                }
            }
            (8_u8, gray)
        }
        RasterSamples::Sixteen(s) => {
            let mut gray: Vec<u16> = s.chunks_exact(mask_ch.max(1)).map(|px| px[0]).collect();
            if let Some((mx0, mx1, my0, my1)) = pixel_bounds_for_quads(mw, mh, inv, quads) {
                for my in my0..my1 {
                    for mx in mx0..mx1 {
                        if pixel_touches_quads(mx, my, mw, mh, ctm, quads)
                            && let Some(slot) = gray.get_mut(my * mw + mx)
                        {
                            *slot = 0;
                            mask_changed = true;
                        }
                    }
                }
            }
            let mut bytes = Vec::with_capacity(gray.len() * 2);
            for v in gray {
                bytes.extend_from_slice(&v.to_be_bytes());
            }
            (16_u8, bytes)
        }
    };
    let mut mdict = Dict::new();
    mdict.set("Type", Object::name("XObject"));
    mdict.set("Subtype", Object::name("Image"));
    mdict.set("Width", mask_raster.width);
    mdict.set("Height", mask_raster.height);
    mdict.set("BitsPerComponent", i64::from(mask_bits));
    mdict.set("ColorSpace", Object::name("DeviceGray"));
    mdict.set("Filter", Object::name("FlateDecode"));
    Ok(Some(BlankedExternalMask::SoftMask {
        stream: Stream::new(mdict, encode_flate(&mask_bytes, FLATE_LEVEL)),
        changed: mask_changed,
        dims: (mw, mh),
        matte,
    }))
}

/// Blanks every pixel of `image` (and any `/SMask` or `/Mask` stream) overlapping `quads`.
/// Returns `Ok(None)` if no pixels were touched, or `Ok(Some(new_stream))` with a fresh stream.
fn blank_image_pixels(
    orig_stream: &Stream,
    image: &Image,
    ctm: Matrix,
    quads: &[Quad],
    context: &mut FilterContext<'_>,
) -> Result<Option<Stream>, ContentError> {
    let Some(inv) = ctm.invert() else {
        return Ok(None);
    };
    let request = ImageRequest {
        reduce: 0,
        limit: context.loader().limits().max_bitmap,
    };
    let raster = image.decode(request, context.cancel_token())?;
    let width = raster.width as usize;
    let height = raster.height as usize;
    if width == 0 || height == 0 {
        return Ok(None);
    }

    let Some(ext_mask) =
        blank_external_mask(orig_stream, image, request, ctm, inv, quads, context)?
    else {
        // An undecodable external mask cannot be safely partially blanked; tell caller to drop.
        return Err(ContentError::Unsupported(
            "cannot safely blank damaged image mask during redaction",
        ));
    };
    let (ext_mask_changed, ext_mask_dims) = match &ext_mask {
        BlankedExternalMask::None => (false, None),
        BlankedExternalMask::SoftMask { changed, dims, .. }
        | BlankedExternalMask::StencilMask { changed, dims, .. } => (*changed, Some(*dims)),
    };
    let has_higher_res_mask = ext_mask_dims.is_some_and(|(mw, mh)| mw > width || mh > height);

    let base_bounds = pixel_bounds_for_quads(width, height, inv, quads);
    if base_bounds.is_none() && !ext_mask_changed {
        return Ok(None);
    }
    let (px_min, px_max, py_min, py_max) = base_bounds.unwrap_or((0, 0, 0, 0));

    let should_blank_base = |px: usize, py: usize| -> bool {
        if has_higher_res_mask {
            pixel_covered_by_quads(px, py, width, height, ctm, quads)
        } else {
            pixel_touches_quads(px, py, width, height, ctm, quads)
        }
    };

    let is_stencil = matches!(image.kind(), ImageKind::Stencil);
    let non_device_space = match image.kind() {
        ImageKind::Color(space)
            if !matches!(
                space.kind(),
                ColorSpaceKind::Gray | ColorSpaceKind::Rgb | ColorSpaceKind::Cmyk
            ) =>
        {
            Some(space)
        }
        _ => None,
    };
    let is_cmyk = non_device_space.is_none()
        && image
            .color_space()
            .is_some_and(|space| space.kind() == ColorSpaceKind::Cmyk);
    // Paper white for Gray/RGB (max sample), zero ink for CMYK, and 0 (unpainted) for stencil.
    let fill_u8: u8 = if is_stencil || is_cmyk { 0 } else { 255 };
    let fill_u16: u16 = if is_stencil || is_cmyk { 0 } else { u16::MAX };

    let orig_color_ch = usize::from(raster.components);
    let orig_total_ch = orig_color_ch + usize::from(raster.has_alpha);
    let mut changed = false;

    let (bits, color_ch, color_bytes, alpha_bytes) = if let Some(orig_space) = non_device_space {
        // Convert Indexed / Separation / DeviceN / Lab / ICC images to DeviceRGB so blanked
        // pixels paint pure white even if white is not in the palette.
        let pixels = width.saturating_mul(height);
        let mut src_color = Vec::with_capacity(pixels * orig_color_ch);
        let mut alpha = raster.has_alpha.then(|| Vec::with_capacity(pixels));
        match &raster.samples {
            RasterSamples::Eight(samples) => {
                for pixel in samples.chunks_exact(orig_total_ch) {
                    src_color.extend_from_slice(&pixel[..orig_color_ch]);
                    if let Some(a) = &mut alpha {
                        a.push(pixel[orig_color_ch]);
                    }
                }
            }
            RasterSamples::Sixteen(samples) => {
                for pixel in samples.chunks_exact(orig_total_ch) {
                    for &s in &pixel[..orig_color_ch] {
                        src_color.push((s >> 8) as u8);
                    }
                    if let Some(a) = &mut alpha {
                        a.push((pixel[orig_color_ch] >> 8) as u8);
                    }
                }
            }
        }
        let params = context.state().color_params(PaintTarget::Fill);
        let defaults = context.default_color_spaces();
        let from = defaults.resolve(orig_space);
        let to = defaults.resolve(&ColorSpace::device_rgb());
        let converter = Converter::new(&from, &to, params)
            .map_err(|_| ContentError::Unsupported("nested color space during redaction"))?;
        let mut rgb = vec![0_u8; pixels * 3];
        converter.convert_pixels_8(&src_color, &mut rgb, ExtraChannels::default());
        for py in py_min..py_max {
            for px in px_min..px_max {
                if should_blank_base(px, py) {
                    let pixel_idx = py * width + px;
                    if let Some(pixel) = rgb.get_mut(pixel_idx * 3..pixel_idx * 3 + 3) {
                        pixel.fill(255);
                        if let Some(a) = &mut alpha
                            && let Some(slot) = a.get_mut(pixel_idx)
                        {
                            *slot = 0;
                        }
                        changed = true;
                    }
                }
            }
        }
        if !changed && !ext_mask_changed {
            return Ok(None);
        }
        (8_u8, 3_usize, rgb, alpha)
    } else {
        match &raster.samples {
            RasterSamples::Eight(samples) => {
                let mut work = samples.clone();
                for py in py_min..py_max {
                    for px in px_min..px_max {
                        if should_blank_base(px, py) {
                            let base = (py * width + px) * orig_total_ch;
                            if let Some(pixel) = work.get_mut(base..base + orig_total_ch) {
                                for sample in &mut pixel[..orig_color_ch] {
                                    *sample = fill_u8;
                                }
                                if raster.has_alpha {
                                    pixel[orig_color_ch] = 0;
                                }
                                changed = true;
                            }
                        }
                    }
                }
                if !changed && !ext_mask_changed {
                    return Ok(None);
                }
                if raster.has_alpha {
                    let mut color = Vec::with_capacity(width * height * orig_color_ch);
                    let mut alpha = Vec::with_capacity(width * height);
                    for pixel in work.chunks_exact(orig_total_ch) {
                        color.extend_from_slice(&pixel[..orig_color_ch]);
                        alpha.push(pixel[orig_color_ch]);
                    }
                    (8_u8, orig_color_ch, color, Some(alpha))
                } else {
                    (8_u8, orig_color_ch, work, None)
                }
            }
            RasterSamples::Sixteen(samples) => {
                let mut work = samples.clone();
                for py in py_min..py_max {
                    for px in px_min..px_max {
                        if should_blank_base(px, py) {
                            let base = (py * width + px) * orig_total_ch;
                            if let Some(pixel) = work.get_mut(base..base + orig_total_ch) {
                                for sample in &mut pixel[..orig_color_ch] {
                                    *sample = fill_u16;
                                }
                                if raster.has_alpha {
                                    pixel[orig_color_ch] = 0;
                                }
                                changed = true;
                            }
                        }
                    }
                }
                if !changed && !ext_mask_changed {
                    return Ok(None);
                }
                let mut color = Vec::with_capacity(width * height * orig_color_ch * 2);
                let mut alpha = raster
                    .has_alpha
                    .then(|| Vec::with_capacity(width * height * 2));
                for pixel in work.chunks_exact(orig_total_ch) {
                    for &s in &pixel[..orig_color_ch] {
                        color.extend_from_slice(&s.to_be_bytes());
                    }
                    if let Some(alpha_buf) = &mut alpha {
                        alpha_buf.extend_from_slice(&pixel[orig_color_ch].to_be_bytes());
                    }
                }
                (16_u8, orig_color_ch, color, alpha)
            }
        }
    };

    let mut dict = Dict::new();
    dict.set("Type", Object::name("XObject"));
    dict.set("Subtype", Object::name("Image"));
    dict.set("Width", raster.width);
    dict.set("Height", raster.height);
    for key in ["OC", "Intent", "Interpolate"] {
        if let Some(val) = orig_stream.dict.get(key) {
            dict.set(key, val.clone());
        }
    }
    if is_stencil {
        // ISO 32000-2 table 89 requires 1-bit samples for /ImageMask true.
        // With /Decode [1 0], bit 1 paints (original sample >= 128) and bit 0 is transparent.
        let row_bytes = width.div_ceil(8);
        let mut packed = vec![0_u8; row_bytes * height];
        for py in 0..height {
            for px in 0..width {
                let sample = color_bytes.get(py * width + px).copied().unwrap_or(0);
                if sample >= 128 {
                    packed[py * row_bytes + px / 8] |= 0x80_u8 >> (px % 8);
                }
            }
        }
        dict.set("BitsPerComponent", 1);
        dict.set("ImageMask", true);
        dict.set("Decode", vec![Object::Int(1), Object::Int(0)]);
        dict.set("Filter", Object::name("FlateDecode"));
        return Ok(Some(Stream::new(dict, encode_flate(&packed, FLATE_LEVEL))));
    }
    dict.set("BitsPerComponent", i64::from(bits));
    let cs = match color_ch {
        1 => Object::name("DeviceGray"),
        3 => Object::name("DeviceRGB"),
        4 => Object::name("DeviceCMYK"),
        _ => orig_stream
            .dict
            .get("ColorSpace")
            .cloned()
            .unwrap_or_else(|| Object::name("DeviceRGB")),
    };
    dict.set("ColorSpace", cs);
    if let Some(alpha) = alpha_bytes {
        let mut mask_dict = Dict::new();
        mask_dict.set("Type", Object::name("XObject"));
        mask_dict.set("Subtype", Object::name("Image"));
        mask_dict.set("Width", raster.width);
        mask_dict.set("Height", raster.height);
        mask_dict.set("BitsPerComponent", i64::from(bits));
        mask_dict.set("ColorSpace", Object::name("DeviceGray"));
        mask_dict.set("Filter", Object::name("FlateDecode"));
        let mask_ref =
            context.add_object(Stream::new(mask_dict, encode_flate(&alpha, FLATE_LEVEL)));
        dict.set("SMask", mask_ref);
    } else {
        match ext_mask {
            BlankedExternalMask::None => {}
            BlankedExternalMask::SoftMask {
                mut stream, matte, ..
            } => {
                if non_device_space.is_none()
                    && let Some(m) = matte
                {
                    stream.dict.set("Matte", m);
                }
                let mask_ref = context.add_object(stream);
                dict.set("SMask", mask_ref);
            }
            BlankedExternalMask::StencilMask { stream, .. } => {
                let mask_ref = context.add_object(stream);
                dict.set("Mask", mask_ref);
            }
        }
    }
    dict.set("Filter", Object::name("FlateDecode"));
    Ok(Some(Stream::new(
        dict,
        encode_flate(&color_bytes, FLATE_LEVEL),
    )))
}

// =========================================================================
// Annotations, overlays, structure, metadata, and attachments
// =========================================================================

fn scrub_redacted_page_artifacts(edit: &mut Edit, page_index: usize) -> Result<(), ProtectError> {
    let file = edit.file().clone();
    let page = file.page(page_index)?;
    let Some(page_id) = page.id() else {
        return Ok(());
    };
    let thumb_ref = page.dict().get("Thumb").and_then(Object::as_reference);
    let piece_ref = page.dict().get("PieceInfo").and_then(Object::as_reference);
    let has_thumb = page.dict().contains_key("Thumb");
    let has_piece = page.dict().contains_key("PieceInfo");
    if let Some(id) = thumb_ref {
        edit.delete(id);
    }
    if let Some(id) = piece_ref {
        edit.delete(id);
    }
    if has_thumb || has_piece {
        edit.update_dict(page_id, |dict| {
            dict.remove("Thumb");
            dict.remove("PieceInfo");
        })?;
    }
    Ok(())
}

fn collect_annot_or_field_terms(file: &File, dict: &Dict, out: &mut Vec<String>) {
    let is_redact_annot = read::name(file, dict, "Subtype").as_deref() == Some("Redact");
    for key in [
        "Contents",
        "Subj",
        "RC",
        "OverlayText",
        "V",
        "DV",
        "RV",
        "TU",
    ] {
        // A `/Redact` annotation's `/OverlayText` is the replacement label painted onto the
        // redacted area, not secret content to verify absent after redaction.
        if is_redact_annot && key == "OverlayText" {
            continue;
        }
        if let Some(text) = read::text(file, dict, key) {
            let trimmed = text.trim();
            if !trimmed.is_empty() && !out.iter().any(|t| t == trimmed) {
                out.push(trimmed.to_owned());
            }
        }
    }
    for opt in choice_opt_texts(file, dict) {
        let trimmed = opt.trim();
        if !trimmed.is_empty() && !out.iter().any(|t| t == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
}

fn remove_overlapping_annotations(
    edit: &mut Edit,
    page_index: usize,
    quads: &[Quad],
    removed_terms: &mut Vec<String>,
    out_removed_ids: &mut HashSet<u32>,
) -> Result<usize, ProtectError> {
    let file = edit.file().clone();
    let page = file.page(page_index)?;
    let Some(page_id) = page.id() else {
        return Ok(0);
    };
    let to_page = page.geometry(&file).to_page();
    let annots = read::array(&file, page.dict(), "Annots");
    if annots.is_empty() {
        return Ok(0);
    }
    let mut kept = Vec::with_capacity(annots.len());
    let mut removed_ids: HashSet<u32> = HashSet::new();
    let mut parent_queue: Vec<ObjRef> = Vec::new();
    let mut removed = 0;

    for item in annots {
        let resolved = file.resolve(&item);
        let Some(dict) = resolved.as_dict() else {
            kept.push(item);
            continue;
        };
        let rect_overlaps = read::rect(&file, dict, "Rect").is_some_and(|pdf_rect| {
            let page_rect = to_page.transform_rect(pdf_rect);
            quads.iter().any(|q| rect_intersects_quad(page_rect, *q))
        });
        let quad_overlaps = redact_annot_quads(&file, dict, to_page)
            .into_iter()
            .any(|aq| {
                let bounds = aq.bounds();
                !bounds.is_empty() && quads.iter().any(|q| rect_intersects_quad(bounds, *q))
            });
        if rect_overlaps || quad_overlaps {
            removed += 1;
            collect_annot_or_field_terms(&file, dict, removed_terms);
            let subtype = read::name(&file, dict, "Subtype");
            if subtype.as_deref() == Some("Widget")
                && let Some(parent_id) = dict.get("Parent").and_then(Object::as_reference)
            {
                parent_queue.push(parent_id);
            }
            if let Some(id) = item.as_reference() {
                if subtype.as_deref() == Some("Popup")
                    && let Some(parent_id) = dict.get("Parent").and_then(Object::as_reference)
                {
                    let _ = edit.update_dict(parent_id, |parent_dict| {
                        if parent_dict.get("Popup").and_then(Object::as_reference) == Some(id) {
                            parent_dict.remove("Popup");
                        }
                    });
                }
                removed_ids.insert(id.number);
                edit.delete(id);
            }
        } else {
            kept.push(item);
        }
    }

    if removed > 0 {
        edit.update_dict(page_id, |dict| {
            if kept.is_empty() {
                dict.remove("Annots");
            } else {
                dict.set("Annots", kept);
            }
        })?;
        // Walk full multi-level `/Parent` chains up to `/AcroForm /Fields`, scrubbing and pruning
        // any field node whose `/Kids` have all been removed.
        let mut seen_parents: HashSet<u32> = HashSet::new();
        while let Some(parent_ref) = parent_queue.pop() {
            if !seen_parents.insert(parent_ref.number) || seen_parents.len() > 256 {
                continue;
            }
            let snap = edit.file().clone();
            if let Object::Dict(parent_dict) = snap.object(parent_ref) {
                let kids = read::array(&snap, &parent_dict, "Kids");
                let remaining_kids: Vec<Object> = kids
                    .into_iter()
                    .filter(|k| {
                        k.as_reference()
                            .is_none_or(|id| !removed_ids.contains(&id.number))
                    })
                    .collect();
                if remaining_kids.is_empty() {
                    collect_annot_or_field_terms(&snap, &parent_dict, removed_terms);
                    removed_ids.insert(parent_ref.number);
                    if let Some(grandparent) =
                        parent_dict.get("Parent").and_then(Object::as_reference)
                    {
                        parent_queue.push(grandparent);
                    }
                    let _ = edit.update_dict(parent_ref, |d| {
                        d.remove("Kids");
                        d.remove("V");
                        d.remove("DV");
                        d.remove("RV");
                        d.remove("Opt");
                        d.remove("TU");
                        d.remove("AP");
                    });
                    edit.delete(parent_ref);
                } else {
                    let _ = edit.update_dict(parent_ref, |d| d.set("Kids", remaining_kids));
                }
            }
        }
        if !removed_ids.is_empty() {
            let root = edit.file().root();
            let mut acro = read::dict(edit.file(), &root, "AcroForm");
            if !acro.is_empty() {
                acro.remove("XFA");
                let fields = read::array(edit.file(), &acro, "Fields");
                let remaining: Vec<Object> = fields
                    .into_iter()
                    .filter(|obj| {
                        obj.as_reference()
                            .is_none_or(|id| !removed_ids.contains(&id.number))
                    })
                    .collect();
                if remaining.is_empty() {
                    edit.update_root(|root| {
                        root.remove("AcroForm");
                    });
                } else {
                    acro.set("Fields", remaining);
                    let acro_ref = root.get("AcroForm").and_then(Object::as_reference);
                    match acro_ref {
                        Some(id) => edit.set(id, acro),
                        None => edit.update_root(|root| root.set("AcroForm", acro)),
                    }
                }
            }
        }
        out_removed_ids.extend(removed_ids);
    }
    Ok(removed)
}

fn draw_overlays(
    edit: &mut Edit,
    page_index: usize,
    areas: &[&RedactionArea],
    options: &RedactOptions,
) -> Result<(), ProtectError> {
    let file = edit.file().clone();
    let page = file.page(page_index)?;
    let Some(page_id) = page.id() else {
        return Ok(());
    };
    let to_pdf = page.geometry(&file).to_pdf();
    let num = format_real_f32;
    let mut overlay_stream = String::new();
    let mut needs_font = false;
    let mut used_overlay_codes: BTreeSet<u8> = BTreeSet::new();

    for area in areas {
        let Some(overlay) = area.overlay.as_ref().or(options.default_overlay.as_ref()) else {
            continue;
        };
        let [fr, fg, fb] = overlay.fill_color;
        for quad in &area.quads {
            if quad.is_empty() {
                continue;
            }
            let pdf_quad = to_pdf.transform_quad(*quad);
            overlay_stream.push_str("q\n");
            overlay_stream.push_str(&format!(
                "{} {} {} rg\n{} {} m {} {} l {} {} l {} {} l h f\n",
                num(fr.clamp(0.0, 1.0)),
                num(fg.clamp(0.0, 1.0)),
                num(fb.clamp(0.0, 1.0)),
                num(pdf_quad.ul.x),
                num(pdf_quad.ul.y),
                num(pdf_quad.ur.x),
                num(pdf_quad.ur.y),
                num(pdf_quad.lr.x),
                num(pdf_quad.lr.y),
                num(pdf_quad.ll.x),
                num(pdf_quad.ll.y),
            ));
            if let Some([br, bg, bb]) = overlay.border_color {
                overlay_stream.push_str(&format!(
                    "0.5 w {} {} {} RG\n{} {} m {} {} l {} {} l {} {} l h S\n",
                    num(br.clamp(0.0, 1.0)),
                    num(bg.clamp(0.0, 1.0)),
                    num(bb.clamp(0.0, 1.0)),
                    num(pdf_quad.ul.x),
                    num(pdf_quad.ul.y),
                    num(pdf_quad.ur.x),
                    num(pdf_quad.ur.y),
                    num(pdf_quad.lr.x),
                    num(pdf_quad.lr.y),
                    num(pdf_quad.ll.x),
                    num(pdf_quad.ll.y),
                ));
            }
            if let Some(text) = overlay.text.as_deref().filter(|t| !t.is_empty()) {
                needs_font = true;
                for ch in text.chars() {
                    used_overlay_codes.insert(redact_winansi_byte(ch));
                }
                let bounds = pdf_quad.bounds();
                if !bounds.is_empty() {
                    let unit_em_w = estimate_winansi_em_width(text).max(0.3);
                    let size = overlay.font_size.unwrap_or_else(|| {
                        if overlay.repeat {
                            (bounds.height() * 0.7).clamp(4.0, 12.0)
                        } else {
                            (bounds.height() * 0.7)
                                .min(bounds.width() / (unit_em_w * 1.08))
                                .clamp(4.0, 24.0)
                        }
                    });
                    let [tr, tg, tb] = overlay.text_color;
                    overlay_stream.push_str(&format!(
                        "{} {} {} {} re W n\n{} {} {} rg\nBT /RuRedactF {} Tf\n",
                        num(bounds.x0),
                        num(bounds.y0),
                        num(bounds.width()),
                        num(bounds.height()),
                        num(tr.clamp(0.0, 1.0)),
                        num(tg.clamp(0.0, 1.0)),
                        num(tb.clamp(0.0, 1.0)),
                        num(size),
                    ));
                    if overlay.repeat {
                        used_overlay_codes.insert(b' ');
                        let unit_with_space = format!("{text} ");
                        let unit_pts =
                            (estimate_winansi_em_width(&unit_with_space) * size).max(1.0);
                        let cols = ((bounds.width() / unit_pts).ceil() as usize + 1).clamp(1, 512);
                        let line_text = unit_with_space.repeat(cols);
                        let line_text = line_text.trim_end();
                        let line_w = estimate_winansi_em_width(line_text) * size;
                        let line_h = (size * 1.15).max(1.0);
                        let rows = ((bounds.height() / line_h).ceil() as usize).clamp(1, 512);
                        let encoded = encode_winansi_pdf_literal(line_text);
                        for row in 0..rows {
                            let ty = bounds.y1 - size * 0.85 - (row as f32) * line_h;
                            if row > 0 && ty + size < bounds.y0 {
                                break;
                            }
                            let tx = aligned_overlay_x(bounds, line_w, overlay.align);
                            overlay_stream.push_str(&format!(
                                "1 0 0 1 {} {} Tm ({}) Tj\n",
                                num(tx),
                                num(ty),
                                encoded,
                            ));
                        }
                    } else {
                        let est_w = unit_em_w * size;
                        let tx = aligned_overlay_x(bounds, est_w, overlay.align);
                        let ty = bounds.y0 + (bounds.height() - size * 0.72) * 0.5;
                        overlay_stream.push_str(&format!(
                            "1 0 0 1 {} {} Tm ({}) Tj\n",
                            num(tx),
                            num(ty),
                            encode_winansi_pdf_literal(text),
                        ));
                    }
                    overlay_stream.push_str("ET\n");
                }
            }
            overlay_stream.push_str("Q\n");
        }
    }

    if overlay_stream.is_empty() {
        return Ok(());
    }

    // Wrap original page content in q ... Q and append drawn redaction overlays inside
    // `/Artifact BMC ... EMC` so redaction boxes never create untagged content (`ISO 14289-1, 7.1`).
    let existing = read::page_content(&file, &page)?;
    let mut combined = Vec::with_capacity(existing.len() + overlay_stream.len() + 32);
    if !existing.is_empty() {
        combined.extend_from_slice(b"q\n");
        combined.extend_from_slice(&existing);
        combined.extend_from_slice(b"\nQ\n");
    }
    combined.extend_from_slice(b"/Artifact BMC\n");
    combined.extend_from_slice(overlay_stream.as_bytes());
    combined.extend_from_slice(b"EMC\n");

    let mut stream_dict = Dict::new();
    stream_dict.set("Filter", Object::name("FlateDecode"));
    let new_content = edit.add(Stream::new(
        stream_dict,
        encode_flate(&combined, FLATE_LEVEL),
    ));

    let mut resources = Dict::clone(&read::page_resources(&file, &page));
    if needs_font {
        let mut fonts = read::dict(&file, &resources, "Font");
        let needs_embedded = file.root().contains_key("StructTreeRoot")
            || XmpPacket::from_file(&file)
                .is_some_and(|xmp| xmp.pdfua_part.is_some() || xmp.pdfa_part.is_some());
        if needs_embedded {
            let font_ref = embed_redact_overlay_font(edit, &used_overlay_codes);
            fonts.set("RuRedactF", font_ref);
        } else {
            let mut helv = Dict::new();
            helv.set("Type", Object::name("Font"));
            helv.set("Subtype", Object::name("Type1"));
            helv.set("BaseFont", Object::name("Helvetica"));
            helv.set("Encoding", Object::name("WinAnsiEncoding"));
            fonts.set("RuRedactF", helv);
        }
        resources.set("Font", fonts);
    }

    edit.update_dict(page_id, |dict| {
        dict.set("Contents", new_content);
        if needs_font {
            dict.set("Resources", resources);
        }
    })?;
    Ok(())
}

fn redact_winansi_byte(ch: char) -> u8 {
    match ch {
        ' '..='~' => ch as u8,
        '\u{00A0}'..='\u{00FF}' => ch as u8,
        '\u{20AC}' => 0x80,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        _ => b'?',
    }
}

fn embed_redact_overlay_font(edit: &mut Edit, used_codes: &BTreeSet<u8>) -> ObjRef {
    let fallback = |edit: &mut Edit| -> ObjRef {
        let mut helv = Dict::new();
        helv.set("Type", Object::name("Font"));
        helv.set("Subtype", Object::name("Type1"));
        helv.set("BaseFont", Object::name("Helvetica"));
        helv.set("Encoding", Object::name("WinAnsiEncoding"));
        edit.add(helv)
    };
    let Some(font) = BUNDLED_REDACT_FONTS.standard14_without_system("Helvetica") else {
        return fallback(edit);
    };
    let Some(raw_bytes) = font.to_bytes() else {
        return fallback(edit);
    };
    let is_pdfa_1 = XmpPacket::from_file(edit.file()).is_some_and(|xmp| xmp.pdfa_part == Some(1));
    let enc = Encoding::new(Some(BaseEncoding::WinAnsi));
    let effective_codes: BTreeSet<u8> = if used_codes.is_empty() {
        BTreeSet::from(*b" ")
    } else {
        used_codes.clone()
    };
    let lookup_glyph = |code: u8| -> Option<GlyphId> {
        enc.name(code)
            .and_then(|gname| font.glyph_for_name(gname))
            .or_else(|| {
                enc.unicode(code)
                    .and_then(|s| s.chars().next())
                    .and_then(|ch| font.glyph_for_char(ch))
            })
            .or_else(|| {
                (0x20..=0x7E)
                    .contains(&code)
                    .then(|| font.glyph_for_char(char::from(code)))
                    .flatten()
            })
    };
    let mut used_glyphs: BTreeSet<u32> = BTreeSet::from([0]);
    for &code in &effective_codes {
        if let Some(gid) = lookup_glyph(code) {
            used_glyphs.insert(gid.0);
        }
    }
    let embed_opts = EmbedOptions {
        cmap: CmapPolicy::Drop,
        keying: CffKeying::Preserve,
        container: CffContainer::Bare,
    };
    let glyphs_to_keep: BTreeSet<u32> = if is_pdfa_1 {
        (0..font.glyph_count()).collect()
    } else {
        used_glyphs.clone()
    };
    let built = font_file(&raw_bytes, 0, &glyphs_to_keep, &embed_opts).or_else(|_| {
        let all: BTreeSet<u32> = (0..font.glyph_count()).collect();
        font_file(&raw_bytes, 0, &all, &embed_opts)
    });
    let Ok(built) = built else {
        return fallback(edit);
    };
    let clean_name: String = font
        .name()
        .chars()
        .filter(|c| {
            c.is_ascii_graphic()
                && !matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}' | '/' | '%')
        })
        .collect();
    let clean_name = if clean_name.is_empty() {
        "NimbusSans".to_owned()
    } else {
        clean_name
    };
    let base_font = if is_pdfa_1 {
        clean_name
    } else {
        let mut input = clean_name.as_bytes().to_vec();
        for &gid in &used_glyphs {
            input.extend_from_slice(&gid.to_le_bytes());
        }
        let hash = sha256(&input);
        let tag: String = hash[..6]
            .iter()
            .map(|&b| char::from(b'A' + (b % 26)))
            .collect();
        format!("{tag}+{clean_name}")
    };

    let mut fstream_dict = Dict::new();
    if built.kind == FontFileKind::TrueType {
        fstream_dict.set("Length1", read::count(built.data.len()));
    }
    if let Some(sub) = built.kind.stream_subtype() {
        fstream_dict.set("Subtype", Object::name(sub));
    }
    fstream_dict.set("Filter", Object::name("FlateDecode"));
    let fstream_ref = edit.add(Stream::new(
        fstream_dict,
        encode_flate(&built.data, FLATE_LEVEL),
    ));

    let metrics = font.metrics();
    let bbox = font.bbox();
    let notdef_w = font.advance(GlyphId::NOTDEF, WritingMode::Horizontal) * 1000.0;
    let missing_width = if notdef_w > 0.0 && notdef_w.is_finite() {
        notdef_w
    } else {
        500.0
    };
    let cap_height = metrics.cap_height.unwrap_or(metrics.ascent * 0.72) * 1000.0;
    let mut fd = Dict::new();
    fd.set("Type", Object::name("FontDescriptor"));
    fd.set("FontName", Object::name(&base_font));
    fd.set("Flags", 32);
    fd.set(
        "FontBBox",
        read::rect_object(Rect::new(
            (bbox.x0 * 1000.0).round(),
            (bbox.y0 * 1000.0).round(),
            (bbox.x1 * 1000.0).round(),
            (bbox.y1 * 1000.0).round(),
        )),
    );
    fd.set("ItalicAngle", read::number(metrics.italic_angle));
    fd.set("Ascent", read::number((metrics.ascent * 1000.0).round()));
    fd.set("Descent", read::number((metrics.descent * 1000.0).round()));
    fd.set("CapHeight", read::number(cap_height.round()));
    fd.set("StemV", 80);
    fd.set("MissingWidth", read::number(missing_width.round()));
    fd.set(built.kind.descriptor_key(), fstream_ref);
    let fd_ref = edit.add(fd);

    let first_char = effective_codes.first().copied().unwrap_or(32);
    let last_char = effective_codes.last().copied().unwrap_or(first_char);
    let mut widths: Vec<Object> = Vec::with_capacity(usize::from(last_char - first_char) + 1);
    for code in first_char..=last_char {
        let w = lookup_glyph(code)
            .map(|gid| font.advance(gid, WritingMode::Horizontal) * 1000.0)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(missing_width);
        widths.push(read::number(w.round()));
    }
    let mut to_unicode: BTreeMap<u32, String> = BTreeMap::new();
    for &code in &effective_codes {
        if let Some(ch) = enc
            .unicode(code)
            .and_then(|s| s.chars().next())
            .filter(|&c| c != '\0' && c != '\u{FEFF}' && c != '\u{FFFE}')
        {
            to_unicode.insert(u32::from(code), ch.to_string());
        }
    }
    let tu_bytes = write_to_unicode(&to_unicode, 1);
    let mut tu_dict = Dict::new();
    tu_dict.set("Filter", Object::name("FlateDecode"));
    let tu_ref = edit.add(Stream::new(tu_dict, encode_flate(&tu_bytes, FLATE_LEVEL)));

    let font_subtype = match built.kind {
        FontFileKind::TrueType => "TrueType",
        _ => "Type1",
    };
    let mut font_dict = Dict::new();
    font_dict.set("Type", Object::name("Font"));
    font_dict.set("Subtype", Object::name(font_subtype));
    font_dict.set("BaseFont", Object::name(&base_font));
    font_dict.set("FirstChar", i64::from(first_char));
    font_dict.set("LastChar", i64::from(last_char));
    font_dict.set("Widths", widths);
    font_dict.set("Encoding", Object::name("WinAnsiEncoding"));
    font_dict.set("FontDescriptor", fd_ref);
    font_dict.set("ToUnicode", tu_ref);
    edit.add(font_dict)
}

fn resolve_mcid_from_properties(
    file: &File,
    resources: &Dict,
    properties: Option<&Properties>,
) -> Option<i64> {
    match properties? {
        Properties::Inline(dict) => read::int(file, dict, "MCID"),
        Properties::Named(prop_name) => {
            let props = read::dict(file, resources, "Properties");
            let entry = props.get_bytes(prop_name.as_bytes())?;
            let resolved = file.resolve(entry);
            let dict = resolved.as_dict()?;
            read::int(file, dict, "MCID")
        }
    }
}

/// Identifies redacted `/MCID` sequences on `page_index` that no longer contain any painted
/// content after redaction, strips their empty `BDC ... EMC` wrappers from the page content
/// stream (preserving graphics state ops), and returns the set of completely-removed MCIDs.
fn strip_empty_redacted_mcids_on_page(
    edit: &mut Edit,
    page_index: usize,
    redacted_mcids: &HashSet<i64>,
) -> Result<HashSet<i64>, ProtectError> {
    let file = edit.file().clone();
    let page = file.page(page_index)?;
    let Some(page_id) = page.id() else {
        return Ok(HashSet::new());
    };
    let content = read::page_content(&file, &page)?;
    if content.is_empty() {
        return Ok(redacted_mcids.clone());
    }
    let resources = read::page_resources(&file, &page);
    let ops: Vec<Operation> = OperationParser::new(&content, 64).collect();

    let mut stack: Vec<Option<i64>> = Vec::new();
    let mut painted_mcids: HashSet<i64> = HashSet::new();
    for op in &ops {
        match op {
            Operation::BeginMarked { properties, .. } => {
                let mcid = resolve_mcid_from_properties(&file, &resources, properties.as_ref());
                stack.push(mcid);
            }
            Operation::EndMarked => {
                stack.pop();
            }
            op if is_painted_op(op) => {
                for mcid in stack.iter().flatten() {
                    painted_mcids.insert(*mcid);
                }
            }
            _ => {}
        }
    }

    let empty_mcids: HashSet<i64> = redacted_mcids
        .iter()
        .copied()
        .filter(|m| !painted_mcids.contains(m))
        .collect();
    if empty_mcids.is_empty() {
        return Ok(empty_mcids);
    }

    // Strip only the BeginMarked/EndMarked wrappers for completely-empty redacted MCIDs.
    let mut stripped_stack: Vec<bool> = Vec::new();
    let mut out_ops: Vec<Operation> = Vec::with_capacity(ops.len());
    let mut stripped_any = false;
    for op in ops {
        match &op {
            Operation::BeginMarked { properties, .. } => {
                let is_empty_mcid =
                    resolve_mcid_from_properties(&file, &resources, properties.as_ref())
                        .is_some_and(|m| empty_mcids.contains(&m));
                stripped_stack.push(is_empty_mcid);
                if is_empty_mcid {
                    stripped_any = true;
                } else {
                    out_ops.push(op);
                }
            }
            Operation::EndMarked => {
                if let Some(was_stripped) = stripped_stack.pop() {
                    if !was_stripped {
                        out_ops.push(op);
                    }
                } else {
                    out_ops.push(op);
                }
            }
            _ => out_ops.push(op),
        }
    }

    if stripped_any {
        let encoded = write_operations(&out_ops);
        let mut stm_dict = Dict::new();
        stm_dict.set("Filter", Object::name("FlateDecode"));
        let new_stm = edit.add(Stream::new(stm_dict, encode_flate(&encoded, FLATE_LEVEL)));
        edit.update_dict(page_id, |dict| dict.set("Contents", new_stm))?;
    }

    Ok(empty_mcids)
}

fn is_painted_op(op: &Operation) -> bool {
    match op {
        Operation::ShowText(s)
        | Operation::NextLineShow(s)
        | Operation::NextLineShowSpaced { text: s, .. } => !s.as_bytes().is_empty(),
        Operation::ShowAdjusted(items) => items.iter().any(|item| match item {
            TextItem::Text(s) => !s.as_bytes().is_empty(),
            TextItem::Adjust(_) => false,
        }),
        Operation::XObject(_) | Operation::InlineImage(_) | Operation::Shading(_) => true,
        Operation::PaintPath(p) => *p != PathPainting::Discard,
        _ => false,
    }
}

struct StructPruneCtx<'a> {
    empty_mcids_by_page: &'a HashMap<u32, HashSet<i64>>,
    removed_annots: &'a HashSet<u32>,
    visited: HashSet<u32>,
    pruned_elems: HashSet<u32>,
    updates: HashMap<ObjRef, Dict>,
}

/// Removes references to completely-redacted MCIDs and removed annotations from `/StructTreeRoot`,
/// prunes structure elements that become empty as a result, and clears their `/ParentTree` and
/// `/IDTree` entries so zero dangling MCID references remain.
fn prune_empty_struct_elements(
    edit: &mut Edit,
    empty_mcids_by_page: &HashMap<u32, HashSet<i64>>,
    removed_annots: &HashSet<u32>,
) {
    let file = edit.file().clone();
    let root = file.root();
    let sr_ref = root.get("StructTreeRoot").and_then(Object::as_reference);
    let Some(mut sr_dict) = file.get(&root, "StructTreeRoot").as_dict().cloned() else {
        return;
    };

    let mut ctx = StructPruneCtx {
        empty_mcids_by_page,
        removed_annots,
        visited: HashSet::new(),
        pruned_elems: HashSet::new(),
        updates: HashMap::new(),
    };

    let mut sr_changed = false;
    if let Some(k_obj) = sr_dict.get("K").cloned() {
        let (kept_k, changed) =
            prune_struct_k_for_redaction(&file, &k_obj, None, true, 0, &mut ctx);
        if changed {
            sr_changed = true;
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
    }

    for (elem_ref, elem_dict) in ctx.updates {
        edit.set(elem_ref, elem_dict);
    }

    // Update /ParentTree: clear completely-removed MCID slots and drop entries for pruned elems.
    let mut page_sp_to_num: HashMap<i64, u32> = HashMap::new();
    for idx in 0..file.page_count() {
        if let Ok(pg) = file.page(idx)
            && let Some(pg_id) = pg.id()
            && let Some(sp) = read::int(&file, pg.dict(), "StructParents")
        {
            page_sp_to_num.insert(sp, pg_id.number);
        }
    }
    if let Some(pt_obj) = sr_dict.get("ParentTree").cloned() {
        let entries = read_number_tree(&file, &pt_obj);
        let mut pt_changed = false;
        let mut new_entries: Vec<(i64, Object)> = Vec::with_capacity(entries.len());
        for (key, val) in entries {
            if let Some(r) = val.as_reference() {
                if ctx.pruned_elems.contains(&r.number) {
                    pt_changed = true;
                    continue;
                }
                if let Object::Array(arr) = file.object(r) {
                    let removed_set = page_sp_to_num
                        .get(&key)
                        .and_then(|pg| empty_mcids_by_page.get(pg));
                    let mut arr_changed = false;
                    let mapped: Vec<Object> = arr
                        .iter()
                        .enumerate()
                        .map(|(slot_idx, item)| {
                            let drop_slot = removed_set
                                .is_some_and(|s| s.contains(&(slot_idx as i64)))
                                || item
                                    .as_reference()
                                    .is_some_and(|er| ctx.pruned_elems.contains(&er.number));
                            if drop_slot && !item.is_null() {
                                arr_changed = true;
                                Object::Null
                            } else {
                                item.clone()
                            }
                        })
                        .collect();
                    if arr_changed {
                        pt_changed = true;
                        let arr_ref = edit.add(mapped);
                        new_entries.push((key, Object::Reference(arr_ref)));
                    } else {
                        new_entries.push((key, val));
                    }
                } else {
                    new_entries.push((key, val));
                }
            } else if let Object::Array(arr) = &val {
                let removed_set = page_sp_to_num
                    .get(&key)
                    .and_then(|pg| empty_mcids_by_page.get(pg));
                let mut arr_changed = false;
                let mapped: Vec<Object> = arr
                    .iter()
                    .enumerate()
                    .map(|(slot_idx, item)| {
                        let drop_slot = removed_set.is_some_and(|s| s.contains(&(slot_idx as i64)))
                            || item
                                .as_reference()
                                .is_some_and(|er| ctx.pruned_elems.contains(&er.number));
                        if drop_slot && !item.is_null() {
                            arr_changed = true;
                            Object::Null
                        } else {
                            item.clone()
                        }
                    })
                    .collect();
                if arr_changed {
                    pt_changed = true;
                    new_entries.push((key, mapped.into()));
                } else {
                    new_entries.push((key, val));
                }
            } else {
                new_entries.push((key, val));
            }
        }
        if pt_changed {
            sr_changed = true;
            let new_pt = write_number_tree(edit, new_entries);
            let new_pt_ref = match new_pt {
                Object::Reference(r) => r,
                other => edit.add(other),
            };
            sr_dict.set("ParentTree", new_pt_ref);
        }
    }

    // Remove /IDTree entries pointing to pruned structure elements.
    if !ctx.pruned_elems.is_empty()
        && let Some(id_tree_obj) = sr_dict.get("IDTree").cloned()
    {
        let entries = read_name_tree(&file, &id_tree_obj);
        let orig_len = entries.len();
        let kept: Vec<_> = entries
            .into_iter()
            .filter(|(_, v)| {
                v.as_reference()
                    .is_none_or(|r| !ctx.pruned_elems.contains(&r.number))
            })
            .collect();
        if kept.len() != orig_len {
            sr_changed = true;
            if kept.is_empty() {
                sr_dict.remove("IDTree");
            } else {
                let new_id = write_name_tree(edit, kept);
                let new_id_ref = match new_id {
                    Object::Reference(r) => r,
                    other => edit.add(other),
                };
                sr_dict.set("IDTree", new_id_ref);
            }
        }
    }

    if sr_changed {
        match sr_ref {
            Some(id) => edit.set(id, sr_dict),
            None => edit.update_root(|r| r.set("StructTreeRoot", sr_dict)),
        }
    }
}

fn prune_struct_k_for_redaction(
    file: &File,
    item: &Object,
    inherited_pg: Option<u32>,
    is_top_level: bool,
    depth: usize,
    ctx: &mut StructPruneCtx<'_>,
) -> (Vec<Object>, bool) {
    if depth >= MAX_STRUCT_DEPTH {
        return (vec![item.clone()], false);
    }
    let item_ref = item.as_reference();
    if let Some(r) = item_ref
        && !ctx.visited.insert(r.number)
    {
        return if ctx.pruned_elems.contains(&r.number) {
            (Vec::new(), true)
        } else {
            (vec![item.clone()], false)
        };
    }

    let empty_mcids_by_page = ctx.empty_mcids_by_page;
    let is_removed_mcid = |pg: Option<u32>, mcid: i64| -> bool {
        match pg {
            Some(pg_num) => empty_mcids_by_page
                .get(&pg_num)
                .is_some_and(|set| set.contains(&mcid)),
            None => empty_mcids_by_page.values().any(|set| set.contains(&mcid)),
        }
    };

    match file.resolve(item) {
        Object::Int(mcid) => {
            if is_removed_mcid(inherited_pg, mcid) {
                (Vec::new(), true)
            } else {
                (vec![Object::Int(mcid)], false)
            }
        }
        Object::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            let mut changed = false;
            for child in items.iter() {
                let (kept, child_changed) = prune_struct_k_for_redaction(
                    file,
                    child,
                    inherited_pg,
                    is_top_level,
                    depth + 1,
                    ctx,
                );
                changed |= child_changed;
                out.extend(kept);
            }
            (out, changed)
        }
        Object::Dict(dict) => {
            let obj_type = read::name(file, &dict, "Type");
            if obj_type.as_deref() == Some("MCR") {
                let mcr_pg = dict
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .map(|r| r.number)
                    .or(inherited_pg);
                if let Some(mcid) = read::int(file, &dict, "MCID")
                    && is_removed_mcid(mcr_pg, mcid)
                {
                    return (Vec::new(), true);
                }
                return (vec![item.clone()], false);
            }
            if obj_type.as_deref() == Some("OBJR") {
                if let Some(obj_ref) = dict.get("Obj").and_then(Object::as_reference)
                    && ctx.removed_annots.contains(&obj_ref.number)
                {
                    return (Vec::new(), true);
                }
                return (vec![item.clone()], false);
            }
            if !dict.contains_key("S") {
                return (vec![item.clone()], false);
            }

            let elem_pg = dict
                .get("Pg")
                .and_then(Object::as_reference)
                .map(|r| r.number)
                .or(inherited_pg);
            let Some(k_entry) = dict.get("K") else {
                return (vec![item.clone()], false);
            };
            let (kept_kids, k_changed) =
                prune_struct_k_for_redaction(file, k_entry, elem_pg, false, depth + 1, ctx);
            if !k_changed {
                return (vec![item.clone()], false);
            }

            let is_doc_root =
                is_top_level && read::name(file, &dict, "S").as_deref() == Some("Document");
            if kept_kids.is_empty() && !is_doc_root {
                if let Some(r) = item_ref {
                    ctx.pruned_elems.insert(r.number);
                }
                return (Vec::new(), true);
            }

            let mut updated = Dict::clone(&dict);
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
            if let Some(r) = item_ref {
                ctx.updates.insert(r, updated);
                (vec![Object::Reference(r)], false)
            } else {
                (vec![Object::from(updated)], true)
            }
        }
        _ => (vec![item.clone()], false),
    }
}

struct StructScrubCtx<'a> {
    terms: &'a [String],
    redacted_mcids_by_page: &'a HashMap<u32, HashSet<i64>>,
    visited: HashSet<u32>,
    count: usize,
}

fn scrub_structure_tree(
    edit: &mut Edit,
    terms: &[String],
    redacted_mcids_by_page: &HashMap<u32, HashSet<i64>>,
) -> usize {
    let file = edit.file().clone();
    let root = file.root();
    let Some(struct_entry) = root.get("StructTreeRoot").cloned() else {
        return 0;
    };
    let mut ctx = StructScrubCtx {
        terms,
        redacted_mcids_by_page,
        visited: HashSet::new(),
        count: 0,
    };
    if let Some(struct_ref) = struct_entry.as_reference() {
        scrub_struct_object(edit, struct_ref, None, 0, &mut ctx);
    } else if let Some(struct_dict) = struct_entry.as_dict() {
        let (updated, modified) = scrub_struct_dict(edit, struct_dict, None, 0, &mut ctx);
        if modified {
            edit.update_root(|r| r.set("StructTreeRoot", updated));
        }
    }
    ctx.count
}

fn struct_dict_matches_redacted_mcid(
    file: &File,
    dict: &Dict,
    inherited_pg: Option<u32>,
    redacted_mcids_by_page: &HashMap<u32, HashSet<i64>>,
) -> bool {
    if redacted_mcids_by_page.is_empty() {
        return false;
    }
    let pg = dict
        .get("Pg")
        .and_then(Object::as_reference)
        .map(|id| id.number)
        .or(inherited_pg);

    let check_mcid = |page_opt: Option<u32>, mcid: i64| -> bool {
        match page_opt {
            Some(page_num) => redacted_mcids_by_page
                .get(&page_num)
                .is_some_and(|set| set.contains(&mcid)),
            None => redacted_mcids_by_page
                .values()
                .any(|set| set.contains(&mcid)),
        }
    };

    if let Some(mcid) = read::int(file, dict, "MCID")
        && check_mcid(pg, mcid)
    {
        return true;
    }

    let kids = match file.get(dict, "K") {
        Object::Array(items) => Vec::clone(&items),
        other => vec![other],
    };
    for kid in kids {
        match file.resolve(&kid) {
            Object::Int(mcid) => {
                if check_mcid(pg, mcid) {
                    return true;
                }
            }
            Object::Dict(kdict) => {
                if read::name(file, &kdict, "Type").as_deref() == Some("MCR")
                    && let Some(mcid) = read::int(file, &kdict, "MCID")
                {
                    let mcr_pg = kdict
                        .get("Pg")
                        .and_then(Object::as_reference)
                        .map(|id| id.number)
                        .or(pg);
                    if check_mcid(mcr_pg, mcid) {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn scrub_struct_object(
    edit: &mut Edit,
    id: ObjRef,
    inherited_pg: Option<u32>,
    depth: usize,
    ctx: &mut StructScrubCtx<'_>,
) {
    if depth >= MAX_STRUCT_DEPTH || !ctx.visited.insert(id.number) {
        return;
    }
    let file = edit.file().clone();
    let obj = file.object(id);
    let Some(dict) = obj.as_dict() else {
        return;
    };
    let (updated, modified) = scrub_struct_dict(edit, dict, inherited_pg, depth, ctx);
    if modified {
        edit.set(id, updated);
    }
}

fn scrub_struct_dict(
    edit: &mut Edit,
    dict: &Dict,
    inherited_pg: Option<u32>,
    depth: usize,
    ctx: &mut StructScrubCtx<'_>,
) -> (Dict, bool) {
    if depth >= MAX_STRUCT_DEPTH {
        return (dict.clone(), false);
    }
    let file = edit.file().clone();
    let current_pg = dict
        .get("Pg")
        .and_then(Object::as_reference)
        .map(|id| id.number)
        .or(inherited_pg);
    let mcid_hit =
        struct_dict_matches_redacted_mcid(&file, dict, current_pg, ctx.redacted_mcids_by_page);

    let mut updated = dict.clone();
    let mut modified = false;
    for key in ["ActualText", "Alt", "E", "T"] {
        if let Some(text) = read::text(&file, dict, key)
            && (mcid_hit || contains_any_term(&text, ctx.terms))
        {
            updated.remove(key);
            modified = true;
            ctx.count += 1;
        }
    }

    // Recurse into both indirect and inline (direct) `/K` children.
    if let Some(k_entry) = dict.get("K").cloned() {
        match k_entry {
            Object::Reference(kid_ref) => {
                let resolved = file.object(kid_ref);
                if let Object::Array(items) = resolved {
                    let mut new_items = Vec::with_capacity(items.len());
                    let mut arr_modified = false;
                    for item in items.iter() {
                        if let Some(item_ref) = item.as_reference() {
                            scrub_struct_object(edit, item_ref, current_pg, depth + 1, ctx);
                            new_items.push(item.clone());
                        } else if let Some(item_dict) = item.as_dict() {
                            let (child_upd, child_mod) =
                                scrub_struct_dict(edit, item_dict, current_pg, depth + 1, ctx);
                            if child_mod {
                                arr_modified = true;
                                new_items.push(Object::from(child_upd));
                            } else {
                                new_items.push(item.clone());
                            }
                        } else {
                            new_items.push(item.clone());
                        }
                    }
                    if arr_modified {
                        edit.set(kid_ref, new_items);
                    }
                } else {
                    scrub_struct_object(edit, kid_ref, current_pg, depth + 1, ctx);
                }
            }
            Object::Dict(kid_dict) => {
                let (child_upd, child_mod) =
                    scrub_struct_dict(edit, &kid_dict, current_pg, depth + 1, ctx);
                if child_mod {
                    updated.set("K", child_upd);
                    modified = true;
                }
            }
            Object::Array(items) => {
                let mut new_items = Vec::with_capacity(items.len());
                let mut arr_modified = false;
                for item in items.iter() {
                    if let Some(item_ref) = item.as_reference() {
                        scrub_struct_object(edit, item_ref, current_pg, depth + 1, ctx);
                        new_items.push(item.clone());
                    } else if let Some(item_dict) = item.as_dict() {
                        let (child_upd, child_mod) =
                            scrub_struct_dict(edit, item_dict, current_pg, depth + 1, ctx);
                        if child_mod {
                            arr_modified = true;
                            new_items.push(Object::from(child_upd));
                        } else {
                            new_items.push(item.clone());
                        }
                    } else {
                        new_items.push(item.clone());
                    }
                }
                if arr_modified {
                    updated.set("K", new_items);
                    modified = true;
                }
            }
            _ => {}
        }
    }

    (updated, modified)
}

fn scrub_metadata_and_navigation(
    edit: &mut Edit,
    terms: &[String],
    warnings: &mut Vec<String>,
) -> usize {
    let mut count = 0;

    // 1. Metadata (/Info and XMP together via metadata module).
    let file = edit.file().clone();
    let mut meta = read_metadata(&file);
    let mut meta_changed = false;
    let scrub_opt = |field: &mut Option<String>, changed: &mut bool, cnt: &mut usize| {
        if let Some(val) = field.as_deref()
            && contains_any_term(val, terms)
        {
            *field = None;
            *changed = true;
            *cnt += 1;
        }
    };
    scrub_opt(&mut meta.title, &mut meta_changed, &mut count);
    scrub_opt(&mut meta.author, &mut meta_changed, &mut count);
    scrub_opt(&mut meta.subject, &mut meta_changed, &mut count);
    scrub_opt(&mut meta.keywords, &mut meta_changed, &mut count);
    scrub_opt(&mut meta.creator, &mut meta_changed, &mut count);
    scrub_opt(&mut meta.producer, &mut meta_changed, &mut count);
    let custom_keys: Vec<String> = meta
        .custom
        .iter()
        .filter(|(k, v)| contains_any_term(k, terms) || contains_any_term(v, terms))
        .map(|(k, _)| k.clone())
        .collect();
    for key in custom_keys {
        meta.custom.remove(&key);
        meta_changed = true;
        count += 1;
    }
    if meta_changed {
        let updated = set_metadata(edit.file(), &meta);
        *edit = Edit::new(&updated);
    } else if let Object::Stream(xmp) = edit.file().get(&edit.file().root(), "Metadata") {
        // Also check extracted XMP text values in case of custom tags outside standard fields.
        let data = edit.file().stream_bytes(&xmp).data;
        let text = String::from_utf8_lossy(&data);
        if contains_any_term(&extract_xmp_text_values(&text), terms) {
            let updated = set_metadata(edit.file(), &meta);
            *edit = Edit::new(&updated);
            count += 1;
        }
    }

    // 1b. Page-level and image-level `/Metadata` streams.
    let snap = edit.file().clone();
    for page_index in 0..snap.page_count() {
        let Ok(page) = snap.page(page_index) else {
            continue;
        };
        let Some(page_id) = page.id() else {
            continue;
        };
        if let Object::Stream(xmp) = snap.get(page.dict(), "Metadata") {
            let data = snap.stream_bytes(&xmp).data;
            let text = String::from_utf8_lossy(&data);
            if contains_any_term(&extract_xmp_text_values(&text), terms) {
                if let Some(meta_ref) = page.dict().get("Metadata").and_then(Object::as_reference) {
                    edit.delete(meta_ref);
                }
                let _ = edit.update_dict(page_id, |d| {
                    d.remove("Metadata");
                });
                count += 1;
            }
        }
    }
    for id in reachable_object_ids(&snap) {
        if let Object::Stream(stream) = snap.object(id)
            && read::name(&snap, &stream.dict, "Subtype").as_deref() == Some("Image")
            && let Object::Stream(xmp) = snap.get(&stream.dict, "Metadata")
        {
            let data = snap.stream_bytes(&xmp).data;
            let text = String::from_utf8_lossy(&data);
            if contains_any_term(&extract_xmp_text_values(&text), terms) {
                if let Some(meta_ref) = stream.dict.get("Metadata").and_then(Object::as_reference) {
                    edit.delete(meta_ref);
                }
                let mut updated = Stream::clone(&stream);
                updated.dict.remove("Metadata");
                edit.set(id, updated);
                count += 1;
            }
        }
    }

    // 2. Outlines (bookmarks), supporting both indirect and inline (direct) outline dicts.
    let file = edit.file().clone();
    if let Some(outline_entry) = file.root().get("Outlines").cloned() {
        let mut seen = HashSet::new();
        if let Some(outline_ref) = outline_entry.as_reference() {
            scrub_outline_node(edit, outline_ref, terms, &mut seen, 0, &mut count);
        } else if let Some(outline_dict) = outline_entry.as_dict() {
            let (updated, modified) =
                scrub_outline_dict(edit, outline_dict, terms, &mut seen, 0, &mut count);
            if modified {
                edit.update_root(|r| r.set("Outlines", updated));
            }
        }
    }

    // 3. Form field values (/V, /DV, /RV — including stream-valued fields — /TU, choice /Opt),
    // widget /Kids /AP, and /AcroForm /XFA.
    let mut scrubbed_any_field = false;
    let mut seen_field_ids: HashSet<u32> = HashSet::new();
    let fields = read_fields(edit.file());
    for field in fields {
        let Some(field_id) = field.id else {
            continue;
        };
        seen_field_ids.insert(field_id.number);
        let file = edit.file().clone();
        let val_hit =
            field_value_text(&file, &field.value).is_some_and(|s| contains_any_term(&s, terms));
        let dv_obj = file.get(&field.dict, "DV");
        let dv_hit = field_value_text(&file, &dv_obj).is_some_and(|s| contains_any_term(&s, terms));
        let rv_obj = file.get(&field.dict, "RV");
        let rv_hit = field_value_text(&file, &rv_obj).is_some_and(|s| contains_any_term(&s, terms));
        let tu_hit =
            read::text(&file, &field.dict, "TU").is_some_and(|s| contains_any_term(&s, terms));
        let filtered_opt = scrub_choice_opt(&file, &field.dict, terms);
        let opt_hit = filtered_opt.is_some();
        if val_hit || dv_hit || rv_hit || tu_hit || opt_hit {
            scrubbed_any_field = true;
            let kids = if val_hit {
                read::array(&file, &field.dict, "Kids")
            } else {
                Vec::new()
            };
            let v_stream_ref = if val_hit {
                field.dict.get("V").and_then(Object::as_reference)
            } else {
                None
            };
            let dv_stream_ref = if dv_hit {
                field.dict.get("DV").and_then(Object::as_reference)
            } else {
                None
            };
            let rv_stream_ref = if rv_hit {
                field.dict.get("RV").and_then(Object::as_reference)
            } else {
                None
            };
            let _ = edit.update_dict(field_id, |dict| {
                if val_hit {
                    dict.remove("V");
                    dict.remove("AP");
                    count += 1;
                }
                if dv_hit {
                    dict.remove("DV");
                    count += 1;
                }
                if rv_hit {
                    dict.remove("RV");
                    count += 1;
                }
                if tu_hit {
                    dict.remove("TU");
                    count += 1;
                }
                if let Some(new_opt) = filtered_opt {
                    if new_opt.is_empty() {
                        dict.remove("Opt");
                    } else {
                        dict.set("Opt", new_opt);
                    }
                    count += 1;
                }
            });
            for sref in [v_stream_ref, dv_stream_ref, rv_stream_ref]
                .into_iter()
                .flatten()
            {
                if matches!(file.object(sref), Object::Stream(_)) {
                    edit.set(sref, Stream::new(Dict::new(), Vec::new()));
                }
            }
            for kid in kids {
                if let Some(kid_id) = kid.as_reference() {
                    let _ = edit.update_dict(kid_id, |d| {
                        d.remove("AP");
                    });
                }
            }
        }
    }
    // Also scrub any indirect field dictionary carrying `/FT` not returned as a leaf by `read_fields`.
    let snap = edit.file().clone();
    for id in reachable_object_ids(&snap) {
        if seen_field_ids.contains(&id.number) {
            continue;
        }
        let obj = snap.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if !dict.contains_key("FT") {
            continue;
        }
        let mut to_remove: Vec<&'static str> = Vec::new();
        let mut nullify_refs: Vec<ObjRef> = Vec::new();
        for key in ["V", "DV", "RV", "TU"] {
            if field_value_text(&snap, &snap.get(dict, key))
                .is_some_and(|s| contains_any_term(&s, terms))
            {
                to_remove.push(key);
                if let Some(sref) = dict.get(key).and_then(Object::as_reference)
                    && matches!(snap.object(sref), Object::Stream(_))
                {
                    nullify_refs.push(sref);
                }
            }
        }
        if !to_remove.is_empty() {
            scrubbed_any_field = true;
            let _ = edit.update_dict(id, |d| {
                for key in &to_remove {
                    d.remove(key);
                    if *key == "V" {
                        d.remove("AP");
                    }
                    count += 1;
                }
            });
            for sref in nullify_refs {
                edit.set(sref, Stream::new(Dict::new(), Vec::new()));
            }
        }
    }

    // 4. Document-level JavaScript (`/OpenAction` and `/Names /JavaScript`).
    count += scrub_javascript_entries(edit, terms);

    // 4b. Link targets, named destinations (`/Dests`, `/Names /Dests`, `/Dest`, `/A /D`, `/A /URI`).
    count += scrub_destinations_and_actions(edit, terms);

    // 4c. Optional-content (OCG) layer names and `/PageLabels` prefixes.
    count += scrub_ocg_layer_names(edit, terms);
    count += scrub_page_labels(edit, terms);

    // 4d. Signature metadata (`/Reason`, `/Location`, `/ContactInfo`, `/Name`), article threads
    // (`/Threads` -> `/I`), catalog `/URI /Base`, and `/Collection` schema/items (`/CI`).
    count += scrub_signature_metadata(edit, terms, warnings);
    count += scrub_article_threads(edit, terms);
    count += scrub_catalog_uri_base(edit, terms);
    count += scrub_collection_fields(edit, terms);

    // 5. Check or strip `/AcroForm /XFA` if any field was scrubbed or XFA contains a redacted term.
    let snap = edit.file().clone();
    let root = snap.root();
    let mut acro = read::dict(&snap, &root, "AcroForm");
    if acro.contains_key("XFA") {
        let xfa_hit = scrubbed_any_field || xfa_contains_terms(&snap, &acro, terms);
        if xfa_hit {
            acro.remove("XFA");
            let acro_ref = root.get("AcroForm").and_then(Object::as_reference);
            match acro_ref {
                Some(id) => edit.set(id, acro),
                None => edit.update_root(|r| r.set("AcroForm", acro)),
            }
            count += 1;
        }
    }

    count
}

fn xfa_contains_terms(file: &File, acro: &Dict, terms: &[String]) -> bool {
    match file.get(acro, "XFA") {
        Object::Stream(s) => {
            let data = file.stream_bytes(&s).data;
            contains_any_term(&String::from_utf8_lossy(&data), terms)
        }
        Object::Array(items) => items.iter().any(|item| {
            if let Object::Stream(s) = file.resolve(item) {
                let data = file.stream_bytes(&s).data;
                contains_any_term(&String::from_utf8_lossy(&data), terms)
            } else {
                false
            }
        }),
        _ => false,
    }
}

fn scrub_outline_node(
    edit: &mut Edit,
    root_id: ObjRef,
    terms: &[String],
    seen: &mut HashSet<u32>,
    depth: usize,
    count: &mut usize,
) {
    let mut stack = vec![root_id];
    while let Some(mut cur_id) = stack.pop() {
        while seen.insert(cur_id.number) {
            let file = edit.file().clone();
            let obj = file.object(cur_id);
            let Some(dict) = obj.as_dict() else {
                break;
            };
            let mut updated = dict.clone();
            let mut modified = false;
            if let Some(title) = read::text(&file, dict, "Title")
                && contains_any_term(&title, terms)
            {
                updated.set("Title", PdfString::from_text("[Redacted]"));
                modified = true;
                *count += 1;
            }
            if let Some(first_entry) = dict.get("First").cloned() {
                if let Some(first_ref) = first_entry.as_reference() {
                    stack.push(first_ref);
                } else if let Some(first_dict) = first_entry.as_dict() {
                    let (child_upd, child_mod) =
                        scrub_outline_dict(edit, first_dict, terms, seen, depth + 1, count);
                    if child_mod {
                        updated.set("First", child_upd);
                        modified = true;
                    }
                }
            }
            let next_ref = if let Some(next_entry) = dict.get("Next").cloned() {
                if let Some(next_id) = next_entry.as_reference() {
                    Some(next_id)
                } else if let Some(next_dict) = next_entry.as_dict() {
                    let (sib_upd, sib_mod) =
                        scrub_outline_dict(edit, next_dict, terms, seen, depth + 1, count);
                    if sib_mod {
                        updated.set("Next", sib_upd);
                        modified = true;
                    }
                    None
                } else {
                    None
                }
            } else {
                None
            };
            if modified {
                edit.set(cur_id, updated);
            }
            match next_ref {
                Some(next) => cur_id = next,
                None => break,
            }
        }
    }
}

fn scrub_outline_dict(
    edit: &mut Edit,
    dict: &Dict,
    terms: &[String],
    seen: &mut HashSet<u32>,
    depth: usize,
    count: &mut usize,
) -> (Dict, bool) {
    if depth >= MAX_STRUCT_DEPTH {
        return (dict.clone(), false);
    }
    let file = edit.file().clone();
    let mut updated = dict.clone();
    let mut modified = false;
    if let Some(title) = read::text(&file, dict, "Title")
        && contains_any_term(&title, terms)
    {
        updated.set("Title", PdfString::from_text("[Redacted]"));
        modified = true;
        *count += 1;
    }
    for key in ["First", "Next"] {
        if let Some(child_entry) = dict.get(key).cloned() {
            if let Some(child_ref) = child_entry.as_reference() {
                scrub_outline_node(edit, child_ref, terms, seen, depth + 1, count);
            } else if let Some(child_dict) = child_entry.as_dict() {
                let (child_upd, child_mod) =
                    scrub_outline_dict(edit, child_dict, terms, seen, depth + 1, count);
                if child_mod {
                    updated.set(key, child_upd);
                    modified = true;
                }
            }
        }
    }
    (updated, modified)
}

fn decode_utf16_bytes(bytes: &[u8], big_endian: bool) -> Option<String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(if big_endian {
            u16::from_be_bytes
        } else {
            u16::from_le_bytes
        })
        .collect();
    String::from_utf16(&units).ok()
}

/// Extracts text from an `AcroForm` field value (`/V`, `/DV`, `/RV`, `/TU`), supporting PDF
/// strings, stream-valued text fields (UTF-8, UTF-16BE/LE, or Windows-1252), names, and arrays.
fn field_value_text(file: &File, obj: &Object) -> Option<String> {
    match file.resolve(obj) {
        Object::String(s) => Some(s.to_text()),
        Object::Name(n) => Some(n.to_text().into_owned()),
        Object::Stream(stream) => {
            let decoded = file.stream_bytes(&stream);
            decode_plain_text_bytes(&decoded.data)
        }
        Object::Array(items) => {
            let parts: Vec<String> = items
                .iter()
                .filter_map(|item| field_value_text(file, item))
                .collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        _ => None,
    }
}

/// Decodes raw plain-text bytes (UTF-8, UTF-16BE/LE with or without BOM, or Windows-1252).
fn decode_plain_text_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16_bytes(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16_bytes(rest, false);
    }
    let utf8_slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if !utf8_slice.contains(&0)
        && let Ok(text) = std::str::from_utf8(utf8_slice)
    {
        return Some(text.to_owned());
    }
    if bytes.len() >= 4 && bytes.len().is_multiple_of(2) {
        if let Some(text) = decode_utf16_bytes(bytes, true)
            && !text.contains('\0')
        {
            return Some(text);
        }
        if let Some(text) = decode_utf16_bytes(bytes, false)
            && !text.contains('\0')
        {
            return Some(text);
        }
    }
    if !looks_like_binary_stream(bytes) {
        return Some(decode_windows_1252(bytes));
    }
    None
}

/// Collects indirect object numbers of known PDF content streams (page `/Contents`, Form
/// `XObject`s, Tiling Patterns, and annotation `/AP` streams) so auxiliary plain-text stream
/// checks do not false-positive on standard PDF graphics operators.
fn collect_content_stream_nums(file: &File) -> HashSet<u32> {
    let mut nums = HashSet::new();
    for page_index in 0..file.page_count() {
        let Ok(page) = file.page(page_index) else {
            continue;
        };
        if let Some(contents) = page.dict().get("Contents") {
            if let Some(r) = contents.as_reference() {
                nums.insert(r.number);
            } else if let Object::Array(arr) = file.resolve(contents) {
                for item in arr.iter() {
                    if let Some(r) = item.as_reference() {
                        nums.insert(r.number);
                    }
                }
            }
        }
        for annot in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&annot);
            let Some(adict) = resolved.as_dict() else {
                continue;
            };
            if let Some(ap) = file.get(adict, "AP").as_dict() {
                for key in ["N", "R", "D"] {
                    if let Some(entry) = ap.get(key) {
                        collect_ap_stream_nums(file, entry, &mut nums, 0);
                    }
                }
            }
        }
    }
    for id in file.object_ids() {
        if let Object::Stream(stream) = file.object(id)
            && (read::name(file, &stream.dict, "Subtype").as_deref() == Some("Form")
                || file.get(&stream.dict, "PatternType").as_int() == Some(1))
        {
            nums.insert(id.number);
        }
    }
    nums
}

fn collect_ap_stream_nums(file: &File, entry: &Object, out: &mut HashSet<u32>, depth: usize) {
    if depth > 16 {
        return;
    }
    if let Some(r) = entry.as_reference()
        && matches!(file.object(r), Object::Stream(_))
    {
        out.insert(r.number);
        return;
    }
    if let Object::Dict(dict) = file.resolve(entry) {
        for (_, val) in dict.iter() {
            collect_ap_stream_nums(file, val, out, depth + 1);
        }
    }
}

/// Strips JPEG `COM` (`0xFFFE`), `APP1` EXIF/XMP (`0xFFE1`), `APP12` (`0xFFEC`), and `APP13`
/// IPTC/Photoshop (`0xFFED`) metadata markers (plus any trailing data after `EOI`) while
/// preserving image pixel and color-profile segments (`SOI`, `APP0`, `APP2`, `APP14`, `DQT`,
/// `DHT`, `SOF*`, `DRI`, `SOS` + entropy scan data, `EOI`) byte-for-byte.
///
/// Returns `Some(cleaned)` when at least one metadata segment or trailing byte was removed, or
/// `None` when the JPEG is already clean or malformed.
fn strip_jpeg_metadata_markers(jpeg: &[u8]) -> Option<Vec<u8>> {
    if jpeg.len() < 4 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return None;
    }
    let mut out = Vec::with_capacity(jpeg.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut pos = 2_usize;
    let mut stripped = false;

    while pos < jpeg.len() {
        // Expect a 0xFF marker prefix; bail safely without modifying malformed data.
        if jpeg[pos] != 0xFF {
            return None;
        }
        while pos < jpeg.len() && jpeg[pos] == 0xFF {
            pos += 1;
        }
        if pos >= jpeg.len() {
            return None;
        }
        let marker = jpeg[pos];
        pos += 1;

        // EOI: stop immediately; any bytes after EOI are stripped trailing data.
        if marker == 0xD9 {
            out.extend_from_slice(&[0xFF, 0xD9]);
            if pos < jpeg.len() {
                stripped = true;
            }
            break;
        }
        // Standalone markers with no length payload (TEM, RST0..RST7, SOI).
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            out.extend_from_slice(&[0xFF, marker]);
            continue;
        }
        // Variable-length segment: 2-byte big-endian length includes the 2 length bytes itself.
        if pos + 2 > jpeg.len() {
            return None;
        }
        let seg_len = usize::from(u16::from_be_bytes([jpeg[pos], jpeg[pos + 1]]));
        if seg_len < 2 || pos + seg_len > jpeg.len() {
            return None;
        }
        let seg_end = pos + seg_len;

        if marker == 0xDA {
            // SOS: copy header, then copy entropy-coded scan until the next real marker.
            out.extend_from_slice(&[0xFF, 0xDA]);
            out.extend_from_slice(&jpeg[pos..seg_end]);
            pos = seg_end;
            let scan_start = pos;
            while pos < jpeg.len() {
                if jpeg[pos] != 0xFF {
                    pos += 1;
                    continue;
                }
                let ff_start = pos;
                while pos < jpeg.len() && jpeg[pos] == 0xFF {
                    pos += 1;
                }
                if pos >= jpeg.len() {
                    break;
                }
                let next = jpeg[pos];
                if next == 0x00 || (0xD0..=0xD7).contains(&next) {
                    // Byte-stuffed literal 0xFF or RSTn restart marker inside entropy scan.
                    pos += 1;
                    continue;
                }
                // Found next real marker starting at `ff_start`.
                out.extend_from_slice(&jpeg[scan_start..ff_start]);
                pos = ff_start;
                break;
            }
            if pos >= jpeg.len() {
                out.extend_from_slice(&jpeg[scan_start..]);
                break;
            }
        } else if matches!(marker, 0xFE | 0xE1 | 0xEC | 0xED) {
            // Strip COM, APP1 (EXIF/XMP), APP12, and APP13 (IPTC/Photoshop).
            stripped = true;
            pos = seg_end;
        } else {
            out.extend_from_slice(&[0xFF, marker]);
            out.extend_from_slice(&jpeg[pos..seg_end]);
            pos = seg_end;
        }
    }

    stripped.then_some(out)
}

/// Extracts payloads of all JPEG `COM` (`0xFFFE`) and `APP1..APP15` (`0xFFE1..0xFFEF`) markers
/// plus any trailing bytes after `EOI` (`0xFFD9`) for post-redaction verification.
fn extract_jpeg_metadata_segments(jpeg: &[u8]) -> Vec<&[u8]> {
    let mut segments = Vec::new();
    if jpeg.len() < 4 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return segments;
    }
    let mut pos = 2_usize;
    while pos < jpeg.len() {
        if jpeg[pos] != 0xFF {
            break;
        }
        while pos < jpeg.len() && jpeg[pos] == 0xFF {
            pos += 1;
        }
        if pos >= jpeg.len() {
            break;
        }
        let marker = jpeg[pos];
        pos += 1;
        if marker == 0xD9 {
            if pos < jpeg.len() {
                segments.push(&jpeg[pos..]);
            }
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if pos + 2 > jpeg.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([jpeg[pos], jpeg[pos + 1]]));
        if seg_len < 2 || pos + seg_len > jpeg.len() {
            break;
        }
        let payload = &jpeg[pos + 2..pos + seg_len];
        pos += seg_len;
        if marker == 0xDA {
            while pos < jpeg.len() {
                if jpeg[pos] != 0xFF {
                    pos += 1;
                    continue;
                }
                let ff_start = pos;
                while pos < jpeg.len() && jpeg[pos] == 0xFF {
                    pos += 1;
                }
                if pos >= jpeg.len() {
                    break;
                }
                let next = jpeg[pos];
                if next == 0x00 || (0xD0..=0xD7).contains(&next) {
                    pos += 1;
                    continue;
                }
                pos = ff_start;
                break;
            }
        } else if marker == 0xFE || (0xE1..=0xEF).contains(&marker) {
            segments.push(payload);
        }
    }
    segments
}

/// Strips JPEG `COM`/`APP1`/`APP12`/`APP13` markers from `DCTDecode` image streams in the
/// document so embedded camera/EXIF/XMP/IPTC/comment metadata cannot survive redaction.
///
/// When `match_only_terms` is `Some(terms)`, only JPEGs whose metadata segments contain one of
/// `terms` are rewritten (avoiding spurious rewrites when running empty-area term-only searches
/// that find no matches). When `None`, every JPEG's metadata markers are stripped unconditionally.
fn sanitize_jpeg_image_metadata(edit: &mut Edit, match_only_terms: Option<&[String]>) -> usize {
    let snap = edit.file().clone();
    let mut sanitized = 0_usize;
    for id in reachable_object_ids(&snap) {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        if read::name(&snap, &stream.dict, "Subtype").as_deref() != Some("Image") {
            continue;
        }
        let partly = snap.stream_partly_decoded(&stream);
        let is_dct = partly.image.as_ref().is_some_and(|f| f.name == "DCTDecode");
        if !is_dct || partly.decoded.error.is_some() {
            continue;
        }
        if let Some(terms) = match_only_terms {
            if terms.is_empty() {
                continue;
            }
            let has_match = extract_jpeg_metadata_segments(&partly.decoded.data)
                .into_iter()
                .any(|seg| {
                    decode_plain_text_bytes(seg).is_some_and(|text| contains_any_term(&text, terms))
                        || contains_any_term(&decode_windows_1252(seg), terms)
                });
            if !has_match {
                continue;
            }
        }
        let Some(clean_jpeg) = strip_jpeg_metadata_markers(&partly.decoded.data) else {
            continue;
        };
        let filters = snap.stream_filters(&stream);
        if filters.len() == 1 && filters[0].name == "DCTDecode" {
            edit.set(id, Stream::new(stream.dict.clone(), clean_jpeg));
        } else if filters.len() == 2
            && filters[0].name == "FlateDecode"
            && filters[0].params.is_empty()
            && filters[1].name == "DCTDecode"
        {
            let recompressed = encode_flate(&clean_jpeg, FLATE_LEVEL);
            edit.set(id, Stream::new(stream.dict.clone(), recompressed));
        } else {
            let mut new_dict = stream.dict.clone();
            new_dict.set("Filter", Object::name("DCTDecode"));
            if let Some(img_filter) = partly.image
                && !img_filter.params.is_empty()
            {
                new_dict.set("DecodeParms", img_filter.params);
            } else {
                new_dict.remove("DecodeParms");
            }
            new_dict.remove("DP");
            edit.set(id, Stream::new(new_dict, clean_jpeg));
        }
        sanitized += 1;
    }
    sanitized
}

/// Inspects raw bytes and embedded metadata markers (JPEG `COM`/`APP*`/trailing data) of an
/// image stream so no hidden comment or EXIF/IPTC/XMP secret can survive verification.
fn check_image_stream_raw_absent(
    file: &File,
    id: ObjRef,
    stream: &Stream,
    folded_terms: &[String],
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    let partly = file.stream_partly_decoded(stream);
    let owned_raw: Vec<u8>;
    let raw_image: &[u8] = if partly.decoded.error.is_none() && !partly.decoded.data.is_empty() {
        &partly.decoded.data
    } else {
        owned_raw = file.stream_raw(stream);
        &owned_raw
    };

    // 1. Check all JPEG COM/APP* markers and trailing data after EOI unconditionally.
    if raw_image.starts_with(&[0xFF, 0xD8]) {
        for segment in extract_jpeg_metadata_segments(raw_image) {
            check_attachment_payload_absent(
                &format!("image {} JPEG metadata", id.number),
                segment,
                check_str,
            )?;
        }
    }

    // 2. Scan raw image bytes for ASCII/UTF-8 and UTF-16BE/LE occurrences of redacted terms
    // (length >= 4 bytes to avoid accidental random-entropy collisions in compressed pixels).
    for term in folded_terms {
        if term.len() < 4 {
            continue;
        }
        let needle_bytes = term.as_bytes();
        if raw_image
            .windows(needle_bytes.len())
            .any(|w| w.eq_ignore_ascii_case(needle_bytes))
        {
            return Err(ProtectError::TextRemains(format!(
                "image {} raw bytes ({term})",
                id.number
            )));
        }
        let utf16_be: Vec<u8> = term.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let utf16_le: Vec<u8> = term.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if (utf16_be.len() >= 8
            && raw_image
                .windows(utf16_be.len())
                .any(|w| w.eq_ignore_ascii_case(&utf16_be)))
            || (utf16_le.len() >= 8
                && raw_image
                    .windows(utf16_le.len())
                    .any(|w| w.eq_ignore_ascii_case(&utf16_le)))
        {
            return Err(ProtectError::TextRemains(format!(
                "image {} raw UTF-16 bytes ({term})",
                id.number
            )));
        }
    }
    Ok(())
}

/// Scrubs redacted terms inside named destinations (`/Dests`, `/Names /Dests`), `/Dest` entries,
/// and action dictionaries (`/A /D`, `/A /URI`, `/A /F`, `/A /UF`, `/OpenAction`, `/Next`).
fn scrub_destinations_and_actions(edit: &mut Edit, terms: &[String]) -> usize {
    let mut count = 0_usize;
    let mut rename_map: HashMap<String, String> = HashMap::new();
    let mut next_dest_id = 1_usize;

    let mut alloc_neutral = |old: &str| -> String {
        if let Some(existing) = rename_map.get(old) {
            return existing.clone();
        }
        let fresh = format!("redacted_dest_{next_dest_id}");
        next_dest_id += 1;
        rename_map.insert(old.to_owned(), fresh.clone());
        fresh
    };

    // 1. Catalog `/Dests` dictionary (PDF Name keys -> destinations).
    let snap = edit.file().clone();
    if let Some(dests_entry) = snap.root().get("Dests").cloned() {
        let dests_ref = dests_entry.as_reference();
        if let Some(dests_dict) = snap.resolve(&dests_entry).as_dict() {
            let mut new_dests = Dict::new();
            let mut changed = false;
            for (key, val) in dests_dict.iter() {
                let key_text = key.to_text();
                if contains_any_term(&key_text, terms) {
                    let neutral = alloc_neutral(&key_text);
                    new_dests.insert(Name::new(neutral), val.clone());
                    changed = true;
                    count += 1;
                } else {
                    new_dests.insert(key.clone(), val.clone());
                }
            }
            if changed {
                match dests_ref {
                    Some(id) => edit.set(id, new_dests),
                    None => edit.update_root(|r| r.set("Dests", new_dests)),
                }
            }
        }
    }

    // 2. Catalog `/Names /Dests` name tree (PDF String keys -> destinations).
    let snap = edit.file().clone();
    if let Some(names_entry) = snap.root().get("Names").cloned()
        && let Some(names_dict) = snap.resolve(&names_entry).as_dict()
        && let Some(dests_tree) = names_dict.get("Dests")
    {
        let entries = read_name_tree(&snap, dests_tree);
        if entries
            .iter()
            .any(|(k, _)| contains_any_term(&k.to_text(), terms))
        {
            let mut rebuilt: Vec<(String, Object)> = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                let key_text = k.to_text();
                if contains_any_term(&key_text, terms) {
                    let neutral = alloc_neutral(&key_text);
                    rebuilt.push((neutral, v));
                    count += 1;
                } else {
                    rebuilt.push((key_text, v));
                }
            }
            rebuilt.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            let mut arr: Vec<Object> = Vec::with_capacity(rebuilt.len() * 2);
            for (k, v) in rebuilt {
                arr.push(PdfString::from_text(&k).into());
                arr.push(v);
            }
            let mut tree_dict = Dict::new();
            tree_dict.set("Names", arr);
            let new_tree_ref = edit.add(tree_dict);
            let mut new_names = names_dict.clone();
            new_names.set("Dests", new_tree_ref);
            match names_entry.as_reference() {
                Some(id) => edit.set(id, new_names),
                None => edit.update_root(|r| r.set("Names", new_names)),
            }
        }
    }

    // 3. Walk Catalog and every reachable indirect dictionary for `/Dest`, `/D`, `/URI`, `/F`,
    // `/UF`, and inline `/A`, `/OpenAction`, `/Next`, `/AA`, `/Annots` sub-dictionaries.
    let snap = edit.file().clone();
    if let Some(root_ref) = snap.trailer().get("Root").and_then(Object::as_reference) {
        let root_dict = snap.root();
        let (updated_root, modified) =
            scrub_dest_and_action_dict(&root_dict, terms, &rename_map, &mut count, 0);
        if modified {
            edit.set(root_ref, updated_root);
        }
    }
    let snap = edit.file().clone();
    for id in reachable_object_ids(&snap) {
        let obj = snap.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        let (updated, modified) =
            scrub_dest_and_action_dict(dict, terms, &rename_map, &mut count, 0);
        if modified {
            edit.set(id, updated);
        }
    }

    count
}

fn scrub_dest_and_action_dict(
    dict: &Dict,
    terms: &[String],
    rename_map: &HashMap<String, String>,
    count: &mut usize,
    depth: usize,
) -> (Dict, bool) {
    if depth > 32 {
        return (dict.clone(), false);
    }
    let mut updated = dict.clone();
    let mut modified = false;

    let scrub_target_obj = |val: &Object, count: &mut usize| -> Option<Option<Object>> {
        match val {
            Object::Name(name) => {
                let text = name.to_text();
                if let Some(neutral) = rename_map.get(text.as_ref()) {
                    *count += 1;
                    Some(Some(Object::name(neutral.clone())))
                } else if contains_any_term(&text, terms) {
                    *count += 1;
                    Some(None)
                } else {
                    None
                }
            }
            Object::String(s) => {
                let text = s.to_text();
                if let Some(neutral) = rename_map.get(&text) {
                    *count += 1;
                    Some(Some(PdfString::from_text(neutral).into()))
                } else if contains_any_term(&text, terms) {
                    *count += 1;
                    Some(None)
                } else {
                    None
                }
            }
            _ => None,
        }
    };

    if let Some(dest) = dict.get("Dest")
        && let Some(replacement) = scrub_target_obj(dest, count)
    {
        match replacement {
            Some(obj) => updated.set("Dest", obj),
            None => {
                updated.remove("Dest");
            }
        }
        modified = true;
    }

    let is_action = dict.is_type("Action") || dict.contains_key("S");
    if is_action {
        if let Some(d_val) = dict.get("D")
            && let Some(replacement) = scrub_target_obj(d_val, count)
        {
            match replacement {
                Some(obj) => updated.set("D", obj),
                None => {
                    updated.remove("D");
                }
            }
            modified = true;
        }
        if let Some(Object::String(uri)) = dict.get("URI")
            && contains_any_term(&uri.to_text(), terms)
        {
            updated.remove("URI");
            *count += 1;
            modified = true;
        }
        for key in ["F", "UF"] {
            if let Some(Object::String(s)) = dict.get(key)
                && contains_any_term(&s.to_text(), terms)
            {
                updated.remove(key);
                *count += 1;
                modified = true;
            }
        }
    }

    // Recurse into inline sub-dictionaries and arrays (`/A`, `/OpenAction`, `/Next`, `/AA`, `/Annots`).
    for key in ["A", "OpenAction", "Next", "AA"] {
        match dict.get(key) {
            Some(Object::Dict(sub)) => {
                let (new_sub, sub_mod) =
                    scrub_dest_and_action_dict(sub, terms, rename_map, count, depth + 1);
                if sub_mod {
                    updated.set(key, new_sub);
                    modified = true;
                }
            }
            Some(Object::Array(items)) => {
                let mut new_items = Vec::with_capacity(items.len());
                let mut arr_mod = false;
                for item in items.iter() {
                    if let Object::Dict(sub) = item {
                        let (new_sub, sub_mod) =
                            scrub_dest_and_action_dict(sub, terms, rename_map, count, depth + 1);
                        if sub_mod {
                            new_items.push(new_sub.into());
                            arr_mod = true;
                        } else {
                            new_items.push(item.clone());
                        }
                    } else {
                        new_items.push(item.clone());
                    }
                }
                if arr_mod {
                    updated.set(key, new_items);
                    modified = true;
                }
            }
            _ => {}
        }
    }
    if let Some(Object::Array(annots)) = dict.get("Annots") {
        let mut new_annots = Vec::with_capacity(annots.len());
        let mut arr_mod = false;
        for item in annots.iter() {
            if let Object::Dict(sub) = item {
                let (new_sub, sub_mod) =
                    scrub_dest_and_action_dict(sub, terms, rename_map, count, depth + 1);
                if sub_mod {
                    new_annots.push(new_sub.into());
                    arr_mod = true;
                } else {
                    new_annots.push(item.clone());
                }
            } else {
                new_annots.push(item.clone());
            }
        }
        if arr_mod {
            updated.set("Annots", new_annots);
            modified = true;
        }
    }

    (updated, modified)
}

/// Scrubs matching terms inside optional-content layer (`/OCG`) names, `/OCProperties /D`,
/// `/OCProperties /Configs`, and `/Order` display label strings.
fn scrub_ocg_layer_names(edit: &mut Edit, terms: &[String]) -> usize {
    let mut count = 0_usize;
    let snap = edit.file().clone();

    // 1. Indirect `/Type /OCG` dictionaries.
    for id in reachable_object_ids(&snap) {
        let obj = snap.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if dict.is_type("OCG")
            && let Some(name) = read::text(&snap, dict, "Name")
            && contains_any_term(&name, terms)
        {
            let _ = edit.update_dict(id, |d| {
                d.set("Name", PdfString::from_text("[Redacted]"));
            });
            count += 1;
        }
    }

    // 2. Catalog `/OCProperties` (`/OCGs` inline dicts, `/D`, and `/Configs`).
    let snap = edit.file().clone();
    let Some(oc_entry) = snap.root().get("OCProperties").cloned() else {
        return count;
    };
    let oc_ref = oc_entry.as_reference();
    let oc_resolved = snap.resolve(&oc_entry);
    let Some(oc_dict) = oc_resolved.as_dict() else {
        return count;
    };
    let mut new_oc = oc_dict.clone();
    let mut oc_changed = false;

    if let Some(Object::Array(ocgs)) = oc_dict.get("OCGs") {
        let mut new_ocgs = Vec::with_capacity(ocgs.len());
        let mut arr_changed = false;
        for item in ocgs.iter() {
            match item {
                Object::Reference(id) => {
                    if let Some(d) = snap.object(*id).as_dict()
                        && let Some(name) = read::text(&snap, d, "Name")
                        && contains_any_term(&name, terms)
                    {
                        let _ = edit.update_dict(*id, |ocg| {
                            ocg.set("Name", PdfString::from_text("[Redacted]"));
                        });
                        count += 1;
                    }
                    new_ocgs.push(item.clone());
                }
                Object::Dict(d) => {
                    if let Some(name) = read::text(&snap, d, "Name")
                        && contains_any_term(&name, terms)
                    {
                        let mut upd = Dict::clone(d);
                        upd.set("Name", PdfString::from_text("[Redacted]"));
                        new_ocgs.push(upd.into());
                        arr_changed = true;
                        count += 1;
                    } else {
                        new_ocgs.push(item.clone());
                    }
                }
                _ => new_ocgs.push(item.clone()),
            }
        }
        if arr_changed {
            new_oc.set("OCGs", new_ocgs);
            oc_changed = true;
        }
    }

    if let Some(d_entry) = oc_dict.get("D").cloned()
        && let Some(updated_d) = scrub_oc_config_entry(edit, &snap, &d_entry, terms, &mut count)
    {
        new_oc.set("D", updated_d);
        oc_changed = true;
    }

    if let Some(Object::Array(configs)) = oc_dict.get("Configs") {
        let mut new_cfgs = Vec::with_capacity(configs.len());
        let mut cfgs_changed = false;
        for cfg in configs.iter() {
            if let Some(updated_cfg) = scrub_oc_config_entry(edit, &snap, cfg, terms, &mut count) {
                new_cfgs.push(updated_cfg);
                cfgs_changed = true;
            } else {
                new_cfgs.push(cfg.clone());
            }
        }
        if cfgs_changed {
            new_oc.set("Configs", new_cfgs);
            oc_changed = true;
        }
    }

    if oc_changed {
        match oc_ref {
            Some(id) => edit.set(id, new_oc),
            None => edit.update_root(|r| r.set("OCProperties", new_oc)),
        }
    }
    count
}

fn scrub_oc_config_entry(
    edit: &mut Edit,
    snap: &File,
    entry: &Object,
    terms: &[String],
    count: &mut usize,
) -> Option<Object> {
    let resolved = snap.resolve(entry);
    let dict = resolved.as_dict()?;
    let mut upd = dict.clone();
    let mut changed = false;
    if let Some(name) = read::text(snap, dict, "Name")
        && contains_any_term(&name, terms)
    {
        upd.set("Name", PdfString::from_text("[Redacted]"));
        changed = true;
        *count += 1;
    }
    if let Some(order_entry) = dict.get("Order")
        && let Object::Array(order) = snap.resolve(order_entry)
    {
        let (new_order, order_changed) = scrub_oc_order_array(snap, &order, terms, count, 0);
        if order_changed {
            upd.set("Order", new_order);
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    if let Some(id) = entry.as_reference() {
        edit.set(id, upd);
        None
    } else {
        Some(upd.into())
    }
}

fn scrub_oc_order_array(
    snap: &File,
    items: &[Object],
    terms: &[String],
    count: &mut usize,
    depth: usize,
) -> (Vec<Object>, bool) {
    if depth > 32 {
        return (items.to_vec(), false);
    }
    let mut out = Vec::with_capacity(items.len());
    let mut changed = false;
    for item in items {
        match snap.resolve(item) {
            Object::String(s) if contains_any_term(&s.to_text(), terms) => {
                out.push(PdfString::from_text("[Redacted]").into());
                changed = true;
                *count += 1;
            }
            Object::Array(nested) => {
                let (new_nested, nested_changed) =
                    scrub_oc_order_array(snap, &nested, terms, count, depth + 1);
                if nested_changed {
                    out.push(new_nested.into());
                    changed = true;
                } else {
                    out.push(item.clone());
                }
            }
            _ => out.push(item.clone()),
        }
    }
    (out, changed)
}

/// Scrubs matching terms inside Catalog `/PageLabels` number-tree `/P` prefix strings.
fn scrub_page_labels(edit: &mut Edit, terms: &[String]) -> usize {
    let snap = edit.file().clone();
    let Some(labels_entry) = snap.root().get("PageLabels").cloned() else {
        return 0;
    };
    let mut count = 0_usize;
    let mut seen = HashSet::new();
    if let Some(updated) =
        scrub_page_labels_node(edit, &snap, &labels_entry, terms, &mut seen, &mut count, 0)
    {
        edit.update_root(|r| r.set("PageLabels", updated));
    }
    count
}

fn scrub_page_labels_node(
    edit: &mut Edit,
    snap: &File,
    node: &Object,
    terms: &[String],
    seen: &mut HashSet<u32>,
    count: &mut usize,
    depth: usize,
) -> Option<Object> {
    if depth > 32 {
        return None;
    }
    if let Some(id) = node.as_reference()
        && !seen.insert(id.number)
    {
        return None;
    }
    let resolved = snap.resolve(node);
    let dict = resolved.as_dict()?;
    let mut upd = dict.clone();
    let mut changed = false;

    if let Some(nums_entry) = dict.get("Nums")
        && let Object::Array(nums) = snap.resolve(nums_entry)
    {
        let mut new_nums = nums.to_vec();
        let mut nums_changed = false;
        let mut idx = 0_usize;
        while idx + 1 < new_nums.len() {
            let label_obj = &new_nums[idx + 1];
            let label_ref = label_obj.as_reference();
            if let Some(label_dict) = snap.resolve(label_obj).as_dict()
                && let Some(prefix) = read::text(snap, label_dict, "P")
                && contains_any_term(&prefix, terms)
            {
                let mut new_label = label_dict.clone();
                new_label.remove("P");
                *count += 1;
                if let Some(lid) = label_ref {
                    edit.set(lid, new_label);
                } else {
                    new_nums[idx + 1] = new_label.into();
                    nums_changed = true;
                }
            }
            idx += 2;
        }
        if nums_changed {
            upd.set("Nums", new_nums);
            changed = true;
        }
    }

    if let Some(kids_entry) = dict.get("Kids")
        && let Object::Array(kids) = snap.resolve(kids_entry)
    {
        let mut new_kids = kids.to_vec();
        let mut kids_changed = false;
        for kid in &mut new_kids {
            if let Some(new_kid) =
                scrub_page_labels_node(edit, snap, kid, terms, seen, count, depth + 1)
            {
                *kid = new_kid;
                kids_changed = true;
            }
        }
        if kids_changed {
            upd.set("Kids", new_kids);
            changed = true;
        }
    }

    if !changed {
        return None;
    }
    if let Some(id) = node.as_reference() {
        edit.set(id, upd);
        None
    } else {
        Some(upd.into())
    }
}

fn check_destinations_and_actions_absent(
    file: &File,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let root = file.root();
    if let Object::Dict(uri_dict) = file.get(&root, "URI")
        && let Some(base) = read::text(file, &uri_dict, "Base")
    {
        check_str("catalog /URI /Base", &base)?;
    }
    if let Object::Dict(dests) = file.get(&root, "Dests") {
        for (key, _) in dests.iter() {
            cancel.check()?;
            check_str("catalog /Dests key", &key.to_text())?;
        }
    }
    if let Object::Dict(names) = file.get(&root, "Names") {
        let dests_tree = file.get(&names, "Dests");
        for (key, _) in read_name_tree(file, &dests_tree) {
            cancel.check()?;
            check_str("catalog /Names /Dests key", &key.to_text())?;
        }
    }
    check_dict_dest_and_action_absent(file, &root, "catalog", check_str, 0)?;
    for page_index in 0..file.page_count() {
        cancel.check()?;
        let Ok(page) = file.page(page_index) else {
            continue;
        };
        for item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&item);
            if let Some(adict) = resolved.as_dict() {
                check_dict_dest_and_action_absent(
                    file,
                    adict,
                    &format!("page {} annotation", page_index + 1),
                    check_str,
                    0,
                )?;
            }
        }
    }
    Ok(())
}

fn check_dict_dest_and_action_absent(
    file: &File,
    dict: &Dict,
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    depth: usize,
) -> Result<(), ProtectError> {
    if depth > 32 {
        return Ok(());
    }
    if let Some(dest) = dict.get("Dest") {
        match file.resolve(dest) {
            Object::Name(n) => check_str(&format!("{place} /Dest"), &n.to_text())?,
            Object::String(s) => check_str(&format!("{place} /Dest"), &s.to_text())?,
            _ => {}
        }
    }
    if dict.is_type("Action") || dict.contains_key("S") {
        if let Some(d_val) = dict.get("D") {
            match file.resolve(d_val) {
                Object::Name(n) => check_str(&format!("{place} action /D"), &n.to_text())?,
                Object::String(s) => check_str(&format!("{place} action /D"), &s.to_text())?,
                _ => {}
            }
        }
        if let Some(uri) = read::text(file, dict, "URI") {
            check_str(&format!("{place} action /URI"), &uri)?;
        }
        for key in ["F", "UF"] {
            if let Some(val) = read::text(file, dict, key) {
                check_str(&format!("{place} action /{key}"), &val)?;
            }
        }
    }
    for key in ["A", "OpenAction", "Next", "AA"] {
        if let Some(entry) = dict.get(key) {
            match file.resolve(entry) {
                Object::Dict(sub) => {
                    check_dict_dest_and_action_absent(
                        file,
                        &sub,
                        &format!("{place} /{key}"),
                        check_str,
                        depth + 1,
                    )?;
                }
                Object::Array(items) => {
                    for item in items.iter() {
                        if let Object::Dict(sub) = file.resolve(item) {
                            check_dict_dest_and_action_absent(
                                file,
                                &sub,
                                &format!("{place} /{key}"),
                                check_str,
                                depth + 1,
                            )?;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn check_ocg_and_page_labels_absent(
    file: &File,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let root = file.root();
    if let Object::Dict(oc) = file.get(&root, "OCProperties") {
        for item in read::array(file, &oc, "OCGs") {
            cancel.check()?;
            if let Some(d) = file.resolve(&item).as_dict()
                && let Some(name) = read::text(file, d, "Name")
            {
                check_str("OCG layer /Name", &name)?;
            }
        }
        if let Object::Dict(d_cfg) = file.get(&oc, "D") {
            if let Some(name) = read::text(file, &d_cfg, "Name") {
                check_str("/OCProperties /D /Name", &name)?;
            }
            if let Object::Array(order) = file.get(&d_cfg, "Order") {
                check_oc_order_absent(file, &order, check_str, 0)?;
            }
        }
        for cfg in read::array(file, &oc, "Configs") {
            if let Some(cdict) = file.resolve(&cfg).as_dict() {
                if let Some(name) = read::text(file, cdict, "Name") {
                    check_str("/OCProperties /Configs /Name", &name)?;
                }
                if let Object::Array(order) = file.get(cdict, "Order") {
                    check_oc_order_absent(file, &order, check_str, 0)?;
                }
            }
        }
    }
    if let Some(labels) = root.get("PageLabels") {
        let mut seen = HashSet::new();
        check_page_labels_node_absent(file, labels, &mut seen, check_str, cancel, 0)?;
    }
    Ok(())
}

fn check_oc_order_absent(
    file: &File,
    items: &[Object],
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    depth: usize,
) -> Result<(), ProtectError> {
    if depth > 32 {
        return Ok(());
    }
    for item in items {
        match file.resolve(item) {
            Object::String(s) => check_str("/OCProperties /Order label", &s.to_text())?,
            Object::Array(nested) => check_oc_order_absent(file, &nested, check_str, depth + 1)?,
            _ => {}
        }
    }
    Ok(())
}

fn check_page_labels_node_absent(
    file: &File,
    node: &Object,
    seen: &mut HashSet<u32>,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
    depth: usize,
) -> Result<(), ProtectError> {
    if depth > 32 {
        return Ok(());
    }
    cancel.check()?;
    if let Some(id) = node.as_reference()
        && !seen.insert(id.number)
    {
        return Ok(());
    }
    let resolved = file.resolve(node);
    let Some(dict) = resolved.as_dict() else {
        return Ok(());
    };
    if let Object::Array(nums) = file.get(dict, "Nums") {
        let mut idx = 0_usize;
        while idx + 1 < nums.len() {
            if let Some(label_dict) = file.resolve(&nums[idx + 1]).as_dict()
                && let Some(prefix) = read::text(file, label_dict, "P")
            {
                check_str("/PageLabels /P", &prefix)?;
            }
            idx += 2;
        }
    }
    if let Object::Array(kids) = file.get(dict, "Kids") {
        for kid in kids.iter() {
            check_page_labels_node_absent(file, kid, seen, check_str, cancel, depth + 1)?;
        }
    }
    Ok(())
}

const SIG_META_KEYS: [&str; 4] = ["Reason", "Location", "ContactInfo", "Name"];

fn is_signature_dict(dict: &Dict) -> bool {
    dict.is_type("Sig")
        || dict.is_type("DocTimeStamp")
        || (dict.contains_key("ByteRange") && dict.contains_key("Contents"))
        || (dict.contains_key("Filter")
            && !dict.contains_key("Length")
            && (dict.contains_key("SubFilter")
                || dict.contains_key("Reason")
                || dict.contains_key("Location")
                || dict.contains_key("ContactInfo")))
}

fn scrub_sig_dict_in_place(file: &File, dict: &Dict, terms: &[String]) -> (Dict, usize, bool) {
    let mut updated = dict.clone();
    let mut scrubbed = 0_usize;
    for key in SIG_META_KEYS {
        if let Some(text) = read::text(file, dict, key)
            && contains_any_term(&text, terms)
        {
            updated.remove(key);
            scrubbed += 1;
        }
    }
    (updated, scrubbed, dict.contains_key("ByteRange"))
}

/// Scrubs matching terms from signature dictionary metadata (`/Reason`, `/Location`,
/// `/ContactInfo`, `/Name`) across indirect `/Sig` objects and inline `/FT /Sig` field `/V`
/// dictionaries, emitting a warning whenever a cryptographically signed (`/ByteRange`) object is
/// modified.
fn scrub_signature_metadata(
    edit: &mut Edit,
    terms: &[String],
    warnings: &mut Vec<String>,
) -> usize {
    let mut count = 0_usize;
    let snap = edit.file().clone();
    for id in reachable_object_ids(&snap) {
        let Object::Dict(dict) = snap.object(id) else {
            continue;
        };
        if is_signature_dict(&dict) {
            let (updated, scrubbed, has_byte_range) = scrub_sig_dict_in_place(&snap, &dict, terms);
            if scrubbed > 0 {
                edit.set(id, updated);
                count += scrubbed;
                if has_byte_range {
                    warnings.push(format!(
                        "scrubbed signature metadata in object {}; full redaction rewrite invalidates cryptographic signatures",
                        id.number
                    ));
                }
            }
        } else if read::name(&snap, &dict, "FT").as_deref() == Some("Sig")
            && let Some(Object::Dict(inline_sig)) = dict.get("V")
        {
            let (updated_sig, scrubbed, has_byte_range) =
                scrub_sig_dict_in_place(&snap, inline_sig, terms);
            if scrubbed > 0 {
                let mut updated_field = Dict::clone(&dict);
                updated_field.set("V", updated_sig);
                edit.set(id, updated_field);
                count += scrubbed;
                if has_byte_range {
                    warnings.push(format!(
                        "scrubbed inline signature metadata in field object {}; full redaction rewrite invalidates cryptographic signatures",
                        id.number
                    ));
                }
            }
        }
    }
    count
}

fn check_signatures_absent(
    file: &File,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let ids = if file.is_changed() {
        reachable_object_ids(file)
    } else {
        file.object_ids()
    };
    for id in ids {
        cancel.check()?;
        let Object::Dict(dict) = file.object(id) else {
            continue;
        };
        if is_signature_dict(&dict) {
            for key in SIG_META_KEYS {
                if let Some(text) = read::text(file, &dict, key) {
                    check_str(&format!("signature object {} /{key}", id.number), &text)?;
                }
            }
        } else if read::name(file, &dict, "FT").as_deref() == Some("Sig")
            && let Some(Object::Dict(inline_sig)) = dict.get("V")
        {
            for key in SIG_META_KEYS {
                if let Some(text) = read::text(file, inline_sig, key) {
                    check_str(
                        &format!("signature field object {} /V /{key}", id.number),
                        &text,
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn scrub_thread_info_dict(file: &File, info: &Dict, terms: &[String]) -> (Dict, usize) {
    let mut updated = Dict::new();
    let mut scrubbed = 0_usize;
    for (key, val) in info.iter() {
        if *key == "CreationDate" || *key == "ModDate" {
            updated.insert(key.clone(), val.clone());
            continue;
        }
        let key_text = decode_name_text(key);
        let key_hit = !is_standard_info_key(&key_text) && contains_any_term(&key_text, terms);
        let val_hit = file
            .resolve(val)
            .as_string()
            .is_some_and(|s| contains_any_term(&s.to_text(), terms));
        if key_hit {
            scrubbed += 1;
        } else if val_hit {
            if *key == "Title" {
                updated.insert(key.clone(), PdfString::from_text("[Redacted]").into());
            }
            scrubbed += 1;
        } else {
            updated.insert(key.clone(), val.clone());
        }
    }
    (updated, scrubbed)
}

fn scrub_thread_dict(
    edit: &mut Edit,
    snap: &File,
    dict: &Dict,
    terms: &[String],
    count: &mut usize,
) -> (Dict, bool) {
    let mut updated = dict.clone();
    let mut modified = false;
    if let Some(title) = read::text(snap, dict, "Title")
        && contains_any_term(&title, terms)
    {
        updated.set("Title", PdfString::from_text("[Redacted]"));
        modified = true;
        *count += 1;
    }
    if let Some(info_entry) = dict.get("I") {
        if let Some(info_ref) = info_entry.as_reference() {
            if let Object::Dict(info_dict) = snap.object(info_ref) {
                let (new_info, scrubbed) = scrub_thread_info_dict(snap, &info_dict, terms);
                if scrubbed > 0 {
                    edit.set(info_ref, new_info);
                    *count += scrubbed;
                }
            }
        } else if let Some(info_dict) = info_entry.as_dict() {
            let (new_info, scrubbed) = scrub_thread_info_dict(snap, info_dict, terms);
            if scrubbed > 0 {
                updated.set("I", new_info);
                modified = true;
                *count += scrubbed;
            }
        }
    }
    (updated, modified)
}

/// Scrubs matching terms in article threads (`/Catalog /Threads` and indirect `/Type /Thread`
/// objects), including `/I` thread information dictionaries (`/Title`, `/Author`, `/Subject`,
/// `/Keywords`, etc.).
fn scrub_article_threads(edit: &mut Edit, terms: &[String]) -> usize {
    let mut count = 0_usize;
    let mut seen_threads: HashSet<u32> = HashSet::new();
    let snap = edit.file().clone();

    if let Some(threads_entry) = snap.root().get("Threads").cloned() {
        let threads_ref = threads_entry.as_reference();
        if let Object::Array(threads) = snap.resolve(&threads_entry) {
            let mut new_threads = Vec::with_capacity(threads.len());
            let mut arr_changed = false;
            for item in threads.iter() {
                if let Some(tid) = item.as_reference() {
                    if seen_threads.insert(tid.number)
                        && let Object::Dict(tdict) = snap.object(tid)
                    {
                        let (upd, modified) =
                            scrub_thread_dict(edit, &snap, &tdict, terms, &mut count);
                        if modified {
                            edit.set(tid, upd);
                        }
                    }
                    new_threads.push(item.clone());
                } else if let Object::Dict(tdict) = item {
                    let (upd, modified) = scrub_thread_dict(edit, &snap, tdict, terms, &mut count);
                    if modified {
                        new_threads.push(upd.into());
                        arr_changed = true;
                    } else {
                        new_threads.push(item.clone());
                    }
                } else {
                    new_threads.push(item.clone());
                }
            }
            if arr_changed {
                match threads_ref {
                    Some(id) => edit.set(id, new_threads),
                    None => edit.update_root(|r| r.set("Threads", new_threads)),
                }
            }
        }
    }

    let snap = edit.file().clone();
    for id in reachable_object_ids(&snap) {
        if !seen_threads.insert(id.number) {
            continue;
        }
        if let Object::Dict(dict) = snap.object(id)
            && dict.is_type("Thread")
        {
            let (upd, modified) = scrub_thread_dict(edit, &snap, &dict, terms, &mut count);
            if modified {
                edit.set(id, upd);
            }
        }
    }

    count
}

fn check_thread_dict_absent(
    file: &File,
    dict: &Dict,
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    if let Some(title) = read::text(file, dict, "Title") {
        check_str(&format!("{place} /Title"), &title)?;
    }
    if let Object::Dict(info) = file.get(dict, "I") {
        for (key, val) in info.iter() {
            let key_text = decode_name_text(key);
            if !is_standard_info_key(&key_text) {
                check_str(&format!("{place} /I key /{key_text}"), &key_text)?;
            }
            if *key == "CreationDate" || *key == "ModDate" {
                continue;
            }
            if let Some(text) = file.resolve(val).as_string().map(PdfString::to_text) {
                check_str(&format!("{place} /I /{key_text}"), &text)?;
            }
        }
    }
    Ok(())
}

fn check_article_threads_absent(
    file: &File,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let mut seen_threads: HashSet<u32> = HashSet::new();
    for (idx, item) in read::array(file, &file.root(), "Threads")
        .iter()
        .enumerate()
    {
        cancel.check()?;
        if let Some(id) = item.as_reference() {
            seen_threads.insert(id.number);
        }
        if let Some(tdict) = file.resolve(item).as_dict() {
            check_thread_dict_absent(
                file,
                tdict,
                &format!("article thread {}", idx + 1),
                check_str,
            )?;
        }
    }
    let ids = if file.is_changed() {
        reachable_object_ids(file)
    } else {
        file.object_ids()
    };
    for id in ids {
        cancel.check()?;
        if !seen_threads.insert(id.number) {
            continue;
        }
        if let Object::Dict(dict) = file.object(id)
            && dict.is_type("Thread")
        {
            check_thread_dict_absent(
                file,
                &dict,
                &format!("article thread object {}", id.number),
                check_str,
            )?;
        }
    }
    Ok(())
}

/// Scrubs matching terms from the document catalog's `/URI << /Base (...) >>` entry.
fn scrub_catalog_uri_base(edit: &mut Edit, terms: &[String]) -> usize {
    let snap = edit.file().clone();
    let Some(uri_entry) = snap.root().get("URI").cloned() else {
        return 0;
    };
    let uri_ref = uri_entry.as_reference();
    let resolved = snap.resolve(&uri_entry);
    let Some(uri_dict) = resolved.as_dict() else {
        return 0;
    };
    let Some(base) = read::text(&snap, uri_dict, "Base") else {
        return 0;
    };
    if !contains_any_term(&base, terms) {
        return 0;
    }
    let mut updated = uri_dict.clone();
    updated.remove("Base");
    if updated.is_empty() {
        if let Some(id) = uri_ref {
            edit.delete(id);
        }
        edit.update_root(|r| {
            r.remove("URI");
        });
    } else {
        match uri_ref {
            Some(id) => edit.set(id, updated),
            None => edit.update_root(|r| r.set("URI", updated)),
        }
    }
    1
}

/// Scrubs matching terms in `/Catalog /Collection` (`/D`, `/Schema` field keys and `/N` display
/// labels, `/Sort /S`) and all collection item (`/CI` / `/CollectionItem` / `/CollectionSubitem`)
/// dictionaries.
fn scrub_collection_fields(edit: &mut Edit, terms: &[String]) -> usize {
    let mut count = 0_usize;
    let mut renamed_keys: HashMap<String, String> = HashMap::new();
    let mut next_field_id = 1_usize;

    let mut alloc_neutral_key = |old: &str| -> String {
        if let Some(existing) = renamed_keys.get(old) {
            return existing.clone();
        }
        let fresh = format!("col_field_{next_field_id}");
        next_field_id += 1;
        renamed_keys.insert(old.to_owned(), fresh.clone());
        fresh
    };

    // 1. `/Catalog /Collection`
    let snap = edit.file().clone();
    if let Some(col_entry) = snap.root().get("Collection").cloned() {
        let col_ref = col_entry.as_reference();
        if let Some(col_dict) = snap.resolve(&col_entry).as_dict() {
            let mut new_col = col_dict.clone();
            let mut col_changed = false;

            if let Some(initial_doc) = read::text(&snap, col_dict, "D")
                && contains_any_term(&initial_doc, terms)
            {
                new_col.remove("D");
                col_changed = true;
                count += 1;
            }

            if let Some(schema_entry) = col_dict.get("Schema").cloned() {
                let schema_ref = schema_entry.as_reference();
                if let Some(schema_dict) = snap.resolve(&schema_entry).as_dict() {
                    let mut new_schema = Dict::new();
                    let mut schema_changed = false;
                    for (key, val) in schema_dict.iter() {
                        if *key == "Type" {
                            new_schema.insert(key.clone(), val.clone());
                            continue;
                        }
                        let key_text = decode_name_text(key);
                        let target_key = if contains_any_term(&key_text, terms) {
                            schema_changed = true;
                            count += 1;
                            Name::new(alloc_neutral_key(&key_text))
                        } else {
                            key.clone()
                        };
                        let target_val = if let Some(fref) = val.as_reference() {
                            if let Object::Dict(fdict) = snap.object(fref)
                                && let Some(label) = read::text(&snap, &fdict, "N")
                                && contains_any_term(&label, terms)
                            {
                                let mut upd_f = Dict::clone(&fdict);
                                upd_f.set("N", PdfString::from_text("[Redacted]"));
                                edit.set(fref, upd_f);
                                count += 1;
                            }
                            val.clone()
                        } else if let Object::Dict(fdict) = val {
                            if let Some(label) = read::text(&snap, fdict, "N")
                                && contains_any_term(&label, terms)
                            {
                                let mut upd_f = Dict::clone(fdict);
                                upd_f.set("N", PdfString::from_text("[Redacted]"));
                                schema_changed = true;
                                count += 1;
                                upd_f.into()
                            } else {
                                val.clone()
                            }
                        } else {
                            val.clone()
                        };
                        new_schema.insert(target_key, target_val);
                    }
                    if schema_changed {
                        match schema_ref {
                            Some(id) => edit.set(id, new_schema),
                            None => {
                                new_col.set("Schema", new_schema);
                                col_changed = true;
                            }
                        }
                    }
                }
            }

            if let Some(sort_entry) = col_dict.get("Sort").cloned() {
                let sort_ref = sort_entry.as_reference();
                if let Some(sort_dict) = snap.resolve(&sort_entry).as_dict()
                    && let Some(s_val) = sort_dict.get("S")
                {
                    let mut new_sort = sort_dict.clone();
                    let mut sort_changed = false;
                    match snap.resolve(s_val) {
                        Object::Name(name) => {
                            let name_text = decode_name_text(&name);
                            if let Some(neutral) = renamed_keys.get(&name_text) {
                                new_sort.set("S", Object::name(neutral.clone()));
                                sort_changed = true;
                                count += 1;
                            } else if contains_any_term(&name_text, terms) {
                                new_sort.remove("S");
                                sort_changed = true;
                                count += 1;
                            }
                        }
                        Object::Array(items) => {
                            let mut kept: Vec<Object> = Vec::with_capacity(items.len());
                            for item in items.iter() {
                                if let Some(name) = snap.resolve(item).as_name() {
                                    let name_text = decode_name_text(name);
                                    if let Some(neutral) = renamed_keys.get(&name_text) {
                                        kept.push(Object::name(neutral.clone()));
                                        sort_changed = true;
                                        count += 1;
                                    } else if contains_any_term(&name_text, terms) {
                                        sort_changed = true;
                                        count += 1;
                                    } else {
                                        kept.push(item.clone());
                                    }
                                } else {
                                    kept.push(item.clone());
                                }
                            }
                            if sort_changed {
                                if kept.is_empty() {
                                    new_sort.remove("S");
                                } else {
                                    new_sort.set("S", kept);
                                }
                            }
                        }
                        _ => {}
                    }
                    if sort_changed {
                        match sort_ref {
                            Some(id) => edit.set(id, new_sort),
                            None => {
                                new_col.set("Sort", new_sort);
                                col_changed = true;
                            }
                        }
                    }
                }
            }

            if col_changed {
                match col_ref {
                    Some(id) => edit.set(id, new_col),
                    None => edit.update_root(|r| r.set("Collection", new_col)),
                }
            }
        }
    }

    // 2. Collection item (`/CI` / `/Type /CollectionItem`) dictionaries on FileSpecs or standalone.
    let snap = edit.file().clone();
    let mut seen_ci: HashSet<u32> = HashSet::new();
    for id in reachable_object_ids(&snap) {
        let Object::Dict(dict) = snap.object(id) else {
            continue;
        };
        if dict.is_type("CollectionItem") {
            if seen_ci.insert(id.number) {
                let (new_ci, modified) =
                    scrub_ci_dict(edit, &snap, &dict, terms, &renamed_keys, &mut count);
                if modified {
                    edit.set(id, new_ci);
                }
            }
        } else if let Some(ci_entry) = dict.get("CI") {
            if let Some(ci_ref) = ci_entry.as_reference() {
                if seen_ci.insert(ci_ref.number)
                    && let Object::Dict(ci_dict) = snap.object(ci_ref)
                {
                    let (new_ci, modified) =
                        scrub_ci_dict(edit, &snap, &ci_dict, terms, &renamed_keys, &mut count);
                    if modified {
                        edit.set(ci_ref, new_ci);
                    }
                }
            } else if let Object::Dict(ci_dict) = ci_entry {
                let (new_ci, modified) =
                    scrub_ci_dict(edit, &snap, ci_dict, terms, &renamed_keys, &mut count);
                if modified {
                    let mut upd = Dict::clone(&dict);
                    upd.set("CI", new_ci);
                    edit.set(id, upd);
                }
            }
        }
    }

    count
}

fn scrub_ci_dict(
    edit: &mut Edit,
    snap: &File,
    ci_dict: &Dict,
    terms: &[String],
    renamed_keys: &HashMap<String, String>,
    count: &mut usize,
) -> (Dict, bool) {
    let mut updated = Dict::new();
    let mut modified = false;
    for (key, val) in ci_dict.iter() {
        if *key == "Type" {
            updated.insert(key.clone(), val.clone());
            continue;
        }
        let key_text = decode_name_text(key);
        let target_key = if let Some(neutral) = renamed_keys.get(&key_text) {
            modified = true;
            *count += 1;
            Name::new(neutral.clone())
        } else if contains_any_term(&key_text, terms) {
            modified = true;
            *count += 1;
            continue;
        } else {
            key.clone()
        };

        let resolved = snap.resolve(val);
        match resolved {
            Object::String(s) if contains_any_term(&s.to_text(), terms) => {
                if let Some(vref) = val.as_reference() {
                    edit.delete(vref);
                }
                modified = true;
                *count += 1;
            }
            Object::Dict(sub) => {
                let d_hit =
                    read::text(snap, &sub, "D").is_some_and(|d| contains_any_term(&d, terms));
                let p_hit =
                    read::text(snap, &sub, "P").is_some_and(|p| contains_any_term(&p, terms));
                if d_hit {
                    if let Some(vref) = val.as_reference() {
                        edit.delete(vref);
                    }
                    modified = true;
                    *count += 1;
                } else if p_hit {
                    let mut upd_sub = Dict::clone(&sub);
                    upd_sub.remove("P");
                    *count += 1;
                    if let Some(vref) = val.as_reference() {
                        edit.set(vref, upd_sub);
                        updated.insert(target_key, val.clone());
                    } else {
                        modified = true;
                        updated.insert(target_key, upd_sub.into());
                    }
                } else {
                    updated.insert(target_key, val.clone());
                }
            }
            _ => {
                updated.insert(target_key, val.clone());
            }
        }
    }
    (updated, modified)
}

fn check_ci_dict_absent(
    file: &File,
    ci_dict: &Dict,
    place: &str,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    for (key, val) in ci_dict.iter() {
        if *key == "Type" {
            continue;
        }
        let key_text = decode_name_text(key);
        if !is_standard_pdf_name(&key_text) {
            check_str(&format!("{place} key /{key_text}"), &key_text)?;
        }
        match file.resolve(val) {
            Object::String(s) => {
                check_str(&format!("{place} /{key_text}"), &s.to_text())?;
            }
            Object::Dict(sub) => {
                for sub_key in ["D", "P"] {
                    if let Some(text) = read::text(file, &sub, sub_key) {
                        check_str(&format!("{place} /{key_text} /{sub_key}"), &text)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_collection_absent(
    file: &File,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    if let Object::Dict(col) = file.get(&file.root(), "Collection") {
        if let Some(initial) = read::text(file, &col, "D") {
            check_str("catalog /Collection /D", &initial)?;
        }
        if let Object::Dict(schema) = file.get(&col, "Schema") {
            for (key, val) in schema.iter() {
                cancel.check()?;
                if *key == "Type" {
                    continue;
                }
                let key_text = decode_name_text(key);
                if !is_standard_pdf_name(&key_text) {
                    check_str(
                        &format!("catalog /Collection /Schema key /{key_text}"),
                        &key_text,
                    )?;
                }
                if let Some(fdict) = file.resolve(val).as_dict()
                    && let Some(label) = read::text(file, fdict, "N")
                {
                    check_str(
                        &format!("catalog /Collection /Schema /{key_text} /N"),
                        &label,
                    )?;
                }
            }
        }
        if let Object::Dict(sort) = file.get(&col, "Sort") {
            match file.get(&sort, "S") {
                Object::Name(name) => {
                    let name_text = decode_name_text(&name);
                    if !is_standard_pdf_name(&name_text) {
                        check_str("catalog /Collection /Sort /S", &name_text)?;
                    }
                }
                Object::Array(items) => {
                    for item in items.iter() {
                        if let Some(name) = file.resolve(item).as_name() {
                            let name_text = decode_name_text(name);
                            if !is_standard_pdf_name(&name_text) {
                                check_str("catalog /Collection /Sort /S", &name_text)?;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let ids = if file.is_changed() {
        reachable_object_ids(file)
    } else {
        file.object_ids()
    };
    let mut seen_ci: HashSet<u32> = HashSet::new();
    for id in ids {
        cancel.check()?;
        let Object::Dict(dict) = file.object(id) else {
            continue;
        };
        if dict.is_type("CollectionItem") && seen_ci.insert(id.number) {
            check_ci_dict_absent(
                file,
                &dict,
                &format!("collection item object {}", id.number),
                check_str,
            )?;
        } else if let Some(ci_entry) = dict.get("CI") {
            let proceed = ci_entry
                .as_reference()
                .is_none_or(|cid| seen_ci.insert(cid.number));
            if proceed && let Some(ci_dict) = file.resolve(ci_entry).as_dict() {
                check_ci_dict_absent(
                    file,
                    ci_dict,
                    &format!("object {} /CI", id.number),
                    check_str,
                )?;
            }
        }
    }
    Ok(())
}

/// Windows-1252 `0x80..=0x9F` code point table for legacy single-byte Latin-1 / CP1252 text.
const WIN1252_EXTRA: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

fn decode_windows_1252(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x80..=0x9F).contains(&b) {
            out.push(WIN1252_EXTRA[usize::from(b - 0x80)]);
        } else {
            out.push(char::from(b));
        }
    }
    out
}

fn looks_like_binary_stream(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    // Check common binary container / image / font / archive magic signatures.
    let magic_hit = bytes.starts_with(b"%PDF-")
        || bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
        || bytes.starts_with(b"PK\x07\x08")
        || bytes.starts_with(&[0x1F, 0x8B])
        || bytes.starts_with(b"BZh")
        || bytes.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00])
        || bytes.starts_with(&[b'7', b'z', 0xBC, 0xAF])
        || bytes.starts_with(b"Rar!")
        || bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"RIFF")
        || bytes.starts_with(b"II*\x00")
        || bytes.starts_with(b"MM\x00*")
        || bytes.starts_with(b"\x7FELF")
        || bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
        || bytes.starts_with(b"\x00asm")
        || bytes.get(36..40) == Some(b"acsp");
    if magic_hit {
        return true;
    }
    // Allow UTF-16 BOM text streams (handled separately by UTF-16 decoders).
    if bytes.starts_with(&[0xFE, 0xFF]) || bytes.starts_with(&[0xFF, 0xFE]) {
        return false;
    }
    if bytes.contains(&0) {
        // Still allow BOM-less UTF-16 ASCII streams.
        if bytes.len() >= 4 && bytes.len().is_multiple_of(2) {
            let pairs = bytes.as_chunks::<2>().0;
            let sample = pairs.len().min(128);
            let be = pairs[..sample]
                .iter()
                .filter(|&&[hi, lo]| hi == 0 && (lo.is_ascii_graphic() || lo.is_ascii_whitespace()))
                .count();
            let le = pairs[..sample]
                .iter()
                .filter(|&&[lo, hi]| hi == 0 && (lo.is_ascii_graphic() || lo.is_ascii_whitespace()))
                .count();
            if be * 10 >= sample * 7 || le * 10 >= sample * 7 {
                return false;
            }
        }
        return true;
    }
    // Reject streams with disallowed C0 control bytes outside TAB/LF/VT/FF/CR/ESC.
    let bad_ctrl = bytes
        .iter()
        .take(4096)
        .filter(|&&b| b < 0x09 || (b > 0x0D && b < 0x20 && b != 0x1B))
        .count();
    bad_ctrl > 0
}

/// Checks an embedded attachment payload (UTF-8, UTF-16BE/LE, XML, and raw ASCII) against
/// `check_str` without requiring PDF string literal delimiters.
fn check_attachment_payload_absent(
    place: &str,
    data: &[u8],
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    if data.is_empty() {
        return Ok(());
    }
    if let Some(rest) = data.strip_prefix(&[0xFE, 0xFF]) {
        if let Some(text) = decode_utf16_bytes(rest, true) {
            check_str(place, &text)?;
        }
        return Ok(());
    }
    if let Some(rest) = data.strip_prefix(&[0xFF, 0xFE]) {
        if let Some(text) = decode_utf16_bytes(rest, false) {
            check_str(place, &text)?;
        }
        return Ok(());
    }
    let utf8_slice = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    if !utf8_slice.contains(&0)
        && let Ok(text) = std::str::from_utf8(utf8_slice)
    {
        check_str(place, text)?;
        if trim_ascii_ws(utf8_slice).starts_with(b"<") {
            check_str(place, &extract_xmp_text_values(text))?;
        }
        return Ok(());
    }
    // Check BOM-less UTF-16BE, UTF-16LE, and Windows-1252/Latin-1 single-byte representations.
    if data.len() >= 4 && data.len().is_multiple_of(2) {
        if let Some(text) = decode_utf16_bytes(data, true) {
            check_str(place, &text)?;
        }
        if let Some(text) = decode_utf16_bytes(data, false) {
            check_str(place, &text)?;
        }
    }
    let latin1 = decode_windows_1252(data);
    check_str(place, &latin1)?;
    Ok(())
}

/// Checks every attachment across `/Names /EmbeddedFiles`, `/Catalog /AF`, `/Page /AF`,
/// `/FileAttachment` annotations, and any other `/AF` array for surviving redacted terms.
fn check_all_attachments_absent(
    file: &File,
    check_str: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    cancel: &CancelToken,
) -> Result<(), ProtectError> {
    let mut checked_specs = HashSet::<u32>::new();
    let check_spec = |place_prefix: &str,
                      tree_name: Option<&str>,
                      obj: &Object,
                      checked_specs: &mut HashSet<u32>|
     -> Result<(), ProtectError> {
        if let Some(id) = obj.as_reference()
            && !checked_specs.insert(id.number)
        {
            if let Some(tn) = tree_name {
                check_str(&format!("{place_prefix} name {tn}"), tn)?;
            }
            return Ok(());
        }
        if let Some(tn) = tree_name {
            check_str(&format!("{place_prefix} name {tn}"), tn)?;
        }
        let Some(spec) = FileSpec::read(file, obj) else {
            return Ok(());
        };
        let label = if !spec.name.is_empty() {
            spec.name.as_str()
        } else {
            tree_name.unwrap_or("<unnamed>")
        };
        check_str(&format!("{place_prefix} spec {label}"), &spec.name)?;
        if let Some(desc) = &spec.description {
            check_str(&format!("{place_prefix} {label} description"), desc)?;
        }
        if let Some(decoded) = spec.data(file) {
            check_attachment_payload_absent(
                &format!("{place_prefix} {label} data"),
                &decoded.data,
                check_str,
            )?;
        }
        Ok(())
    };

    // 1. /Names /EmbeddedFiles
    if let Object::Dict(names) = file.get(&file.root(), "Names") {
        let ef_tree = file.get(&names, "EmbeddedFiles");
        for (key, val) in read_name_tree(file, &ef_tree) {
            cancel.check()?;
            let key_text = key.to_text();
            check_spec("attachment", Some(&key_text), &val, &mut checked_specs)?;
        }
    }

    // 2. /Catalog /AF
    for item in read::array(file, &file.root(), "AF") {
        cancel.check()?;
        check_spec("catalog /AF", None, &item, &mut checked_specs)?;
    }

    // 3. Per-page /AF and /FileAttachment annotations
    for page_index in 0..file.page_count() {
        cancel.check()?;
        let Ok(page) = file.page(page_index) else {
            continue;
        };
        let page_prefix = format!("page {} /AF", page_index + 1);
        for item in read::array(file, page.dict(), "AF") {
            check_spec(&page_prefix, None, &item, &mut checked_specs)?;
        }
        let annot_prefix = format!("page {} /FileAttachment", page_index + 1);
        for item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&item);
            let Some(adict) = resolved.as_dict() else {
                continue;
            };
            if read::name(file, adict, "Subtype").as_deref() != Some("FileAttachment") {
                continue;
            }
            if let Some(fs_obj) = adict.get("FS") {
                check_spec(&annot_prefix, None, fs_obj, &mut checked_specs)?;
            }
        }
    }

    // 4. Any other indirect dictionary or stream carrying `/AF`.
    for id in file.object_ids() {
        cancel.check()?;
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if !dict.contains_key("AF") {
            continue;
        }
        let prefix = format!("object {} /AF", id.number);
        for item in read::array(file, dict, "AF") {
            check_spec(&prefix, None, &item, &mut checked_specs)?;
        }
    }

    Ok(())
}

fn collect_filespec_ef_refs(file: &File, obj: &Object, out: &mut HashSet<ObjRef>) {
    let resolved = file.resolve(obj);
    let Some(dict) = resolved.as_dict() else {
        return;
    };
    if let Object::Dict(ef) = file.get(dict, "EF") {
        for (_, val) in ef.iter() {
            if let Some(ef_ref) = val.as_reference() {
                out.insert(ef_ref);
            }
        }
    }
}

fn collect_name_tree_node_refs(
    file: &File,
    entry: &Object,
    out: &mut HashSet<ObjRef>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    if let Some(id) = entry.as_reference()
        && !out.insert(id)
    {
        return;
    }
    if let Some(dict) = file.resolve(entry).as_dict() {
        for kid in read::array(file, dict, "Kids") {
            collect_name_tree_node_refs(file, &kid, out, depth + 1);
        }
    }
}

fn strip_nested_af_in_dict(
    file: &File,
    dict: &Dict,
    spec_refs: &mut HashSet<ObjRef>,
    ef_refs: &mut HashSet<ObjRef>,
    aux_refs: &mut HashSet<ObjRef>,
    inline_removed: &mut usize,
    depth: usize,
) -> (Dict, bool) {
    if depth > 48 {
        return (dict.clone(), false);
    }
    let mut updated = Dict::new();
    let mut changed = false;
    for (key, val) in dict.iter() {
        if *key == "AF" {
            if let Some(af_arr_ref) = val.as_reference() {
                aux_refs.insert(af_arr_ref);
            }
            for item in read::array(file, dict, "AF") {
                if let Some(id) = item.as_reference() {
                    spec_refs.insert(id);
                } else if !item.is_null() {
                    *inline_removed += 1;
                }
                collect_filespec_ef_refs(file, &item, ef_refs);
            }
            changed = true;
            continue;
        }
        match val {
            Object::Dict(sub) => {
                let (new_sub, sub_changed) = strip_nested_af_in_dict(
                    file,
                    sub,
                    spec_refs,
                    ef_refs,
                    aux_refs,
                    inline_removed,
                    depth + 1,
                );
                if sub_changed {
                    changed = true;
                    updated.insert(key.clone(), new_sub.into());
                } else {
                    updated.insert(key.clone(), val.clone());
                }
            }
            Object::Array(items) => {
                let (new_items, arr_changed) = strip_nested_af_in_array(
                    file,
                    items,
                    spec_refs,
                    ef_refs,
                    aux_refs,
                    inline_removed,
                    depth + 1,
                );
                if arr_changed {
                    changed = true;
                    updated.insert(key.clone(), new_items.into());
                } else {
                    updated.insert(key.clone(), val.clone());
                }
            }
            _ => {
                updated.insert(key.clone(), val.clone());
            }
        }
    }
    (updated, changed)
}

fn strip_nested_af_in_array(
    file: &File,
    items: &[Object],
    spec_refs: &mut HashSet<ObjRef>,
    ef_refs: &mut HashSet<ObjRef>,
    aux_refs: &mut HashSet<ObjRef>,
    inline_removed: &mut usize,
    depth: usize,
) -> (Vec<Object>, bool) {
    if depth > 48 {
        return (items.to_vec(), false);
    }
    let mut out = Vec::with_capacity(items.len());
    let mut changed = false;
    for item in items {
        match item {
            Object::Dict(sub) => {
                let (new_sub, sub_changed) = strip_nested_af_in_dict(
                    file,
                    sub,
                    spec_refs,
                    ef_refs,
                    aux_refs,
                    inline_removed,
                    depth + 1,
                );
                if sub_changed {
                    changed = true;
                    out.push(new_sub.into());
                } else {
                    out.push(item.clone());
                }
            }
            Object::Array(nested) => {
                let (new_nested, nested_changed) = strip_nested_af_in_array(
                    file,
                    nested,
                    spec_refs,
                    ef_refs,
                    aux_refs,
                    inline_removed,
                    depth + 1,
                );
                if nested_changed {
                    changed = true;
                    out.push(new_nested.into());
                } else {
                    out.push(item.clone());
                }
            }
            _ => out.push(item.clone()),
        }
    }
    (out, changed)
}

/// Permanently removes ALL embedded attachments regardless of type (text, Office/Word, archives,
/// PDFs, images, or arbitrary binary streams), unlinking `/Names /EmbeddedFiles`, catalog/page/
/// structure/object `/AF` arrays, and `/FileAttachment` annotations, and deleting every underlying
/// `/Filespec` dictionary and `/EF` embedded file stream so zero attachment bytes remain.
fn remove_all_attachments(edit: &mut Edit) -> usize {
    let snap = edit.file().clone();
    let mut spec_refs: HashSet<ObjRef> = HashSet::new();
    let mut linked_ef_refs: HashSet<ObjRef> = HashSet::new();
    let mut orphan_ef_refs: HashSet<ObjRef> = HashSet::new();
    let mut aux_refs: HashSet<ObjRef> = HashSet::new();
    let mut inline_removed: usize = 0;

    // 1. `/Catalog /Names /EmbeddedFiles` name tree (all entries, text or binary).
    if let Some(names_entry) = snap.root().get("Names").cloned() {
        let names_ref = names_entry.as_reference();
        if let Some(names_dict) = snap.resolve(&names_entry).as_dict()
            && let Some(ef_entry) = names_dict.get("EmbeddedFiles")
        {
            collect_name_tree_node_refs(&snap, ef_entry, &mut aux_refs, 0);
            for (_, val) in read_name_tree(&snap, ef_entry) {
                if let Some(id) = val.as_reference() {
                    spec_refs.insert(id);
                } else if !val.is_null() {
                    inline_removed += 1;
                }
                collect_filespec_ef_refs(&snap, &val, &mut linked_ef_refs);
            }
            let mut new_names = names_dict.clone();
            new_names.remove("EmbeddedFiles");
            if new_names.is_empty() {
                if let Some(nid) = names_ref {
                    aux_refs.insert(nid);
                }
                edit.update_root(|r| {
                    r.remove("Names");
                });
            } else {
                match names_ref {
                    Some(nid) => edit.set(nid, new_names),
                    None => edit.update_root(|r| r.set("Names", new_names)),
                }
            }
        }
    }

    // 2. `/Catalog /AF` (and any inline `/AF` nested directly inside catalog).
    let snap = edit.file().clone();
    let root_dict = snap.root();
    let (new_root, root_changed) = strip_nested_af_in_dict(
        &snap,
        &root_dict,
        &mut spec_refs,
        &mut linked_ef_refs,
        &mut aux_refs,
        &mut inline_removed,
        0,
    );
    if root_changed {
        match snap.trailer().get("Root").and_then(Object::as_reference) {
            Some(rid) => edit.set(rid, new_root),
            None => edit.update_root(|r| *r = new_root),
        }
    }

    // 3. Per-page `/AF` and `/FileAttachment` annotations.
    let snap = edit.file().clone();
    for page_index in 0..snap.page_count() {
        let Ok(page) = snap.page(page_index) else {
            continue;
        };
        let Some(page_id) = page.id() else {
            continue;
        };
        if let Some(af_entry) = page.dict().get("AF") {
            if let Some(af_ref) = af_entry.as_reference() {
                aux_refs.insert(af_ref);
            }
            for item in read::array(&snap, page.dict(), "AF") {
                if let Some(id) = item.as_reference() {
                    spec_refs.insert(id);
                } else if !item.is_null() {
                    inline_removed += 1;
                }
                collect_filespec_ef_refs(&snap, &item, &mut linked_ef_refs);
            }
            let _ = edit.update_dict(page_id, |d| {
                d.remove("AF");
            });
        }

        let annots = read::array(&snap, page.dict(), "Annots");
        if !annots.is_empty() {
            let mut removed_annot_nums: HashSet<u32> = HashSet::new();
            let mut removed_any = false;
            let mut kept_annots: Vec<Object> = Vec::with_capacity(annots.len());
            for item in annots {
                let resolved = snap.resolve(&item);
                let is_file_annot = resolved
                    .as_dict()
                    .and_then(|adict| read::name(&snap, adict, "Subtype"))
                    .as_deref()
                    == Some("FileAttachment");
                if is_file_annot {
                    removed_any = true;
                    if let Some(adict) = resolved.as_dict() {
                        match adict.get("FS") {
                            Some(fs_obj) => {
                                if let Some(fs_id) = fs_obj.as_reference() {
                                    spec_refs.insert(fs_id);
                                } else if !fs_obj.is_null() {
                                    inline_removed += 1;
                                }
                                collect_filespec_ef_refs(&snap, fs_obj, &mut linked_ef_refs);
                            }
                            None => {
                                inline_removed += 1;
                            }
                        }
                    }
                    if let Some(aid) = item.as_reference() {
                        removed_annot_nums.insert(aid.number);
                        aux_refs.insert(aid);
                    }
                } else {
                    kept_annots.push(item);
                }
            }
            if removed_any {
                if !removed_annot_nums.is_empty() {
                    kept_annots.retain(|item| {
                        let resolved = snap.resolve(item);
                        let is_orphan_popup = resolved.as_dict().is_some_and(|adict| {
                            read::name(&snap, adict, "Subtype").as_deref() == Some("Popup")
                                && adict
                                    .get("Parent")
                                    .and_then(Object::as_reference)
                                    .is_some_and(|p| removed_annot_nums.contains(&p.number))
                        });
                        if is_orphan_popup && let Some(pid) = item.as_reference() {
                            aux_refs.insert(pid);
                        }
                        !is_orphan_popup
                    });
                }
                let _ = edit.update_dict(page_id, |d| {
                    if kept_annots.is_empty() {
                        d.remove("Annots");
                    } else {
                        d.set("Annots", kept_annots);
                    }
                });
            }
        }
    }

    // 4. Every remaining indirect object: strip `/AF` (including nested inline dicts/arrays such
    // as inline structure elements) and collect all standalone `/Filespec` dicts and
    // `/Type /EmbeddedFile` streams.
    let snap = edit.file().clone();
    for id in snap.object_ids() {
        match snap.object(id) {
            Object::Dict(dict) => {
                if dict.is_type("Filespec") || dict.contains_key("EF") {
                    spec_refs.insert(id);
                    collect_filespec_ef_refs(&snap, &Object::Reference(id), &mut linked_ef_refs);
                } else {
                    let (new_dict, changed) = strip_nested_af_in_dict(
                        &snap,
                        &dict,
                        &mut spec_refs,
                        &mut linked_ef_refs,
                        &mut aux_refs,
                        &mut inline_removed,
                        0,
                    );
                    if changed {
                        edit.set(id, new_dict);
                    }
                }
            }
            Object::Stream(stream) => {
                if read::name(&snap, &stream.dict, "Type").as_deref() == Some("EmbeddedFile") {
                    orphan_ef_refs.insert(id);
                } else {
                    let (new_dict, changed) = strip_nested_af_in_dict(
                        &snap,
                        &stream.dict,
                        &mut spec_refs,
                        &mut linked_ef_refs,
                        &mut aux_refs,
                        &mut inline_removed,
                        0,
                    );
                    if changed {
                        let mut updated = Stream::clone(&stream);
                        updated.dict = new_dict;
                        edit.set(id, updated);
                    }
                }
            }
            _ => {}
        }
    }

    // 5. Destructively delete every `/EF` embedded file stream, `/Filespec` dictionary, and
    // unlinked name-tree / annotation object so zero attachment payload bytes survive compaction.
    let extra_orphan_efs = orphan_ef_refs.difference(&linked_ef_refs).count();
    for ef_ref in linked_ef_refs.union(&orphan_ef_refs) {
        edit.delete(*ef_ref);
    }
    for fs_ref in &spec_refs {
        edit.delete(*fs_ref);
    }
    for aux_ref in &aux_refs {
        edit.delete(*aux_ref);
    }

    spec_refs.len() + inline_removed + extra_orphan_efs
}

fn collect_nested_af_names(
    file: &File,
    dict: &Dict,
    place: &str,
    inspect_entry: &mut dyn FnMut(&Object, String),
    depth: usize,
) {
    if depth > 48 {
        return;
    }
    for (key, val) in dict.iter() {
        if *key == "AF" {
            for (idx, item) in read::array(file, dict, "AF").iter().enumerate() {
                inspect_entry(item, format!("{place}_af_{}", idx + 1));
            }
            continue;
        }
        match val {
            Object::Dict(sub) => {
                collect_nested_af_names(file, sub, place, inspect_entry, depth + 1);
            }
            Object::Array(items) => {
                for item in items.iter() {
                    if let Object::Dict(sub) = item {
                        collect_nested_af_names(file, sub, place, inspect_entry, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_attachment_names_impl(file: &File) -> Vec<String> {
    fn record_label(uninspected: &mut Vec<String>, label: String) {
        let display = if label.trim().is_empty() {
            "<unnamed attachment>".to_owned()
        } else {
            label
        };
        if !uninspected.contains(&display) {
            uninspected.push(display);
        }
    }

    let mut uninspected: Vec<String> = Vec::new();
    let mut seen_refs: HashSet<u32> = HashSet::new();

    let mut inspect_entry = |obj: &Object, fallback_label: String| {
        if let Some(id) = obj.as_reference()
            && !seen_refs.insert(id.number)
        {
            return;
        }
        match FileSpec::read(file, obj) {
            None => record_label(&mut uninspected, fallback_label),
            Some(spec) => {
                let label = if !spec.name.is_empty() {
                    spec.name.clone()
                } else {
                    fallback_label
                };
                record_label(&mut uninspected, label);
            }
        }
    };

    // 1. `/Names /EmbeddedFiles`
    if let Object::Dict(names) = file.get(&file.root(), "Names") {
        let ef_tree = file.get(&names, "EmbeddedFiles");
        for (tree_name, val) in read_name_tree(file, &ef_tree) {
            inspect_entry(&val, tree_name.to_text());
        }
    }

    // 2. `/Catalog /AF` (and any inline nested `/AF` under catalog)
    collect_nested_af_names(file, &file.root(), "catalog", &mut inspect_entry, 0);

    // 3. Per-page `/AF` and `/FileAttachment` annotations
    for page_index in 0..file.page_count() {
        let Ok(page) = file.page(page_index) else {
            continue;
        };
        for (idx, item) in read::array(file, page.dict(), "AF").iter().enumerate() {
            inspect_entry(item, format!("page_{}_af_{}", page_index + 1, idx + 1));
        }
        for item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&item);
            let Some(adict) = resolved.as_dict() else {
                continue;
            };
            if read::name(file, adict, "Subtype").as_deref() != Some("FileAttachment") {
                continue;
            }
            let fallback_name = read::text(file, adict, "Contents")
                .or_else(|| read::text(file, adict, "NM"))
                .unwrap_or_else(|| format!("page_{}_file_attachment", page_index + 1));
            match adict.get("FS") {
                Some(fs_obj) => inspect_entry(fs_obj, fallback_name),
                None => inspect_entry(&Object::Null, fallback_name),
            }
        }
    }

    // 4. Any other indirect object carrying `/AF` (including nested inline dicts).
    for id in file.object_ids() {
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        collect_nested_af_names(
            file,
            dict,
            &format!("object_{}", id.number),
            &mut inspect_entry,
            0,
        );
    }

    uninspected
}

// =========================================================================
// Text extraction and verification helpers
// =========================================================================

fn extract_page_text(
    file: &File,
    loader: &Loader,
    page: &Page,
    out: &mut String,
) -> Result<(), ProtectError> {
    let resources = read::page_resources(file, page);
    let bytes = read::page_content(file, page)?;
    let mut visited_forms = HashSet::new();
    extract_stream_text(file, loader, &bytes, &resources, &mut visited_forms, 0, out);
    Ok(())
}

fn extract_stream_text(
    file: &File,
    loader: &Loader,
    bytes: &[u8],
    resources: &Arc<Dict>,
    visited_forms: &mut HashSet<u32>,
    depth: usize,
    out: &mut String,
) {
    if depth > 16 {
        return;
    }
    let mut current_font = None;
    let fonts = read::dict(file, resources, "Font");
    let xobjects = read::dict(file, resources, "XObject");
    let props_res = read::dict(file, resources, "Properties");
    let patterns = read::dict(file, resources, "Pattern");
    let extgstates = read::dict(file, resources, "ExtGState");

    for op in OperationParser::new(bytes, file.limits().max_depth) {
        match op {
            Operation::Font { name, .. } => {
                if let Some(font_obj) = fonts.get_bytes(name.as_bytes()) {
                    current_font = loader.font(font_obj).ok();
                    // Also inspect Type 3 /CharProcs streams if this font is a Type 3 font.
                    if let Object::Dict(font_dict) = file.resolve(font_obj)
                        && read::name(file, &font_dict, "Subtype").as_deref() == Some("Type3")
                        && let Object::Dict(procs) = file.get(&font_dict, "CharProcs")
                    {
                        let font_res = match file.get(&font_dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(resources),
                        };
                        for (_, proc_val) in procs.iter() {
                            let ok = proc_val
                                .as_reference()
                                .is_none_or(|id| visited_forms.insert(id.number));
                            if ok && let Object::Stream(stream) = file.resolve(proc_val) {
                                let decoded = file.stream_bytes(&stream).data;
                                extract_stream_text(
                                    file,
                                    loader,
                                    &decoded,
                                    &font_res,
                                    visited_forms,
                                    depth + 1,
                                    out,
                                );
                            }
                        }
                    }
                }
            }
            Operation::ShowText(s)
            | Operation::NextLineShow(s)
            | Operation::NextLineShowSpaced { text: s, .. } => {
                decode_text_into(current_font.as_deref(), s.as_bytes(), out);
            }
            Operation::ShowAdjusted(items) => {
                for item in items.iter() {
                    if let TextItem::Text(s) = item {
                        decode_text_into(current_font.as_deref(), s.as_bytes(), out);
                    }
                }
            }
            Operation::BeginMarked {
                properties: Some(Properties::Inline(dict)),
                ..
            } => {
                for key in ["ActualText", "Alt", "E"] {
                    if let Some(t) = read::text(file, &dict, key) {
                        out.push(' ');
                        out.push_str(&t);
                    }
                }
            }
            Operation::BeginMarked {
                properties: Some(Properties::Named(name)),
                ..
            } => {
                if let Some(prop_obj) = props_res.get_bytes(name.as_bytes())
                    && let Some(dict) = file.resolve(prop_obj).as_dict()
                {
                    for key in ["ActualText", "Alt", "E"] {
                        if let Some(t) = read::text(file, dict, key) {
                            out.push(' ');
                            out.push_str(&t);
                        }
                    }
                }
            }
            Operation::XObject(name) => {
                if let Some(obj) = xobjects.get_bytes(name.as_bytes()) {
                    let ok = obj
                        .as_reference()
                        .is_none_or(|id| visited_forms.insert(id.number));
                    if ok
                        && let Object::Stream(stream) = file.resolve(obj)
                        && read::name(file, &stream.dict, "Subtype").as_deref() == Some("Form")
                    {
                        let form_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(resources),
                        };
                        let decoded = file.stream_bytes(&stream).data;
                        extract_stream_text(
                            file,
                            loader,
                            &decoded,
                            &form_res,
                            visited_forms,
                            depth + 1,
                            out,
                        );
                    }
                }
            }
            Operation::Color {
                pattern: Some(name),
                ..
            } => {
                if let Some(obj) = patterns.get_bytes(name.as_bytes()) {
                    let ok = obj
                        .as_reference()
                        .is_none_or(|id| visited_forms.insert(id.number));
                    if ok && let Object::Stream(stream) = file.resolve(obj) {
                        let pat_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(resources),
                        };
                        let decoded = file.stream_bytes(&stream).data;
                        extract_stream_text(
                            file,
                            loader,
                            &decoded,
                            &pat_res,
                            visited_forms,
                            depth + 1,
                            out,
                        );
                    }
                }
            }
            Operation::ExtGState(name) => {
                if let Some(obj) = extgstates.get_bytes(name.as_bytes())
                    && let Object::Dict(gs) = file.resolve(obj)
                    && let Object::Dict(smask) = file.get(&gs, "SMask")
                    && let Some(g_obj) = smask.get("G")
                {
                    let ok = g_obj
                        .as_reference()
                        .is_none_or(|id| visited_forms.insert(id.number));
                    if ok && let Object::Stream(stream) = file.resolve(g_obj) {
                        let g_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(resources),
                        };
                        let decoded = file.stream_bytes(&stream).data;
                        extract_stream_text(
                            file,
                            loader,
                            &decoded,
                            &g_res,
                            visited_forms,
                            depth + 1,
                            out,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn decode_text_into(font: Option<&PdfFont>, bytes: &[u8], out: &mut String) {
    match font {
        Some(font) => {
            for code in font.decode(bytes) {
                if code.code == 0xAD && code.len == 1 && code.text.as_str() == "-" {
                    out.push('\u{00AD}');
                } else {
                    out.push_str(code.text.as_str());
                }
            }
        }
        None => {
            out.push_str(&decode_pdf_doc(bytes));
        }
    }
}

fn check_outline_nodes(
    file: &File,
    parent: &Dict,
    seen: &mut HashSet<u32>,
    check: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    fn walk_outline_obj(
        file: &File,
        obj: &Object,
        seen: &mut HashSet<u32>,
        depth: usize,
        check: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
    ) -> Result<(), ProtectError> {
        if depth >= MAX_STRUCT_DEPTH {
            return Ok(());
        }
        let dict = if let Some(id) = obj.as_reference() {
            if !seen.insert(id.number) {
                return Ok(());
            }
            let resolved = file.object(id);
            let Some(d) = resolved.as_dict().cloned() else {
                return Ok(());
            };
            d
        } else if let Some(d) = obj.as_dict() {
            d.clone()
        } else {
            return Ok(());
        };
        if let Some(title) = read::text(file, &dict, "Title") {
            check("outline title", &title)?;
        }
        if let Some(first) = dict.get("First") {
            walk_outline_obj(file, first, seen, depth + 1, check)?;
        }
        if let Some(next) = dict.get("Next") {
            walk_outline_obj(file, next, seen, depth + 1, check)?;
        }
        Ok(())
    }

    if let Some(title) = read::text(file, parent, "Title") {
        check("outline title", &title)?;
    }
    if let Some(first) = parent.get("First") {
        walk_outline_obj(file, first, seen, 0, check)?;
    }
    Ok(())
}

fn check_struct_node(
    file: &File,
    dict: &Dict,
    seen: &mut HashSet<u32>,
    depth: usize,
    check: &dyn Fn(&str, &str) -> Result<(), ProtectError>,
) -> Result<(), ProtectError> {
    if depth >= MAX_STRUCT_DEPTH {
        return Ok(());
    }
    if let Some(s_name) = file.get(dict, "S").as_name() {
        let tag = decode_name_text(s_name);
        if !is_standard_struct_type(&tag) {
            check(&format!("structure /S /{tag}"), &tag)?;
        }
    }
    for key in ["ActualText", "Alt", "E", "T"] {
        if let Some(text) = read::text(file, dict, key) {
            check(&format!("structure /{key}"), &text)?;
        }
    }
    let kids = match file.get(dict, "K") {
        Object::Array(items) => Vec::clone(&items),
        other => vec![other],
    };
    for kid in kids {
        if let Some(id) = kid.as_reference() {
            if !seen.insert(id.number) {
                continue;
            }
            if let Object::Dict(child) = file.object(id) {
                check_struct_node(file, &child, seen, depth + 1, check)?;
            }
        } else if let Some(child) = kid.as_dict() {
            check_struct_node(file, child, seen, depth + 1, check)?;
        }
    }
    Ok(())
}

fn contains_any_term(text: &str, terms: &[String]) -> bool {
    let folded = fold_for_search(text);
    let hay = folded.as_str();
    terms.iter().any(|term| {
        let needle = fold_for_search(term);
        let needle = needle.as_str().trim();
        !needle.is_empty() && hay.contains(needle)
    })
}

/// Extracts human-readable text values from an XMP or XML stream while ignoring XML tag names,
/// namespace declarations, and technical date/identifier elements.
fn extract_xmp_text_values(xml: &str) -> String {
    fn is_ignored_local_name(name: &str) -> bool {
        let local = name.rsplit(':').next().unwrap_or(name);
        matches!(
            local,
            "CreateDate"
                | "ModifyDate"
                | "MetadataDate"
                | "DocumentID"
                | "InstanceID"
                | "OriginalDocumentID"
        )
    }

    fn unescape_xml(s: &str) -> String {
        s.replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
    }

    let bytes = xml.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::new();
    let mut skip_depth = 0_usize;

    while i < len {
        if bytes[i] == b'<' {
            if xml[i..].starts_with("<!--") {
                i = xml[i + 4..].find("-->").map_or(len, |pos| i + 4 + pos + 3);
                continue;
            }
            if xml[i..].starts_with("<?") {
                i = xml[i + 2..].find("?>").map_or(len, |pos| i + 2 + pos + 2);
                continue;
            }
            if xml[i..].starts_with("<![CDATA[") {
                let start = i + 9;
                let end = xml[start..].find("]]>").map_or(len, |pos| start + pos);
                if skip_depth == 0 {
                    let chunk = xml[start..end].trim();
                    if !chunk.is_empty() {
                        if !out.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(chunk);
                    }
                }
                i = (end + 3).min(len);
                continue;
            }
            let Some(rel_gt) = xml[i + 1..].find('>') else {
                break;
            };
            let tag_inner = xml[i + 1..i + 1 + rel_gt].trim();
            i = i + 1 + rel_gt + 1;

            if let Some(closing) = tag_inner.strip_prefix('/') {
                let name = closing.split_whitespace().next().unwrap_or("");
                if is_ignored_local_name(name) {
                    skip_depth = skip_depth.saturating_sub(1);
                }
                continue;
            }
            let self_closing = tag_inner.ends_with('/');
            let body = tag_inner.strip_suffix('/').unwrap_or(tag_inner).trim();
            let mut parts = body.splitn(2, char::is_whitespace);
            let tag_name = parts.next().unwrap_or("");
            let attrs = parts.next().unwrap_or("").trim();
            if !self_closing && is_ignored_local_name(tag_name) {
                skip_depth += 1;
            }
            // Extract non-technical attribute values (e.g., `pdf:Keywords="..."` on rdf:Description).
            if skip_depth == 0 && !attrs.is_empty() {
                let mut rest = attrs;
                while let Some(eq) = rest.find('=') {
                    let attr_name = rest[..eq].trim();
                    let after_eq = rest[eq + 1..].trim_start();
                    let Some(quote) = after_eq.chars().next().filter(|&c| c == '"' || c == '\'')
                    else {
                        break;
                    };
                    let val_rest = &after_eq[1..];
                    let Some(end_q) = val_rest.find(quote) else {
                        break;
                    };
                    let val = &val_rest[..end_q];
                    rest = val_rest[end_q + 1..].trim_start();
                    let ignore_attr = attr_name == "xmlns"
                        || attr_name.starts_with("xmlns:")
                        || matches!(
                            attr_name,
                            "rdf:about" | "rdf:parseType" | "rdf:resource" | "xml:lang"
                        )
                        || is_ignored_local_name(attr_name);
                    if !ignore_attr {
                        let decoded = unescape_xml(val);
                        let trimmed = decoded.trim();
                        if !trimmed.is_empty() {
                            if !out.is_empty() {
                                out.push(' ');
                            }
                            out.push_str(trimmed);
                        }
                    }
                }
            }
        } else {
            let next_lt = xml[i..].find('<').map_or(len, |pos| i + pos);
            if skip_depth == 0 {
                let decoded = unescape_xml(&xml[i..next_lt]);
                let trimmed = decoded.trim();
                if !trimmed.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(trimmed);
                }
            }
            i = next_lt;
        }
    }
    out
}

fn record_replaced_image_refs(
    replaced: &mut HashSet<ObjRef>,
    listed: Option<&Object>,
    stream_dict: &Dict,
) {
    if let Some(id) = listed.and_then(Object::as_reference) {
        replaced.insert(id);
    }
    for key in ["SMask", "Mask"] {
        if let Some(mask_id) = stream_dict.get(key).and_then(Object::as_reference) {
            replaced.insert(mask_id);
        }
    }
}

/// Collects resource `ObjRef`s (images, their masks, Form `XObjects`, and named `/Properties`)
/// actually drawn by redacted pages and by unredacted pages, along with the unredacted page
/// indices referencing each resource.
fn collect_drawn_resource_refs(
    file: &File,
    redacted_pages: &BTreeMap<usize, Vec<&RedactionArea>>,
) -> (
    HashSet<ObjRef>,
    HashSet<ObjRef>,
    HashMap<ObjRef, Vec<usize>>,
) {
    let mut on_redacted = HashSet::new();
    let mut on_unredacted = HashSet::new();
    let mut unredacted_pages_by_ref: HashMap<ObjRef, Vec<usize>> = HashMap::new();
    for page_index in 0..file.page_count() {
        let Ok(page) = file.page(page_index) else {
            continue;
        };
        let is_redacted = redacted_pages.contains_key(&page_index);
        let mut page_refs = HashSet::new();
        let resources = read::page_resources(file, &page);
        let mut visited_streams = HashSet::new();
        if let Ok(bytes) = read::page_content(file, &page) {
            collect_stream_drawn_refs(
                file,
                &bytes,
                &resources,
                &mut visited_streams,
                0,
                &mut page_refs,
            );
        }
        // Also inspect annotation appearances on the page.
        for item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&item);
            let Some(annot) = resolved.as_dict() else {
                continue;
            };
            let Object::Dict(ap) = file.get(annot, "AP") else {
                continue;
            };
            for (_, ap_val) in ap.iter() {
                match file.resolve(ap_val) {
                    Object::Stream(stream) => {
                        if let Some(id) = ap_val.as_reference() {
                            page_refs.insert(id);
                        }
                        let ap_res = match file.get(&stream.dict, "Resources") {
                            Object::Dict(d) => d,
                            _ => Arc::clone(&resources),
                        };
                        let data = file.stream_bytes(&stream).data;
                        collect_stream_drawn_refs(
                            file,
                            &data,
                            &ap_res,
                            &mut visited_streams,
                            1,
                            &mut page_refs,
                        );
                    }
                    Object::Dict(states) => {
                        for (_, st_val) in states.iter() {
                            if let Object::Stream(stream) = file.resolve(st_val) {
                                if let Some(id) = st_val.as_reference() {
                                    page_refs.insert(id);
                                }
                                let ap_res = match file.get(&stream.dict, "Resources") {
                                    Object::Dict(d) => d,
                                    _ => Arc::clone(&resources),
                                };
                                let data = file.stream_bytes(&stream).data;
                                collect_stream_drawn_refs(
                                    file,
                                    &data,
                                    &ap_res,
                                    &mut visited_streams,
                                    1,
                                    &mut page_refs,
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if is_redacted {
            on_redacted.extend(page_refs);
        } else {
            for id in page_refs {
                on_unredacted.insert(id);
                unredacted_pages_by_ref
                    .entry(id)
                    .or_default()
                    .push(page_index);
            }
        }
    }
    (on_redacted, on_unredacted, unredacted_pages_by_ref)
}

fn collect_stream_drawn_refs(
    file: &File,
    bytes: &[u8],
    resources: &Arc<Dict>,
    visited_streams: &mut HashSet<u32>,
    depth: usize,
    out: &mut HashSet<ObjRef>,
) {
    if depth > 24 {
        return;
    }
    let xobjects = read::dict(file, resources, "XObject");
    let props = read::dict(file, resources, "Properties");
    let extgstates = read::dict(file, resources, "ExtGState");
    let patterns = read::dict(file, resources, "Pattern");
    let fonts = read::dict(file, resources, "Font");

    for op in OperationParser::new(bytes, file.limits().max_depth) {
        match op {
            Operation::Font { name, .. } => {
                if let Some(obj) = fonts.get_bytes(name.as_bytes())
                    && let Some(id) = obj.as_reference()
                {
                    out.insert(id);
                }
            }
            Operation::XObject(name) => {
                if let Some(obj) = xobjects.get_bytes(name.as_bytes()) {
                    if let Some(id) = obj.as_reference() {
                        out.insert(id);
                    }
                    if let Object::Stream(stream) = file.resolve(obj) {
                        let subtype = read::name(file, &stream.dict, "Subtype");
                        if subtype.as_deref() == Some("Image") {
                            for key in ["SMask", "Mask"] {
                                if let Some(mask_id) =
                                    stream.dict.get(key).and_then(Object::as_reference)
                                {
                                    out.insert(mask_id);
                                }
                            }
                        } else if subtype.as_deref() == Some("Form") {
                            let proceed = obj
                                .as_reference()
                                .is_none_or(|id| visited_streams.insert(id.number));
                            if proceed {
                                let form_res = match file.get(&stream.dict, "Resources") {
                                    Object::Dict(d) => d,
                                    _ => Arc::clone(resources),
                                };
                                let data = file.stream_bytes(&stream).data;
                                collect_stream_drawn_refs(
                                    file,
                                    &data,
                                    &form_res,
                                    visited_streams,
                                    depth + 1,
                                    out,
                                );
                            }
                        }
                    }
                }
            }
            Operation::BeginMarked {
                properties: Some(Properties::Named(name)),
                ..
            } => {
                if let Some(obj) = props.get_bytes(name.as_bytes())
                    && let Some(id) = obj.as_reference()
                {
                    out.insert(id);
                }
            }
            Operation::ExtGState(name) => {
                if let Some(obj) = extgstates.get_bytes(name.as_bytes()) {
                    if let Some(id) = obj.as_reference() {
                        out.insert(id);
                    }
                    if let Object::Dict(gs) = file.resolve(obj)
                        && let Object::Dict(smask) = file.get(&gs, "SMask")
                        && let Some(g_obj) = smask.get("G")
                        && let Object::Stream(stream) = file.resolve(g_obj)
                    {
                        if let Some(id) = g_obj.as_reference() {
                            out.insert(id);
                        }
                        let proceed = g_obj
                            .as_reference()
                            .is_none_or(|id| visited_streams.insert(id.number));
                        if proceed {
                            let g_res = match file.get(&stream.dict, "Resources") {
                                Object::Dict(d) => d,
                                _ => Arc::clone(resources),
                            };
                            let data = file.stream_bytes(&stream).data;
                            collect_stream_drawn_refs(
                                file,
                                &data,
                                &g_res,
                                visited_streams,
                                depth + 1,
                                out,
                            );
                        }
                    }
                }
            }
            Operation::Color {
                pattern: Some(name),
                ..
            } => {
                if let Some(obj) = patterns.get_bytes(name.as_bytes()) {
                    if let Some(id) = obj.as_reference() {
                        out.insert(id);
                    }
                    if let Object::Stream(stream) = file.resolve(obj) {
                        let proceed = obj
                            .as_reference()
                            .is_none_or(|id| visited_streams.insert(id.number));
                        if proceed {
                            let pat_res = match file.get(&stream.dict, "Resources") {
                                Object::Dict(d) => d,
                                _ => Arc::clone(resources),
                            };
                            let data = file.stream_bytes(&stream).data;
                            collect_stream_drawn_refs(
                                file,
                                &data,
                                &pat_res,
                                visited_streams,
                                depth + 1,
                                out,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Removes references to `purgeable` objects from shared indirect `/Resources` dictionaries,
/// inherited `/Pages /Resources`, page `/Resources`, and Form `XObject` `/Resources`, then deletes
/// each object in `purgeable` so `Garbage::Compact` physically purges its stream bytes.
fn purge_unused_resource_refs(edit: &mut Edit, purgeable: &HashSet<ObjRef>) {
    fn filter_subdict(dict: &Dict, purgeable: &HashSet<ObjRef>) -> Option<Dict> {
        let mut changed = false;
        let mut out = Dict::new();
        for (k, v) in dict.iter() {
            if v.as_reference().is_some_and(|id| purgeable.contains(&id)) {
                changed = true;
            } else {
                out.insert(k.clone(), v.clone());
            }
        }
        changed.then_some(out)
    }

    fn clean_resources_dict(
        edit: &mut Edit,
        snap: &File,
        res_dict: &Dict,
        purgeable: &HashSet<ObjRef>,
        seen_subdicts: &mut HashSet<u32>,
    ) -> Option<Dict> {
        let mut changed = false;
        let mut updated = res_dict.clone();
        for category in ["XObject", "Properties", "Pattern", "ExtGState", "Font"] {
            let Some(entry) = res_dict.get(category) else {
                continue;
            };
            if let Some(sub_id) = entry.as_reference() {
                if seen_subdicts.insert(sub_id.number)
                    && let Object::Dict(sub) = snap.object(sub_id)
                    && let Some(filtered) = filter_subdict(&sub, purgeable)
                {
                    edit.set(sub_id, filtered);
                }
            } else if let Some(sub) = entry.as_dict()
                && let Some(filtered) = filter_subdict(sub, purgeable)
            {
                updated.set(category, filtered);
                changed = true;
            }
        }
        changed.then_some(updated)
    }

    let snap = edit.file().clone();
    let mut seen_res_dicts: HashSet<u32> = HashSet::new();
    let mut seen_subdicts: HashSet<u32> = HashSet::new();

    // 1. Walk the entire `/Pages` tree (both intermediate `/Pages` nodes with inherited
    // `/Resources` and leaf `/Page` nodes).
    if let Some(pages_root) = snap.root().get("Pages").and_then(Object::as_reference) {
        let mut visited_nodes = HashSet::new();
        let mut stack = vec![pages_root];
        while let Some(node_id) = stack.pop() {
            if !visited_nodes.insert(node_id.number) {
                continue;
            }
            let Object::Dict(node_dict) = snap.object(node_id) else {
                continue;
            };
            if let Some(res_entry) = node_dict.get("Resources") {
                if let Some(res_id) = res_entry.as_reference() {
                    if seen_res_dicts.insert(res_id.number)
                        && let Object::Dict(res_dict) = snap.object(res_id)
                        && let Some(updated_res) = clean_resources_dict(
                            edit,
                            &snap,
                            &res_dict,
                            purgeable,
                            &mut seen_subdicts,
                        )
                    {
                        edit.set(res_id, updated_res);
                    }
                } else if let Some(res_dict) = res_entry.as_dict()
                    && let Some(updated_res) =
                        clean_resources_dict(edit, &snap, res_dict, purgeable, &mut seen_subdicts)
                {
                    let mut updated_node = Dict::clone(&node_dict);
                    updated_node.set("Resources", updated_res);
                    edit.set(node_id, updated_node);
                }
            }
            for kid in read::array(&snap, &node_dict, "Kids") {
                if let Some(kid_id) = kid.as_reference() {
                    stack.push(kid_id);
                }
            }
        }
    }

    // 2. Also clean `/Resources` on any surviving indirect Form/Pattern streams.
    for id in reachable_object_ids(&snap) {
        if purgeable.contains(&id) {
            continue;
        }
        if let Object::Stream(stream) = snap.object(id)
            && let Some(res_entry) = stream.dict.get("Resources")
        {
            if let Some(res_id) = res_entry.as_reference() {
                if seen_res_dicts.insert(res_id.number)
                    && let Object::Dict(res_dict) = snap.object(res_id)
                    && let Some(updated_res) =
                        clean_resources_dict(edit, &snap, &res_dict, purgeable, &mut seen_subdicts)
                {
                    edit.set(res_id, updated_res);
                }
            } else if let Some(res_dict) = res_entry.as_dict()
                && let Some(updated_res) =
                    clean_resources_dict(edit, &snap, res_dict, purgeable, &mut seen_subdicts)
            {
                let mut updated_stream = Stream::clone(&stream);
                updated_stream.dict.set("Resources", updated_res);
                edit.set(id, updated_stream);
            }
        }
    }

    // 3. Delete the unreferenced indirect objects so they cannot survive compaction.
    for &id in purgeable {
        edit.delete(id);
    }
}

fn choice_opt_texts(file: &File, dict: &Dict) -> Vec<String> {
    let mut texts = Vec::new();
    for item in read::array(file, dict, "Opt") {
        match file.resolve(&item) {
            Object::String(s) => texts.push(s.to_text()),
            Object::Array(pair) => {
                for elem in pair.iter() {
                    if let Some(s) = file.resolve(elem).as_string() {
                        texts.push(s.to_text());
                    }
                }
            }
            _ => {}
        }
    }
    texts
}

fn scrub_choice_opt(file: &File, dict: &Dict, terms: &[String]) -> Option<Vec<Object>> {
    if !dict.contains_key("Opt") {
        return None;
    }
    let items = read::array(file, dict, "Opt");
    let mut changed = false;
    let mut kept = Vec::with_capacity(items.len());
    for item in items {
        let hit = match file.resolve(&item) {
            Object::String(s) => contains_any_term(&s.to_text(), terms),
            Object::Array(pair) => pair.iter().any(|elem| {
                file.resolve(elem)
                    .as_string()
                    .is_some_and(|s| contains_any_term(&s.to_text(), terms))
            }),
            _ => false,
        };
        if hit {
            changed = true;
        } else {
            kept.push(item);
        }
    }
    changed.then_some(kept)
}

fn extract_js_action_text(file: &File, obj: &Object) -> Option<String> {
    let resolved = file.resolve(obj);
    let dict = resolved.as_dict()?;
    if read::name(file, dict, "S").as_deref() != Some("JavaScript") {
        return None;
    }
    match file.get(dict, "JS") {
        Object::String(s) => Some(s.to_text()),
        Object::Stream(stream) => {
            let data = file.stream_bytes(&stream).data;
            Some(String::from_utf8_lossy(&data).into_owned())
        }
        _ => None,
    }
}

fn collect_name_tree_pairs(file: &File, node: &Dict) -> Vec<(String, Object)> {
    let mut out = Vec::new();
    let mut stack = vec![node.clone()];
    let mut visited = HashSet::new();
    let mut steps = 0_usize;
    while let Some(cur) = stack.pop() {
        steps += 1;
        if steps > 4096 {
            break;
        }
        let names = read::array(file, &cur, "Names");
        for pair in names.as_chunks::<2>().0 {
            if let Some(key) = file.resolve(&pair[0]).as_string() {
                out.push((key.to_text(), pair[1].clone()));
            }
        }
        for kid in read::array(file, &cur, "Kids") {
            let ok = kid
                .as_reference()
                .is_none_or(|id| visited.insert(id.number));
            if ok && let Some(kid_dict) = file.resolve(&kid).as_dict() {
                stack.push(kid_dict.clone());
            }
        }
    }
    out
}

fn collect_document_javascript(file: &File) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let root = file.root();
    if let Some(oa) = root.get("OpenAction")
        && let Some(js) = extract_js_action_text(file, oa)
    {
        found.push(("/OpenAction JavaScript".to_owned(), js));
    }
    if let Object::Dict(names) = file.get(&root, "Names")
        && let Object::Dict(js_tree) = file.get(&names, "JavaScript")
    {
        for (name, action) in collect_name_tree_pairs(file, &js_tree) {
            if let Some(js) = extract_js_action_text(file, &action) {
                found.push((format!("/Names /JavaScript {name}"), js));
            }
        }
    }
    found
}

fn scrub_javascript_entries(edit: &mut Edit, terms: &[String]) -> usize {
    let mut count = 0;
    let snap = edit.file().clone();
    let root = snap.root();

    // 1. Catalog `/OpenAction` JavaScript.
    if let Some(oa) = root.get("OpenAction")
        && let Some(js) = extract_js_action_text(&snap, oa)
        && contains_any_term(&js, terms)
    {
        if let Some(oa_ref) = oa.as_reference() {
            if let Object::Dict(d) = snap.object(oa_ref)
                && let Some(js_ref) = d.get("JS").and_then(Object::as_reference)
            {
                edit.delete(js_ref);
            }
            edit.delete(oa_ref);
        }
        edit.update_root(|r| {
            r.remove("OpenAction");
        });
        count += 1;
    }

    // 2. `/Names /JavaScript` name tree.
    let snap = edit.file().clone();
    let root = snap.root();
    if let Object::Dict(names) = snap.get(&root, "Names")
        && let Object::Dict(js_tree) = snap.get(&names, "JavaScript")
    {
        let pairs = collect_name_tree_pairs(&snap, &js_tree);
        let mut kept: Vec<Object> = Vec::new();
        let mut removed_any = false;
        for (name, action) in pairs {
            let name_hit = contains_any_term(&name, terms);
            let js_hit = extract_js_action_text(&snap, &action)
                .is_some_and(|js| contains_any_term(&js, terms));
            if name_hit || js_hit {
                removed_any = true;
                count += 1;
                if let Some(act_ref) = action.as_reference() {
                    if let Object::Dict(d) = snap.object(act_ref)
                        && let Some(js_ref) = d.get("JS").and_then(Object::as_reference)
                    {
                        edit.delete(js_ref);
                    }
                    edit.delete(act_ref);
                }
            } else {
                kept.push(Object::from(PdfString::from_text(&name)));
                kept.push(action);
            }
        }
        if removed_any {
            if let Some(js_tree_ref) = names.get("JavaScript").and_then(Object::as_reference) {
                edit.delete(js_tree_ref);
            }
            let mut updated_names = Dict::clone(&names);
            if kept.is_empty() {
                updated_names.remove("JavaScript");
            } else {
                let mut new_tree = Dict::new();
                new_tree.set("Names", kept);
                let tree_ref = edit.add(new_tree);
                updated_names.set("JavaScript", tree_ref);
            }
            match root.get("Names").and_then(Object::as_reference) {
                Some(names_ref) => edit.set(names_ref, updated_names),
                None => edit.update_root(|r| {
                    if updated_names.is_empty() {
                        r.remove("Names");
                    } else {
                        r.set("Names", updated_names);
                    }
                }),
            }
        }
    }
    count
}

fn redact_annot_quads(file: &File, dict: &Dict, to_page: Matrix) -> Vec<Quad> {
    let nums = read::numbers(file, dict, "QuadPoints");
    if nums.len() >= 8 {
        let mut quads = Vec::with_capacity(nums.len() / 8);
        for chunk in nums.as_chunks::<8>().0 {
            let quad = Quad {
                ul: Point::new(chunk[0], chunk[1]),
                ur: Point::new(chunk[2], chunk[3]),
                ll: Point::new(chunk[4], chunk[5]),
                lr: Point::new(chunk[6], chunk[7]),
            };
            quads.push(to_page.transform_quad(quad));
        }
        return quads;
    }
    match read::rect(file, dict, "Rect") {
        Some(pdf_rect) => vec![to_page.transform_quad(Quad::from_rect(pdf_rect))],
        None => Vec::new(),
    }
}

fn redact_annot_overlay(file: &File, dict: &Dict) -> Option<RedactOverlay> {
    let ic = read::numbers(file, dict, "IC");
    let text = read::text(file, dict, "OverlayText").filter(|s| !s.is_empty());
    let repeat = file.get(dict, "Repeat").as_bool() == Some(true);
    let has_da = dict.contains_key("DA");
    let has_q = dict.contains_key("Q");
    if ic.is_empty() && text.is_none() && !repeat && !has_da && !has_q {
        return None;
    }
    let fill_color = match ic.as_slice() {
        [g] => [*g, *g, *g],
        [r, g, b, ..] => [*r, *g, *b],
        _ => [0.0, 0.0, 0.0],
    };
    let (da_size, da_color) = read::text(file, dict, "DA")
        .map(|da| parse_redact_da(&da))
        .unwrap_or((None, None));
    let luminance = 0.299 * fill_color[0] + 0.587 * fill_color[1] + 0.114 * fill_color[2];
    let default_text_color = if luminance > 0.5 {
        [0.0, 0.0, 0.0]
    } else {
        [1.0, 1.0, 1.0]
    };
    let align = crate::interactive::TextAlign::from_quadding(&file.get(dict, "Q"));
    Some(RedactOverlay {
        fill_color,
        text,
        text_color: da_color.unwrap_or(default_text_color),
        font_size: da_size,
        border_color: None,
        align,
        repeat,
    })
}

fn parse_redact_da(da: &str) -> (Option<f32>, Option<[f32; 3]>) {
    let mut font_size = None;
    let mut color = None;
    let mut nums: Vec<f32> = Vec::new();
    for token in da.split_whitespace() {
        if let Ok(v) = token.parse::<f32>() {
            if v.is_finite() {
                nums.push(v);
            }
            continue;
        }
        match token {
            "Tf" => {
                if let Some(&sz) = nums.last()
                    && sz > 0.0
                {
                    font_size = Some(sz);
                }
                nums.clear();
            }
            "g" | "G" => {
                if let Some(&g) = nums.last() {
                    let v = g.clamp(0.0, 1.0);
                    color = Some([v, v, v]);
                }
                nums.clear();
            }
            "rg" | "RG" => {
                if nums.len() >= 3 {
                    let n = nums.len();
                    color = Some([
                        nums[n - 3].clamp(0.0, 1.0),
                        nums[n - 2].clamp(0.0, 1.0),
                        nums[n - 1].clamp(0.0, 1.0),
                    ]);
                }
                nums.clear();
            }
            "k" | "K" => {
                if nums.len() >= 4 {
                    let n = nums.len();
                    let c = nums[n - 4].clamp(0.0, 1.0);
                    let m = nums[n - 3].clamp(0.0, 1.0);
                    let y = nums[n - 2].clamp(0.0, 1.0);
                    let k = nums[n - 1].clamp(0.0, 1.0);
                    color = Some([
                        (1.0 - c) * (1.0 - k),
                        (1.0 - m) * (1.0 - k),
                        (1.0 - y) * (1.0 - k),
                    ]);
                }
                nums.clear();
            }
            _ => nums.clear(),
        }
    }
    (font_size, color)
}

fn aligned_overlay_x(bounds: Rect, text_w: f32, align: crate::interactive::TextAlign) -> f32 {
    let pad = 2.0_f32.min(bounds.width() * 0.1);
    match align {
        crate::interactive::TextAlign::Left | crate::interactive::TextAlign::Justify => {
            bounds.x0 + pad
        }
        crate::interactive::TextAlign::Center => {
            bounds.x0 + ((bounds.width() - text_w) * 0.5).max(0.0)
        }
        crate::interactive::TextAlign::Right => (bounds.x1 - text_w - pad).max(bounds.x0),
    }
}

/// Tests whether an axis-aligned rectangle overlaps a convex quadrilateral.
fn rect_intersects_quad(rect: Rect, quad: Quad) -> bool {
    let q_bounds = quad.bounds();
    if rect.intersect(q_bounds).is_empty() {
        return false;
    }
    // Check if any corner or center of rect is in quad, or any corner of quad is in rect.
    let rect_pts = [
        Point::new(rect.x0, rect.y0),
        Point::new(rect.x1, rect.y0),
        Point::new(rect.x1, rect.y1),
        Point::new(rect.x0, rect.y1),
        Point::new((rect.x0 + rect.x1) * 0.5, (rect.y0 + rect.y1) * 0.5),
    ];
    if rect_pts.iter().any(|&p| quad.contains(p)) {
        return true;
    }
    let quad_pts = [quad.ul, quad.ur, quad.lr, quad.ll];
    if quad_pts.iter().any(|&p| rect.contains(p)) {
        return true;
    }
    // Check edge-edge intersections for diagonal quads crossing through a rect.
    let r_edges = [
        (rect_pts[0], rect_pts[1]),
        (rect_pts[1], rect_pts[2]),
        (rect_pts[2], rect_pts[3]),
        (rect_pts[3], rect_pts[0]),
    ];
    let q_edges = [
        (quad.ul, quad.ur),
        (quad.ur, quad.lr),
        (quad.lr, quad.ll),
        (quad.ll, quad.ul),
    ];
    for (a0, a1) in r_edges {
        for (b0, b1) in q_edges {
            if segments_intersect(a0, a1, b0, b1) {
                return true;
            }
        }
    }
    false
}

fn segments_intersect(a0: Point, a1: Point, b0: Point, b1: Point) -> bool {
    let orient = |p: Point, q: Point, r: Point| -> f64 {
        (f64::from(q.x) - f64::from(p.x)) * (f64::from(r.y) - f64::from(p.y))
            - (f64::from(q.y) - f64::from(p.y)) * (f64::from(r.x) - f64::from(p.x))
    };
    let o1 = orient(a0, a1, b0);
    let o2 = orient(a0, a1, b1);
    let o3 = orient(b0, b1, a0);
    let o4 = orient(b0, b1, a1);
    (o1 * o2 < 0.0) && (o3 * o4 < 0.0)
}

fn unicode_to_winansi(ch: char) -> Option<u8> {
    let code = u32::from(ch);
    match code {
        0x20..=0x7E | 0xA0..=0xFF => Some(code as u8),
        0x20AC => Some(0x80),
        0x201A => Some(0x82),
        0x0192 => Some(0x83),
        0x201E => Some(0x84),
        0x2026 => Some(0x85),
        0x2020 => Some(0x86),
        0x2021 => Some(0x87),
        0x02C6 => Some(0x88),
        0x2030 => Some(0x89),
        0x0160 => Some(0x8A),
        0x2039 => Some(0x8B),
        0x0152 => Some(0x8C),
        0x017D => Some(0x8E),
        0x2018 => Some(0x91),
        0x2019 => Some(0x92),
        0x201C => Some(0x93),
        0x201D => Some(0x94),
        0x2022 => Some(0x95),
        0x2013 => Some(0x96),
        0x2014 => Some(0x97),
        0x02DC => Some(0x98),
        0x2122 => Some(0x99),
        0x0161 => Some(0x9A),
        0x203A => Some(0x9B),
        0x0153 => Some(0x9C),
        0x017E => Some(0x9E),
        0x0178 => Some(0x9F),
        _ => None,
    }
}

fn estimate_winansi_em_width(text: &str) -> f32 {
    text.chars()
        .map(|ch| match ch {
            ' ' | 'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' => 0.28,
            'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' => 0.34,
            'm' | 'w' | 'M' | 'W' => 0.82,
            'A'..='Z' => 0.67,
            '0'..='9' => 0.56,
            _ => 0.54,
        })
        .sum()
}

fn encode_winansi_pdf_literal(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        let byte = unicode_to_winansi(ch).unwrap_or(b'?');
        match byte {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(char::from(byte));
            }
            0x20..=0x7E => out.push(char::from(byte)),
            _ => {
                let _ = write!(out, "\\{byte:03o}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use rupdf_font::FontLibrary;
    use rupdf_font::cmap::NoCMaps;

    use super::*;
    use crate::protect::testing::{open_text, page_file, page_text, stream};
    use crate::resource::LoaderOptions;

    fn test_loader(file: File) -> Loader {
        Loader::new(
            file,
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        )
    }

    #[test]
    fn redacts_glyph_by_glyph_preserving_remaining_text_position_and_verifies_absent() {
        // Page is 200x100 (MediaBox [0 0 200 100]).
        // Text "AB SECRET CD" at (10, 50) in PDF space -> y_page = 100 - 50 = 50.
        let font = "5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding/FirstChar 32/LastChar 90/Widths[278 278 355 556 556 889 667 191 333 333 389 584 278 333 278 278 556 556 556 556 556 556 556 556 556 556 278 278 584 584 584 556 1015 667 667 722 722 667 611 778 722 278 500 667 556 833 722 778 667 778 722 667 611 722 667 944 667 667 611]>>endobj";
        let content = "BT /F1 10 Tf 10 50 Td (AB SECRET CD) Tj ET";
        let file = page_file("/Resources<</Font<</F1 5 0 R>>>>", content, font);
        let loader = test_loader(file.clone());

        // "AB " ends near x = 10 + (6.67 + 6.67 + 2.78) = 26.12; "SECRET" spans ~26..66.
        let area = RedactionArea::rect(0, Rect::new(25.0, 38.0, 67.0, 55.0));
        let opts = RedactOptions {
            default_overlay: Some(RedactOverlay::black()),
            extra_terms: vec!["SECRET".into()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, report) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        assert!(report.removed_glyphs >= 6);
        let text_out = page_text(&clean, 0);
        // "SECRET" is completely gone, "AB" and "CD" remain, and a TJ adjustment keeps CD in place!
        assert!(!text_out.contains("SECRET"), "stream: {text_out}");
        assert!(text_out.contains("AB"), "stream: {text_out}");
        assert!(text_out.contains("CD"), "stream: {text_out}");
        assert!(
            text_out.contains("TJ"),
            "expected TJ adjustment: {text_out}"
        );
        // Raw source must not contain "SECRET" either (no old revisions).
        assert!(!String::from_utf8_lossy(clean.source()).contains("SECRET"));
    }

    #[test]
    fn redacting_shared_image_keeps_other_page_intact() {
        // Two pages sharing image object 6 (2x2 gray image filled with 100).
        let img = stream(
            "/Type/XObject/Subtype/Image/Width 2/Height 2/BitsPerComponent 8/ColorSpace/DeviceGray",
            "dddd",
        );
        let c1 = stream("", "q 100 0 0 100 0 0 cm /Im1 Do Q");
        let file = open_text(&format!(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Resources<</XObject<</Im1 6 0 R>>>>/Contents 5 0 R>>endobj \
             4 0 obj<</Type/Page/Parent 2 0 R/Resources<</XObject<</Im1 6 0 R>>>>/Contents 5 0 R>>endobj \
             5 0 obj{c1}endobj \
             6 0 obj{img}endobj"
        ));
        let loader = test_loader(file.clone());
        // Blank top-left quadrant of page 0 only.
        let area = RedactionArea::rect(0, Rect::new(0.0, 0.0, 50.0, 50.0));
        let opts = RedactOptions {
            default_overlay: None,
            verify_removed: false,
            ..RedactOptions::default()
        };
        let (clean, report) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        assert_eq!(report.blanked_images, 1);

        // Page 0 and Page 1 must now point to DIFFERENT image objects (original stays whole on page 1).
        let p0_res = read::page_resources(&clean, &clean.page(0).expect("p0"));
        let p1_res = read::page_resources(&clean, &clean.page(1).expect("p1"));
        let im0 = read::dict(&clean, &p0_res, "XObject")
            .iter()
            .next()
            .map(|(_, v)| v.clone())
            .expect("im0");
        let im1 = read::dict(&clean, &p1_res, "XObject")
            .iter()
            .next()
            .map(|(_, v)| v.clone())
            .expect("im1");
        assert_ne!(im0, im1);
        let Object::Stream(s0) = clean.resolve(&im0) else {
            panic!("stream 0");
        };
        let Object::Stream(s1) = clean.resolve(&im1) else {
            panic!("stream 1");
        };
        let d0 = clean.stream_bytes(&s0).data;
        let d1 = clean.stream_bytes(&s1).data;
        // Page 0 pixel (0,0) blanked to 255; page 1 still all 100 ('d').
        assert_eq!(d0[0], 255);
        assert_eq!(d1, b"dddd");
    }

    #[test]
    fn redacting_image_blanks_smask_and_explicit_stencil_mask_streams() {
        // 1. MRC-style 1x1 black foreground image with a 2x2 /SMask stream containing secret pixels.
        let smask = stream(
            "/Type/XObject/Subtype/Image/Width 2/Height 2/BitsPerComponent 8/ColorSpace/DeviceGray",
            "~~~~",
        );
        let base_smask = stream(
            "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray/SMask 7 0 R",
            "\x00",
        );
        let file1 = page_file(
            "/Resources<</XObject<</Im1 6 0 R>>>>",
            "q 100 0 0 100 0 0 cm /Im1 Do Q",
            &format!("6 0 obj{base_smask}endobj 7 0 obj{smask}endobj"),
        );
        let loader1 = test_loader(file1.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 0.0, 50.0, 50.0));
        let opts = RedactOptions {
            default_overlay: None,
            ..RedactOptions::default()
        };
        let (clean1, rep1) = redact(
            &file1,
            &loader1,
            std::slice::from_ref(&area),
            &opts,
            &CancelToken::default(),
        )
        .expect("redacts MRC SMask image");
        assert_eq!(rep1.blanked_images, 1);

        let res1 = read::page_resources(&clean1, &clean1.page(0).expect("p0"));
        let im1_obj = read::dict(&clean1, &res1, "XObject")
            .iter()
            .next()
            .expect("xobj")
            .1
            .clone();
        let Object::Stream(im1_stream) = clean1.resolve(&im1_obj) else {
            panic!("image stream");
        };
        let Object::Stream(new_smask) = clean1.get(&im1_stream.dict, "SMask") else {
            panic!("expected redacted SMask stream");
        };
        let smask_data = clean1.stream_bytes(&new_smask).data;
        // Top-left mask pixel (0,0) must be zeroed (transparent); remaining pixels stay 126 ('~')!
        assert_eq!(smask_data, vec![0, b'~', b'~', b'~']);
        // And the 1x1 black foreground base pixel stayed black for unredacted letters!
        assert_eq!(clean1.stream_bytes(&im1_stream).data, vec![0]);

        // 2. Image with an explicit 1-bit `/Mask` stencil stream (2x1: both pixels painted = 0x00
        // under default /Decode [0 1]).
        let mut stencil_dict = Dict::new();
        stencil_dict.set("Type", Object::name("XObject"));
        stencil_dict.set("Subtype", Object::name("Image"));
        stencil_dict.set("Width", 2);
        stencil_dict.set("Height", 1);
        stencil_dict.set("BitsPerComponent", 1);
        stencil_dict.set("ImageMask", true);
        let mut edit2 = Edit::new(&page_file("", "", ""));
        let mask_ref = edit2.add(Stream::new(stencil_dict, vec![0x00_u8]));
        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 2);
        img_dict.set("Height", 1);
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("ColorSpace", Object::name("DeviceGray"));
        img_dict.set("Mask", mask_ref);
        let img_ref = edit2.add(Stream::new(img_dict, vec![40_u8, 40_u8]));
        let mut xobjs = Dict::new();
        xobjs.set("Im1", img_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        let c_ref = edit2.add(Stream::new(
            Dict::new(),
            b"q 100 0 0 100 0 0 cm /Im1 Do Q".to_vec(),
        ));
        let pid = edit2.file().page(0).expect("p").id().expect("id");
        edit2
            .update_dict(pid, |d| {
                d.set("Resources", res);
                d.set("Contents", c_ref);
            })
            .expect("updates");
        let file2 = edit2.commit();
        let loader2 = test_loader(file2.clone());
        let (clean2, rep2) = redact(&file2, &loader2, &[area], &opts, &CancelToken::default())
            .expect("redacts explicit Mask image");
        assert_eq!(rep2.blanked_images, 1);
        let res2 = read::page_resources(&clean2, &clean2.page(0).expect("p0"));
        let im2_obj = read::dict(&clean2, &res2, "XObject")
            .iter()
            .next()
            .expect("xobj")
            .1
            .clone();
        let Object::Stream(im2_stream) = clean2.resolve(&im2_obj) else {
            panic!("image stream");
        };
        let Object::Stream(new_mask) = clean2.get(&im2_stream.dict, "Mask") else {
            panic!("explicit /Mask stream must be preserved and redacted");
        };
        // With /Decode [1 0], bit 1 paints and bit 0 is transparent: left pixel cleared (0), right kept (1) => 0x40.
        assert_eq!(clean2.stream_bytes(&new_mask).data, vec![0x40]);
    }

    #[test]
    fn redacts_unmapped_glyphs_single_letter_operators_and_deletes_page_thumb() {
        // Symbolic font without ToUnicode or standard encoding names for codes 1, 2, 3, plus
        // page /Thumb and /PieceInfo, plus single-glyph Tj operators on a second line.
        let sym_font = "5 0 obj<</Type/Font/Subtype/Type1/FirstChar 1/LastChar 3/Widths[600 600 600]/Encoding<</Type/Encoding/Differences[1 /g1 /g2 /g3]>>>>endobj";
        let helv =
            "6 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj";
        let thumb = stream(
            "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray",
            "~",
        );
        let content = "BT /F1 10 Tf 10 80 Td <010203> Tj ET \
                       BT /F2 10 Tf 10 50 Td (P) Tj 6 0 Td (a) Tj 6 0 Td (g) Tj 6 0 Td (e) Tj ET";
        let file = crate::protect::testing::page_file_with(
            "/PieceInfo<</App<</Private(secret)>>>>",
            "/Resources<</Font<</F1 5 0 R/F2 6 0 R>>>>/Thumb 7 0 R/PieceInfo<</PageApp<<>>>>",
            content,
            &format!("{sym_font} {helv} 7 0 obj{thumb}endobj"),
        );
        let loader = test_loader(file.clone());

        // Redact middle unmapped glyph <02> (at x ~ 16..22, y_page ~ 12..23) AND single-letter
        // "Page" word (which also tests no false positive against `/Type /Page` syntax!).
        let areas = [
            RedactionArea::rect(0, Rect::new(16.5, 10.0, 21.5, 25.0)),
            RedactionArea::rect(0, Rect::new(9.0, 40.0, 40.0, 55.0)),
        ];
        let (clean, report) = redact(
            &file,
            &loader,
            &areas,
            &RedactOptions::default(),
            &CancelToken::default(),
        )
        .expect("redacts unmapped glyph and word 'Page'");

        // 1 unmapped glyph (<02>) + 4 single-letter glyphs ("Page") = 5 removed glyphs.
        assert_eq!(report.removed_glyphs, 5);
        assert!(
            report.removed_text.iter().any(|t| t == "Page"),
            "single-letter Tj operators must join into 'Page': {:?}",
            report.removed_text
        );
        let p0 = clean.page(0).expect("page 0");
        assert!(!p0.dict().contains_key("Thumb"), "/Thumb must be deleted");
        assert!(
            !p0.dict().contains_key("PieceInfo"),
            "page /PieceInfo must be deleted"
        );
        assert!(
            !clean.root().contains_key("PieceInfo"),
            "catalog /PieceInfo must be deleted"
        );
    }

    #[test]
    fn verify_text_absent_handles_in_memory_edits_and_catches_leaked_revisions() {
        let orig = page_file(
            "/Resources<</Font<</F1 5 0 R>>>>",
            "BT /F1 12 Tf 10 50 Td (TOPSECRET) Tj ET",
            "5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj",
        );
        // Serialize orig so it has raw `source()` bytes containing "TOPSECRET".
        let orig_bytes = write(&orig, &WriteOptions::default()).expect("writes orig");
        let saved_orig =
            File::open(Arc::from(orig_bytes), &OpenOptions::default()).expect("opens orig");

        // Replace page content in memory via Edit::commit() WITHOUT rewriting to bytes yet.
        // `edited.source()` still holds `saved_orig`'s pre-edit bytes!
        let mut edit = Edit::new(&saved_orig);
        let clean_stream = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 10 50 Td (PUBLIC) Tj ET".to_vec(),
        ));
        let pid = saved_orig.page(0).expect("p").id().expect("id");
        edit.update_dict(pid, |d| d.set("Contents", clean_stream))
            .expect("replaces content");
        let edited = edit.commit();
        assert!(edited.is_changed());

        // 1. In-memory edited snapshot must pass verify_text_absent!
        let edited_loader = test_loader(edited.clone());
        verify_text_absent(
            &edited,
            &edited_loader,
            &["TOPSECRET".into()],
            AttachmentCheck::Skip,
            &CancelToken::default(),
        )
        .expect("in-memory edited File must pass verification");

        // 2. If saved incrementally (leaving "TOPSECRET" in revision 0 of raw bytes!), verification
        // MUST catch the real leak in `source()`!
        let inc_bytes = write(
            &edited,
            &WriteOptions {
                mode: WriteMode::Incremental,
                ..WriteOptions::default()
            },
        )
        .expect("writes incremental");
        let leaked_inc =
            File::open(Arc::from(inc_bytes), &OpenOptions::default()).expect("opens inc");
        let leaked_loader = test_loader(leaked_inc.clone());
        let err = verify_text_absent(
            &leaked_inc,
            &leaked_loader,
            &["TOPSECRET".into()],
            AttachmentCheck::Skip,
            &CancelToken::default(),
        );
        assert!(
            matches!(err, Err(ProtectError::TextRemains(_))),
            "incremental save retaining old revision must fail verification, got {err:?}"
        );
    }

    #[test]
    fn redacts_shading_operators_and_handles_embedded_pdf_attachments() {
        let mut edit = Edit::new(&page_file(
            "/Shading << /Sh1 << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 100 0] /BBox [10 10 90 90] /Function << /FunctionType 2 /Domain [0 1] /C0 [1 0 0] /C1 [0 0 1] /N 1 >> >> >>",
            "q /Sh1 sh Q",
            "",
        ));
        let mut pdf_spec = FileSpec::default();
        pdf_spec.name = "nested.pdf".to_owned();
        pdf_spec.mime_type = Some("application/pdf".to_owned());
        edit.attach_file(&pdf_spec, b"%PDF-1.7\n%%EOF\n");
        let file = edit.commit();

        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(5.0, 5.0, 95.0, 95.0));

        // 1. With `scrub_attachments = false`, nested.pdf stays reported in
        // `uninspected_attachments` and `warnings` includes the actionable CLI hint.
        let keep_opts = RedactOptions {
            scrub_attachments: false,
            extra_terms: vec!["SECRET".to_owned()],
            ..RedactOptions::default()
        };
        let (clean_keep, report_keep) = redact(
            &file,
            &loader,
            std::slice::from_ref(&area),
            &keep_opts,
            &CancelToken::default(),
        )
        .expect("redacts keeping attachment");
        assert_eq!(
            report_keep.removed_paths, 1,
            "expected shading op to be removed"
        );
        assert!(
            report_keep
                .uninspected_attachments
                .iter()
                .any(|n| n == "nested.pdf"),
            "expected nested.pdf in uninspected_attachments, got {:?}",
            report_keep.uninspected_attachments
        );
        assert!(
            report_keep
                .warnings
                .iter()
                .any(|w| w.contains("rupdf attach --remove <name>")),
            "expected actionable `rupdf attach --remove <name>` hint in warnings: {:?}",
            report_keep.warnings
        );
        let content =
            read::page_content(&clean_keep, &clean_keep.page(0).expect("page")).expect("content");
        assert!(
            !String::from_utf8_lossy(&content).contains("/Sh1 sh"),
            "shading operator must be stripped"
        );

        // 2. With `scrub_attachments = true`, nested.pdf is completely removed with zero payload
        // bytes surviving.
        let scrub_opts = RedactOptions {
            scrub_attachments: true,
            extra_terms: vec!["SECRET".to_owned()],
            ..RedactOptions::default()
        };
        let (clean_scrub, report_scrub) = redact(
            &file,
            &loader,
            &[area],
            &scrub_opts,
            &CancelToken::default(),
        )
        .expect("redacts removing all attachments");
        assert_eq!(report_scrub.removed_paths, 1);
        assert_eq!(report_scrub.removed_attachments, 1);
        assert!(
            report_scrub.uninspected_attachments.is_empty(),
            "expected zero uninspected attachments, got {:?}",
            report_scrub.uninspected_attachments
        );
        assert!(collect_all_attachment_names(&clean_scrub).is_empty());
    }

    #[test]
    fn redacts_authenticated_encrypted_file_without_password_in_options() {
        use crate::syntax::write::EncryptionChange;
        use crate::syntax::{EncryptionMethod, EncryptionSettings};

        let plain = page_file(
            "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >>",
            "BT /F1 12 Tf 20 50 Td (CONFIDENTIAL) Tj ET",
            "",
        );
        let enc_bytes = write(
            &plain,
            &WriteOptions {
                deterministic: true,
                encryption: EncryptionChange::Set(EncryptionSettings {
                    method: EncryptionMethod::Aes256,
                    user_password: "pw".into(),
                    owner_password: "owner".into(),
                    ..EncryptionSettings::default()
                }),
                ..WriteOptions::default()
            },
        )
        .expect("encrypts");
        let authed = File::open(
            Arc::from(enc_bytes),
            &OpenOptions {
                password: Some("pw".into()),
                ..OpenOptions::default()
            },
        )
        .expect("opens encrypted");
        let loader = test_loader(authed.clone());

        // RedactOptions::default() has password: None -- must preserve existing authentication!
        let area = RedactionArea::rect(0, Rect::new(0.0, 0.0, 200.0, 100.0));
        let (clean, report) = redact(
            &authed,
            &loader,
            &[area],
            &RedactOptions::default(),
            &CancelToken::default(),
        )
        .expect("redacts encrypted file");
        assert!(clean.is_encrypted());
        assert!(report.removed_glyphs > 0);
    }

    #[test]
    fn redact_annotation_overlay_honors_da_quadding_repeat_and_winansi_encoding() {
        let mut edit = Edit::new(&page_file("", "BT ET", ""));
        let page_id = edit.file().page(0).expect("p0").id().expect("p0 id");
        let mut annot = Dict::new();
        annot.set("Type", Object::name("Annot"));
        annot.set("Subtype", Object::name("Redact"));
        annot.set(
            "Rect",
            vec![
                Object::Int(10),
                Object::Int(20),
                Object::Int(180),
                Object::Int(60),
            ],
        );
        annot.set("IC", vec![Object::Int(1), Object::Int(1), Object::Int(1)]);
        annot.set(
            "OverlayText",
            PdfString::from_text("Caf\u{00E9} \u{20AC} \u{201C}X\u{201D}"),
        );
        annot.set("DA", PdfString::from_text("/Helv 11 Tf 0.8 0.1 0.2 rg"));
        annot.set("Q", 2);
        annot.set("Repeat", true);
        let annot_id = edit.add(annot);
        edit.update_dict(page_id, |d| d.set("Annots", vec![Object::from(annot_id)]))
            .expect("sets annots");
        let file = edit.commit();

        let loader = test_loader(file.clone());
        let (clean, _report) = apply_redact_annotations(
            &file,
            &loader,
            &RedactOptions::default(),
            &CancelToken::default(),
        )
        .expect("applies redact annot");
        let raw_content = read::page_content(&clean, &clean.page(0).expect("p0")).expect("content");
        let text = String::from_utf8_lossy(&raw_content);
        assert!(
            text.contains("/RuRedactF 11 Tf"),
            "expected /DA size 11: {text}"
        );
        assert!(
            text.contains("0.8 0.1 0.2 rg"),
            "expected /DA color: {text}"
        );
        // WinAnsi octal escapes: e-acute = 0xE9 = \351, Euro = 0x80 = \200, left quote = 0x93 = \223.
        assert!(
            text.contains("\\351") && text.contains("\\200") && text.contains("\\223"),
            "expected WinAnsi octal escapes, got: {text}"
        );
        assert!(
            !text.contains('?'),
            "WinAnsi characters must not become '?': {text}"
        );
    }

    #[test]
    fn redacting_image_in_shared_resources_purges_unreferenced_original_pixels() {
        // Page 0 and Page 1 share an indirect /Resources dict (7 0 R) containing image 6 0 R.
        // Only Page 0 draws /Im1; Page 1 has empty content. Redacting Page 0 must purge 6 0 R
        // from the shared /Resources dict so Garbage::Compact removes the original pixels.
        let secret_pixels = "SECRET_IMG_DATA!";
        let img = stream(
            "/Type/XObject/Subtype/Image/Width 4/Height 4/BitsPerComponent 8/ColorSpace/DeviceGray",
            secret_pixels,
        );
        let c0 = stream("", "q 100 0 0 100 0 0 cm /Im1 Do Q");
        let c1 = stream("", "");
        let file = open_text(&format!(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Resources 7 0 R/Contents 5 0 R>>endobj \
             4 0 obj<</Type/Page/Parent 2 0 R/Resources 7 0 R/Contents 8 0 R>>endobj \
             5 0 obj{c0}endobj \
             6 0 obj{img}endobj \
             7 0 obj<</XObject<</Im1 6 0 R>>>>endobj \
             8 0 obj{c1}endobj"
        ));
        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 0.0, 50.0, 50.0));
        let opts = RedactOptions {
            default_overlay: None,
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, report) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        assert_eq!(report.blanked_images, 1);
        assert!(
            report.warnings.is_empty(),
            "warnings: {:?}",
            report.warnings
        );

        // No surviving Image XObject in `clean` may still carry the untouched original pixels.
        for id in reachable_object_ids(&clean) {
            if let Object::Stream(s) = clean.object(id)
                && read::name(&clean, &s.dict, "Subtype").as_deref() == Some("Image")
            {
                let decoded = clean.stream_bytes(&s).data;
                assert_ne!(
                    decoded.as_slice(),
                    secret_pixels.as_bytes(),
                    "original unredacted image pixels must be purged from shared resources"
                );
            }
        }
    }

    #[test]
    fn redacts_inline_struct_tree_outlines_mcid_linked_short_and_image_alt_and_multi_filter_streams()
     {
        // 1. Inline /StructTreeRoot + inline /K + inline /Outlines + short 3-char PIN linked by MCID.
        let c0 = stream(
            "",
            "/P <</MCID 7>> BDC BT /F1 12 Tf 10 50 Td (429) Tj ET EMC",
        );
        let file = open_text(&format!(
            "1 0 obj<</Type/Catalog/Pages 2 0 R\
             /StructTreeRoot<</Type/StructTreeRoot/K<</Type/StructElem/S/P/Pg 3 0 R/K 7/Alt(Confidential PIN 429)>>>>\
             /Outlines<</Type/Outlines/First<</Title(SecretBookmarkTitle)>>>>\
             >>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>endobj \
             4 0 obj{c0}endobj \
             5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj"
        ));
        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 80.0, 70.0));
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec!["SecretBookmarkTitle".into()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, report) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        assert!(report.scrubbed_structure_entries >= 1);
        assert!(report.scrubbed_metadata_entries >= 1);
        let st_root = clean.get(&clean.root(), "StructTreeRoot");
        let st_k = clean.get(st_root.as_dict().expect("st dict"), "K");
        assert!(
            st_k.is_null() || st_k.as_dict().is_some_and(|d| d.get("Alt").is_none()),
            "MCID-linked inline /Alt must be scrubbed (or its emptied element pruned) even for 3-char text: {st_k:?}"
        );
        let outlines = clean.get(&clean.root(), "Outlines");
        let first = clean.get(outlines.as_dict().expect("outlines"), "First");
        assert_eq!(
            read::text(&clean, first.as_dict().expect("first"), "Title").as_deref(),
            Some("[Redacted]")
        );

        // 2. scan_raw_pdf_bytes decodes ASCIIHexDecode and RunLengthDecode streams.
        let hex_payload = rupdf_codec::encode_ascii_hex(b"(LeakedSecretHex) Tj");
        let raw_hex_pdf = format!(
            "%PDF-1.7\n1 0 obj<</Filter/ASCIIHexDecode/Length {}>>stream\n{}\nendstream endobj\n",
            hex_payload.len(),
            String::from_utf8_lossy(&hex_payload)
        );
        let terms = ["leakedsecrethex".to_owned()];
        let check = |place: &str, text: &str| -> Result<(), ProtectError> {
            let folded = fold_for_search(text);
            if folded.as_str().contains(&terms[0]) {
                return Err(ProtectError::TextRemains(place.to_owned()));
            }
            Ok(())
        };
        assert!(matches!(
            scan_raw_pdf_bytes(
                raw_hex_pdf.as_bytes(),
                &[],
                &HashSet::new(),
                &check,
                &CancelToken::default()
            ),
            Err(ProtectError::TextRemains(_))
        ));

        let rl_payload = rupdf_codec::encode_run_length(b"(LeakedSecretRL) Tj");
        let mut raw_rl_pdf = format!(
            "%PDF-1.7\n1 0 obj<</Filter/RunLengthDecode/Length {}>>stream\n",
            rl_payload.len()
        )
        .into_bytes();
        raw_rl_pdf.extend_from_slice(&rl_payload);
        raw_rl_pdf.extend_from_slice(b"\nendstream endobj\n");
        let check_rl = |place: &str, text: &str| -> Result<(), ProtectError> {
            let folded = fold_for_search(text);
            if folded.as_str().contains("leakedsecretrl") {
                return Err(ProtectError::TextRemains(place.to_owned()));
            }
            Ok(())
        };
        assert!(matches!(
            scan_raw_pdf_bytes(
                &raw_rl_pdf,
                &[],
                &HashSet::new(),
                &check_rl,
                &CancelToken::default()
            ),
            Err(ProtectError::TextRemains(_))
        ));
    }

    #[test]
    fn redacting_pattern_path_purges_unreferenced_pattern_and_multi_level_widget_parent() {
        let pat_stream = stream(
            "/Type/Pattern/PatternType 1/PaintType 1/TilingType 1/BBox[0 0 50 50]/XStep 50/YStep 50/Resources<</Font<</F1 6 0 R>>>>",
            "BT /F1 10 Tf 2 20 Td (PatternSecret) Tj ET",
        );
        let c0 = stream("", "/Pattern cs /P1 scn 10 10 40 40 re f");
        let file = open_text(&format!(
            "1 0 obj<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[8 0 R]>>>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 200]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Resources<</Pattern<</P1 5 0 R>>>>/Contents 4 0 R/Annots[10 0 R]>>endobj \
             4 0 obj{c0}endobj \
             5 0 obj{pat_stream}endobj \
             6 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj \
             8 0 obj<</FT/Tx/T(Group)/V(GrandparentSecret)/Kids[9 0 R]>>endobj \
             9 0 obj<</T(Sub)/Parent 8 0 R/Kids[10 0 R]>>endobj \
             10 0 obj<</Type/Annot/Subtype/Widget/Parent 9 0 R/Rect[100 100 180 140]/V(WidgetSecret)>>endobj"
        ));
        let loader = test_loader(file.clone());
        let areas = vec![RedactionArea::rect(0, Rect::new(0.0, 0.0, 200.0, 200.0))];
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec![
                "PatternSecret".into(),
                "GrandparentSecret".into(),
                "WidgetSecret".into(),
            ],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, report) =
            redact(&file, &loader, &areas, &opts, &CancelToken::default()).expect("redacts");
        assert!(report.removed_paths >= 1);
        assert_eq!(report.removed_annotations, 1);
        assert!(
            clean.get(&clean.root(), "AcroForm").is_null(),
            "multi-level parent field chain should be cleaned out of AcroForm"
        );
        // Pattern stream must be purged completely from compacted output.
        let clean_bytes = write(
            &clean,
            &WriteOptions {
                mode: WriteMode::Rewrite,
                garbage: Garbage::Compact,
                ..WriteOptions::default()
            },
        )
        .expect("writes");
        assert!(
            !clean_bytes
                .windows(b"PatternSecret".len())
                .any(|w| w == b"PatternSecret")
        );
    }

    #[test]
    fn redacts_all_seven_attachment_and_af_link_combinations_and_verifies_bytes() {
        #[derive(Clone, Copy)]
        enum Mode {
            ListOnly,
            AnnotOnly,
            ListAndDocAf,
            ListAndPageAf,
            AnnotAndDocAf,
            DocAfOnly,
            PageAfOnly,
        }

        let secret = "S01_SECRET_TOKEN_9482";
        let payload = format!("Internal memo containing {secret} in plain text.\n");

        let build_fixture = |mode: Mode| -> File {
            let base = page_file(
                "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>",
                &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
                "",
            );
            let mut edit = Edit::new(&base);
            let page_id = edit.file().page(0).expect("page 0").id().expect("page id");
            let mut spec = FileSpec::new("memo.txt");
            spec.mime_type = Some("text/plain".to_owned());
            spec.relationship = Some(Name::new("Supplement"));
            let fs_ref = match mode {
                Mode::ListOnly | Mode::ListAndDocAf | Mode::ListAndPageAf => {
                    edit.attach_file(&spec, payload.as_bytes())
                }
                Mode::AnnotOnly | Mode::AnnotAndDocAf | Mode::DocAfOnly | Mode::PageAfOnly => {
                    edit.embed_file(&spec, payload.as_bytes())
                }
            };
            if matches!(mode, Mode::AnnotOnly | Mode::AnnotAndDocAf) {
                let mut annot = Dict::new();
                annot.set("Type", Object::name("Annot"));
                annot.set("Subtype", Object::name("FileAttachment"));
                // Place the FileAttachment annotation at the bottom-right corner (PDF y = 2..15,
                // top-down y = 85..98), outside the redacted text band (top-down y = 20..75), so
                // plain redaction (`scrub_attachments = false`) leaves the attachment intact and
                // must report it in `uninspected_attachments`.
                annot.set(
                    "Rect",
                    vec![
                        Object::Int(120),
                        Object::Int(2),
                        Object::Int(140),
                        Object::Int(15),
                    ],
                );
                annot.set("FS", fs_ref);
                let annot_ref = edit.add(annot);
                edit.update_dict(page_id, |d| d.set("Annots", vec![Object::from(annot_ref)]))
                    .expect("page annot");
            }
            if matches!(
                mode,
                Mode::ListAndDocAf | Mode::AnnotAndDocAf | Mode::DocAfOnly
            ) {
                edit.update_root(|root| root.set("AF", vec![Object::Reference(fs_ref)]));
            }
            if matches!(mode, Mode::ListAndPageAf | Mode::PageAfOnly) {
                edit.update_dict(page_id, |d| d.set("AF", vec![Object::Reference(fs_ref)]))
                    .expect("page AF");
            }
            edit.commit()
        };

        let modes = [
            ("list-only", Mode::ListOnly),
            ("annot-only", Mode::AnnotOnly),
            ("list+doc-AF", Mode::ListAndDocAf),
            ("list+page-AF", Mode::ListAndPageAf),
            ("annot+doc-AF", Mode::AnnotAndDocAf),
            ("doc-AF-only", Mode::DocAfOnly),
            ("page-AF-only", Mode::PageAfOnly),
        ];

        for (label, mode) in modes {
            let file = build_fixture(mode);
            let loader = test_loader(file.clone());
            let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));

            // 1. Plain redact (scrub_attachments = false) must flag the attachment as uninspected
            // across ALL 7 rows (including Doc /AF only and Page /AF only).
            let plain_opts = RedactOptions {
                default_overlay: None,
                scrub_attachments: false,
                verify_removed: true,
                ..RedactOptions::default()
            };
            let (plain_out, plain_report) = redact(
                &file,
                &loader,
                std::slice::from_ref(&area),
                &plain_opts,
                &CancelToken::default(),
            )
            .expect("plain redacts");
            assert!(
                plain_report
                    .uninspected_attachments
                    .iter()
                    .any(|n| n == "memo.txt"),
                "mode {label}: plain redact must flag uninspected attachment, got {:?}",
                plain_report.uninspected_attachments
            );
            // Mandatory post-save check with AttachmentCheck::Include MUST fail because the
            // uninspected plain-text attachment still contains the secret.
            assert!(
                matches!(
                    verify_redacted_bytes(plain_out.source(), &[secret.to_owned()]),
                    Err(ProtectError::TextRemains(_))
                ),
                "mode {label}: verify_redacted_bytes must detect surviving plain-text secret"
            );

            // 2. With scrub_attachments = true, ALL links (/Names/EmbeddedFiles, /Catalog/AF,
            // /Page/AF, /FileAttachment) AND the /EF stream must be gone and post-save check passes.
            let scrub_opts = RedactOptions {
                default_overlay: None,
                scrub_attachments: true,
                extra_terms: vec![secret.to_owned()],
                verify_removed: true,
                ..RedactOptions::default()
            };
            let (clean, scrub_report) = redact(
                &file,
                &loader,
                &[area],
                &scrub_opts,
                &CancelToken::default(),
            )
            .expect("scrub redacts");
            assert!(
                scrub_report.removed_attachments >= 1,
                "mode {label}: expected removed_attachments >= 1"
            );
            assert!(
                scrub_report.uninspected_attachments.is_empty(),
                "mode {label}: expected zero uninspected attachments, got {:?}",
                scrub_report.uninspected_attachments
            );
            assert!(
                collect_all_attachment_names(&clean).is_empty(),
                "mode {label}: expected zero remaining attachments"
            );
            verify_redacted_bytes(clean.source(), &[secret.to_owned()])
                .expect("mode must pass post-save verification");
            assert!(
                !clean
                    .source()
                    .windows(secret.len())
                    .any(|w| w == secret.as_bytes()),
                "mode {label}: raw bytes must not contain secret"
            );
        }
    }

    #[test]
    fn verify_redacted_bytes_catches_surviving_utf16_attachment_secret() {
        let base = page_file("", "BT ET", "");
        let mut edit = Edit::new(&base);
        let mut utf16 = vec![0xFE_u8, 0xFF];
        for unit in "UTF16_CLASSIFIED_777".encode_utf16() {
            utf16.extend_from_slice(&unit.to_be_bytes());
        }
        let spec = FileSpec::new("notes.txt");
        let fs_ref = edit.embed_file(&spec, &utf16);
        edit.update_root(|root| root.set("AF", vec![Object::Reference(fs_ref)]));
        let saved = write(&edit.commit(), &WriteOptions::default()).expect("writes");

        assert!(matches!(
            verify_redacted_bytes(&saved, &["UTF16_CLASSIFIED_777".to_owned()]),
            Err(ProtectError::TextRemains(_))
        ));
    }

    #[test]
    fn redacting_shared_raster_image_warns_about_unredacted_pages() {
        let img = stream(
            "/Type/XObject/Subtype/Image/Width 4/Height 4/BitsPerComponent 8/ColorSpace/DeviceGray",
            "0123456789ABCDEF",
        );
        let c0 = stream("", "q 100 0 0 100 0 0 cm /Im1 Do Q");
        let c1 = stream("", "q 100 0 0 100 0 0 cm /Im1 Do Q");
        let file = open_text(&format!(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj \
             2 0 obj<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 100 100]>>endobj \
             3 0 obj<</Type/Page/Parent 2 0 R/Resources<</XObject<</Im1 6 0 R>>>>/Contents 5 0 R>>endobj \
             4 0 obj<</Type/Page/Parent 2 0 R/Resources<</XObject<</Im1 6 0 R>>>>/Contents 7 0 R>>endobj \
             5 0 obj{c0}endobj \
             6 0 obj{img}endobj \
             7 0 obj{c1}endobj"
        ));
        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 0.0, 50.0, 50.0));
        let opts = RedactOptions {
            default_overlay: None,
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (_clean, report) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        assert_eq!(report.blanked_images, 1);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("shared raster image") && w.contains("page(s) 2")),
            "expected shared raster image warning mentioning page 2, got {:?}",
            report.warnings
        );
    }

    #[test]
    fn redacts_link_target_and_named_destination_names_and_catches_leaks() {
        let secret = "LINK_SECRET_4242";
        let base = page_file(
            "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>",
            &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
            "",
        );
        let mut edit = Edit::new(&base);
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");

        // 1. Catalog `/Dests` dict with Name key containing the secret.
        let mut dests = Dict::new();
        dests.set(
            secret,
            vec![Object::Reference(page_id), Object::name("Fit")],
        );
        let dests_ref = edit.add(dests);

        // 2. Catalog `/Names /Dests` name tree with String key containing the secret.
        let mut names_dests = Dict::new();
        names_dests.set(
            "Names",
            vec![
                PdfString::from_text(&format!("named_{secret}")).into(),
                vec![Object::Reference(page_id), Object::name("Fit")].into(),
            ],
        );
        let names_dests_ref = edit.add(names_dests);
        let mut names = Dict::new();
        names.set("Dests", names_dests_ref);
        let names_ref = edit.add(names);

        edit.update_root(|root| {
            root.set("Dests", dests_ref);
            root.set("Names", names_ref);
        });

        // 3. Link annotations placed OUTSIDE the redaction box using `/Dest /<secret>`,
        // `/A << /S /GoTo /D /<secret> >>`, and `/A << /S /URI /URI (https://example.com/<secret>) >>`.
        let mut link_dest = Dict::new();
        link_dest.set("Type", Object::name("Annot"));
        link_dest.set("Subtype", Object::name("Link"));
        link_dest.set(
            "Rect",
            vec![
                Object::Int(120),
                Object::Int(2),
                Object::Int(150),
                Object::Int(12),
            ],
        );
        link_dest.set("Dest", Object::name(secret));
        let link_dest_ref = edit.add(link_dest);

        let mut goto_act = Dict::new();
        goto_act.set("Type", Object::name("Action"));
        goto_act.set("S", Object::name("GoTo"));
        goto_act.set("D", Object::name(secret));
        let mut link_goto = Dict::new();
        link_goto.set("Type", Object::name("Annot"));
        link_goto.set("Subtype", Object::name("Link"));
        link_goto.set(
            "Rect",
            vec![
                Object::Int(155),
                Object::Int(2),
                Object::Int(175),
                Object::Int(12),
            ],
        );
        link_goto.set("A", goto_act);
        let link_goto_ref = edit.add(link_goto);

        let mut uri_act = Dict::new();
        uri_act.set("Type", Object::name("Action"));
        uri_act.set("S", Object::name("URI"));
        uri_act.set(
            "URI",
            PdfString::from_text(&format!("https://x.test/{secret}")),
        );
        let mut link_uri = Dict::new();
        link_uri.set("Type", Object::name("Annot"));
        link_uri.set("Subtype", Object::name("Link"));
        link_uri.set(
            "Rect",
            vec![
                Object::Int(180),
                Object::Int(2),
                Object::Int(198),
                Object::Int(12),
            ],
        );
        link_uri.set("A", uri_act);
        let link_uri_ref = edit.add(link_uri);

        edit.update_dict(page_id, |p| {
            p.set(
                "Annots",
                vec![
                    Object::Reference(link_dest_ref),
                    Object::Reference(link_goto_ref),
                    Object::Reference(link_uri_ref),
                ],
            );
        })
        .expect("sets annots");

        let file = edit.commit();
        let raw_before = write(&file, &WriteOptions::default()).expect("writes");
        // Verify `verify_redacted_bytes` catches the unredacted link-target secret.
        assert!(matches!(
            verify_redacted_bytes(&raw_before, &[secret.to_owned()]),
            Err(ProtectError::TextRemains(_))
        ));

        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec![secret.to_owned()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, _) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        verify_redacted_bytes(clean.source(), &[secret.to_owned()])
            .expect("all link target & destination names must be scrubbed");
        assert!(
            !clean
                .source()
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "raw bytes must not retain link target secret"
        );
    }

    #[test]
    fn redacts_stream_valued_form_field_v_dv_rv_and_catches_leaks() {
        let secret = "STREAM_FIELD_SECRET_9911";
        let base = page_file(
            "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>",
            &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
            "",
        );
        let mut edit = Edit::new(&base);
        let v_stream = edit.add(Stream::new(
            Dict::new(),
            format!("Plain stream value containing {secret} without parens").into_bytes(),
        ));
        let dv_stream = edit.add(Stream::new(
            Dict::new(),
            format!("Default stream value {secret}").into_bytes(),
        ));
        let mut field = Dict::new();
        field.set("FT", Object::name("Tx"));
        field.set("T", PdfString::from_text("Notes"));
        field.set("V", v_stream);
        field.set("DV", dv_stream);
        let field_ref = edit.add(field);
        let mut acro = Dict::new();
        acro.set("Fields", vec![Object::Reference(field_ref)]);
        edit.update_root(|r| r.set("AcroForm", acro));
        let file = edit.commit();

        // Even if the page content were empty, verify_redacted_bytes MUST catch stream-valued /V.
        let mut only_field = Edit::new(&page_file("", "BT ET", ""));
        let s_ref = only_field.add(Stream::new(
            Dict::new(),
            format!("Stream value {secret}").into_bytes(),
        ));
        let mut f = Dict::new();
        f.set("FT", Object::name("Tx"));
        f.set("T", PdfString::from_text("Bio"));
        f.set("V", s_ref);
        let f_ref = only_field.add(f);
        let mut af = Dict::new();
        af.set("Fields", vec![Object::Reference(f_ref)]);
        only_field.update_root(|r| r.set("AcroForm", af));
        let only_field_bytes =
            write(&only_field.commit(), &WriteOptions::default()).expect("writes");
        assert!(matches!(
            verify_redacted_bytes(&only_field_bytes, &[secret.to_owned()]),
            Err(ProtectError::TextRemains(_))
        ));

        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec![secret.to_owned()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, _) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        verify_redacted_bytes(clean.source(), &[secret.to_owned()])
            .expect("stream-valued /V and /DV must be scrubbed");
        assert!(
            !clean
                .source()
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "raw bytes must not retain stream-valued field secret"
        );
    }

    #[test]
    fn strips_jpeg_com_and_app_metadata_markers_preserving_image_bytes_and_catches_leaks() {
        let secret = "JPEG_COMMENT_SECRET_5512";
        // Build a synthetic JPEG with SOI, APP0 (keep), COM (strip), APP1 EXIF (strip),
        // APP2 ICC (keep), SOS + byte-stuffed 0xFF 0x00 + RST0 + entropy bytes (keep), EOI.
        let mut jpeg = Vec::new();
        jpeg.extend_from_slice(&[0xFF, 0xD8]); // SOI
        let app0_payload = b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";
        jpeg.extend_from_slice(&[0xFF, 0xE0]);
        jpeg.extend_from_slice(&((app0_payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(app0_payload);
        let com_payload = format!("Author comment: {secret}");
        jpeg.extend_from_slice(&[0xFF, 0xFE]); // COM
        jpeg.extend_from_slice(&((com_payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(com_payload.as_bytes());
        let app1_payload = format!("Exif\0\0{secret}");
        jpeg.extend_from_slice(&[0xFF, 0xE1]); // APP1
        jpeg.extend_from_slice(&((app1_payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(app1_payload.as_bytes());
        let app2_payload = b"ICC_PROFILE\0\x01\x01KEEP";
        jpeg.extend_from_slice(&[0xFF, 0xE2]); // APP2 (must survive!)
        jpeg.extend_from_slice(&((app2_payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(app2_payload);
        let sos_header = [0x01_u8, 0x01, 0x00, 0x00, 0x3F, 0x00];
        let entropy = [0x12_u8, 0x34, 0xFF, 0x00, 0x56, 0xFF, 0xD0, 0x78, 0x9A];
        jpeg.extend_from_slice(&[0xFF, 0xDA]);
        jpeg.extend_from_slice(&((sos_header.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(&sos_header);
        jpeg.extend_from_slice(&entropy);
        jpeg.extend_from_slice(&[0xFF, 0xD9]); // EOI

        // 1. Direct unit check of JPEG marker stripper.
        let stripped = strip_jpeg_metadata_markers(&jpeg).expect("strips COM and APP1");
        assert!(stripped.starts_with(&[0xFF, 0xD8]));
        assert!(stripped.ends_with(&[0xFF, 0xD9]));
        assert!(
            stripped
                .windows(app0_payload.len())
                .any(|w| w == app0_payload)
        );
        assert!(
            stripped
                .windows(app2_payload.len())
                .any(|w| w == app2_payload)
        );
        assert!(stripped.windows(entropy.len()).any(|w| w == entropy));
        assert!(
            !stripped
                .windows(secret.len())
                .any(|w| w == secret.as_bytes()),
            "stripped JPEG must not contain secret"
        );
        // Second pass is idempotent (returns None).
        assert!(strip_jpeg_metadata_markers(&stripped).is_none());

        // 2. End-to-end PDF redaction + verify_redacted_bytes check.
        let base = page_file(
            "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>",
            &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
            "",
        );
        let mut edit = Edit::new(&base);
        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 1);
        img_dict.set("Height", 1);
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("ColorSpace", Object::name("DeviceRGB"));
        img_dict.set("Filter", Object::name("DCTDecode"));
        let img_ref = edit.add(Stream::new(img_dict, jpeg.clone()));
        let pid = edit.file().page(0).expect("p0").id().expect("pid");
        edit.update_dict(pid, |p| {
            let mut xobjs = Dict::new();
            xobjs.set("Im1", img_ref);
            let mut res = p
                .get("Resources")
                .and_then(Object::as_dict)
                .cloned()
                .unwrap_or_default();
            res.set("XObject", xobjs);
            p.set("Resources", res);
        })
        .expect("adds image");
        let file = edit.commit();

        // Unredacted JPEG COM secret alone MUST be caught by verify_redacted_bytes.
        let mut only_jpeg = Edit::new(&page_file("", "BT ET", ""));
        let mut idict = Dict::new();
        idict.set("Type", Object::name("XObject"));
        idict.set("Subtype", Object::name("Image"));
        idict.set("Width", 1);
        idict.set("Height", 1);
        idict.set("BitsPerComponent", 8);
        idict.set("ColorSpace", Object::name("DeviceRGB"));
        idict.set("Filter", Object::name("DCTDecode"));
        let jref = only_jpeg.add(Stream::new(idict, jpeg));
        let pid2 = only_jpeg.file().page(0).expect("p0").id().expect("pid");
        only_jpeg
            .update_dict(pid2, |p| {
                let mut xo = Dict::new();
                xo.set("Im1", jref);
                let mut r = Dict::new();
                r.set("XObject", xo);
                p.set("Resources", r);
            })
            .expect("sets img");
        let only_jpeg_bytes = write(&only_jpeg.commit(), &WriteOptions::default()).expect("writes");
        assert!(matches!(
            verify_redacted_bytes(&only_jpeg_bytes, &[secret.to_owned()]),
            Err(ProtectError::TextRemains(_))
        ));

        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec![secret.to_owned()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, _) =
            redact(&file, &loader, &[area], &opts, &CancelToken::default()).expect("redacts");
        verify_redacted_bytes(clean.source(), &[secret.to_owned()])
            .expect("JPEG COM/APP1 metadata must be stripped");
    }

    #[test]
    fn scrubs_ocg_layer_names_and_page_label_prefixes_instead_of_refusing() {
        let secret = "LAYER_LABEL_SECRET_8181";
        let base = page_file(
            "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >>",
            &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
            "",
        );
        let mut edit = Edit::new(&base);

        // OCG layer + /OCProperties /D /Name & /Order group string containing secret.
        let mut ocg = Dict::new();
        ocg.set("Type", Object::name("OCG"));
        ocg.set("Name", PdfString::from_text(&format!("Layer {secret}")));
        let ocg_ref = edit.add(ocg);
        let mut d_cfg = Dict::new();
        d_cfg.set("Name", PdfString::from_text(&format!("Config {secret}")));
        d_cfg.set(
            "Order",
            vec![
                PdfString::from_text(&format!("Group {secret}")).into(),
                Object::Reference(ocg_ref),
            ],
        );
        let mut oc_props = Dict::new();
        oc_props.set("OCGs", vec![Object::Reference(ocg_ref)]);
        oc_props.set("D", d_cfg);

        // /PageLabels number tree with /P prefix containing secret.
        let mut label_dict = Dict::new();
        label_dict.set("S", Object::name("D"));
        label_dict.set("P", PdfString::from_text(&format!("{secret}-")));
        let mut page_labels = Dict::new();
        page_labels.set("Nums", vec![Object::Int(0), label_dict.into()]);

        edit.update_root(|root| {
            root.set("OCProperties", oc_props);
            root.set("PageLabels", page_labels);
        });
        let file = edit.commit();

        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec![secret.to_owned()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, _) = redact(&file, &loader, &[area], &opts, &CancelToken::default())
            .expect("must scrub OCG names and PageLabels instead of refusing");
        verify_redacted_bytes(clean.source(), &[secret.to_owned()])
            .expect("OCG names and page label prefixes must pass post-save verification");
    }

    #[test]
    fn u04_scrub_attachments_removes_all_binary_and_text_types_and_warns_when_disabled() {
        let secret = "LATIN1_SECRET_3344";
        let base = page_file(
            "/Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >>",
            &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
            "",
        );
        let mut edit = Edit::new(&base);
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");

        // 1. Latin-1 plain text attachment in /Names /EmbeddedFiles.
        let mut latin1_bytes = b"Confidentiel caf\xE9 ".to_vec();
        latin1_bytes.extend_from_slice(secret.as_bytes());
        latin1_bytes.push(b'\n');
        let mut txt_spec = FileSpec::new("notes_latin1.txt");
        txt_spec.mime_type = Some("text/plain".to_owned());
        edit.attach_file(&txt_spec, &latin1_bytes);

        // 2. Word (.docx) attachment linked via /Names /EmbeddedFiles + /Catalog /AF.
        let docx_payload = b"PK\x03\x04DOCX_MARKER_UNIQUE_PAYLOAD_8811";
        let mut docx_spec = FileSpec::new("report.docx");
        docx_spec.mime_type = Some(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document".to_owned(),
        );
        let docx_ref = edit.attach_file(&docx_spec, docx_payload);
        edit.update_root(|root| root.set("AF", vec![Object::Reference(docx_ref)]));

        // 3. Binary ZIP attachment linked via /Page /AF.
        let zip_payload = b"PK\x03\x04ZIP_MARKER_UNIQUE_PAYLOAD_8822";
        let mut zip_spec = FileSpec::new("archive.zip");
        zip_spec.mime_type = Some("application/zip".to_owned());
        let zip_ref = edit.embed_file(&zip_spec, zip_payload);
        edit.update_dict(page_id, |d| d.set("AF", vec![Object::Reference(zip_ref)]))
            .expect("sets page AF");

        // 4. Gzip attachment in /Names /EmbeddedFiles.
        let gz_payload = b"\x1F\x8B\x08\x00GZIP_MARKER_UNIQUE_PAYLOAD_8833";
        let mut gz_spec = FileSpec::new("data.gz");
        gz_spec.mime_type = Some("application/gzip".to_owned());
        edit.attach_file(&gz_spec, gz_payload);

        // 5. Embedded PDF attachment in a /FileAttachment annotation outside the redacted box.
        let pdf_payload = b"%PDF-1.7\n%EMBEDDED_PDF_MARKER_8844\n%%EOF\n";
        let mut pdf_spec = FileSpec::new("nested.pdf");
        pdf_spec.mime_type = Some("application/pdf".to_owned());
        let pdf_ref = edit.embed_file(&pdf_spec, pdf_payload);
        let mut fa_annot = Dict::new();
        fa_annot.set("Type", Object::name("Annot"));
        fa_annot.set("Subtype", Object::name("FileAttachment"));
        fa_annot.set(
            "Rect",
            vec![
                Object::Int(140),
                Object::Int(2),
                Object::Int(160),
                Object::Int(14),
            ],
        );
        fa_annot.set("FS", pdf_ref);
        let fa_ref = edit.add(fa_annot);
        edit.update_dict(page_id, |d| {
            d.set("Annots", vec![Object::Reference(fa_ref)]);
        })
        .expect("sets FileAttachment annot");

        // 6. Harmless PNG attachment linked via a StructElem /AF array.
        let png_payload = b"\x89PNG\r\n\x1A\nPNG_MARKER_UNIQUE_PAYLOAD_8855";
        let mut png_spec = FileSpec::new("photo.png");
        png_spec.mime_type = Some("image/png".to_owned());
        let png_ref = edit.embed_file(&png_spec, png_payload);
        let mut struct_elem = Dict::new();
        struct_elem.set("Type", Object::name("StructElem"));
        struct_elem.set("S", Object::name("Figure"));
        struct_elem.set("AF", vec![Object::Reference(png_ref)]);
        let struct_elem_ref = edit.add(struct_elem);
        let mut struct_root = Dict::new();
        struct_root.set("Type", Object::name("StructTreeRoot"));
        struct_root.set("K", struct_elem_ref);
        let struct_root_ref = edit.add(struct_root);
        edit.update_root(|root| root.set("StructTreeRoot", struct_root_ref));

        let file = edit.commit();
        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));

        // Part A: `scrub_attachments = false` keeps attachments, lists all 6 in
        // `uninspected_attachments`, and warns with exact `rupdf attach --remove <name>` hint.
        let keep_opts = RedactOptions {
            default_overlay: None,
            scrub_attachments: false,
            extra_terms: vec![secret.to_owned()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (_kept, kept_report) = redact(
            &file,
            &loader,
            std::slice::from_ref(&area),
            &keep_opts,
            &CancelToken::default(),
        )
        .expect("redacts with scrub_attachments=false");
        for expected in [
            "notes_latin1.txt",
            "report.docx",
            "archive.zip",
            "data.gz",
            "nested.pdf",
            "photo.png",
        ] {
            assert!(
                kept_report
                    .uninspected_attachments
                    .iter()
                    .any(|n| n == expected),
                "missing {expected} in uninspected_attachments: {:?}",
                kept_report.uninspected_attachments
            );
        }
        assert!(
            kept_report
                .warnings
                .iter()
                .any(|w| w.contains("rupdf attach --remove <name>")),
            "expected `rupdf attach --remove <name>` hint in warnings: {:?}",
            kept_report.warnings
        );

        // Part B: `scrub_attachments = true` removes ALL 6 attachments completely (text, docx,
        // zip, gz, pdf, and harmless png) leaving zero uninspected attachments and zero payload
        // bytes — even when `extra_terms` is empty!
        let scrub_opts = RedactOptions {
            default_overlay: None,
            scrub_attachments: true,
            extra_terms: Vec::new(),
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, scrub_report) = redact(
            &file,
            &loader,
            &[area],
            &scrub_opts,
            &CancelToken::default(),
        )
        .expect("must remove all attachments cleanly");
        assert_eq!(scrub_report.removed_attachments, 6);
        assert!(
            scrub_report.uninspected_attachments.is_empty(),
            "expected zero uninspected attachments, got {:?}",
            scrub_report.uninspected_attachments
        );
        assert!(collect_all_attachment_names(&clean).is_empty());
        assert!(clean.get(&clean.root(), "AF").is_null());
        assert!(
            clean
                .get(clean.page(0).expect("page 0").dict(), "AF")
                .is_null()
        );
        assert!(
            clean
                .get(clean.page(0).expect("page 0").dict(), "Annots")
                .is_null()
        );
        verify_redacted_bytes(clean.source(), &[secret.to_owned()])
            .expect("post-save verification must pass");
        for marker in [
            b"DOCX_MARKER_UNIQUE_PAYLOAD_8811".as_slice(),
            b"ZIP_MARKER_UNIQUE_PAYLOAD_8822",
            b"GZIP_MARKER_UNIQUE_PAYLOAD_8833",
            b"EMBEDDED_PDF_MARKER_8844",
            b"PNG_MARKER_UNIQUE_PAYLOAD_8855",
            secret.as_bytes(),
        ] {
            assert!(
                !clean.source().windows(marker.len()).any(|w| w == marker),
                "raw bytes must not retain attachment payload marker"
            );
        }
        // Also verify no EmbeddedFile streams survive anywhere in object table.
        for id in clean.object_ids() {
            if let Object::Stream(stream) = clean.object(id) {
                assert_ne!(
                    read::name(&clean, &stream.dict, "Type").as_deref(),
                    Some("EmbeddedFile"),
                    "no EmbeddedFile stream may survive scrub_attachments=true"
                );
            }
        }
    }

    #[test]
    fn u06_verify_catches_all_five_name_hiding_places_and_relatives_without_spec_fps() {
        // 0. Assert all binary-searched PDF spec name slices are strictly sorted (zero duplicates).
        for (label, table) in [
            ("STANDARD_INFO_KEYS", STANDARD_INFO_KEYS),
            ("STANDARD_PAGE_KEYS", STANDARD_PAGE_KEYS),
            ("STANDARD_STRUCT_TYPES", STANDARD_STRUCT_TYPES),
            ("STANDARD_MARKED_CONTENT_TAGS", STANDARD_MARKED_CONTENT_TAGS),
            ("STANDARD_XOBJECT_NAMES", STANDARD_XOBJECT_NAMES),
            ("STANDARD_PDF_NAMES", STANDARD_PDF_NAMES),
        ] {
            for pair in table.windows(2) {
                assert!(
                    pair[0] < pair[1],
                    "{label} not strictly sorted: {:?} >= {:?}",
                    pair[0],
                    pair[1]
                );
            }
        }

        let secret = "CANARY_NAME_7741";
        let terms = vec![secret.to_owned()];

        // 1. Custom /Info dictionary key (plain and #XX hex-escaped).
        {
            let mut edit = Edit::new(&page_file("", "BT ET", ""));
            let mut info = Dict::new();
            info.insert(
                Name::new(format!("User_{secret}")),
                PdfString::from_text("harmless").into(),
            );
            let info_ref = edit.add(info);
            edit.set_trailer_entry("Info", Some(info_ref.into()));
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "custom /Info key must be caught"
            );
        }

        // 1b. Hex-escaped custom /Info key (`/#43#41NARY_NAME_7741`) in raw PDF syntax.
        {
            let raw_hex_pdf = b"%PDF-1.7\n\
                1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
                2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 100 100]>>endobj\n\
                3 0 obj<</Type/Page/Parent 2 0 R/Contents 4 0 R>>endobj\n\
                4 0 obj<</Length 0>>stream\n\nendstream endobj\n\
                5 0 obj<</#43#41NARY_NAME_7741(ok)>>endobj\n\
                trailer<</Root 1 0 R/Info 5 0 R>>\nstartxref\n0\n%%EOF\n";
            assert!(
                matches!(
                    verify_redacted_bytes(raw_hex_pdf, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "hex-escaped custom /Info key must be caught"
            );
        }

        // 2. Unknown key on a /Page dictionary.
        {
            let mut edit = Edit::new(&page_file("", "BT ET", ""));
            let pid = edit.file().page(0).expect("p0").id().expect("pid");
            edit.update_dict(pid, |d| {
                d.insert(Name::new(format!("PageKey_{secret}")), Object::Int(1));
            })
            .expect("updates page");
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "unknown page key must be caught"
            );
        }

        // 3. Custom structure tag type `/S` (and close relative `/RoleMap` key).
        {
            let mut edit = Edit::new(&page_file("", "BT ET", ""));
            let mut elem = Dict::new();
            elem.set("Type", Object::name("StructElem"));
            elem.set("S", Object::name(format!("Tag_{secret}")));
            let elem_ref = edit.add(elem);
            let mut root_st = Dict::new();
            root_st.set("Type", Object::name("StructTreeRoot"));
            root_st.set("K", elem_ref);
            let st_ref = edit.add(root_st);
            edit.update_root(|r| r.set("StructTreeRoot", st_ref));
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "custom StructElem /S tag type must be caught"
            );
        }
        {
            let mut edit = Edit::new(&page_file("", "BT ET", ""));
            let mut role_map = Dict::new();
            role_map.set(&format!("Role_{secret}"), Object::name("P"));
            let mut root_st = Dict::new();
            root_st.set("Type", Object::name("StructTreeRoot"));
            root_st.set("RoleMap", role_map);
            let st_ref = edit.add(root_st);
            edit.update_root(|r| r.set("StructTreeRoot", st_ref));
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "custom /RoleMap key must be caught"
            );
        }

        // 4. Custom `/XObject` picture resource name (and close relative `/Properties` name).
        {
            let img = stream(
                "/Type/XObject/Subtype/Image/Width 1/Height 1/BitsPerComponent 8/ColorSpace/DeviceGray",
                "~",
            );
            let file = page_file(
                &format!("/Resources<</XObject<</Pic_{secret} 5 0 R>>>>"),
                &format!("q 10 0 0 10 0 0 cm /Pic_{secret} Do Q"),
                &format!("5 0 obj{img}endobj"),
            );
            let bytes = write(&file, &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "custom /XObject picture name must be caught"
            );
        }

        // 5. Custom `BMC` and `BDC` marked-content tags in page code (plain and hex-escaped).
        for (label, content) in [
            ("BMC", format!("/{secret}_Mark BMC EMC")),
            ("BDC", format!("/Tag_{secret} <</MCID 0>> BDC EMC")),
            (
                "hex_BDC",
                "/#43#41NARY_NAME_7741 <</MCID 0>> BDC EMC".to_owned(),
            ),
        ] {
            let file = page_file("", &content, "");
            let bytes = write(&file, &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "marked-content tag {label} must be caught"
            );
        }

        // 6. Close relatives: unknown `/Catalog` key and `/Separation` colorant name in array.
        {
            let mut edit = Edit::new(&page_file("", "BT ET", ""));
            edit.update_root(|r| {
                r.insert(Name::new(format!("Cat_{secret}")), Object::Bool(true));
            });
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "custom catalog key must be caught"
            );
        }
        {
            let mut edit = Edit::new(&page_file("", "BT ET", ""));
            let sep_cs = vec![
                Object::name("Separation"),
                Object::name(format!("Spot_{secret}")),
                Object::name("DeviceGray"),
                Object::Int(0),
            ];
            let cs_ref = edit.add(sep_cs);
            let pid = edit.file().page(0).expect("p0").id().expect("pid");
            edit.update_dict(pid, |p| {
                let mut cs_dict = Dict::new();
                cs_dict.set("CS1", cs_ref);
                let mut res = Dict::new();
                res.set("ColorSpace", cs_dict);
                p.set("Resources", res);
            })
            .expect("sets ColorSpace");
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            assert!(
                matches!(
                    verify_redacted_bytes(&bytes, &terms),
                    Err(ProtectError::TextRemains(_))
                ),
                "custom /Separation colorant name must be caught"
            );
        }

        // 7. Zero false positives when literally redacting standard PDF spec words on a clean
        // tagged PDF.
        {
            let mut edit = Edit::new(&page_file(
                "/Resources<</Font<</F1 5 0 R>>>>",
                "/Artifact BMC BT /F1 12 Tf 10 50 Td (Safe text) Tj ET EMC",
                "5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj",
            ));
            let mut elem = Dict::new();
            elem.set("Type", Object::name("StructElem"));
            elem.set("S", Object::name("Table"));
            let elem_ref = edit.add(elem);
            let mut st = Dict::new();
            st.set("Type", Object::name("StructTreeRoot"));
            st.set("K", elem_ref);
            let st_ref = edit.add(st);
            edit.update_root(|r| r.set("StructTreeRoot", st_ref));
            let bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes");
            let spec_terms: Vec<String> = [
                "Page",
                "Font",
                "Document",
                "Table",
                "Helvetica",
                "FlateDecode",
                "Artifact",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect();
            verify_redacted_bytes(&bytes, &spec_terms)
                .expect("standard PDF spec names must never trigger false positives");
        }
    }

    #[test]
    fn u06_actively_scrubs_signatures_threads_uri_base_collections_and_plurals() {
        let secret = "ZEBRA_SECRET";
        let base = page_file(
            "/Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >>",
            &format!("BT /F1 12 Tf 10 50 Td ({secret}) Tj ET"),
            "",
        );
        let mut edit = Edit::new(&base);

        // 1. Cryptographically signed `/Sig` dict with `/ByteRange` + `/Reason`, `/Location`,
        // `/ContactInfo`, `/Name`, plus an inline unsigned `/Sig` field `/V`.
        let mut sig_dict = Dict::new();
        sig_dict.set("Type", Object::name("Sig"));
        sig_dict.set("Filter", Object::name("Adobe.PPKLite"));
        sig_dict.set("SubFilter", Object::name("adbe.pkcs7.detached"));
        sig_dict.set(
            "ByteRange",
            vec![
                Object::Int(0),
                Object::Int(10),
                Object::Int(20),
                Object::Int(30),
            ],
        );
        sig_dict.set("Contents", PdfString::new_hex(vec![0x30, 0x00]));
        sig_dict.set(
            "Reason",
            PdfString::from_text(&format!("Approved {secret}")),
        );
        sig_dict.set("Location", PdfString::from_text(&format!("HQ {secret}")));
        sig_dict.set(
            "ContactInfo",
            PdfString::from_text(&format!("{secret}@example.test")),
        );
        sig_dict.set("Name", PdfString::from_text(&format!("Signer {secret}")));
        let sig_ref = edit.add(sig_dict);
        let mut sig_field = Dict::new();
        sig_field.set("FT", Object::name("Sig"));
        sig_field.set("T", PdfString::from_text("Sig1"));
        sig_field.set("V", sig_ref);
        let sig_field_ref = edit.add(sig_field);

        let mut inline_sig = Dict::new();
        inline_sig.set("Type", Object::name("Sig"));
        inline_sig.set("Reason", PdfString::from_text(&format!("Draft {secret}s")));
        let mut sig_field2 = Dict::new();
        sig_field2.set("FT", Object::name("Sig"));
        sig_field2.set("T", PdfString::from_text("Sig2"));
        sig_field2.set("V", inline_sig);
        let sig_field2_ref = edit.add(sig_field2);

        // Regular form field with plural value `"zebra_secrets"`.
        let mut tx_field = Dict::new();
        tx_field.set("FT", Object::name("Tx"));
        tx_field.set("T", PdfString::from_text("Memo"));
        tx_field.set("V", PdfString::from_text(&format!("All {secret}s stored")));
        let tx_field_ref = edit.add(tx_field);

        let mut acro = Dict::new();
        acro.set(
            "Fields",
            vec![
                Object::Reference(sig_field_ref),
                Object::Reference(sig_field2_ref),
                Object::Reference(tx_field_ref),
            ],
        );

        // 2. Article threads (`/Threads` -> `/I` info dict with `/Title`, `/Author`, `/Subject`).
        let mut thread_info = Dict::new();
        thread_info.set("Title", PdfString::from_text(&format!("Article {secret}")));
        thread_info.set("Author", PdfString::from_text(&format!("Dr. {secret}")));
        thread_info.set("Subject", PdfString::from_text(&format!("Topic {secret}s")));
        let thread_info_ref = edit.add(thread_info);
        let mut thread = Dict::new();
        thread.set("Type", Object::name("Thread"));
        thread.set("I", thread_info_ref);
        let thread_ref = edit.add(thread);

        // 3. Catalog `/URI << /Base (...) >>`.
        let mut uri_dict = Dict::new();
        uri_dict.set(
            "Base",
            PdfString::from_text(&format!("https://intranet.test/{secret}/")),
        );
        let uri_ref = edit.add(uri_dict);

        // 4. `/Collection` schema field display `/N`, custom schema key, `/Sort /S`, `/D`, and
        // standalone `/CollectionItem` (`/CI`) + `/CollectionSubitem` `/P`.
        let mut col_field = Dict::new();
        col_field.set("Type", Object::name("CollectionField"));
        col_field.set("Subtype", Object::name("S"));
        col_field.set("N", PdfString::from_text(&format!("Column {secret}")));
        let mut schema = Dict::new();
        schema.set("Type", Object::name("CollectionSchema"));
        schema.insert(Name::new(format!("Key_{secret}")), col_field.into());
        let mut sort = Dict::new();
        sort.set("Type", Object::name("CollectionSort"));
        sort.set("S", Object::name(format!("Key_{secret}")));
        let mut collection = Dict::new();
        collection.set("Type", Object::name("Collection"));
        collection.set("D", PdfString::from_text(&format!("{secret}.pdf")));
        collection.set("Schema", schema);
        collection.set("Sort", sort);

        let mut subitem = Dict::new();
        subitem.set("Type", Object::name("CollectionSubitem"));
        subitem.set("D", PdfString::from_text("ok"));
        subitem.set("P", PdfString::from_text(&format!("Prefix-{secret}")));
        let mut ci = Dict::new();
        ci.set("Type", Object::name("CollectionItem"));
        ci.insert(
            Name::new(format!("Key_{secret}")),
            PdfString::from_text(&format!("Val {secret}")).into(),
        );
        ci.set("Sub", subitem);
        let ci_ref = edit.add(ci);
        let clean_spec = FileSpec::new("clean.txt");
        let spec_ref = edit.attach_file(&clean_spec, b"harmless portfolio item");
        edit.update_dict(spec_ref, |d| d.set("CI", ci_ref))
            .expect("sets FileSpec /CI");

        // 5. Plural/substring matches in `/Info /Title` (plus custom `/Info` key name),
        // `/Outlines`, and `/StructTreeRoot /Alt`.
        let mut info = Dict::new();
        info.set(
            "Title",
            PdfString::from_text(&format!("The {secret}s file")),
        );
        info.insert(
            Name::new(format!("Custom_{secret}")),
            PdfString::from_text("harmless").into(),
        );
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));

        let mut outline_item = Dict::new();
        outline_item.set("Title", PdfString::from_text(&format!("Chapter {secret}s")));
        let mut outlines = Dict::new();
        outlines.set("Type", Object::name("Outlines"));
        outlines.set("First", outline_item);

        let mut st_elem = Dict::new();
        st_elem.set("Type", Object::name("StructElem"));
        st_elem.set("S", Object::name("P"));
        st_elem.set("Alt", PdfString::from_text(&format!("Many {secret}s")));
        let mut st_root = Dict::new();
        st_root.set("Type", Object::name("StructTreeRoot"));
        st_root.set("K", st_elem);

        edit.update_root(|root| {
            root.set("AcroForm", acro);
            root.set("Threads", vec![Object::Reference(thread_ref)]);
            root.set("URI", uri_ref);
            root.set("Collection", collection);
            root.set("Outlines", outlines);
            root.set("StructTreeRoot", st_root);
        });

        let file = edit.commit();
        let before_bytes = write(&file, &WriteOptions::default()).expect("writes before");
        assert!(matches!(
            verify_redacted_bytes(&before_bytes, &[secret.to_owned()]),
            Err(ProtectError::TextRemains(_))
        ));

        let loader = test_loader(file.clone());
        let area = RedactionArea::rect(0, Rect::new(0.0, 20.0, 200.0, 75.0));
        let opts = RedactOptions {
            default_overlay: None,
            extra_terms: vec![secret.to_owned()],
            verify_removed: true,
            ..RedactOptions::default()
        };
        let (clean, report) = redact(&file, &loader, &[area], &opts, &CancelToken::default())
            .expect("must scrub signatures, threads, URI base, collections, and plurals");

        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("cryptographic signatures")),
            "expected cryptographic signature invalidation warning, got {:?}",
            report.warnings
        );
        verify_redacted_bytes(clean.source(), &[secret.to_owned()])
            .expect("all 7 previously-refused hiding places must pass post-save verification");
        assert!(
            !clean
                .source()
                .windows(secret.len())
                .any(|w| w.eq_ignore_ascii_case(secret.as_bytes())),
            "zero secret bytes may survive in rewritten PDF"
        );
    }

    #[test]
    fn redacting_tagged_pdfua1_wraps_box_in_artifact_and_prunes_empty_struct_elems() {
        use crate::writer::{Conformance, PdfUaLevel, check_conformance};

        let mut edit = Edit::new(&File::empty());
        let codes: BTreeSet<u8> = b"Keep Visible Confidential Token "
            .iter()
            .copied()
            .collect();
        let font_ref = embed_redact_overlay_font(&mut edit, &codes);
        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut resources = Dict::new();
        resources.set("Font", fonts);

        // Two paragraphs in separate MCIDs: MCID 0 at y=700 (kept), MCID 1 at y=600 (fully redacted).
        let content = "/P <</MCID 0>> BDC BT /F1 12 Tf 72 700 Td (Keep Visible) Tj ET EMC\n\
                       /P <</MCID 1>> BDC BT /F1 12 Tf 72 600 Td (Confidential Token) Tj ET EMC";
        let mut stm_dict = Dict::new();
        stm_dict.set("Filter", Object::name("FlateDecode"));
        let stm_ref = edit.add(Stream::new(
            stm_dict,
            encode_flate(content.as_bytes(), FLATE_LEVEL),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            read::rect_object(Rect::new(0.0, 0.0, 612.0, 792.0)),
        );
        page.set("Resources", resources);
        page.set("Contents", stm_ref);
        page.set("Tabs", Object::name("S"));
        page.set("StructParents", 0_i64);
        let pg_ref = edit.insert_page(0, page).expect("page 0");

        let sr_ref = edit.allocate();
        let doc_ref = edit.allocate();
        let p0_ref = edit.allocate();
        let p1_ref = edit.allocate();

        let mut p0 = Dict::new();
        p0.set("Type", Object::name("StructElem"));
        p0.set("S", Object::name("P"));
        p0.set("P", doc_ref);
        p0.set("Pg", pg_ref);
        p0.set("ID", PdfString::from_text("kept_p"));
        p0.set("K", 0_i64);
        edit.set(p0_ref, p0);

        let mut p1 = Dict::new();
        p1.set("Type", Object::name("StructElem"));
        p1.set("S", Object::name("P"));
        p1.set("P", doc_ref);
        p1.set("Pg", pg_ref);
        p1.set("ID", PdfString::from_text("redacted_p"));
        p1.set("K", 1_i64);
        edit.set(p1_ref, p1);

        let mut doc = Dict::new();
        doc.set("Type", Object::name("StructElem"));
        doc.set("S", Object::name("Document"));
        doc.set("P", sr_ref);
        doc.set(
            "K",
            vec![Object::Reference(p0_ref), Object::Reference(p1_ref)],
        );
        edit.set(doc_ref, doc);

        let arr_ref = edit.add(vec![Object::Reference(p0_ref), Object::Reference(p1_ref)]);
        let pt_obj = write_number_tree(&mut edit, vec![(0, Object::Reference(arr_ref))]);
        let pt_ref = edit.add(pt_obj);
        let id_obj = write_name_tree(
            &mut edit,
            vec![
                (PdfString::from_text("kept_p"), Object::Reference(p0_ref)),
                (
                    PdfString::from_text("redacted_p"),
                    Object::Reference(p1_ref),
                ),
            ],
        );
        let id_ref = edit.add(id_obj);

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        sr.set("ParentTree", pt_ref);
        sr.set("ParentTreeNextKey", 1_i64);
        sr.set("IDTree", id_ref);
        edit.set(sr_ref, sr);

        let mut mark = Dict::new();
        mark.set("Marked", true);
        let mut vp = Dict::new();
        vp.set("DisplayDocTitle", true);
        edit.update_root(|r| {
            r.set("StructTreeRoot", sr_ref);
            r.set("MarkInfo", mark);
            r.set("Lang", PdfString::from_text("en-US"));
            r.set("ViewerPreferences", vp);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("Tagged Document Report".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let raw = write(&edit.commit(), &WriteOptions::default()).expect("writes base");
        let base = File::open(Arc::from(raw), &OpenOptions::default()).expect("opens base");
        let base_rep = check_conformance(&base, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            base_rep.violations.is_empty(),
            "base PDF/UA-1 must be valid: {:?}",
            base_rep.violations
        );

        // Redact MCID 1 (PDF y=600 -> page-space y=792-600=192, height ~12 -> y in 175..210).
        let loader = test_loader(base.clone());
        let area = RedactionArea::rect(0, Rect::new(60.0, 170.0, 260.0, 215.0));
        let (clean, _) = redact(
            &base,
            &loader,
            &[area],
            &RedactOptions::default(),
            &CancelToken::default(),
        )
        .expect("redacts tagged PDF");

        // 1. Redaction overlay box is wrapped in `/Artifact BMC ... EMC`.
        let page0 = clean.page(0).expect("page 0");
        let page_bytes = read::page_content(&clean, &page0).expect("reads content");
        let ops: Vec<Operation> = OperationParser::new(&page_bytes, 64).collect();
        assert!(
            ops.iter().any(|op| matches!(
                op,
                Operation::BeginMarked { tag, .. } if *tag == "Artifact"
            )),
            "redaction box must be wrapped in /Artifact BMC ... EMC"
        );

        // 2. Empty redacted StructElem ("redacted_p") was pruned while "kept_p" survived.
        let clean_sr = clean
            .get(&clean.root(), "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("StructTreeRoot");
        let ids: Vec<String> = read_name_tree(&clean, clean_sr.get("IDTree").expect("IDTree"))
            .into_iter()
            .map(|(k, _)| k.to_text())
            .collect();
        assert_eq!(ids, vec!["kept_p"]);

        // 3. Redacted file remains valid PDF/UA-1 with 0 violations!
        let clean_rep = check_conformance(&clean, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            clean_rep.violations.is_empty(),
            "redacted tagged PDF/UA-1 must have 0 violations: {:?}",
            clean_rep.violations
        );
    }
}
