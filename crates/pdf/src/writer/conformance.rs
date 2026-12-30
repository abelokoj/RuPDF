//! PDF/A (ISO 19005-1..4) and PDF/UA (ISO 14289-1..2) conformance validation.
//!
//! [`check_conformance`] inspects any [`File`] and reports every violated rule in plain words with
//! its standard clause. [`PdfWriter`](super::PdfWriter) also tracks features while streaming pages
//! and refuses to claim any conformance level whose requirements are not met.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use rupdf_color::{IccProfile, IccSpace};
use rupdf_display::StructureRole;
use rupdf_font::encoding::glyph_name_to_unicode;
use rupdf_font::{Font, GlyphId};

use super::options::{Conformance, PdfALevel, PdfUaLevel, Trapped};
use super::xmp::{XmpPacket, parse_xmp_date, validate_xmp_for_pdfa};
use crate::content::{Operation, OperationParser, PathPainting, Properties};
use crate::syntax::{
    Dict, File, ObjRef, Object, PdfDate, PdfString, PdfVersion, Stream, read_name_tree,
};

/// Maximum objects walked in structure or resource graphs to guard against cycles.
const MAX_WALK: usize = 100_000;

/// One broken conformance rule with its exact standard and clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceViolation {
    /// Standard name, such as `"PDF/A-1b"` or `"PDF/UA-1"`.
    pub standard: &'static str,
    /// Clause reference in that standard, such as `"ISO 19005-1, 6.4"`.
    pub clause: &'static str,
    /// Plain-language explanation of the problem.
    pub message: String,
    /// Indirect object involved, if a specific object caused the failure.
    pub object: Option<ObjRef>,
}

impl fmt::Display for ConformanceViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{} ({})] {}", self.standard, self.clause, self.message)?;
        if let Some(id) = self.object {
            write!(f, " (object {id})")?;
        }
        Ok(())
    }
}

/// Complete result of checking a PDF against a [`Conformance`] profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceReport {
    /// The profile checked against.
    pub conformance: Conformance,
    /// Every violated rule found. Empty when the file satisfies all checked rules.
    pub violations: Vec<ConformanceViolation>,
}

impl ConformanceReport {
    /// Creates an empty report for `conformance`.
    #[must_use]
    pub const fn new(conformance: Conformance) -> Self {
        Self {
            conformance,
            violations: Vec::new(),
        }
    }

    /// Returns `true` when `RuPDF`'s built-in checks found zero violations.
    ///
    /// Note that passing `RuPDF`'s built-in checks is not a substitute for full external
    /// verification (such as `veraPDF`).
    #[must_use]
    pub fn is_conformant(&self) -> bool {
        self.violations.is_empty()
    }

    /// Appends a violation.
    pub(super) fn push(
        &mut self,
        standard: &'static str,
        clause: &'static str,
        message: impl Into<String>,
        object: Option<ObjRef>,
    ) {
        self.violations.push(ConformanceViolation {
            standard,
            clause,
            message: message.into(),
            object,
        });
    }
}

impl fmt::Display for ConformanceReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.violations.is_empty() {
            return write!(
                f,
                "{}: no issues detected by RuPDF's built-in checks",
                self.conformance
            );
        }
        writeln!(
            f,
            "{} check found {} violation(s):",
            self.conformance,
            self.violations.len()
        )?;
        for (i, violation) in self.violations.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "  - {violation}")?;
        }
        Ok(())
    }
}

/// Features tracked while [`PdfWriter`](super::PdfWriter) streams pages to disk so conformance
/// can be verified before emitting the catalog and XMP claim.
#[derive(Debug, Default)]
pub(super) struct WriterConformanceState {
    pub(super) uses_transparency: bool,
    pub(super) uses_jpx: bool,
    pub(super) uses_jbig2: bool,
    pub(super) uses_device_gray: bool,
    pub(super) uses_device_rgb: bool,
    pub(super) uses_device_cmyk: bool,
    pub(super) uses_icc_v4: bool,
    pub(super) unembedded_fonts: Vec<String>,
    pub(super) missing_unicode_glyphs: usize,
    pub(super) has_text: bool,
    pub(super) has_structure: bool,
    pub(super) has_untagged_content: bool,
    pub(super) figures_missing_alt: usize,
    pub(super) links_missing_alt: usize,
    pub(super) heading_skips: Vec<(u8, u8)>,
    pub(super) tables_without_headers: usize,
    pub(super) has_attachments: bool,
    pub(super) attachments_missing_af_rel: usize,
    pub(super) attachments_missing_mime: usize,
    pub(super) has_forbidden_actions: bool,
}

/// Document-level context needed to validate conformance when finalizing a PDF.
pub(super) struct ConformanceContext<'a> {
    pub(super) target: Conformance,
    pub(super) version: PdfVersion,
    pub(super) output_intent_space: Option<IccSpace>,
    pub(super) output_intent_v4: bool,
    pub(super) title: Option<&'a str>,
    pub(super) language: Option<&'a str>,
    pub(super) display_doc_title: bool,
}

impl WriterConformanceState {
    /// Checks all rules applicable to `ctx.target` given the document's metadata, output intent,
    /// and viewer preferences.
    pub(super) fn validate(&self, ctx: ConformanceContext<'_>) -> ConformanceReport {
        let ConformanceContext {
            target,
            version,
            output_intent_space,
            output_intent_v4,
            title,
            language,
            display_doc_title,
        } = ctx;
        let mut report = ConformanceReport::new(target);

        if target.required_version().is_none() {
            report.push(
                "PDF/A+UA",
                "ISO 19005 / ISO 14289",
                format!("{target} combines incompatible PDF version requirements"),
                None,
            );
            return report;
        }

        if let Some(pdf_a) = target.pdf_a {
            let std_name = pdf_a.label();
            let required_ver = pdf_a.pdf_version();
            if pdf_a.part() == 1 && version != PdfVersion::new(1, 4) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.2",
                    format!("{std_name} requires PDF version 1.4, found {version}"),
                    None,
                );
            } else if pdf_a.part() == 4 && version != PdfVersion::new(2, 0) {
                report.push(
                    std_name,
                    "ISO 19005-4, 6.1.2",
                    format!("{std_name} requires PDF version 2.0, found {version}"),
                    None,
                );
            } else if version > required_ver {
                report.push(
                    std_name,
                    "ISO 19005-2, 6.1.2",
                    format!("{std_name} requires PDF version <= {required_ver}, found {version}"),
                    None,
                );
            }

            if !pdf_a.allows_transparency() && self.uses_transparency {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.4",
                    format!(
                        "transparency (alpha < 1, non-normal blend modes, soft masks, or transparency groups) is forbidden in {std_name}"
                    ),
                    None,
                );
            }

            if !pdf_a.allows_jpeg2000() && (self.uses_jpx || self.uses_jbig2) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.10",
                    format!(
                        "JPEG 2000 (JPXDecode) and JBIG2 (JBIG2Decode) image streams are forbidden in {std_name}"
                    ),
                    None,
                );
            }

            if pdf_a.part() == 1 && (self.uses_icc_v4 || output_intent_v4) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.2.2",
                    format!("ICC v4 profiles are forbidden in {std_name}; use ICC v2 profiles"),
                    None,
                );
            }

            // Device color spaces require a matching PDF/A OutputIntent.
            check_device_colors(
                &mut report,
                std_name,
                pdf_a,
                self.uses_device_gray,
                self.uses_device_rgb,
                self.uses_device_cmyk,
                output_intent_space,
            );

            for font_name in &self.unembedded_fonts {
                report.push(
                    std_name,
                    match pdf_a.part() {
                        1 => "ISO 19005-1, 6.3.5",
                        4 => "ISO 19005-4, 6.2.10.4",
                        _ => "ISO 19005-2, 6.2.11.4",
                    },
                    format!("font '{font_name}' is not embedded"),
                    None,
                );
            }

            if pdf_a.requires_unicode() && self.missing_unicode_glyphs > 0 {
                report.push(
                    std_name,
                    if pdf_a.part() == 4 {
                        "ISO 19005-4, 6.2.10.7"
                    } else if pdf_a.part() == 1 {
                        "ISO 19005-1, 6.3.8"
                    } else {
                        "ISO 19005-2, 6.2.11.7.2"
                    },
                    format!(
                        "{} glyph(s) lack a valid Unicode mapping in ToUnicode",
                        self.missing_unicode_glyphs
                    ),
                    None,
                );
            }

            if pdf_a.requires_structure() && !self.has_structure {
                report.push(
                    std_name,
                    if pdf_a.part() == 1 {
                        "ISO 19005-1, 6.8.3"
                    } else {
                        "ISO 19005-2, 6.7.3"
                    },
                    format!("{std_name} requires a tagged PDF structure tree (/StructTreeRoot)"),
                    None,
                );
            }

            if self.has_attachments {
                match pdf_a {
                    PdfALevel::A1a | PdfALevel::A1b => report.push(
                        std_name,
                        "ISO 19005-1, 6.1.11",
                        format!("embedded file attachments are forbidden in {std_name}"),
                        None,
                    ),
                    PdfALevel::A2a | PdfALevel::A2b | PdfALevel::A2u => report.push(
                        std_name,
                        "ISO 19005-2, 6.8",
                        "non-PDF/A embedded files are forbidden in PDF/A-2; use PDF/A-3b or PDF/A-4f for arbitrary attachments",
                        None,
                    ),
                    PdfALevel::A4 => report.push(
                        std_name,
                        "ISO 19005-4, 6.8",
                        "embedded files are forbidden in plain PDF/A-4; use PDF/A-4f or PDF/A-3b",
                        None,
                    ),
                    PdfALevel::A3b | PdfALevel::A4e | PdfALevel::A4f => {
                        let clause = if pdf_a.part() == 4 {
                            "ISO 19005-4, 6.8"
                        } else {
                            "ISO 19005-3, 6.8"
                        };
                        if self.attachments_missing_af_rel > 0 {
                            report.push(
                                std_name,
                                clause,
                                "every embedded file must specify /AFRelationship",
                                None,
                            );
                        }
                        if self.attachments_missing_mime > 0 {
                            report.push(
                                std_name,
                                clause,
                                "every embedded file stream must specify a MIME /Subtype",
                                None,
                            );
                        }
                    }
                }
            }

            if self.has_forbidden_actions {
                report.push(
                    std_name,
                    match pdf_a.part() {
                        1 => "ISO 19005-1, 6.6.1",
                        4 => "ISO 19005-4, 6.6.1",
                        _ => "ISO 19005-2, 6.6.1",
                    },
                    "Launch, JavaScript, and other non-archival actions are forbidden in PDF/A",
                    None,
                );
            }
        }

        if let Some(pdf_ua) = target.pdf_ua {
            let std_name = pdf_ua.label();
            let base_clause = if pdf_ua == PdfUaLevel::Ua2 {
                "ISO 14289-2, 8.2"
            } else {
                "ISO 14289-1, 7.1"
            };
            if pdf_ua == PdfUaLevel::Ua2 && version < PdfVersion::new(2, 0) {
                report.push(
                    std_name,
                    "ISO 14289-2, 8.1",
                    format!("PDF/UA-2 requires PDF 2.0, found {version}"),
                    None,
                );
            }
            if !self.has_structure {
                report.push(
                    std_name,
                    base_clause,
                    "document must be a tagged PDF with a non-empty structure tree (/StructTreeRoot)",
                    None,
                );
            }
            if self.has_untagged_content {
                report.push(
                    std_name,
                    base_clause,
                    "all real page content must be enclosed in structure tags or marked as /Artifact",
                    None,
                );
            }
            if title.is_none_or(|t| t.trim().is_empty()) {
                report.push(
                    std_name,
                    base_clause,
                    "document must have a non-empty title in XMP (dc:title)",
                    None,
                );
            }
            if !display_doc_title {
                report.push(
                    std_name,
                    base_clause,
                    "ViewerPreferences must set /DisplayDocTitle true",
                    None,
                );
            }
            if language.is_none_or(|l| l.trim().is_empty()) {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.2.1"
                    } else {
                        "ISO 14289-1, 7.2"
                    },
                    "document catalog must specify a natural language tag (/Lang)",
                    None,
                );
            }
            for font_name in &self.unembedded_fonts {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.21.4.1",
                    format!("font '{font_name}' must be embedded for PDF/UA"),
                    None,
                );
            }
            if self.has_text && self.missing_unicode_glyphs > 0 {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.21.7",
                    format!(
                        "{} glyph(s) cannot be mapped to Unicode",
                        self.missing_unicode_glyphs
                    ),
                    None,
                );
            }
            if self.figures_missing_alt > 0 {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.3",
                    format!(
                        "{} Figure element(s) lack alternate text (/Alt) or /ActualText",
                        self.figures_missing_alt
                    ),
                    None,
                );
            }
            if self.links_missing_alt > 0 {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.18.5",
                    format!(
                        "{} Link annotation(s) lack a /Contents description",
                        self.links_missing_alt
                    ),
                    None,
                );
            }
            for &(from, to) in &self.heading_skips {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.4.2",
                    format!("heading level skipped from H{from} directly to H{to}"),
                    None,
                );
            }
            if self.tables_without_headers > 0 {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.5",
                    format!(
                        "{} Table element(s) have no table header cells (TH)",
                        self.tables_without_headers
                    ),
                    None,
                );
            }
        }

        report
    }
}

/// Inspects `file` against `target` and returns a plain-language [`ConformanceReport`] listing
/// every violated clause.
#[must_use]
pub fn check_conformance(file: &File, target: Conformance) -> ConformanceReport {
    let mut report = ConformanceReport::new(target);

    if target.required_version().is_none() {
        report.push(
            "PDF/A+UA",
            "ISO 19005 / ISO 14289",
            format!("{target} combines incompatible PDF version requirements"),
            None,
        );
        return report;
    }

    let root = file.root();
    let version = file.version();
    let xmp_stream = match file.get(&root, "Metadata") {
        Object::Stream(stream) => Some(stream),
        _ => None,
    };
    let xmp_packet = xmp_stream
        .as_ref()
        .and_then(|s| XmpPacket::parse(&file.stream_bytes(s).data).ok());

    if let Some(pdf_a) = target.pdf_a {
        check_pdf_a_file(
            file,
            &root,
            version,
            pdf_a,
            xmp_stream.as_deref(),
            xmp_packet.as_ref(),
            &mut report,
        );
    }

    if let Some(pdf_ua) = target.pdf_ua {
        check_pdf_ua_file(
            file,
            &root,
            version,
            pdf_ua,
            xmp_stream.as_deref(),
            xmp_packet.as_ref(),
            &mut report,
        );
    }

    report
}

fn check_pdf_a_file(
    file: &File,
    root: &Dict,
    version: PdfVersion,
    pdf_a: PdfALevel,
    xmp_stream: Option<&Stream>,
    xmp: Option<&XmpPacket>,
    report: &mut ConformanceReport,
) {
    let std_name = pdf_a.label();
    let part = pdf_a.part();

    // Encryption forbidden in all PDF/A parts.
    if file.access().is_some() || file.trailer().contains_key("Encrypt") {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.1.3",
                4 => "ISO 19005-4, 6.1.3",
                _ => "ISO 19005-2, 6.1.3",
            },
            "encryption is forbidden in PDF/A files",
            None,
        );
    }

    // File header & binary comment check (ISO 19005-1/2/4, 6.1.2) on materialized PDF bytes.
    // Skip when the file has uncommitted in-memory edits, whose `source()` still holds the
    // pre-edit bytes that `syntax::write` replaces with a fresh `%PDF-x.y` + binary comment.
    if file.changes().next().is_none() {
        check_pdfa_file_header(file.source(), pdf_a, std_name, report);
    }

    // Version check.
    match part {
        1 if version > PdfVersion::new(1, 4) => report.push(
            std_name,
            "ISO 19005-1, 6.1.2",
            format!("{std_name} requires PDF version 1.4 or earlier, found {version}"),
            None,
        ),
        4 if version != PdfVersion::new(2, 0) => report.push(
            std_name,
            "ISO 19005-4, 6.1.2",
            format!("{std_name} requires PDF version 2.0, found {version}"),
            None,
        ),
        2 | 3 if version > PdfVersion::new(1, 7) => report.push(
            std_name,
            "ISO 19005-2, 6.1.2",
            format!("{std_name} requires PDF version 1.7 or earlier, found {version}"),
            None,
        ),
        _ => {}
    }
    if part == 4
        && let Some(raw_cat_ver) = root.get("Version")
    {
        let resolved_ver = file.resolve(raw_cat_ver);
        if !resolved_ver.is_null() {
            let valid_v2 = resolved_ver
                .as_name()
                .is_some_and(|n| n.as_bytes().starts_with(b"2."));
            if !valid_v2 {
                report.push(
                    std_name,
                    "ISO 19005-4, 6.1.12",
                    "PDF/A-4 catalog /Version key must specify a PDF 2.x version",
                    None,
                );
            }
        }
    }

    // Catalog-level forbidden entries: /AA (Additional Actions), /NeedsRendering (PDF/A-2+),
    // /Names /JavaScript, /AcroForm /NeedAppearances or /XFA, and /OCProperties rules.
    if has_forbidden_aa_for_pdfa(file, root, false, part) {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.6.2",
                4 => "ISO 19005-4, 6.6.3",
                _ => "ISO 19005-2, 6.4.2",
            },
            "catalog additional actions (/AA) are forbidden in PDF/A",
            None,
        );
    }
    if part >= 2 && file.get(root, "NeedsRendering").as_bool() == Some(true) {
        report.push(
            std_name,
            if part == 4 {
                "ISO 19005-4, 6.1.12"
            } else {
                "ISO 19005-2, 6.1.13"
            },
            "catalog /NeedsRendering true is forbidden in PDF/A",
            None,
        );
    }
    if let Some(names) = file.get(root, "Names").as_dict()
        && !read_name_tree(file, &file.get(names, "JavaScript")).is_empty()
    {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.6.1",
                4 => "ISO 19005-4, 6.6.1",
                _ => "ISO 19005-2, 6.6.1",
            },
            "document-level /Names /JavaScript scripts are forbidden in PDF/A",
            None,
        );
    }
    if let Some(acro) = file.get(root, "AcroForm").as_dict() {
        let clause_form = match part {
            1 => "ISO 19005-1, 6.9",
            4 => "ISO 19005-4, 6.4.1",
            _ => "ISO 19005-2, 6.4.1",
        };
        if file.get(acro, "NeedAppearances").as_bool() == Some(true) {
            report.push(
                std_name,
                clause_form,
                "/AcroForm /NeedAppearances true is forbidden in PDF/A",
                None,
            );
        }
        if !file.get(acro, "XFA").is_null() {
            report.push(
                std_name,
                clause_form,
                "/AcroForm /XFA dynamic forms are forbidden in PDF/A",
                None,
            );
        }
    }
    check_optional_content_pdfa(file, root, pdf_a, std_name, report);

    // Level A structure checks (ISO 19005-1 6.8 / ISO 19005-2 6.7).
    if pdf_a.requires_structure() {
        let marked = file
            .get(root, "MarkInfo")
            .as_dict()
            .and_then(|d| file.get(d, "Marked").as_bool())
            == Some(true);
        if !marked {
            report.push(
                std_name,
                if part == 1 {
                    "ISO 19005-1, 6.8.2"
                } else {
                    "ISO 19005-2, 6.7.2"
                },
                "Level A requires catalog /MarkInfo << /Marked true >>",
                None,
            );
        }
        let has_struct_tree = file
            .get(root, "StructTreeRoot")
            .as_dict()
            .is_some_and(|sr| sr.contains_key("K"));
        if !has_struct_tree {
            report.push(
                std_name,
                if part == 1 {
                    "ISO 19005-1, 6.8.3"
                } else {
                    "ISO 19005-2, 6.7.3"
                },
                "Level A requires a non-empty /StructTreeRoot logical structure tree",
                None,
            );
        }
    }

    // Trailer /ID is mandatory in PDF/A-2/3/4 (only recommended in PDF/A-1 per ISO 19005-1 6.1.3).
    if part != 1 {
        let has_id = file
            .get(file.trailer(), "ID")
            .as_array()
            .is_some_and(|arr| arr.len() == 2);
        if !has_id {
            report.push(
                std_name,
                if part == 4 {
                    "ISO 19005-4, 6.1.3"
                } else {
                    "ISO 19005-2, 6.1.3"
                },
                "file trailer must contain a two-element /ID array",
                None,
            );
        }
    }

    // OutputIntent validation (catalog-level, plus per-page overrides in PDF/A-4 per
    // ISO 19005-4, 6.2.2 and 6.2.4.3).
    let mut checked_icc_ids: HashSet<u32> = HashSet::new();
    let mut sep_tracker = SeparationTracker::default();
    let (catalog_oi_space, catalog_oi_v4) =
        inspect_output_intents(file, root, pdf_a, std_name, &mut checked_icc_ids, report);
    if part == 1 && catalog_oi_v4 {
        report.push(
            std_name,
            "ISO 19005-1, 6.2.2",
            format!("{std_name} OutputIntent must use an ICC v2 profile, not ICC v4"),
            None,
        );
    }

    // Scan rendered pages, resources, annotations, and objects for forbidden filters,
    // object streams, transparency, transfer functions, image interpolation, annotations,
    // fonts, CIDSet completeness, external files, ICC profiles, Separation/DeviceN consistency,
    // content stream operators, and actions.
    let mut unvisited_device_gray = false;
    let mut unvisited_device_rgb = false;
    let mut unvisited_device_cmyk = false;
    let mut reported_color_spaces: HashSet<&'static str> = HashSet::new();
    let mut found_transparency = false;
    let mut inline_flags = InlineImageFlags::default();
    let mut has_any_piece_info = !file.get(root, "PieceInfo").is_null();
    let mut visited_substreams: HashSet<ObjRef> = HashSet::new();
    let mut visited_pages: HashSet<ObjRef> = HashSet::new();
    let mut checked_extgstates: HashSet<u32> = HashSet::new();
    let mut checked_annots: HashSet<u32> = HashSet::new();
    let mut mask_image_ids: HashSet<u32> = HashSet::new();
    let mut af_referenced_nums: HashSet<u32> = HashSet::new();
    let mut has_inline_af = false;
    let mut collect_af = |dict: &Dict| {
        if let Some(af_obj) = dict.get("AF")
            && let Some(arr) = file.resolve(af_obj).as_array()
        {
            for entry in arr {
                if let Some(r) = entry.as_reference() {
                    af_referenced_nums.insert(r.number);
                } else if entry.as_dict().is_some() {
                    has_inline_af = true;
                }
            }
        }
    };
    collect_af(root);

    // Pre-collect all `/SMask` and `/Mask` target image IDs (so soft-mask DeviceGray streams never
    // trigger false uncalibrated-color alarms regardless of indirect object order) and all
    // referenced `/Metadata` stream IDs (so unreferenced orphan XMP streams left behind by
    // in-memory edits are not validated as live non-catalog metadata).
    let mut referenced_meta_ids: HashSet<u32> = HashSet::new();
    let all_ids = file.object_ids();
    for &id in all_ids.iter().take(MAX_WALK) {
        let obj = file.object(id);
        let obj_dict = match &obj {
            Object::Dict(d) => Some(d.as_ref()),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        };
        if let Some(d) = obj_dict
            && let Some(meta_ref) = d.get("Metadata").and_then(Object::as_reference)
        {
            referenced_meta_ids.insert(meta_ref.number);
        }
        if let Object::Stream(stream) = &obj
            && stream
                .dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "Image")
        {
            if let Some(sm_ref) = stream.dict.get("SMask").and_then(Object::as_reference) {
                mask_image_ids.insert(sm_ref.number);
            }
            if let Some(mask_ref) = stream.dict.get("Mask").and_then(Object::as_reference) {
                mask_image_ids.insert(mask_ref.number);
            }
        }
    }

    let rendered_fonts = collect_rendered_fonts(file);
    let catalog_meta_id = root.get("Metadata").and_then(Object::as_reference);

    // Walk every page in the page tree first (honoring inherited `/Resources`, `/Default*`
    // color-space substitutions, and PDF/A-4 per-page `/OutputIntents`).
    for page_idx in 0..file.page_count() {
        if let Ok(page) = file.page(page_idx) {
            if let Some(pid) = page.id() {
                visited_pages.insert(pid);
            }
            if !file.get(page.dict(), "PieceInfo").is_null() {
                has_any_piece_info = true;
            }
            if has_forbidden_aa_for_pdfa(file, page.dict(), false, part) {
                report.push(
                    std_name,
                    match part {
                        1 => "ISO 19005-1, 6.6.2",
                        4 => "ISO 19005-4, 6.6.3",
                        _ => "ISO 19005-2, 6.4.2",
                    },
                    "page additional actions (/AA) are forbidden in PDF/A",
                    page.id(),
                );
            }
            let page_oi_space = if part == 4 {
                inspect_output_intents(
                    file,
                    page.dict(),
                    pdf_a,
                    std_name,
                    &mut checked_icc_ids,
                    report,
                )
                .0
                .or(catalog_oi_space)
            } else {
                catalog_oi_space
            };
            let mut page_transparency = false;
            let mut page_has_group_cs = false;
            let mut page_effective_space = page_oi_space;
            if let Some(group) = file.get(page.dict(), "Group").as_dict()
                && file
                    .get(group, "S")
                    .as_name()
                    .is_some_and(|n| *n == "Transparency")
            {
                page_transparency = true;
                found_transparency = true;
                if let Some(cs) = group.get("CS") {
                    page_has_group_cs = true;
                    inspect_color_space_rules(
                        file,
                        cs,
                        pdf_a,
                        std_name,
                        &mut checked_icc_ids,
                        &mut sep_tracker,
                        report,
                        0,
                    );
                    let mut g = false;
                    let mut r = false;
                    let mut c = false;
                    note_color_space(file, cs, &mut g, &mut r, &mut c);
                    check_device_colors_dedup(
                        report,
                        &mut reported_color_spaces,
                        std_name,
                        pdf_a,
                        g,
                        r,
                        c,
                        page_oi_space,
                    );
                    if let Some(blend) = resolve_color_space_icc(file, cs) {
                        page_effective_space = Some(blend);
                    }
                }
            }
            let inherited_res = page
                .attribute("Resources")
                .and_then(|o| file.resolve(o).as_dict().cloned());
            let mut page_gray = false;
            let mut page_rgb = false;
            let mut page_cmyk = false;
            walk_page_and_nested_streams(
                file,
                page.dict(),
                inherited_res.as_ref(),
                pdf_a,
                std_name,
                page_effective_space,
                &mut reported_color_spaces,
                &mut visited_substreams,
                &mut checked_extgstates,
                &mut checked_icc_ids,
                &mut sep_tracker,
                &mut mask_image_ids,
                &mut page_gray,
                &mut page_rgb,
                &mut page_cmyk,
                &mut page_transparency,
                &mut inline_flags,
                report,
            );
            found_transparency |= page_transparency;
            check_device_colors_dedup(
                report,
                &mut reported_color_spaces,
                std_name,
                pdf_a,
                page_gray,
                page_rgb,
                page_cmyk,
                page_effective_space,
            );
            if part >= 2 && page_transparency && !page_has_group_cs && page_oi_space.is_none() {
                report.push(
                    std_name,
                    if part == 4 {
                        "ISO 19005-4, 6.2.9"
                    } else {
                        "ISO 19005-2, 6.2.10"
                    },
                    "transparent page must specify a transparency /Group /CS or a GTS_PDFA1 OutputIntent",
                    page.id(),
                );
            }
            check_page_annotations_pdfa(
                file,
                page.dict(),
                pdf_a,
                std_name,
                &mut checked_annots,
                report,
            );
        }
    }

    let mut limit_reported = false;
    for id in all_ids.into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        if !limit_reported && part <= 3 {
            check_object_limits_pdfa(&obj, id, part, std_name, &mut limit_reported, report);
        }
        if let Object::Stream(stream) = &obj {
            let dict = &stream.dict;
            if part == 1 && (dict.is_type("ObjStm") || dict.is_type("XRef")) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.4",
                    format!(
                        "object streams and cross-reference streams are forbidden in {std_name}"
                    ),
                    Some(id),
                );
            }
            if dict.contains_key("F") || dict.contains_key("FFilter") {
                report.push(
                    std_name,
                    match part {
                        1 => "ISO 19005-1, 6.1.7",
                        4 => "ISO 19005-4, 6.1.7",
                        _ => "ISO 19005-2, 6.1.7",
                    },
                    "external stream files (/F) are forbidden in PDF/A",
                    Some(id),
                );
            }
            let filters = file.stream_filters(stream);
            let mut has_jpx = false;
            for filter in &filters {
                if filter.name == "LZWDecode" {
                    report.push(
                        std_name,
                        match part {
                            1 => "ISO 19005-1, 6.1.10",
                            4 => "ISO 19005-4, 6.1.10",
                            _ => "ISO 19005-2, 6.1.10",
                        },
                        "LZWDecode filter is forbidden in PDF/A",
                        Some(id),
                    );
                }
                if filter.name == "Crypt" {
                    report.push(
                        std_name,
                        match part {
                            1 => "ISO 19005-1, 6.1.10",
                            4 => "ISO 19005-4, 6.1.10",
                            _ => "ISO 19005-2, 6.1.10",
                        },
                        "Crypt stream filter is forbidden in PDF/A",
                        Some(id),
                    );
                }
                if filter.name == "JPXDecode" {
                    has_jpx = true;
                }
                if part == 1 && (filter.name == "JPXDecode" || filter.name == "JBIG2Decode") {
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.1.10",
                        format!("{} filter is forbidden in {std_name}", filter.name),
                        Some(id),
                    );
                }
            }
            // Validate referenced non-catalog embedded XMP `/Metadata` streams too (pages, images, forms).
            if dict.is_type("Metadata")
                && catalog_meta_id != Some(id)
                && referenced_meta_ids.contains(&id.number)
            {
                let meta_clause = match part {
                    1 => "ISO 19005-1, 6.7.2",
                    4 => "ISO 19005-4, 6.7.2",
                    _ => "ISO 19005-2, 6.6.2.2",
                };
                if file
                    .get(dict, "Subtype")
                    .as_name()
                    .is_none_or(|n| *n != "XML")
                {
                    report.push(
                        std_name,
                        meta_clause,
                        "/Metadata stream must specify /Subtype /XML",
                        Some(id),
                    );
                }
                if part == 1 && !filters.is_empty() {
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.7.2",
                        "/Metadata XMP stream must not be compressed or filtered in PDF/A-1",
                        Some(id),
                    );
                }
                let raw_xmp = file.stream_bytes(stream).data;
                for issue in validate_xmp_for_pdfa(&raw_xmp, pdf_a) {
                    report.push(std_name, issue.clause, issue.message, Some(id));
                }
            }
            if dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "Image")
            {
                if !file.get(dict, "PieceInfo").is_null() {
                    has_any_piece_info = true;
                }
                if file.get(dict, "Interpolate").as_bool() == Some(true) {
                    report.push(
                        std_name,
                        interpolate_clause(pdf_a),
                        "image /Interpolate true is forbidden in PDF/A",
                        Some(id),
                    );
                }
                if let Some(smid) = file.get(dict, "SMaskInData").as_int()
                    && smid != 0
                    && (part == 1 || !has_jpx)
                {
                    report.push(
                        std_name,
                        if part == 1 {
                            "ISO 19005-1, 6.4"
                        } else if part == 4 {
                            "ISO 19005-4, 6.2.8"
                        } else {
                            "ISO 19005-2, 6.2.10"
                        },
                        "image /SMaskInData != 0 is forbidden for non-JPX images in PDF/A",
                        Some(id),
                    );
                }
                if dict.contains_key("SMask") {
                    found_transparency = true;
                    if let Object::Stream(sm_stream) = file.get(dict, "SMask") {
                        let clause_sm = if part == 1 {
                            "ISO 19005-1, 6.4"
                        } else if part == 4 {
                            "ISO 19005-4, 6.2.9"
                        } else {
                            "ISO 19005-2, 6.2.10"
                        };
                        if let Some(cs_obj) = sm_stream.dict.get("ColorSpace")
                            && file
                                .resolve(cs_obj)
                                .as_name()
                                .is_none_or(|n| *n != "DeviceGray")
                        {
                            report.push(
                                std_name,
                                clause_sm,
                                "image /SMask soft-mask stream must use /DeviceGray color space",
                                Some(id),
                            );
                        }
                        if sm_stream.dict.contains_key("SMask")
                            || sm_stream.dict.contains_key("Mask")
                        {
                            report.push(
                                std_name,
                                clause_sm,
                                "image /SMask stream must not itself contain /SMask or /Mask",
                                Some(id),
                            );
                        }
                    }
                }
                if !visited_substreams.contains(&id)
                    && !mask_image_ids.contains(&id.number)
                    && file.get(dict, "ImageMask").as_bool() != Some(true)
                {
                    let cs_obj = file.get(dict, "ColorSpace");
                    inspect_color_space_rules(
                        file,
                        &cs_obj,
                        pdf_a,
                        std_name,
                        &mut checked_icc_ids,
                        &mut sep_tracker,
                        report,
                        0,
                    );
                    note_color_space(
                        file,
                        &cs_obj,
                        &mut unvisited_device_gray,
                        &mut unvisited_device_rgb,
                        &mut unvisited_device_cmyk,
                    );
                }
            }
            if dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "PS")
            {
                report.push(
                    std_name,
                    match part {
                        1 => "ISO 19005-1, 6.2.5",
                        4 => "ISO 19005-4, 6.2.6",
                        _ => "ISO 19005-2, 6.2.7",
                    },
                    "PostScript XObject (/Subtype /PS) is forbidden in PDF/A",
                    Some(id),
                );
            }
            if dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "Form")
            {
                if !file.get(dict, "PieceInfo").is_null() {
                    has_any_piece_info = true;
                }
                if dict.contains_key("Ref") {
                    report.push(
                        std_name,
                        match part {
                            1 => "ISO 19005-1, 6.2.6",
                            4 => "ISO 19005-4, 6.2.6",
                            _ => "ISO 19005-2, 6.2.6",
                        },
                        "reference Form XObject (/Ref) is forbidden in PDF/A",
                        Some(id),
                    );
                }
                if let Some(group) = file.get(dict, "Group").as_dict()
                    && file
                        .get(group, "S")
                        .as_name()
                        .is_some_and(|n| *n == "Transparency")
                {
                    found_transparency = true;
                }
            }
            // ICC profile streams have /N in 1..=4 without /Subtype /Image.
            if dict.contains_key("N")
                && !dict.contains_key("Subtype")
                && !dict.is_type("ObjStm")
                && checked_icc_ids.insert(id.number)
            {
                let data = file.stream_bytes(stream).data;
                if data.len() >= 128 && &data[36..40] == b"acsp" {
                    validate_icc_profile_bytes(
                        &data,
                        file.get(dict, "N").as_int(),
                        false,
                        pdf_a,
                        Some(id),
                        std_name,
                        report,
                    );
                }
            }
        }

        let Some(dict) = obj.as_dict() else {
            continue;
        };
        collect_af(dict);

        // Engineering 3D / RichMedia checks for PDF/A-4e (ISO 19005-4, 6.9).
        if pdf_a == PdfALevel::A4e
            && let Some(subtype) = file.get(dict, "Subtype").as_name()
        {
            if *subtype == "3D" {
                let stream_ok = match file.get(dict, "3DD") {
                    Object::Stream(stream) => file
                        .get(&stream.dict, "Subtype")
                        .as_name()
                        .is_some_and(|s| matches!(s.as_bytes(), b"U3D" | b"PRC")),
                    _ => false,
                };
                if !stream_ok {
                    report.push(
                        std_name,
                        "ISO 19005-4, 6.9.2",
                        "3D annotation /3DD stream must specify /Subtype /U3D or /PRC in PDF/A-4e",
                        Some(id),
                    );
                }
            } else if *subtype == "RichMedia" && !dict.contains_key("RichMediaContent") {
                report.push(
                    std_name,
                    "ISO 19005-4, 6.9.3",
                    "RichMedia annotation must contain a /RichMediaContent dictionary in PDF/A-4e",
                    Some(id),
                );
            }
        }

        // Additional actions (`/AA`): forbidden in PDF/A-1/2/3; in PDF/A-4 (ISO 19005-4 §6.4.1 &
        // §6.6.3), Widget/Form non-empty `/AA` is forbidden while non-Widget annotations may carry
        // only permitted trigger keys (`E`, `X`, `D`, `U`, `Fo`, `Bl`).
        let is_widget_or_field = dict.contains_key("FT")
            || file
                .get(dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Widget");
        if (dict.is_type("Annot") || dict.contains_key("FT"))
            && has_forbidden_aa_for_pdfa(file, dict, is_widget_or_field, part)
        {
            report.push(
                std_name,
                match part {
                    1 => "ISO 19005-1, 6.6.2",
                    4 => "ISO 19005-4, 6.6.3",
                    _ => "ISO 19005-2, 6.4.2",
                },
                "annotation or form-field additional actions (/AA) are forbidden in PDF/A",
                Some(id),
            );
        }

        // Check ExtGState transparency & forbidden keys (/TR, /TR2, /HT, /BM, /RI, /SMask).
        // Never treat stream dictionaries (such as Image XObjects with `/SMask <image stream>`)
        // or standalone SoftMask dicts (`/Type /Mask`) as `ExtGState` dictionaries.
        let is_soft_mask_dict = dict.is_type("Mask")
            || (dict.contains_key("G")
                && file
                    .get(dict, "S")
                    .as_name()
                    .is_some_and(|n| matches!(n.as_bytes(), b"Alpha" | b"Luminosity")));
        if !matches!(obj, Object::Stream(_))
            && !is_soft_mask_dict
            && !dict.is_type("Page")
            && !dict.is_type("Annot")
            && !dict.is_type("StructElem")
            && (dict.is_type("ExtGState")
                || dict.contains_key("ca")
                || dict.contains_key("CA")
                || dict.contains_key("BM")
                || dict.contains_key("TR")
                || dict.contains_key("TR2")
                || dict.contains_key("SMask"))
            && checked_extgstates.insert(id.number)
        {
            check_extgstate_dict(
                file,
                Some(id),
                dict,
                pdf_a,
                std_name,
                &mut found_transparency,
                report,
            );
        }

        // Check standalone Halftone dicts with forbidden /TransferFunction, /HalftoneName, or type.
        if dict.is_type("Halftone") {
            check_halftone_dict(file, Some(id), dict, pdf_a, std_name, report);
        }

        // Check any orphan Page dicts not visited through the page tree.
        if dict.is_type("Page") && !visited_pages.contains(&id) {
            if !file.get(dict, "PieceInfo").is_null() {
                has_any_piece_info = true;
            }
            if let Some(group) = file.get(dict, "Group").as_dict()
                && file
                    .get(group, "S")
                    .as_name()
                    .is_some_and(|n| *n == "Transparency")
            {
                found_transparency = true;
            }
            let orphan_oi = if part == 4 {
                inspect_output_intents(file, dict, pdf_a, std_name, &mut checked_icc_ids, report)
                    .0
                    .or(catalog_oi_space)
            } else {
                catalog_oi_space
            };
            let own_res = file.get(dict, "Resources").as_dict().cloned();
            let mut orphan_gray = false;
            let mut orphan_rgb = false;
            let mut orphan_cmyk = false;
            walk_page_and_nested_streams(
                file,
                dict,
                own_res.as_ref(),
                pdf_a,
                std_name,
                orphan_oi,
                &mut reported_color_spaces,
                &mut visited_substreams,
                &mut checked_extgstates,
                &mut checked_icc_ids,
                &mut sep_tracker,
                &mut mask_image_ids,
                &mut orphan_gray,
                &mut orphan_rgb,
                &mut orphan_cmyk,
                &mut found_transparency,
                &mut inline_flags,
                report,
            );
            check_device_colors_dedup(
                report,
                &mut reported_color_spaces,
                std_name,
                pdf_a,
                orphan_gray,
                orphan_rgb,
                orphan_cmyk,
                orphan_oi,
            );
            check_page_annotations_pdfa(file, dict, pdf_a, std_name, &mut checked_annots, report);
        }

        // Check rendered fonts: embedding, CIDToGIDMap, CIDSystemInfo, CIDSet, ToUnicode.
        if (dict.is_type("Font") || dict.contains_key("Subtype"))
            && rendered_fonts.indirect_ids.contains(&id.number)
        {
            check_font_dict(file, Some(id), dict, pdf_a, std_name, report);
        }

        // Check actions (skip non-action dictionaries that also carry an `/S` key).
        if !dict.is_type("StructElem")
            && !dict.is_type("OutputIntent")
            && !dict.is_type("Group")
            && let Some(action_type) = file.get(dict, "S").as_name()
        {
            let forbidden_action = match action_type.as_bytes() {
                b"Launch" | b"Sound" | b"Movie" | b"ResetForm" | b"ImportData" | b"JavaScript"
                | b"SetState" | b"NOP" => true,
                b"Hide" if part >= 2 => true,
                b"GoTo3DView" if pdf_a != PdfALevel::A4e => true,
                _ => false,
            };
            if forbidden_action {
                report.push(
                    std_name,
                    match part {
                        1 => "ISO 19005-1, 6.6.1",
                        4 => "ISO 19005-4, 6.6.1",
                        _ => "ISO 19005-2, 6.6.1",
                    },
                    format!(
                        "action type /{} is forbidden in {std_name}",
                        action_type.to_text()
                    ),
                    Some(id),
                );
            }
        }
    }

    if inline_flags.interpolate {
        report.push(
            std_name,
            interpolate_clause(pdf_a),
            "inline image /Interpolate true is forbidden in PDF/A",
            None,
        );
    }
    if inline_flags.lzw {
        let clause = match part {
            1 => "ISO 19005-1, 6.1.10",
            4 => "ISO 19005-4, 6.1.10",
            _ => "ISO 19005-2, 6.1.10",
        };
        report.push(
            std_name,
            clause,
            "LZWDecode filter is forbidden in PDF/A (inline image)",
            None,
        );
    }
    if part == 1 && inline_flags.jpx_or_jbig2 {
        report.push(
            std_name,
            "ISO 19005-1, 6.1.10",
            format!("JPXDecode/JBIG2Decode filter is forbidden in {std_name} (inline image)"),
            None,
        );
    }
    if let Some(op_name) = &inline_flags.undefined_operator {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.2.1",
                4 => "ISO 19005-4, 6.2.2",
                _ => "ISO 19005-2, 6.2.2",
            },
            format!(
                "content stream contains undefined PDF operator '{op_name}' (forbidden even inside BX/EX)"
            ),
            None,
        );
    }
    if inline_flags.invalid_ri {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.2.9",
                4 => "ISO 19005-4, 6.2.4",
                _ => "ISO 19005-2, 6.2.4",
            },
            "content stream `ri` rendering intent must be one of the 4 standard PDF intents",
            None,
        );
    }

    if !pdf_a.allows_transparency() && found_transparency {
        report.push(
            std_name,
            "ISO 19005-1, 6.4",
            format!(
                "transparency (alpha < 1, non-normal blend modes, soft masks, or transparency groups) is forbidden in {std_name}"
            ),
            None,
        );
    }

    check_device_colors_dedup(
        report,
        &mut reported_color_spaces,
        std_name,
        pdf_a,
        unvisited_device_gray,
        unvisited_device_rgb,
        unvisited_device_cmyk,
        catalog_oi_space,
    );

    // Check any direct/inline font dictionaries (for example inline fonts inside page
    // `/Resources`, Form `XObject`s, or annotation `/AP` appearance streams).
    for (owner, inline_dict) in &rendered_fonts.inline_dicts {
        check_font_dict(file, *owner, inline_dict, pdf_a, std_name, report);
    }

    // Check attachments in /Names /EmbeddedFiles.
    let attachments = file
        .get(root, "Names")
        .as_dict()
        .map(|names| read_name_tree(file, &file.get(names, "EmbeddedFiles")))
        .unwrap_or_default();
    if !attachments.is_empty() {
        match pdf_a {
            PdfALevel::A1a | PdfALevel::A1b => report.push(
                std_name,
                "ISO 19005-1, 6.1.11",
                format!("embedded file attachments are forbidden in {std_name}"),
                None,
            ),
            PdfALevel::A2a | PdfALevel::A2b | PdfALevel::A2u => report.push(
                std_name,
                "ISO 19005-2, 6.8",
                "arbitrary embedded files are forbidden in PDF/A-2 unless each attachment is PDF/A",
                None,
            ),
            PdfALevel::A4 => report.push(
                std_name,
                "ISO 19005-4, 6.8",
                "embedded files are forbidden in plain PDF/A-4; use PDF/A-4f or PDF/A-3b",
                None,
            ),
            PdfALevel::A3b | PdfALevel::A4e | PdfALevel::A4f => {
                let clause = if part == 4 {
                    "ISO 19005-4, 6.8"
                } else {
                    "ISO 19005-3, 6.8"
                };
                for (_, val) in &attachments {
                    let is_associated = match val.as_reference() {
                        Some(r) => af_referenced_nums.contains(&r.number),
                        None => has_inline_af,
                    };
                    if !is_associated {
                        report.push(
                            std_name,
                            clause,
                            "embedded file specification must be associated via an /AF array",
                            val.as_reference(),
                        );
                    }
                    let resolved = file.resolve(val);
                    if let Some(fs_dict) = resolved.as_dict() {
                        if !fs_dict.contains_key("AFRelationship") {
                            report.push(
                                std_name,
                                clause,
                                "embedded file specification must include /AFRelationship",
                                val.as_reference(),
                            );
                        }
                        if let Some(ef) = file.get(fs_dict, "EF").as_dict()
                            && let Object::Stream(ef_stream) = file.get(ef, "F")
                            && !ef_stream.dict.contains_key("Subtype")
                        {
                            report.push(
                                std_name,
                                clause,
                                "embedded file stream must specify a MIME /Subtype",
                                val.as_reference(),
                            );
                        }
                    }
                }
            }
        }
    }

    // Check XMP metadata stream.
    let meta_clause = match part {
        1 => "ISO 19005-1, 6.7.2",
        4 => "ISO 19005-4, 6.7.2",
        _ => "ISO 19005-2, 6.6.2.2",
    };
    match xmp_stream {
        None => report.push(
            std_name,
            meta_clause,
            "catalog must contain an XMP /Metadata stream",
            None,
        ),
        Some(stream) => {
            if !stream.dict.is_type("Metadata")
                || file
                    .get(&stream.dict, "Subtype")
                    .as_name()
                    .is_none_or(|n| *n != "XML")
            {
                report.push(
                    std_name,
                    meta_clause,
                    "catalog /Metadata stream must specify /Type /Metadata and /Subtype /XML",
                    None,
                );
            }
            // Only PDF/A-1 forbids filters on /Metadata streams (ISO 19005-1, 6.7.2);
            // PDF/A-2/3/4 allow Flate compression on /Metadata streams.
            if part == 1 && !file.stream_filters(stream).is_empty() {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.7.2",
                    format!(
                        "catalog /Metadata XMP stream must not be compressed or filtered in {std_name}"
                    ),
                    None,
                );
            }
            let raw_xmp = file.stream_bytes(stream).data;
            for issue in validate_xmp_for_pdfa(&raw_xmp, pdf_a) {
                report.push(std_name, issue.clause, issue.message, None);
            }
            match xmp {
                None => report.push(
                    std_name,
                    meta_clause,
                    "catalog /Metadata stream is not a valid XMP packet",
                    None,
                ),
                Some(packet) => {
                    let part_ok = packet.pdfa_part == Some(part);
                    // ISO 19005 requires exact uppercase pdfaid:conformance ("A", "B", "U", "E", "F").
                    let conf_ok = match pdf_a.conformance_letter() {
                        Some(expected) => packet.pdfa_conformance.as_deref() == Some(expected),
                        None => packet.pdfa_conformance.is_none(),
                    };
                    let rev_ok = match pdf_a.revision() {
                        Some(expected_rev) => packet.pdfa_rev.as_deref() == Some(expected_rev),
                        None => true,
                    };
                    if !part_ok || !conf_ok || !rev_ok {
                        let clause = match part {
                            1 => "ISO 19005-1, 6.7.11",
                            4 => "ISO 19005-4, 6.7.3",
                            _ => "ISO 19005-2, 6.6.4",
                        };
                        report.push(
                            std_name,
                            clause,
                            format!(
                                "XMP pdfaid identification does not match {std_name} (found part={:?}, conformance={:?}, rev={:?})",
                                packet.pdfa_part, packet.pdfa_conformance, packet.pdfa_rev
                            ),
                            None,
                        );
                    }
                    check_info_xmp_sync(file, pdf_a, std_name, has_any_piece_info, packet, report);
                }
            }
        }
    }
}

fn check_pdfa_file_header(
    raw: &[u8],
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    if raw.is_empty() {
        return;
    }
    let clause = match pdf_a.part() {
        1 => "ISO 19005-1, 6.1.2",
        4 => "ISO 19005-4, 6.1.2",
        _ => "ISO 19005-2, 6.1.2",
    };
    if !raw.starts_with(b"%PDF-") {
        report.push(
            std_name,
            clause,
            "PDF/A file header must start at byte 0 with '%PDF-'",
            None,
        );
        return;
    }
    if pdf_a.part() == 4 && !raw.starts_with(b"%PDF-2.") {
        report.push(
            std_name,
            clause,
            "PDF/A-4 file header must start with '%PDF-2.'",
            None,
        );
    }
    // Second line must be a comment (`%...`) containing at least 4 binary bytes (>= 0x80).
    let Some(first_eol) = raw.iter().position(|&b| b == b'\r' || b == b'\n') else {
        return;
    };
    let mut pos = first_eol;
    if raw.get(pos) == Some(&b'\r') && raw.get(pos + 1) == Some(&b'\n') {
        pos += 2;
    } else {
        pos += 1;
    }
    let rest = raw.get(pos..).unwrap_or_default();
    let line2_end = rest
        .iter()
        .position(|&b| b == b'\r' || b == b'\n')
        .unwrap_or(rest.len());
    let line2 = &rest[..line2_end];
    let has_binary_comment =
        line2.starts_with(b"%") && line2[1..].iter().filter(|&&b| b >= 0x80).count() >= 4;
    if !has_binary_comment {
        report.push(
            std_name,
            clause,
            "PDF/A file header must be followed by a binary comment containing at least 4 bytes >= 0x80",
            None,
        );
    }
}

fn inspect_output_intents(
    file: &File,
    owner: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    checked_icc_ids: &mut HashSet<u32>,
    report: &mut ConformanceReport,
) -> (Option<IccSpace>, bool) {
    let clause = match pdf_a.part() {
        1 => "ISO 19005-1, 6.2.2",
        4 => "ISO 19005-4, 6.2.2",
        _ => "ISO 19005-2, 6.2.2",
    };
    let mut space: Option<IccSpace> = None;
    let mut has_v4 = false;
    let mut pdfa_oi_count = 0usize;
    let mut profile_ref: Option<ObjRef> = None;
    if let Object::Array(intents) = file.get(owner, "OutputIntents") {
        for item in intents.iter() {
            let resolved = file.resolve(item);
            let Some(dict) = resolved.as_dict() else {
                continue;
            };
            if let Some(dest_ref) = dict.get("DestOutputProfile").and_then(Object::as_reference) {
                if let Some(prev_ref) = profile_ref {
                    if prev_ref != dest_ref && pdf_a.part() >= 2 {
                        report.push(
                            std_name,
                            clause,
                            "multiple OutputIntents in the same dictionary must share the same /DestOutputProfile stream",
                            item.as_reference(),
                        );
                    }
                } else {
                    profile_ref = Some(dest_ref);
                }
            }
            let is_pdfa_oi = file
                .get(dict, "S")
                .as_name()
                .is_some_and(|n| *n == "GTS_PDFA1");
            if !is_pdfa_oi {
                continue;
            }
            pdfa_oi_count += 1;
            let dest_obj_ref = dict.get("DestOutputProfile").and_then(Object::as_reference);
            if let Object::Stream(profile_stream) = file.get(dict, "DestOutputProfile") {
                let bytes = file.stream_bytes(&profile_stream).data;
                if dest_obj_ref.is_none_or(|r| checked_icc_ids.insert(r.number)) {
                    validate_icc_profile_bytes(
                        &bytes,
                        file.get(&profile_stream.dict, "N").as_int(),
                        true,
                        pdf_a,
                        dest_obj_ref.or_else(|| item.as_reference()),
                        std_name,
                        report,
                    );
                }
                if let Ok(profile) = IccProfile::parse(&bytes) {
                    if space.is_none() {
                        space = Some(profile.space());
                    }
                    if profile.version().0 >= 4 {
                        has_v4 = true;
                    }
                }
            }
        }
    }
    if pdfa_oi_count > 1 {
        report.push(
            std_name,
            clause,
            "at most one GTS_PDFA1 OutputIntent is permitted in a single /OutputIntents array",
            None,
        );
    }
    (space, has_v4)
}

/// Validates an embedded ICC profile stream header (signature, version cap, device class, color
/// space vs `/N`, and full parseability) for both `OutputIntent` `/DestOutputProfile` and
/// `ICCBased` color spaces (ISO 19005-1 6.2.2, ISO 19005-2/4 6.2.4.2).
fn validate_icc_profile_bytes(
    bytes: &[u8],
    declared_n: Option<i64>,
    is_output_intent: bool,
    pdf_a: PdfALevel,
    id: Option<ObjRef>,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let part = pdf_a.part();
    let clause = if is_output_intent {
        match part {
            1 => "ISO 19005-1, 6.2.2",
            4 => "ISO 19005-4, 6.2.2",
            _ => "ISO 19005-2, 6.2.2",
        }
    } else {
        match part {
            1 => "ISO 19005-1, 6.2.2",
            4 => "ISO 19005-4, 6.2.4.2",
            _ => "ISO 19005-2, 6.2.4.2",
        }
    };
    if bytes.len() < 128 || &bytes[36..40] != b"acsp" {
        report.push(
            std_name,
            clause,
            "embedded ICC profile stream has an invalid header or missing 'acsp' signature",
            id,
        );
        return;
    }

    let major = bytes[8];
    let minor_bcd = bytes[9];
    let version_ok = match part {
        1 => major < 4,
        2 | 3 => major < 4 || (major == 4 && minor_bcd <= 0x20),
        _ => major < 4 || (major == 4 && minor_bcd <= 0x40),
    };
    if !version_ok {
        let minor_hi = minor_bcd >> 4;
        let minor_lo = minor_bcd & 0x0F;
        report.push(
            std_name,
            clause,
            format!(
                "embedded ICC profile version {major}.{minor_hi}.{minor_lo} exceeds the limit allowed in {std_name}"
            ),
            id,
        );
    }

    let device_class = &bytes[12..16];
    let class_ok = if is_output_intent {
        matches!(device_class, b"prtr" | b"mntr")
    } else {
        matches!(device_class, b"mntr" | b"prtr" | b"scnr" | b"spac")
    };
    if !class_ok {
        let class_str = String::from_utf8_lossy(device_class);
        report.push(
            std_name,
            clause,
            format!("embedded ICC profile has disallowed device class '{class_str}'"),
            id,
        );
    }

    let color_space = &bytes[16..20];
    let expected_n: Option<i64> = match color_space {
        b"GRAY" => Some(1),
        b"RGB " => Some(3),
        b"CMYK" => Some(4),
        b"Lab " => Some(3),
        _ => None,
    };
    if is_output_intent && !matches!(color_space, b"GRAY" | b"RGB " | b"CMYK") {
        let cs_str = String::from_utf8_lossy(color_space);
        report.push(
            std_name,
            clause,
            format!(
                "OutputIntent ICC profile must use GRAY, RGB, or CMYK color space, found '{cs_str}'"
            ),
            id,
        );
    }
    if let (Some(decl), Some(exp)) = (declared_n, expected_n)
        && decl != exp
    {
        report.push(
            std_name,
            clause,
            format!("ICC profile stream /N ({decl}) does not match profile color space components ({exp})"),
            id,
        );
    }

    if IccProfile::parse(bytes).is_err() {
        report.push(
            std_name,
            clause,
            "embedded ICC profile stream could not be parsed as a valid ICC profile",
            id,
        );
    }
}

fn check_optional_content_pdfa(
    file: &File,
    root: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let oc_obj = file.get(root, "OCProperties");
    if oc_obj.is_null() {
        return;
    }
    if pdf_a.part() == 1 {
        report.push(
            std_name,
            "ISO 19005-1, 6.2.9",
            "optional content (/OCProperties) is forbidden in PDF/A-1",
            None,
        );
        return;
    }
    let clause = if pdf_a.part() == 4 {
        "ISO 19005-4, 6.2.9"
    } else {
        "ISO 19005-2, 6.9"
    };
    let Some(oc) = oc_obj.as_dict() else {
        report.push(std_name, clause, "/OCProperties must be a dictionary", None);
        return;
    };
    let d_obj = file.get(oc, "D");
    let Some(d_dict) = d_obj.as_dict() else {
        report.push(
            std_name,
            clause,
            "/OCProperties must contain a default /D configuration dictionary",
            None,
        );
        return;
    };
    if !file.get(d_dict, "AS").is_null() {
        report.push(
            std_name,
            clause,
            "/OCProperties /D configuration must not contain an /AS usage-application array",
            None,
        );
    }
    if file
        .get(d_dict, "BaseState")
        .as_name()
        .is_some_and(|n| *n == "Unchanged")
    {
        report.push(
            std_name,
            clause,
            "/OCProperties /D /BaseState must not be /Unchanged",
            None,
        );
    }
    if let Object::Array(ocgs) = file.get(oc, "OCGs") {
        for ocg in ocgs.iter() {
            let resolved = file.resolve(ocg);
            if let Some(ocg_dict) = resolved.as_dict() {
                let has_name = file
                    .get(ocg_dict, "Name")
                    .as_string()
                    .is_some_and(|s| !s.to_text().trim().is_empty());
                if !has_name {
                    report.push(
                        std_name,
                        clause,
                        "every optional content group in /OCProperties /OCGs must have a non-empty /Name",
                        ocg.as_reference(),
                    );
                }
            }
        }
    }

    let mut seen_names: HashSet<String> = HashSet::new();
    let has_d_name = file
        .get(d_dict, "Name")
        .as_string()
        .map(PdfString::to_text)
        .filter(|s| !s.is_empty());
    if let Some(d_name) = &has_d_name {
        seen_names.insert(d_name.clone());
    }
    if let Object::Array(configs) = file.get(oc, "Configs") {
        if !configs.is_empty() && has_d_name.is_none() {
            report.push(
                std_name,
                clause,
                "/OCProperties /D configuration must specify a non-empty /Name when /Configs is present",
                None,
            );
        }
        for cfg in configs.iter() {
            let resolved = file.resolve(cfg);
            let Some(cfg_dict) = resolved.as_dict() else {
                continue;
            };
            if !file.get(cfg_dict, "AS").is_null() {
                report.push(
                    std_name,
                    clause,
                    "/OCProperties /Configs entry must not contain an /AS array",
                    cfg.as_reference(),
                );
            }
            let name = file
                .get(cfg_dict, "Name")
                .as_string()
                .map(PdfString::to_text)
                .filter(|s| !s.is_empty());
            match name {
                None => report.push(
                    std_name,
                    clause,
                    "every /OCProperties /Configs dictionary must specify a non-empty /Name",
                    cfg.as_reference(),
                ),
                Some(n) => {
                    if !seen_names.insert(n.clone()) {
                        report.push(
                            std_name,
                            clause,
                            format!(
                                "duplicate optional content configuration /Name '{n}' in /OCProperties"
                            ),
                            cfg.as_reference(),
                        );
                    }
                }
            }
        }
    }

    // If /D /Order is present, every OCG listed in /OCProperties /OCGs must appear in /Order.
    if let Object::Array(order) = file.get(d_dict, "Order")
        && let Object::Array(ocgs) = file.get(oc, "OCGs")
    {
        let mut ordered_refs: HashSet<u32> = HashSet::new();
        collect_order_refs(file, &order, &mut ordered_refs, 0);
        for ocg in ocgs.iter() {
            if let Some(ocg_ref) = ocg.as_reference()
                && !ordered_refs.contains(&ocg_ref.number)
            {
                report.push(
                    std_name,
                    clause,
                    "every OCG in /OCProperties /OCGs must appear in /D /Order",
                    Some(ocg_ref),
                );
            }
        }
    }
}

fn collect_order_refs(file: &File, items: &[Object], out: &mut HashSet<u32>, depth: usize) {
    if depth > 32 {
        return;
    }
    for item in items {
        if let Some(r) = item.as_reference() {
            out.insert(r.number);
        }
        if let Object::Array(nested) = file.resolve(item) {
            collect_order_refs(file, &nested, out, depth + 1);
        }
    }
}

fn check_object_limits_pdfa(
    obj: &Object,
    id: ObjRef,
    part: u8,
    std_name: &'static str,
    reported: &mut bool,
    report: &mut ConformanceReport,
) {
    let clause = if part == 1 {
        "ISO 19005-1, 6.1.12"
    } else {
        "ISO 19005-2, 6.1.13"
    };
    let max_str = if part == 1 { 65_535 } else { 32_767 };
    let mut stack = vec![(obj, 0usize)];
    let mut steps = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        steps += 1;
        if steps > 4_096 || depth > 32 || *reported {
            break;
        }
        match cur {
            Object::Int(n) if *n < i64::from(i32::MIN) || *n > i64::from(i32::MAX) => {
                report.push(
                    std_name,
                    clause,
                    format!("integer value {n} exceeds PDF/A 32-bit implementation limit"),
                    Some(id),
                );
                *reported = true;
            }
            Object::Name(name) if name.as_bytes().len() > 127 => {
                report.push(
                    std_name,
                    clause,
                    "PDF name length exceeds 127-byte implementation limit",
                    Some(id),
                );
                *reported = true;
            }
            Object::String(s) if s.as_bytes().len() > max_str => {
                report.push(
                    std_name,
                    clause,
                    format!("PDF string length exceeds {max_str}-byte implementation limit"),
                    Some(id),
                );
                *reported = true;
            }
            Object::Array(items) => {
                if part == 1 && items.len() > 8_191 {
                    report.push(
                        std_name,
                        clause,
                        "PDF array exceeds 8191-element PDF/A-1 implementation limit",
                        Some(id),
                    );
                    *reported = true;
                }
                if items
                    .first()
                    .and_then(Object::as_name)
                    .is_some_and(|n| *n == "DeviceN")
                    && let Some(Object::Array(names)) = items.get(1)
                {
                    let max_colorants = if part == 1 { 8 } else { 32 };
                    if names.len() > max_colorants {
                        report.push(
                            std_name,
                            clause,
                            format!(
                                "DeviceN color space exceeds {max_colorants}-colorant PDF/A implementation limit"
                            ),
                            Some(id),
                        );
                        *reported = true;
                    }
                }
                for item in items.iter().take(256) {
                    stack.push((item, depth + 1));
                }
            }
            Object::Dict(dict) => {
                if part == 1 && dict.len() > 4_095 {
                    report.push(
                        std_name,
                        clause,
                        "PDF dictionary exceeds 4095-entry PDF/A-1 implementation limit",
                        Some(id),
                    );
                    *reported = true;
                }
                for (k, v) in dict.iter().take(256) {
                    if k.as_bytes().len() > 127 {
                        report.push(
                            std_name,
                            clause,
                            "PDF dictionary key exceeds 127-byte implementation limit",
                            Some(id),
                        );
                        *reported = true;
                        break;
                    }
                    stack.push((v, depth + 1));
                }
            }
            Object::Stream(stream) => {
                for (k, v) in stream.dict.iter().take(256) {
                    if k.as_bytes().len() > 127 {
                        report.push(
                            std_name,
                            clause,
                            "PDF stream dictionary key exceeds 127-byte implementation limit",
                            Some(id),
                        );
                        *reported = true;
                        break;
                    }
                    stack.push((v, depth + 1));
                }
            }
            _ => {}
        }
    }
}

fn check_halftone_dict(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let clause = transfer_clause(pdf_a);
    if let Some(ht_type) = file.get(dict, "HalftoneType").as_int()
        && !matches!(ht_type, 1 | 5)
    {
        report.push(
            std_name,
            clause,
            format!(
                "HalftoneType {ht_type} is forbidden in PDF/A (only types 1 and 5 are allowed)"
            ),
            id,
        );
    }
    if !file.get(dict, "HalftoneName").is_null() {
        report.push(
            std_name,
            clause,
            "/HalftoneName is forbidden in PDF/A halftone dictionaries",
            id,
        );
    }
    if let Some(tf) = dict.get("TransferFunction") {
        let resolved = file.resolve(tf);
        if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Default") {
            report.push(
                std_name,
                clause,
                "non-Default /TransferFunction in halftone dictionary is forbidden in PDF/A",
                id,
            );
        }
    }
}

const fn interpolate_clause(pdf_a: PdfALevel) -> &'static str {
    match pdf_a.part() {
        1 => "ISO 19005-1, 6.2.4",
        4 => "ISO 19005-4, 6.2.7",
        _ => "ISO 19005-2, 6.2.8",
    }
}

const fn transfer_clause(pdf_a: PdfALevel) -> &'static str {
    match pdf_a.part() {
        1 => "ISO 19005-1, 6.2.8",
        4 => "ISO 19005-4, 6.2.5",
        _ => "ISO 19005-2, 6.2.5",
    }
}

const STANDARD_BLEND_MODES: [&[u8]; 17] = [
    b"Normal",
    b"Compatible",
    b"Multiply",
    b"Screen",
    b"Overlay",
    b"Darken",
    b"Lighten",
    b"ColorDodge",
    b"ColorBurn",
    b"HardLight",
    b"SoftLight",
    b"Difference",
    b"Exclusion",
    b"Hue",
    b"Saturation",
    b"Color",
    b"Luminosity",
];

/// Checks an `ExtGState` dictionary (indirect or inline) for PDF/A-1 transparency, PDF/A-2+
/// blend mode / soft-mask / rendering-intent validity, and forbidden transfer functions (`/TR`,
/// non-Default `/TR2`, and `/HT`).
fn check_extgstate_dict(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    found_transparency: &mut bool,
    report: &mut ConformanceReport,
) {
    let part = pdf_a.part();
    let clause_trans = if part == 4 {
        "ISO 19005-4, 6.2.9"
    } else {
        "ISO 19005-2, 6.2.10"
    };
    if let Some(ca) = file.get(dict, "ca").as_f64() {
        if ca < 1.0 - 1e-6 {
            *found_transparency = true;
        }
        if part >= 2 && !(0.0..=1.0).contains(&ca) {
            report.push(
                std_name,
                clause_trans,
                format!("ExtGState /ca alpha ({ca}) must be in 0.0..=1.0"),
                id,
            );
        }
    }
    if let Some(ca) = file.get(dict, "CA").as_f64() {
        if ca < 1.0 - 1e-6 {
            *found_transparency = true;
        }
        if part >= 2 && !(0.0..=1.0).contains(&ca) {
            report.push(
                std_name,
                clause_trans,
                format!("ExtGState /CA alpha ({ca}) must be in 0.0..=1.0"),
                id,
            );
        }
    }
    if let Some(bm_raw) = dict.get("BM") {
        let bm_obj = file.resolve(bm_raw);
        let non_normal = match &bm_obj {
            Object::Name(bm) => *bm != "Normal" && *bm != "Compatible",
            Object::Array(items) => items.iter().any(|it| {
                file.resolve(it)
                    .as_name()
                    .is_none_or(|bm| *bm != "Normal" && *bm != "Compatible")
            }),
            _ => false,
        };
        if non_normal {
            *found_transparency = true;
        }
        if part >= 2 {
            let clause_bm = if part == 4 {
                "ISO 19005-4, 6.2.8"
            } else {
                "ISO 19005-2, 6.2.10"
            };
            match &bm_obj {
                Object::Name(bm) if STANDARD_BLEND_MODES.contains(&bm.as_bytes()) => {}
                Object::Null => {}
                _ => report.push(
                    std_name,
                    clause_bm,
                    "ExtGState /BM must be a single standard PDF blend mode name in PDF/A",
                    id,
                ),
            }
        }
    }
    if let Some(ri) = dict.get("RI") {
        let resolved = file.resolve(ri);
        if !resolved.is_null() {
            let valid_ri = resolved.as_name().is_some_and(|n| {
                matches!(
                    n.as_bytes(),
                    b"RelativeColorimetric"
                        | b"AbsoluteColorimetric"
                        | b"Perceptual"
                        | b"Saturation"
                )
            });
            if !valid_ri {
                report.push(
                    std_name,
                    match part {
                        1 => "ISO 19005-1, 6.2.9",
                        4 => "ISO 19005-4, 6.2.4",
                        _ => "ISO 19005-2, 6.2.4",
                    },
                    "ExtGState /RI rendering intent must be one of the 4 standard PDF intents",
                    id,
                );
            }
        }
    }
    if let Some(smask) = dict.get("SMask") {
        let resolved = file.resolve(smask);
        if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "None") {
            *found_transparency = true;
            if part >= 2
                && let Object::Dict(sm_dict) = &resolved
            {
                let sm_s = file.get(sm_dict, "S").as_name().cloned();
                let valid_sm_s = sm_s
                    .as_ref()
                    .is_some_and(|n| matches!(n.as_bytes(), b"Alpha" | b"Luminosity"));
                if !valid_sm_s {
                    report.push(
                        std_name,
                        clause_trans,
                        "ExtGState /SMask /S subtype must be /Alpha or /Luminosity in PDF/A",
                        id,
                    );
                }
                if let Some(tr) = sm_dict.get("TR") {
                    let tr_res = file.resolve(tr);
                    if !tr_res.is_null() && tr_res.as_name().is_none_or(|n| *n != "Identity") {
                        report.push(
                            std_name,
                            clause_trans,
                            "ExtGState /SMask /TR must be /Identity when present in PDF/A",
                            id,
                        );
                    }
                }
                if let Object::Stream(g_stream) = file.get(sm_dict, "G") {
                    let g_group = file.get(&g_stream.dict, "Group");
                    let g_group_dict = g_group.as_dict();
                    let has_trans_group = g_group_dict
                        .and_then(|g| file.get(g, "S").as_name().cloned())
                        .is_some_and(|s| s == "Transparency");
                    if !has_trans_group {
                        report.push(
                            std_name,
                            clause_trans,
                            "ExtGState /SMask /G Form XObject must have /Group << /S /Transparency >>",
                            id,
                        );
                    } else if sm_s.as_ref().is_some_and(|n| *n == "Luminosity")
                        && g_group_dict.is_some_and(|g| file.get(g, "CS").is_null())
                    {
                        report.push(
                            std_name,
                            clause_trans,
                            "Luminosity ExtGState /SMask /G transparency group must specify /CS",
                            id,
                        );
                    }
                }
            }
        }
    }
    // ISO 19005-1 6.2.8 / 19005-2 6.2.5 / 19005-4 6.2.5: `/TR` is strictly forbidden in PDF/A
    // (even `/TR /Identity`), and `/TR2` is permitted only with value `/Default`.
    if let Some(tr) = dict.get("TR")
        && !file.resolve(tr).is_null()
    {
        report.push(
            std_name,
            transfer_clause(pdf_a),
            "transfer function (/TR) is forbidden in PDF/A",
            id,
        );
    }
    if let Some(tr2) = dict.get("TR2") {
        let resolved = file.resolve(tr2);
        if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Default") {
            report.push(
                std_name,
                transfer_clause(pdf_a),
                "non-Default transfer function (/TR2) is forbidden in PDF/A",
                id,
            );
        }
    }
    if let Some(ht) = dict.get("HT") {
        let resolved = file.resolve(ht);
        if let Some(ht_dict) = resolved.as_dict() {
            check_halftone_dict(file, id, ht_dict, pdf_a, std_name, report);
        }
    }
}

/// Validates PDF/A annotation subtypes, `/F` flags, and `/AP` appearance dictionaries on a page.
fn check_page_annotations_pdfa(
    file: &File,
    page_dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    checked_annots: &mut HashSet<u32>,
    report: &mut ConformanceReport,
) {
    let Object::Array(annots) = file.get(page_dict, "Annots") else {
        return;
    };
    let part = pdf_a.part();
    let clause_type = match part {
        1 => "ISO 19005-1, 6.5.2",
        4 => "ISO 19005-4, 6.3.1",
        _ => "ISO 19005-2, 6.3.1",
    };
    let clause_flags = match part {
        1 => "ISO 19005-1, 6.5.3",
        4 => "ISO 19005-4, 6.3.2",
        _ => "ISO 19005-2, 6.3.2",
    };
    let clause_ap = match part {
        1 => "ISO 19005-1, 6.5.3",
        4 => "ISO 19005-4, 6.3.3",
        _ => "ISO 19005-2, 6.3.3",
    };

    for item in annots.iter() {
        let annot_ref = item.as_reference();
        if let Some(id) = annot_ref
            && !checked_annots.insert(id.number)
        {
            continue;
        }
        let resolved = file.resolve(item);
        let Some(adict) = resolved.as_dict() else {
            continue;
        };
        let subtype_obj = file.get(adict, "Subtype");
        let subtype = subtype_obj
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();

        // 1. Forbidden annotation subtypes.
        let subtype_forbidden = match subtype.as_str() {
            "Sound" | "Movie" | "Screen" => true,
            "Watermark" => part == 1,
            "3D" | "RichMedia" => pdf_a != PdfALevel::A4e,
            "FileAttachment" => matches!(pdf_a, PdfALevel::A1a | PdfALevel::A1b | PdfALevel::A4),
            _ => false,
        };
        if subtype_forbidden {
            report.push(
                std_name,
                clause_type,
                format!("annotation subtype /{subtype} is forbidden in {std_name}"),
                annot_ref,
            );
        }

        // 2. Annotation /F flags (Print bit 4 required for non-Popup; Invisible=1, Hidden=2,
        // NoView=32, and ToggleNoView=256 in PDF/A-2+ must be clear).
        let is_popup = subtype == "Popup";
        match file.get(adict, "F").as_int() {
            None => {
                if !is_popup || part == 1 {
                    report.push(
                        std_name,
                        clause_flags,
                        "annotation dictionary must contain the /F flags key",
                        annot_ref,
                    );
                }
            }
            Some(flags) => {
                let forbidden_mask = if part == 1 {
                    1 | 2 | 32
                } else {
                    1 | 2 | 32 | 256
                };
                if flags & forbidden_mask != 0 {
                    report.push(
                        std_name,
                        clause_flags,
                        format!(
                            "annotation /F flags ({flags}) must not set Invisible, Hidden, NoView, or ToggleNoView"
                        ),
                        annot_ref,
                    );
                }
                if !is_popup && flags & 4 == 0 {
                    report.push(
                        std_name,
                        clause_flags,
                        format!("annotation /F flags ({flags}) must set the Print bit (4)"),
                        annot_ref,
                    );
                }
            }
        }

        // 3. Appearance stream dictionary /AP.
        let zero_area = is_zero_area_rect(file, adict);
        let requires_ap = !is_popup && subtype != "Link" && !zero_area;
        let ap_obj = file.get(adict, "AP");
        match ap_obj.as_dict() {
            None => {
                if requires_ap {
                    report.push(
                        std_name,
                        clause_ap,
                        format!(
                            "annotation (/{subtype}) with non-zero /Rect must have an /AP appearance dictionary"
                        ),
                        annot_ref,
                    );
                }
            }
            Some(ap) => {
                if !ap.contains_key("N") {
                    report.push(
                        std_name,
                        clause_ap,
                        "annotation /AP dictionary must contain a normal (/N) appearance entry",
                        annot_ref,
                    );
                }
                if part == 1 && (ap.contains_key("R") || ap.contains_key("D")) {
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.5.3",
                        "PDF/A-1 annotation /AP dictionary must contain only /N (no /R or /D)",
                        annot_ref,
                    );
                }
                if let Object::Dict(n_subdict) = file.get(ap, "N")
                    && !zero_area
                    && !is_popup
                {
                    let as_name = file.get(adict, "AS").as_name().cloned();
                    let matches_state = as_name
                        .as_ref()
                        .is_some_and(|name| n_subdict.contains_key(&name.to_text()));
                    if !matches_state {
                        report.push(
                            std_name,
                            clause_ap,
                            "annotation with an /AP /N subdictionary must specify a matching /AS appearance state",
                            annot_ref,
                        );
                    }
                }
            }
        }
    }
}

fn is_zero_area_rect(file: &File, annot: &Dict) -> bool {
    let Object::Array(rect) = file.get(annot, "Rect") else {
        return false;
    };
    if rect.len() < 4 {
        return false;
    }
    let vals: Vec<f64> = rect
        .iter()
        .take(4)
        .filter_map(|v| file.resolve(v).as_f64())
        .collect();
    if vals.len() < 4 {
        return false;
    }
    (vals[2] - vals[0]).abs() <= 1e-6 || (vals[3] - vals[1]).abs() <= 1e-6
}

fn has_standard_unicode_encoding(file: &File, dict: &Dict, subtype: &[u8]) -> bool {
    let enc = file.get(dict, "Encoding");
    match enc {
        Object::Null => {
            // Type1 fonts with omitted /Encoding use their built-in AGL encoding per ISO 19005.
            matches!(subtype, b"Type1" | b"MMType1")
        }
        Object::Name(n) => matches!(
            n.as_bytes(),
            b"WinAnsiEncoding" | b"MacRomanEncoding" | b"MacExpertEncoding"
        ),
        Object::Dict(enc_dict) => {
            let base_ok = match file.get(&enc_dict, "BaseEncoding") {
                Object::Null => matches!(subtype, b"Type1" | b"MMType1" | b"TrueType"),
                Object::Name(n) => matches!(
                    n.as_bytes(),
                    b"WinAnsiEncoding"
                        | b"MacRomanEncoding"
                        | b"MacExpertEncoding"
                        | b"StandardEncoding"
                ),
                _ => false,
            };
            if !base_ok {
                return false;
            }
            if let Object::Array(diffs) = file.get(&enc_dict, "Differences") {
                for item in diffs.iter() {
                    if let Some(name) = file.resolve(item).as_name() {
                        let text = name.to_text();
                        if text != ".notdef" && glyph_name_to_unicode(&text).is_none() {
                            return false;
                        }
                    }
                }
            }
            true
        }
        _ => false,
    }
}

fn type0_has_predefined_unicode_mapping(file: &File, dict: &Dict) -> bool {
    if let Some(enc) = file.get(dict, "Encoding").as_name() {
        let name = enc.to_text();
        if (name.starts_with("Uni") && (name.contains("UTF16") || name.contains("UTF8")))
            || name.ends_with("-UCS2")
        {
            return true;
        }
    }
    if let Object::Array(descendants) = file.get(dict, "DescendantFonts")
        && let Some(first) = descendants.first()
        && let Some(cid_dict) = file.resolve(first).as_dict()
        && let Some(csi) = file.get(cid_dict, "CIDSystemInfo").as_dict()
    {
        let reg = file
            .get(csi, "Registry")
            .as_string()
            .map(PdfString::to_text);
        let ord = file
            .get(csi, "Ordering")
            .as_string()
            .map(PdfString::to_text);
        if reg.as_deref() == Some("Adobe")
            && matches!(ord.as_deref(), Some("Japan1" | "GB1" | "CNS1" | "Korea1"))
        {
            return true;
        }
    }
    false
}

fn check_type0_cmap_cidsysteminfo(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    std_name: &'static str,
    clause: &'static str,
    report: &mut ConformanceReport,
) {
    let Object::Stream(cmap_stream) = file.get(dict, "Encoding") else {
        return;
    };
    let csi_obj = file.get(&cmap_stream.dict, "CIDSystemInfo");
    let Some(cmap_csi) = csi_obj.as_dict() else {
        return;
    };
    let cmap_reg = file
        .get(cmap_csi, "Registry")
        .as_string()
        .map(PdfString::to_text);
    let cmap_ord = file
        .get(cmap_csi, "Ordering")
        .as_string()
        .map(PdfString::to_text);
    if let Object::Array(descendants) = file.get(dict, "DescendantFonts")
        && let Some(first) = descendants.first()
        && let Some(cid_dict) = file.resolve(first).as_dict()
        && let Some(cid_csi) = file.get(cid_dict, "CIDSystemInfo").as_dict()
    {
        let cid_reg = file
            .get(cid_csi, "Registry")
            .as_string()
            .map(PdfString::to_text);
        let cid_ord = file
            .get(cid_csi, "Ordering")
            .as_string()
            .map(PdfString::to_text);
        if cmap_reg.is_some() && cid_reg.is_some() && (cmap_reg != cid_reg || cmap_ord != cid_ord) {
            report.push(
                std_name,
                clause,
                format!(
                    "Type0 custom CMap /CIDSystemInfo ({:?}-{:?}) disagrees with descendant CIDFont ({:?}-{:?})",
                    cmap_reg, cmap_ord, cid_reg, cid_ord
                ),
                id,
            );
        }
    }
}

fn tounicode_has_forbidden_codepoints(file: &File, dict: &Dict) -> bool {
    let Object::Stream(stream) = file.get(dict, "ToUnicode") else {
        return false;
    };
    let data = file.stream_bytes(&stream).data;
    let Ok(text) = std::str::from_utf8(&data) else {
        return false;
    };
    let mut in_bfchar = false;
    let mut in_bfrange = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.ends_with("beginbfchar") {
            in_bfchar = true;
            continue;
        }
        if trimmed == "endbfchar" {
            in_bfchar = false;
            continue;
        }
        if trimmed.ends_with("beginbfrange") {
            in_bfrange = true;
            continue;
        }
        if trimmed == "endbfrange" {
            in_bfrange = false;
            continue;
        }
        if !(in_bfchar || in_bfrange) {
            continue;
        }
        // Extract destination hex token(s) after the source code token(s).
        let hex_tokens: Vec<&str> = trimmed
            .split('<')
            .skip(1)
            .filter_map(|part| part.split('>').next())
            .collect();
        let dest_start = if in_bfchar { 1 } else { 2 };
        for hex in hex_tokens.iter().skip(dest_start) {
            let clean: String = hex.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if clean.eq_ignore_ascii_case("0000")
                || clean.eq_ignore_ascii_case("FEFF")
                || clean.eq_ignore_ascii_case("FFFE")
            {
                return true;
            }
        }
    }
    false
}

fn check_font_dict(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let part = pdf_a.part();
    let unicode_clause = match part {
        1 => "ISO 19005-1, 6.3.8",
        4 => "ISO 19005-4, 6.2.10.7",
        _ => "ISO 19005-2, 6.2.11.7.2",
    };
    let csi_clause = match part {
        1 => "ISO 19005-1, 6.3.3.1",
        4 => "ISO 19005-4, 6.2.10.3.1",
        _ => "ISO 19005-2, 6.2.11.3.1",
    };
    let subtype = file.get(dict, "Subtype");
    let Some(subtype) = subtype.as_name() else {
        return;
    };
    if *subtype == "Type3" {
        if pdf_a.requires_unicode() && !dict.contains_key("ToUnicode") {
            report.push(
                std_name,
                unicode_clause,
                "Type 3 font must include a /ToUnicode CMap",
                id,
            );
        }
        return;
    }
    if *subtype == "Type0" {
        check_type0_cmap_cidsysteminfo(file, id, dict, std_name, csi_clause, report);
        if pdf_a.requires_unicode() {
            if !dict.contains_key("ToUnicode") && !type0_has_predefined_unicode_mapping(file, dict)
            {
                report.push(
                    std_name,
                    unicode_clause,
                    "composite Type0 font must include a /ToUnicode CMap",
                    id,
                );
            } else if tounicode_has_forbidden_codepoints(file, dict) {
                report.push(
                    std_name,
                    unicode_clause,
                    "Type0 /ToUnicode CMap must not map glyphs to U+0000, U+FEFF, or U+FFFE",
                    id,
                );
            }
        }
        return;
    }
    // Simple fonts (Type1, TrueType, MMType1) and CIDFonts (CIDFontType0, CIDFontType2) must have
    // a FontDescriptor with an embedded FontFile/FontFile2/FontFile3 stream.
    let descriptor = file.get(dict, "FontDescriptor");
    let embedded = descriptor.as_dict().is_some_and(|fd| {
        fd.contains_key("FontFile") || fd.contains_key("FontFile2") || fd.contains_key("FontFile3")
    });
    if !embedded {
        let name = file
            .get(dict, "BaseFont")
            .as_name()
            .map_or_else(|| "unnamed".to_owned(), |n| n.to_text().into_owned());
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.3.5",
                4 => "ISO 19005-4, 6.2.10.4",
                _ => "ISO 19005-2, 6.2.11.4",
            },
            format!("font '{name}' is not embedded"),
            id,
        );
    }
    if *subtype == "CIDFontType2" {
        let cid_map = file.get(dict, "CIDToGIDMap");
        let valid_cid_map = matches!(cid_map, Object::Stream(_))
            || cid_map.as_name().is_some_and(|n| *n == "Identity");
        if !valid_cid_map {
            report.push(
                std_name,
                match part {
                    1 => "ISO 19005-1, 6.3.3.2",
                    4 => "ISO 19005-4, 6.2.10.3.2",
                    _ => "ISO 19005-2, 6.2.11.3.2",
                },
                "CIDFontType2 font must specify /CIDToGIDMap as /Identity or a stream",
                id,
            );
        }
    }
    if matches!(subtype.as_bytes(), b"CIDFontType0" | b"CIDFontType2")
        && let Some(fd) = descriptor.as_dict()
        && fd.contains_key("CIDSet")
    {
        check_cid_set_completeness(
            file,
            id,
            dict,
            subtype.as_bytes(),
            fd,
            pdf_a,
            std_name,
            report,
        );
    }
    if pdf_a.requires_unicode() && matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1")
    {
        if dict.contains_key("ToUnicode") {
            if tounicode_has_forbidden_codepoints(file, dict) {
                report.push(
                    std_name,
                    unicode_clause,
                    "simple font /ToUnicode CMap must not map glyphs to U+0000, U+FEFF, or U+FFFE",
                    id,
                );
            }
        } else if !has_standard_unicode_encoding(file, dict, subtype.as_bytes()) {
            report.push(
                std_name,
                unicode_clause,
                "simple font without a standard Unicode-mappable encoding must include /ToUnicode",
                id,
            );
        }
    }
}

fn check_device_colors(
    report: &mut ConformanceReport,
    std_name: &'static str,
    pdf_a: PdfALevel,
    uses_gray: bool,
    uses_rgb: bool,
    uses_cmyk: bool,
    oi_space: Option<IccSpace>,
) {
    let mut reported = HashSet::new();
    check_device_colors_dedup(
        report,
        &mut reported,
        std_name,
        pdf_a,
        uses_gray,
        uses_rgb,
        uses_cmyk,
        oi_space,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "deduplicated device-color check threads report, seen-set, profile labels, color flags, and OutputIntent space"
)]
fn check_device_colors_dedup(
    report: &mut ConformanceReport,
    reported: &mut HashSet<&'static str>,
    std_name: &'static str,
    pdf_a: PdfALevel,
    uses_gray: bool,
    uses_rgb: bool,
    uses_cmyk: bool,
    oi_space: Option<IccSpace>,
) {
    let clause = match pdf_a.part() {
        1 => "ISO 19005-1, 6.2.3",
        4 => "ISO 19005-4, 6.2.4.3",
        _ => "ISO 19005-2, 6.2.4.3",
    };
    if uses_rgb && oi_space != Some(IccSpace::Rgb) && reported.insert("DeviceRGB") {
        report.push(
            std_name,
            clause,
            "DeviceRGB is used without an RGB GTS_PDFA1 OutputIntent",
            None,
        );
    }
    if uses_cmyk && oi_space != Some(IccSpace::Cmyk) && reported.insert("DeviceCMYK") {
        report.push(
            std_name,
            clause,
            "DeviceCMYK is used without a CMYK GTS_PDFA1 OutputIntent",
            None,
        );
    }
    if uses_gray && oi_space.is_none() && reported.insert("DeviceGray") {
        report.push(
            std_name,
            clause,
            "DeviceGray is used without a GTS_PDFA1 OutputIntent",
            None,
        );
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "CIDSet completeness check needs file, font id/dict/subtype, descriptor, target level, and report"
)]
fn check_cid_set_completeness(
    file: &File,
    font_id: Option<ObjRef>,
    font_dict: &Dict,
    subtype: &[u8],
    fd: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let clause = match pdf_a.part() {
        1 => "ISO 19005-1, 6.3.5",
        4 => "ISO 19005-4, 6.2.10.4",
        _ => "ISO 19005-2, 6.2.11.4.2",
    };
    let Object::Stream(cidset_stream) = file.get(fd, "CIDSet") else {
        report.push(
            std_name,
            clause,
            "/CIDSet in CIDFont descriptor must be a stream",
            font_id,
        );
        return;
    };
    let cidset_bytes = file.stream_bytes(&cidset_stream).data;
    if cidset_bytes.is_empty() {
        report.push(std_name, clause, "CIDFont /CIDSet stream is empty", font_id);
        return;
    }
    let has_cid_bit = |cid: usize| -> bool {
        let byte_idx = cid / 8;
        let bit_mask = 0x80_u8 >> (cid % 8);
        cidset_bytes
            .get(byte_idx)
            .is_some_and(|&byte| byte & bit_mask != 0)
    };
    if !has_cid_bit(0) {
        report.push(
            std_name,
            clause,
            "CIDFont /CIDSet is incomplete (missing CID 0)",
            font_id,
        );
        return;
    }

    // Parse embedded FontFile2/FontFile3 to verify that all present CIDs/glyphs are covered.
    let font_stream = match file.get(fd, "FontFile2") {
        Object::Stream(s) => Some(s),
        _ => match file.get(fd, "FontFile3") {
            Object::Stream(s) => Some(s),
            _ => None,
        },
    };
    let Some(font_stream) = font_stream else {
        return;
    };
    let font_bytes = file.stream_bytes(&font_stream).data;
    let Ok(font) = Font::from_bytes(Arc::from(font_bytes), 0) else {
        return;
    };
    let glyph_count = font.glyph_count() as usize;
    if glyph_count == 0 {
        return;
    }

    match file.get(font_dict, "CIDToGIDMap") {
        Object::Stream(map_stream) => {
            let map_bytes = file.stream_bytes(&map_stream).data;
            for (cid, &pair) in map_bytes.as_chunks::<2>().0.iter().enumerate() {
                let gid = usize::from(u16::from_be_bytes(pair));
                if gid > 0 && gid < glyph_count && !has_cid_bit(cid) {
                    report.push(
                        std_name,
                        clause,
                        format!("CIDFont /CIDSet is incomplete (missing CID {cid})"),
                        font_id,
                    );
                    return;
                }
            }
        }
        _ if subtype == b"CIDFontType2" => {
            // Identity CIDToGIDMap on TrueType CIDFontType2: every glyph present in the font file
            // (0..glyph_count) with an outline must be covered in /CIDSet.
            for gid in 1..glyph_count.min(4096) {
                let gid_u32 = u32::try_from(gid).unwrap_or(u32::MAX);
                if font
                    .outline(GlyphId(gid_u32))
                    .is_some_and(|path| !path.is_empty())
                    && !has_cid_bit(gid)
                {
                    report.push(
                        std_name,
                        clause,
                        format!("CIDFont /CIDSet is incomplete (missing CID {gid})"),
                        font_id,
                    );
                    return;
                }
            }
        }
        _ => {}
    }
}

fn check_info_xmp_sync(
    file: &File,
    pdf_a: PdfALevel,
    std_name: &'static str,
    has_any_piece_info: bool,
    xmp: &XmpPacket,
    report: &mut ConformanceReport,
) {
    let info = file.get(file.trailer(), "Info");
    let Some(info) = info.as_dict() else {
        return;
    };
    if pdf_a.part() == 4 {
        if !has_any_piece_info {
            report.push(
                std_name,
                "ISO 19005-4, 6.1.3",
                "PDF/A-4 forbids the trailer /Info dictionary unless /PieceInfo is present",
                None,
            );
            return;
        }
        for (key, _) in info.iter() {
            if *key != "ModDate" {
                report.push(
                    std_name,
                    "ISO 19005-4, 6.1.3",
                    format!(
                        "PDF/A-4 forbids /Info entry /{} (only /ModDate is permitted when /PieceInfo is present)",
                        key.to_text()
                    ),
                    None,
                );
            }
        }
        if let Some(info_mod) = file
            .get(info, "ModDate")
            .as_string()
            .map(|s| s.to_text().trim().to_owned())
            .filter(|s| !s.is_empty())
        {
            let info_parsed = PdfDate::parse(&info_mod);
            let xmp_parsed = xmp.modify_date.as_deref().and_then(parse_xmp_date);
            if info_parsed.is_some()
                && info_parsed.map(|d| d.to_unix()) != xmp_parsed.map(|d| d.to_unix())
            {
                report.push(
                    std_name,
                    "ISO 19005-4, 6.1.3",
                    "/Info /ModDate timestamp disagrees with XMP xmp:ModifyDate",
                    None,
                );
            }
        }
        return;
    }

    let info_text = |key: &str| {
        file.get(info, key)
            .as_string()
            .map(|s| s.to_text().trim().to_owned())
            .filter(|s| !s.is_empty())
    };
    let pairs: [(&str, Option<&str>); 5] = [
        ("Title", xmp.title.as_deref()),
        ("Subject", xmp.description.as_deref()),
        ("Keywords", xmp.keywords.as_deref()),
        ("Creator", xmp.creator_tool.as_deref()),
        ("Producer", xmp.producer.as_deref()),
    ];
    for (info_key, xmp_val) in pairs {
        if let Some(info_val) = info_text(info_key)
            && xmp_val.map(str::trim) != Some(info_val.as_str())
        {
            report.push(
                std_name,
                "ISO 19005-1, 6.7.3",
                format!("/Info /{info_key} does not match the corresponding XMP metadata property"),
                None,
            );
        }
    }
    if let Some(info_author) = info_text("Author") {
        let joined_semi = xmp.creators.join("; ");
        let joined_comma = xmp.creators.join(", ");
        let matches_author = xmp.creators.len() == 1 && xmp.creators[0].trim() == info_author
            || joined_semi == info_author
            || joined_comma == info_author;
        if !matches_author {
            report.push(
                std_name,
                "ISO 19005-1, 6.7.3",
                "/Info /Author does not match XMP dc:creator",
                None,
            );
        }
    }
    if pdf_a.part() != 1
        && let Some(info_trapped) = file.get(info, "Trapped").as_name()
    {
        let info_str = info_trapped.to_text();
        let xmp_str = xmp.trapped.and_then(Trapped::xmp_value);
        if xmp_str != Some(info_str.as_ref()) {
            report.push(
                std_name,
                "ISO 19005-2, 6.6.3",
                "/Info /Trapped does not match XMP pdf:Trapped",
                None,
            );
        }
    }
    for (info_key, xmp_date) in [
        ("CreationDate", xmp.create_date.as_deref()),
        ("ModDate", xmp.modify_date.as_deref()),
    ] {
        if let Some(info_str) = info_text(info_key) {
            let info_parsed = PdfDate::parse(&info_str);
            let xmp_parsed = xmp_date.and_then(parse_xmp_date);
            if info_parsed.is_some()
                && info_parsed.map(|d| d.to_unix()) != xmp_parsed.map(|d| d.to_unix())
            {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.7.3",
                    format!("/Info /{info_key} timestamp disagrees with XMP date"),
                    None,
                );
            }
        }
    }
}

fn check_pdf_ua_file(
    file: &File,
    root: &Dict,
    version: PdfVersion,
    pdf_ua: PdfUaLevel,
    xmp_stream: Option<&Stream>,
    xmp: Option<&XmpPacket>,
    report: &mut ConformanceReport,
) {
    let std_name = pdf_ua.label();
    let clause_main = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.2"
    } else {
        "ISO 14289-1, 7.1"
    };

    if pdf_ua == PdfUaLevel::Ua2 && version < PdfVersion::new(2, 0) {
        report.push(
            std_name,
            "ISO 14289-2, 8.1",
            format!("PDF/UA-2 requires PDF 2.0, found {version}"),
            None,
        );
    }

    // Encrypted files must grant accessibility text extraction permission (ISO 14289-1, 7.16).
    if let Some(enc_dict) = file.get(file.trailer(), "Encrypt").as_dict()
        && let Some(p_flags) = file.get(enc_dict, "P").as_int()
        && (p_flags & (1 << 9)) == 0
    {
        report.push(
            std_name,
            if pdf_ua == PdfUaLevel::Ua2 {
                "ISO 14289-2, 8.3"
            } else {
                "ISO 14289-1, 7.16"
            },
            "encrypted PDF/UA document must enable accessibility extraction permission (bit 10)",
            None,
        );
    }

    // XMP metadata stream dictionary, pdfuaid claim, and dc:title.
    if let Some(stream) = xmp_stream
        && (!stream.dict.is_type("Metadata")
            || file
                .get(&stream.dict, "Subtype")
                .as_name()
                .is_none_or(|n| *n != "XML"))
    {
        report.push(
            std_name,
            clause_main,
            "catalog /Metadata stream must specify /Type /Metadata and /Subtype /XML",
            None,
        );
    }
    match xmp {
        None => report.push(
            std_name,
            clause_main,
            "catalog must contain a valid XMP /Metadata stream with pdfuaid identification",
            None,
        ),
        Some(packet) => {
            if packet.pdfua_part != Some(pdf_ua.part()) {
                report.push(
                    std_name,
                    clause_main,
                    format!("XMP pdfuaid:part must be {} for {std_name}", pdf_ua.part()),
                    None,
                );
            }
            if packet.title.as_deref().is_none_or(|t| t.trim().is_empty()) {
                report.push(
                    std_name,
                    clause_main,
                    "XMP metadata must specify a non-empty dc:title",
                    None,
                );
            }
        }
    }

    // /MarkInfo << /Marked true >> and /Suspects must not be true.
    let mark_info = file.get(root, "MarkInfo");
    let mark_dict = mark_info.as_dict();
    let marked = mark_dict.and_then(|d| file.get(d, "Marked").as_bool()) == Some(true);
    if !marked {
        report.push(
            std_name,
            clause_main,
            "catalog /MarkInfo must set /Marked true",
            None,
        );
    }
    if mark_dict.and_then(|d| file.get(d, "Suspects").as_bool()) == Some(true) {
        report.push(
            std_name,
            clause_main,
            "catalog /MarkInfo /Suspects must not be true in PDF/UA",
            None,
        );
    }

    // /ViewerPreferences << /DisplayDocTitle true >> is mandatory in PDF/UA-1 (ISO 14289-1, 7.1)
    // and optional in PDF/UA-2 (ISO 14289-2).
    if pdf_ua == PdfUaLevel::Ua1 {
        let display_title = file
            .get(root, "ViewerPreferences")
            .as_dict()
            .and_then(|d| file.get(d, "DisplayDocTitle").as_bool())
            == Some(true);
        if !display_title {
            report.push(
                std_name,
                clause_main,
                "catalog /ViewerPreferences must set /DisplayDocTitle true",
                None,
            );
        }
    }

    // /StructTreeRoot inspection (also records structure-level /Lang, <Link> /Alt targets, and
    // all OBJR-referenced annotations).
    let struct_root = file.get(root, "StructTreeRoot");
    let struct_info = match struct_root.as_dict() {
        None => {
            report.push(
                std_name,
                clause_main,
                "catalog must contain a /StructTreeRoot structure tree",
                None,
            );
            StructTreeFindings::default()
        }
        Some(sr) => inspect_structure_tree(file, sr, pdf_ua, std_name, report),
    };

    // /Lang required on Catalog (PDF/UA-2 ISO 14289-2 8.4.4, or PDF/UA-1 ISO 14289-1 7.2 when
    // outlines exist or no structure element specifies /Lang) and must be a valid BCP 47 tag.
    let lang_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.4"
    } else {
        "ISO 14289-1, 7.2"
    };
    let catalog_lang = file
        .get(root, "Lang")
        .as_string()
        .map(|s| s.to_text().trim().to_owned());
    let has_catalog_lang = catalog_lang.as_deref().is_some_and(|s| !s.is_empty());
    if let Some(lang) = &catalog_lang
        && !lang.is_empty()
        && !is_valid_bcp47_lang(lang)
    {
        report.push(
            std_name,
            lang_clause,
            format!("catalog /Lang '{lang}' is not a valid BCP 47 language tag"),
            None,
        );
    }
    let has_outline_items = file
        .get(root, "Outlines")
        .as_dict()
        .is_some_and(|o| !file.get(o, "First").is_null());
    if pdf_ua == PdfUaLevel::Ua2 {
        if !has_catalog_lang {
            report.push(
                std_name,
                "ISO 14289-2, 8.4.4",
                "PDF/UA-2 catalog must specify a primary natural language (/Lang)",
                None,
            );
        }
    } else if !has_catalog_lang && (!struct_info.has_lang || has_outline_items) {
        report.push(
            std_name,
            "ISO 14289-1, 7.2",
            "document must specify a primary natural language (/Lang)",
            None,
        );
    }

    // Check every page for untagged real content outside `/Artifact` or `/MCID` (ISO 14289-1, 7.1)
    // and validate any `/Lang` property tags inside marked-content `BDC` sequences.
    let mut reported_untagged_content = false;
    let mut reported_bad_mc_lang = false;
    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let page_res = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned());
        if !reported_untagged_content
            && page_has_untagged_real_content(file, page.dict(), page_res.as_ref())
        {
            report.push(
                std_name,
                if pdf_ua == PdfUaLevel::Ua2 {
                    "ISO 14289-2, 8.2.2"
                } else {
                    "ISO 14289-1, 7.1"
                },
                format!(
                    "page {} contains real painted content neither tagged with /MCID nor marked as /Artifact",
                    page_idx + 1
                ),
                page.id(),
            );
            reported_untagged_content = true;
        }
        if !reported_bad_mc_lang
            && let Some(bad_lang) =
                page_invalid_marked_content_lang(file, page.dict(), page_res.as_ref())
        {
            report.push(
                std_name,
                lang_clause,
                format!("marked-content /Lang '{bad_lang}' is not a valid BCP 47 language tag"),
                page.id(),
            );
            reported_bad_mc_lang = true;
        }
    }

    // Scope font embedding & Unicode checks to fonts actually referenced in rendered content
    // (pages, Form XObjects, Tiling Patterns, Type 3 resources, and annotation /AP streams),
    // covering both indirect and direct inline font dictionaries while excluding unused
    // /AcroForm /DR default resource fonts (ISO 14289-1, 7.21.4.1).
    let rendered_fonts = collect_rendered_fonts(file);
    for (owner, inline_dict) in &rendered_fonts.inline_dicts {
        check_font_dict_pdfua(file, *owner, inline_dict, std_name, report);
    }
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if (dict.is_type("Font") || dict.contains_key("Subtype"))
            && rendered_fonts.indirect_ids.contains(&id.number)
        {
            check_font_dict_pdfua(file, Some(id), dict, std_name, report);
        }
        // Check pages with annotations have /Tabs /S (PDF/UA-1), visible annotations are tagged
        // via OBJR, and link annotations have /Contents or an enclosing <Link> /Alt (PDF/UA-1).
        if dict.is_type("Page")
            && let Object::Array(annots) = file.get(dict, "Annots")
            && !annots.is_empty()
        {
            if pdf_ua == PdfUaLevel::Ua1 {
                let tabs_s = file.get(dict, "Tabs").as_name().is_some_and(|n| *n == "S");
                if !tabs_s {
                    report.push(
                        std_name,
                        "ISO 14289-1, 7.18.3",
                        "pages with annotations must set /Tabs /S for structure tab order",
                        Some(id),
                    );
                }
            }
            for annot in annots.iter() {
                let annot_ref = annot.as_reference();
                let resolved = file.resolve(annot);
                let Some(ad) = resolved.as_dict() else {
                    continue;
                };
                let subtype = file
                    .get(ad, "Subtype")
                    .as_name()
                    .map(|n| n.to_text().into_owned())
                    .unwrap_or_default();
                let flags = file.get(ad, "F").as_int().unwrap_or(0);
                let is_hidden = flags & (1 | 2 | 32) != 0 || is_zero_area_rect(file, ad);
                let exempt_from_tagging = is_hidden
                    || matches!(
                        subtype.as_str(),
                        "Popup" | "PrinterMark" | "TrapNet" | "Watermark"
                    );
                if !exempt_from_tagging
                    && let Some(r) = annot_ref
                    && !struct_info.referenced_annots.contains(&r.number)
                {
                    report.push(
                        std_name,
                        if pdf_ua == PdfUaLevel::Ua2 {
                            "ISO 14289-2, 8.9"
                        } else {
                            "ISO 14289-1, 7.18.1"
                        },
                        format!("visible /{subtype} annotation must be tagged via an /OBJR in /StructTreeRoot"),
                        annot_ref,
                    );
                }
                if pdf_ua == PdfUaLevel::Ua1 && subtype == "Link" {
                    let has_contents = file
                        .get(ad, "Contents")
                        .as_string()
                        .is_some_and(|s| !s.to_text().trim().is_empty());
                    let has_struct_alt =
                        annot_ref.is_some_and(|r| struct_info.link_alt_annots.contains(&r.number));
                    if !has_contents && !has_struct_alt {
                        report.push(
                            std_name,
                            "ISO 14289-1, 7.18.5",
                            "Link annotation must have a /Contents or <Link> /Alt alternate description",
                            annot_ref,
                        );
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct StructTreeFindings {
    has_lang: bool,
    link_alt_annots: HashSet<u32>,
    referenced_annots: HashSet<u32>,
}

const PDF17_STANDARD_ROLES: [&str; 44] = [
    "Document",
    "Part",
    "Art",
    "Sect",
    "Div",
    "BlockQuote",
    "Caption",
    "TOC",
    "TOCI",
    "Index",
    "NonStruct",
    "Private",
    "P",
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "L",
    "LI",
    "Lbl",
    "LBody",
    "Table",
    "TR",
    "TH",
    "TD",
    "THead",
    "TBody",
    "TFoot",
    "Span",
    "Quote",
    "Note",
    "Reference",
    "BibEntry",
    "Code",
    "Link",
    "Annot",
    "Ruby",
    "RB",
    "RT",
    "RP",
    "Warichu",
];

fn is_standard_pdf17_role(name: &str) -> bool {
    PDF17_STANDARD_ROLES.contains(&name)
        || matches!(name, "WT" | "WP" | "Figure" | "Formula" | "Form")
}

fn is_standard_pdf20_role(name: &str) -> bool {
    if is_standard_pdf17_role(name)
        || matches!(
            name,
            "DocumentFragment"
                | "Aside"
                | "Title"
                | "FENote"
                | "Sub"
                | "Em"
                | "Strong"
                | "Artifact"
        )
    {
        return true;
    }
    if let Some(rest) = name.strip_prefix('H')
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
        && rest.parse::<u32>().is_ok_and(|n| n >= 1)
    {
        return true;
    }
    false
}

fn inspect_structure_tree(
    file: &File,
    struct_root: &Dict,
    pdf_ua: PdfUaLevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) -> StructTreeFindings {
    let mut findings = StructTreeFindings::default();
    let role_map_obj = file.get(struct_root, "RoleMap");
    let role_map = role_map_obj.as_dict();

    // Validate /RoleMap for circular mappings and (in PDF/UA-1) remapping standard PDF 1.7 types.
    if let Some(map) = role_map {
        let mut reported_cycle = false;
        let mut reported_std_remap = false;
        for (key, val) in map.iter() {
            let start = key.to_text().into_owned();
            let target = file
                .resolve(val)
                .as_name()
                .map(|n| n.to_text().into_owned());
            if pdf_ua == PdfUaLevel::Ua1
                && !reported_std_remap
                && is_standard_pdf17_role(&start)
                && target.as_deref().is_some_and(|t| t != start)
            {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.1",
                    format!(
                        "/RoleMap must not remap standard PDF 1.7 structure type /{start} to /{}",
                        target.as_deref().unwrap_or("")
                    ),
                    None,
                );
                reported_std_remap = true;
            }
            if !reported_cycle {
                let mut cur = start.clone();
                let mut seen_chain: HashSet<String> = HashSet::new();
                seen_chain.insert(cur.clone());
                for _ in 0..32 {
                    let Some(next) = map
                        .get(&cur)
                        .and_then(|v| file.resolve(v).as_name().map(|n| n.to_text().into_owned()))
                    else {
                        break;
                    };
                    if !seen_chain.insert(next.clone()) {
                        report.push(
                            std_name,
                            if pdf_ua == PdfUaLevel::Ua2 {
                                "ISO 14289-2, 8.2.5.7"
                            } else {
                                "ISO 14289-1, 7.1"
                            },
                            format!("/RoleMap contains a circular mapping involving /{start}"),
                            None,
                        );
                        reported_cycle = true;
                        break;
                    }
                    cur = next;
                }
            }
        }
    }

    let Some(k) = struct_root.get("K") else {
        report.push(
            std_name,
            "ISO 14289-1, 7.1",
            "/StructTreeRoot has no child elements (/K)",
            None,
        );
        return findings;
    };

    // Stack carries `(object, ancestor_has_alt, enclosing_link_has_alt, semantic_parent_role)`.
    let mut stack: Vec<(Object, bool, bool, Option<String>)> =
        vec![(k.clone(), false, false, None)];
    let mut visited = HashSet::new();
    let mut last_heading: Option<u8> = None;
    let mut saw_unnumbered_h = false;
    let mut saw_numbered_h = false;
    let mut reported_mixed_headings = false;
    let mut reported_unmapped_role = false;
    let mut reported_bad_lang = false;
    let mut reported_bad_containment = false;
    let mut steps = 0usize;

    while let Some((item, ancestor_alt, in_link_with_alt, parent_role)) = stack.pop() {
        steps += 1;
        if steps > MAX_WALK {
            break;
        }
        let id = item.as_reference();
        if let Some(obj_id) = id
            && !visited.insert(obj_id.number)
        {
            continue;
        }
        let resolved = file.resolve(&item);
        match resolved {
            Object::Array(kids) => {
                for kid in kids.iter().rev() {
                    stack.push((
                        kid.clone(),
                        ancestor_alt,
                        in_link_with_alt,
                        parent_role.clone(),
                    ));
                }
            }
            Object::Dict(dict) => {
                if let Some(lang_s) = file.get(&dict, "Lang").as_string() {
                    let trimmed = lang_s.to_text();
                    let trimmed = trimmed.trim();
                    if !trimmed.is_empty() {
                        findings.has_lang = true;
                        if !reported_bad_lang && !is_valid_bcp47_lang(trimmed) {
                            report.push(
                                std_name,
                                if pdf_ua == PdfUaLevel::Ua2 {
                                    "ISO 14289-2, 8.4.4"
                                } else {
                                    "ISO 14289-1, 7.2"
                                },
                                format!(
                                    "structure element /Lang '{trimmed}' is not a valid BCP 47 language tag"
                                ),
                                id,
                            );
                            reported_bad_lang = true;
                        }
                    }
                }
                // OBJR referencing an annotation in the structure tree.
                if dict.is_type("OBJR")
                    && let Some(obj_ref) = dict.get("Obj").and_then(Object::as_reference)
                {
                    findings.referenced_annots.insert(obj_ref.number);
                    if in_link_with_alt {
                        findings.link_alt_annots.insert(obj_ref.number);
                    }
                }

                let own_alt = file
                    .get(&dict, "Alt")
                    .as_string()
                    .is_some_and(|s| !s.to_text().trim().is_empty())
                    || file
                        .get(&dict, "ActualText")
                        .as_string()
                        .is_some_and(|s| !s.to_text().trim().is_empty());
                let effective_alt = ancestor_alt || own_alt;
                let mut next_link_alt = in_link_with_alt;
                let mut next_parent_role = parent_role.clone();

                if let Some(s_name) = file.get(&dict, "S").as_name() {
                    let raw_name = s_name.to_text();
                    let role = resolve_role(file, role_map, raw_name.as_ref());
                    let resolved_name =
                        resolve_role_name(file, role_map, raw_name.as_ref(), pdf_ua);
                    let resolved_is_standard = match pdf_ua {
                        PdfUaLevel::Ua1 => {
                            resolved_name.as_deref().is_some_and(is_standard_pdf17_role)
                        }
                        PdfUaLevel::Ua2 => {
                            dict.contains_key("NS")
                                || resolved_name.as_deref().is_some_and(is_standard_pdf20_role)
                        }
                    };
                    if !resolved_is_standard && !reported_unmapped_role {
                        report.push(
                            std_name,
                            if pdf_ua == PdfUaLevel::Ua2 {
                                "ISO 14289-2, 8.2.5.7"
                            } else {
                                "ISO 14289-1, 7.1"
                            },
                            format!(
                                "custom structure element type /{raw_name} is not mapped to a standard structure type in /RoleMap"
                            ),
                            id,
                        );
                        reported_unmapped_role = true;
                    }
                    // Validate strict Table and List containment hierarchy (ISO 14289-1, 7.2 / 7.5 / 7.6),
                    // skipping transparent `NonStruct` wrappers.
                    if !reported_bad_containment && let Some(std_role) = resolved_name.as_deref() {
                        let bad_parent = match std_role {
                            "TH" | "TD" => parent_role.as_deref() != Some("TR"),
                            "TR" => !matches!(
                                parent_role.as_deref(),
                                Some("Table" | "THead" | "TBody" | "TFoot")
                            ),
                            "THead" | "TBody" | "TFoot" => parent_role.as_deref() != Some("Table"),
                            "LI" => parent_role.as_deref() != Some("L"),
                            "LBody" => parent_role.as_deref() != Some("LI"),
                            _ => false,
                        };
                        if bad_parent {
                            report.push(
                                std_name,
                                if pdf_ua == PdfUaLevel::Ua2 {
                                    "ISO 14289-2, 8.2.5.26"
                                } else {
                                    "ISO 14289-1, 7.2"
                                },
                                format!(
                                    "structure element <{std_role}> has invalid parent <{}>",
                                    parent_role.as_deref().unwrap_or("StructTreeRoot")
                                ),
                                id,
                            );
                            reported_bad_containment = true;
                        }
                    }
                    if let Some(std_role) = resolved_name
                        && std_role != "NonStruct"
                    {
                        next_parent_role = Some(std_role);
                    }
                    if role == Some(StructureRole::Link) && effective_alt {
                        next_link_alt = true;
                    }
                    if role == Some(StructureRole::Figure) && !effective_alt {
                        report.push(
                            std_name,
                            "ISO 14289-1, 7.3",
                            "Figure structure element must provide /Alt or /ActualText",
                            id,
                        );
                    }
                    if pdf_ua == PdfUaLevel::Ua1
                        && role == Some(StructureRole::Formula)
                        && !effective_alt
                    {
                        report.push(
                            std_name,
                            "ISO 14289-1, 7.7",
                            "Formula structure element must provide /Alt or /ActualText",
                            id,
                        );
                    }
                    if role == Some(StructureRole::Heading) {
                        saw_unnumbered_h = true;
                    }
                    if let Some(level) = heading_level(role) {
                        saw_numbered_h = true;
                        if pdf_ua == PdfUaLevel::Ua1 {
                            match last_heading {
                                None if level > 1 => {
                                    report.push(
                                        std_name,
                                        "ISO 14289-1, 7.4.2",
                                        format!(
                                            "first numbered heading must be H1, found H{level}"
                                        ),
                                        id,
                                    );
                                }
                                Some(prev) if level > prev + 1 => {
                                    report.push(
                                        std_name,
                                        "ISO 14289-1, 7.4.2",
                                        format!("heading level skipped from H{prev} to H{level}"),
                                        id,
                                    );
                                }
                                _ => {}
                            }
                            last_heading = Some(level);
                        }
                    }
                    if pdf_ua == PdfUaLevel::Ua1
                        && saw_unnumbered_h
                        && saw_numbered_h
                        && !reported_mixed_headings
                    {
                        report.push(
                            std_name,
                            "ISO 14289-1, 7.4.2",
                            "PDF/UA-1 forbids mixing unnumbered <H> with numbered <H1>..<H6> headings",
                            id,
                        );
                        reported_mixed_headings = true;
                    }
                }
                if let Some(kids) = dict.get("K") {
                    stack.push((kids.clone(), effective_alt, next_link_alt, next_parent_role));
                }
            }
            _ => {}
        }
    }
    findings
}

/// Checks whether `owner`'s `/AA` (Additional Actions) entry violates PDF/A trigger-event rules.
fn has_forbidden_aa_for_pdfa(
    file: &File,
    owner: &Dict,
    is_widget_or_field: bool,
    part: u8,
) -> bool {
    let aa = file.get(owner, "AA");
    if aa.is_null() {
        return false;
    }
    if part <= 3 {
        return true;
    }
    let Object::Dict(aa_dict) = aa else {
        return true;
    };
    if aa_dict.is_empty() {
        return false;
    }
    if is_widget_or_field {
        return true;
    }
    aa_dict
        .iter()
        .any(|(k, _)| !matches!(k.as_bytes(), b"E" | b"X" | b"D" | b"U" | b"Fo" | b"Bl"))
}

/// Validates a language tag string per ISO 32000 / RFC 3066 / BCP 47 (`1*8ALPHA *("-" 1*8ALNUM)`).
fn is_valid_bcp47_lang(tag: &str) -> bool {
    let tag = tag.trim();
    if tag.is_empty() || tag.len() > 64 {
        return false;
    }
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    let primary_ok =
        (1..=8).contains(&primary.len()) && primary.bytes().all(|b| b.is_ascii_alphabetic());
    if !primary_ok {
        return false;
    }
    for sub in parts {
        if !(1..=8).contains(&sub.len()) || !sub.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return false;
        }
    }
    true
}

/// Scans a page's content stream `BDC` property dictionaries for malformed `/Lang` BCP 47 tags.
fn page_invalid_marked_content_lang(
    file: &File,
    page: &Dict,
    page_res: Option<&Dict>,
) -> Option<String> {
    let props_dict = page_res
        .map(|r| file.get(r, "Properties"))
        .and_then(|o| o.as_dict().cloned());
    let contents = file.get(page, "Contents");
    let streams: Vec<_> = match contents {
        Object::Stream(s) => vec![s],
        Object::Array(arr) => arr
            .iter()
            .filter_map(|o| match file.resolve(o) {
                Object::Stream(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    for stream in &streams {
        let bytes = file.stream_bytes(stream).data;
        for op in OperationParser::new(&bytes, 64) {
            if let Operation::BeginMarked {
                properties: Some(prop_obj),
                ..
            } = op
            {
                let resolved_dict = match prop_obj {
                    Properties::Inline(d) => Some(Dict::clone(&d)),
                    Properties::Named(name) => props_dict
                        .as_ref()
                        .and_then(|pd| pd.get_bytes(name.as_bytes()))
                        .and_then(|v| file.resolve(v).as_dict().cloned()),
                };
                if let Some(d) = resolved_dict
                    && let Some(lang) = file.get(&d, "Lang").as_string()
                {
                    let text = lang.to_text();
                    let trimmed = text.trim();
                    if !trimmed.is_empty() && !is_valid_bcp47_lang(trimmed) {
                        return Some(trimmed.to_owned());
                    }
                }
            }
        }
    }
    None
}

fn resolve_role_name(
    file: &File,
    role_map: Option<&Dict>,
    name: &str,
    pdf_ua: PdfUaLevel,
) -> Option<String> {
    let mut current = name.to_owned();
    let mut seen: HashSet<String> = HashSet::new();
    for _ in 0..16 {
        let is_std = match pdf_ua {
            PdfUaLevel::Ua1 => is_standard_pdf17_role(&current),
            PdfUaLevel::Ua2 => is_standard_pdf20_role(&current),
        };
        if is_std {
            return Some(current);
        }
        if !seen.insert(current.clone()) {
            return None;
        }
        let next = role_map.and_then(|map| {
            let val = file.get(map, &current);
            val.as_name().map(|n| n.to_text().into_owned())
        })?;
        current = next;
    }
    None
}

fn resolve_role(file: &File, role_map: Option<&Dict>, name: &str) -> Option<StructureRole> {
    let mut current = name.to_owned();
    let mut seen: HashSet<String> = HashSet::new();
    for _ in 0..16 {
        if let Some(role) = StructureRole::from_name(&current) {
            return Some(role);
        }
        if !seen.insert(current.clone()) {
            return None;
        }
        let next = role_map.and_then(|map| {
            let val = file.get(map, &current);
            val.as_name().map(|n| n.to_text().into_owned())
        })?;
        current = next;
    }
    None
}

/// Checks whether a page's content streams (or any Form `XObject` invoked outside an active
/// `/Artifact` or `/MCID` sequence) paint real content without being enclosed in `/Artifact` or
/// an `/MCID` marked-content sequence.
fn page_has_untagged_real_content(file: &File, page: &Dict, page_res: Option<&Dict>) -> bool {
    let contents = file.get(page, "Contents");
    let streams: Vec<_> = match contents {
        Object::Stream(s) => vec![s],
        Object::Array(arr) => arr
            .iter()
            .filter_map(|o| match file.resolve(o) {
                Object::Stream(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    if streams.is_empty() {
        return false;
    }
    let mut combined = Vec::new();
    for (idx, stream) in streams.iter().enumerate() {
        if idx > 0 {
            combined.push(b'\n');
        }
        combined.extend_from_slice(&file.stream_bytes(stream).data);
    }
    let mut visited_forms = HashSet::new();
    stream_has_untagged_real_content(file, &combined, page_res, &mut visited_forms, 0)
}

fn stream_has_untagged_real_content(
    file: &File,
    bytes: &[u8],
    res: Option<&Dict>,
    visited_forms: &mut HashSet<u32>,
    depth: usize,
) -> bool {
    if depth > 16 {
        return false;
    }
    let props_obj = res.map(|d| file.get(d, "Properties"));
    let props_dict = props_obj.as_ref().and_then(Object::as_dict);
    let xobj_obj = res.map(|d| file.get(d, "XObject"));
    let xobj_dict = xobj_obj.as_ref().and_then(Object::as_dict);

    // Each pushed bool indicates whether that BMC/BDC frame establishes a tagged/artifact scope.
    let mut mark_stack: Vec<bool> = Vec::new();
    let mut tagged_depth: usize = 0;

    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::BeginMarked { tag, properties } => {
                let is_artifact = tag.as_bytes() == b"Artifact";
                let has_mcid = match properties {
                    Some(Properties::Inline(dict)) => dict.contains_key("MCID"),
                    Some(Properties::Named(name)) => props_dict
                        .and_then(|pd| pd.get_bytes(name.as_bytes()))
                        .and_then(|o| file.resolve(o).as_dict().cloned())
                        .is_some_and(|d| d.contains_key("MCID")),
                    None => false,
                };
                let is_tagged = is_artifact || has_mcid;
                mark_stack.push(is_tagged);
                if is_tagged {
                    tagged_depth += 1;
                }
            }
            Operation::EndMarked => {
                if let Some(was_tagged) = mark_stack.pop()
                    && was_tagged
                {
                    tagged_depth = tagged_depth.saturating_sub(1);
                }
            }
            Operation::PaintPath(painting) if painting != PathPainting::Discard => {
                if tagged_depth == 0 {
                    return true;
                }
            }
            Operation::ShowText(s)
            | Operation::NextLineShow(s)
            | Operation::NextLineShowSpaced { text: s, .. } => {
                if tagged_depth == 0 && !s.as_bytes().is_empty() {
                    return true;
                }
            }
            Operation::ShowAdjusted(items) => {
                let has_bytes = items.iter().any(|item| match item {
                    crate::content::TextItem::Text(s) => !s.as_bytes().is_empty(),
                    crate::content::TextItem::Adjust(_) => false,
                });
                if tagged_depth == 0 && has_bytes {
                    return true;
                }
            }
            Operation::InlineImage(_) | Operation::Shading(_) => {
                if tagged_depth == 0 {
                    return true;
                }
            }
            Operation::XObject(name) if tagged_depth == 0 => {
                if let Some(xval) = xobj_dict.and_then(|xd| xd.get_bytes(name.as_bytes()))
                    && let Object::Stream(stream) = file.resolve(xval)
                {
                    match file.get(&stream.dict, "Subtype").as_name() {
                        Some(sub) if *sub == "Image" => return true,
                        Some(sub) if *sub == "Form" => {
                            let proceed = xval
                                .as_reference()
                                .is_none_or(|id| visited_forms.insert(id.number));
                            if proceed {
                                let form_res =
                                    file.get(&stream.dict, "Resources").as_dict().cloned();
                                let active_res = form_res.as_ref().or(res);
                                let form_bytes = file.stream_bytes(&stream).data;
                                if stream_has_untagged_real_content(
                                    file,
                                    &form_bytes,
                                    active_res,
                                    visited_forms,
                                    depth + 1,
                                ) {
                                    return true;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn heading_level(role: Option<StructureRole>) -> Option<u8> {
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

fn check_font_dict_pdfua(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let subtype = file.get(dict, "Subtype");
    let Some(subtype) = subtype.as_name() else {
        return;
    };
    if *subtype == "Type0" {
        check_type0_cmap_cidsysteminfo(file, id, dict, std_name, "ISO 14289-1, 7.21.3.1", report);
        if !dict.contains_key("ToUnicode") && !type0_has_predefined_unicode_mapping(file, dict) {
            report.push(
                std_name,
                "ISO 14289-1, 7.21.7",
                "Type0 font must provide a /ToUnicode CMap for PDF/UA",
                id,
            );
        } else if tounicode_has_forbidden_codepoints(file, dict) {
            report.push(
                std_name,
                "ISO 14289-1, 7.21.7",
                "Type0 /ToUnicode CMap must not map glyphs to U+0000, U+FEFF, or U+FFFE",
                id,
            );
        }
    } else if matches!(
        subtype.as_bytes(),
        b"Type1" | b"TrueType" | b"MMType1" | b"CIDFontType0" | b"CIDFontType2"
    ) {
        let embedded = file
            .get(dict, "FontDescriptor")
            .as_dict()
            .is_some_and(|fd| {
                fd.contains_key("FontFile")
                    || fd.contains_key("FontFile2")
                    || fd.contains_key("FontFile3")
            });
        if !embedded {
            report.push(
                std_name,
                "ISO 14289-1, 7.21.4.1",
                "all fonts must be embedded in PDF/UA",
                id,
            );
        }
        if *subtype == "CIDFontType2" {
            let cid_map = file.get(dict, "CIDToGIDMap");
            let valid_cid_map = matches!(cid_map, Object::Stream(_))
                || cid_map.as_name().is_some_and(|n| *n == "Identity");
            if !valid_cid_map {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.21.3.2",
                    "CIDFontType2 font must specify /CIDToGIDMap as /Identity or a stream",
                    id,
                );
            }
        }
        if matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1") {
            if dict.contains_key("ToUnicode") {
                if tounicode_has_forbidden_codepoints(file, dict) {
                    report.push(
                        std_name,
                        "ISO 14289-1, 7.21.7",
                        "font /ToUnicode CMap must not map glyphs to U+0000, U+FEFF, or U+FFFE",
                        id,
                    );
                }
            } else if !has_standard_unicode_encoding(file, dict, subtype.as_bytes()) {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.21.7",
                    "simple font without a standard Unicode-mappable encoding must include /ToUnicode",
                    id,
                );
            }
        }
    }
}

/// Indirect font object numbers and direct inline font dictionaries referenced by rendered content.
struct RenderedFonts {
    indirect_ids: HashSet<u32>,
    inline_dicts: Vec<(Option<ObjRef>, Dict)>,
}

/// Collects indirect object numbers and direct inline dictionaries of every font referenced by
/// rendered content (page `/Resources`, Form `XObject`s, Tiling Patterns, Type 3 `/Resources`,
/// `ExtGState` `/SMask` groups, and annotation `/AP` appearance streams) together with their
/// `/DescendantFonts`, intentionally excluding unused `/AcroForm /DR` default resource fonts and
/// orphan font objects.
fn collect_rendered_fonts(file: &File) -> RenderedFonts {
    let mut fonts = RenderedFonts {
        indirect_ids: HashSet::new(),
        inline_dicts: Vec::new(),
    };
    let mut visited_streams: HashSet<u32> = HashSet::new();

    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let page_id = page.id();
        if let Some(res) = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned())
        {
            collect_fonts_in_resources(file, &res, page_id, &mut fonts, &mut visited_streams, 0);
        }
        if let Object::Array(annots) = file.get(page.dict(), "Annots") {
            for annot_item in annots.iter() {
                let annot_id = annot_item.as_reference().or(page_id);
                let resolved = file.resolve(annot_item);
                let Some(adict) = resolved.as_dict() else {
                    continue;
                };
                let Some(ap) = file.get(adict, "AP").as_dict().cloned() else {
                    continue;
                };
                for key in ["N", "R", "D"] {
                    let Some(entry) = ap.get(key) else {
                        continue;
                    };
                    collect_fonts_in_ap_entry(
                        file,
                        entry,
                        annot_id,
                        &mut fonts,
                        &mut visited_streams,
                        0,
                    );
                }
            }
        }
    }
    fonts
}

fn collect_fonts_in_ap_entry(
    file: &File,
    entry: &Object,
    fallback_owner: Option<ObjRef>,
    fonts: &mut RenderedFonts,
    visited_streams: &mut HashSet<u32>,
    depth: usize,
) {
    if depth > 64 || visited_streams.len() > MAX_WALK {
        return;
    }
    let owner = entry.as_reference().or(fallback_owner);
    if let Some(id) = entry.as_reference()
        && !visited_streams.insert(id.number)
    {
        return;
    }
    match file.resolve(entry) {
        Object::Stream(stream) => {
            if let Some(res) = file.get(&stream.dict, "Resources").as_dict().cloned() {
                collect_fonts_in_resources(file, &res, owner, fonts, visited_streams, depth + 1);
            }
        }
        Object::Dict(states) => {
            for (_, state_val) in states.iter() {
                collect_fonts_in_ap_entry(
                    file,
                    state_val,
                    owner,
                    fonts,
                    visited_streams,
                    depth + 1,
                );
            }
        }
        _ => {}
    }
}

fn collect_fonts_in_resources(
    file: &File,
    res: &Dict,
    owner: Option<ObjRef>,
    fonts: &mut RenderedFonts,
    visited_streams: &mut HashSet<u32>,
    depth: usize,
) {
    if depth > 64 || visited_streams.len() > MAX_WALK {
        return;
    }
    if let Some(font_dict) = file.get(res, "Font").as_dict() {
        for (_, fval) in font_dict.iter() {
            if let Some(fid) = fval.as_reference() {
                if !fonts.indirect_ids.insert(fid.number) {
                    continue;
                }
            } else if let Object::Dict(inline_fd) = fval {
                fonts.inline_dicts.push((owner, Dict::clone(inline_fd)));
            }
            if let Some(fd) = file.resolve(fval).as_dict() {
                if let Object::Array(descendants) = file.get(fd, "DescendantFonts") {
                    for desc in descendants.iter() {
                        if let Some(did) = desc.as_reference() {
                            fonts.indirect_ids.insert(did.number);
                        } else if let Object::Dict(inline_desc) = desc {
                            fonts.inline_dicts.push((owner, Dict::clone(inline_desc)));
                        }
                    }
                }
                if file
                    .get(fd, "Subtype")
                    .as_name()
                    .is_some_and(|n| *n == "Type3")
                    && let Some(t3_res) = file.get(fd, "Resources").as_dict().cloned()
                {
                    collect_fonts_in_resources(
                        file,
                        &t3_res,
                        fval.as_reference().or(owner),
                        fonts,
                        visited_streams,
                        depth + 1,
                    );
                }
            }
        }
    }
    if let Some(xobj_dict) = file.get(res, "XObject").as_dict() {
        for (_, xval) in xobj_dict.iter() {
            if let Some(xid) = xval.as_reference()
                && !visited_streams.insert(xid.number)
            {
                continue;
            }
            if let Object::Stream(xstream) = file.resolve(xval)
                && file
                    .get(&xstream.dict, "Subtype")
                    .as_name()
                    .is_some_and(|n| *n == "Form")
                && let Some(xres) = file.get(&xstream.dict, "Resources").as_dict().cloned()
            {
                collect_fonts_in_resources(
                    file,
                    &xres,
                    xval.as_reference().or(owner),
                    fonts,
                    visited_streams,
                    depth + 1,
                );
            }
        }
    }
    if let Some(pat_dict) = file.get(res, "Pattern").as_dict() {
        for (_, pval) in pat_dict.iter() {
            if let Some(pid) = pval.as_reference()
                && !visited_streams.insert(pid.number)
            {
                continue;
            }
            if let Object::Stream(pstream) = file.resolve(pval)
                && let Some(pres) = file.get(&pstream.dict, "Resources").as_dict().cloned()
            {
                collect_fonts_in_resources(
                    file,
                    &pres,
                    pval.as_reference().or(owner),
                    fonts,
                    visited_streams,
                    depth + 1,
                );
            }
        }
    }
    if let Some(gs_dict) = file.get(res, "ExtGState").as_dict() {
        for (_, gs_val) in gs_dict.iter() {
            if let Some(gs) = file.resolve(gs_val).as_dict()
                && let Some(sm) = gs.get("SMask")
                && let Some(sm_dict) = file.resolve(sm).as_dict()
                && let Some(g) = sm_dict.get("G")
            {
                if let Some(gid) = g.as_reference()
                    && !visited_streams.insert(gid.number)
                {
                    continue;
                }
                if let Object::Stream(g_stream) = file.resolve(g)
                    && let Some(gres) = file.get(&g_stream.dict, "Resources").as_dict().cloned()
                {
                    collect_fonts_in_resources(
                        file,
                        &gres,
                        g.as_reference().or(owner),
                        fonts,
                        visited_streams,
                        depth + 1,
                    );
                }
            }
        }
    }
}

fn note_color_space(file: &File, obj: &Object, gray: &mut bool, rgb: &mut bool, cmyk: &mut bool) {
    let resolved = file.resolve(obj);
    let check_name = |name: &str, gray: &mut bool, rgb: &mut bool, cmyk: &mut bool| match name {
        "DeviceGray" | "G" => *gray = true,
        "DeviceRGB" | "RGB" => *rgb = true,
        "DeviceCMYK" | "CMYK" => *cmyk = true,
        _ => {}
    };
    match resolved {
        Object::Name(name) => check_name(&name.to_text(), gray, rgb, cmyk),
        Object::Array(arr) => {
            if let Some(first) = arr.first().and_then(|o| file.resolve(o).as_name().cloned()) {
                match first.as_bytes() {
                    b"DeviceGray" | b"G" => *gray = true,
                    b"DeviceRGB" | b"RGB" => *rgb = true,
                    b"DeviceCMYK" | b"CMYK" => *cmyk = true,
                    b"Indexed" | b"I" => {
                        if let Some(base) = arr.get(1) {
                            note_color_space(file, base, gray, rgb, cmyk);
                        }
                    }
                    b"Separation" | b"DeviceN" | b"NChannel" => {
                        if let Some(alt) = arr.get(2) {
                            note_color_space(file, alt, gray, rgb, cmyk);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

#[derive(Default)]
struct SeparationTracker {
    seen: HashMap<String, (String, String)>,
    reported: HashSet<String>,
}

fn resolve_color_space_icc(file: &File, obj: &Object) -> Option<IccSpace> {
    match file.resolve(obj) {
        Object::Name(n) => match n.as_bytes() {
            b"DeviceGray" | b"G" => Some(IccSpace::Gray),
            b"DeviceRGB" | b"RGB" => Some(IccSpace::Rgb),
            b"DeviceCMYK" | b"CMYK" => Some(IccSpace::Cmyk),
            _ => None,
        },
        Object::Array(arr) => {
            let first = arr
                .first()
                .and_then(|o| file.resolve(o).as_name().cloned())?;
            match first.as_bytes() {
                b"DeviceGray" | b"G" | b"CalGray" => Some(IccSpace::Gray),
                b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(IccSpace::Rgb),
                b"DeviceCMYK" | b"CMYK" => Some(IccSpace::Cmyk),
                b"ICCBased" => {
                    let stream = match arr.get(1).map(|o| file.resolve(o)) {
                        Some(Object::Stream(s)) => s,
                        _ => return None,
                    };
                    match file.get(&stream.dict, "N").as_int() {
                        Some(1) => Some(IccSpace::Gray),
                        Some(3) => Some(IccSpace::Rgb),
                        Some(4) => Some(IccSpace::Cmyk),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn color_space_signature(file: &File, obj: &Object, depth: usize) -> String {
    if depth > 8 {
        return "?".to_owned();
    }
    match file.resolve(obj) {
        Object::Name(n) => n.to_text().into_owned(),
        Object::Array(arr) => {
            let Some(first) = arr.first().and_then(|o| file.resolve(o).as_name().cloned()) else {
                return "[]".to_owned();
            };
            let tag = first.to_text();
            match first.as_bytes() {
                b"ICCBased" => {
                    if let Some(arg) = arr.get(1)
                        && let Object::Stream(s) = file.resolve(arg)
                    {
                        let n = file.get(&s.dict, "N").as_int().unwrap_or(0);
                        let data = file.stream_bytes(&s).data;
                        let h = rupdf_codec::crypto::sha256(&data);
                        return format!(
                            "ICCBased:{n}:{:02x}{:02x}{:02x}{:02x}",
                            h[0], h[1], h[2], h[3]
                        );
                    }
                    "ICCBased".to_owned()
                }
                b"CalGray" | b"CalRGB" | b"Lab" => format!("{tag}:cal"),
                b"Indexed" => {
                    let base = arr
                        .get(1)
                        .map(|b| color_space_signature(file, b, depth + 1))
                        .unwrap_or_default();
                    format!("Indexed:{base}")
                }
                _ => tag.into_owned(),
            }
        }
        _ => "other".to_owned(),
    }
}

fn function_signature(file: &File, obj: &Object) -> String {
    if let Some(r) = obj.as_reference() {
        // Resolve so identical inline vs indirect function definitions compare by content when
        // small, while distinct stream programs hash their decoded bytes.
        match file.object(r) {
            Object::Dict(d) => return format_function_dict(file, &d, None),
            Object::Stream(s) => {
                let data = file.stream_bytes(&s).data;
                return format_function_dict(file, &s.dict, Some(&data));
            }
            _ => return format!("ref:{}", r.number),
        }
    }
    match file.resolve(obj) {
        Object::Dict(d) => format_function_dict(file, &d, None),
        Object::Stream(s) => {
            let data = file.stream_bytes(&s).data;
            format_function_dict(file, &s.dict, Some(&data))
        }
        _ => "other".to_owned(),
    }
}

fn format_function_dict(file: &File, dict: &Dict, stream_data: Option<&[u8]>) -> String {
    let ftype = file.get(dict, "FunctionType").as_int().unwrap_or(-1);
    let num_list = |key: &str| -> String {
        match file.get(dict, key) {
            Object::Array(arr) => arr
                .iter()
                .map(|o| {
                    file.resolve(o)
                        .as_f64()
                        .map_or_else(|| "?".to_owned(), |v| format!("{v:.4}"))
                })
                .collect::<Vec<_>>()
                .join(","),
            _ => String::new(),
        }
    };
    let n_exp = file
        .get(dict, "N")
        .as_f64()
        .map_or_else(String::new, |v| format!("{v:.4}"));
    let stream_sig = stream_data.map_or_else(String::new, |b| {
        let h = rupdf_codec::crypto::sha256(b);
        format!(":{:02x}{:02x}{:02x}{:02x}", h[0], h[1], h[2], h[3])
    });
    format!(
        "fn{ftype}:D[{}]:R[{}]:C0[{}]:C1[{}]:N{n_exp}{stream_sig}",
        num_list("Domain"),
        num_list("Range"),
        num_list("C0"),
        num_list("C1"),
    )
}

/// Validates `ICCBased` profiles (`6.2.4.2`) and Separation/`DeviceN` colorant consistency
/// (`6.2.4.4`).
#[expect(
    clippy::too_many_arguments,
    reason = "recursive color-space validator threads file, object, PDF/A profile, dedup sets, tracker, report, and depth"
)]
fn inspect_color_space_rules(
    file: &File,
    obj: &Object,
    pdf_a: PdfALevel,
    std_name: &'static str,
    checked_icc_ids: &mut HashSet<u32>,
    sep_tracker: &mut SeparationTracker,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    let Object::Array(arr) = file.resolve(obj) else {
        return;
    };
    let Some(first) = arr.first().and_then(|o| file.resolve(o).as_name().cloned()) else {
        return;
    };
    let part = pdf_a.part();
    let sep_clause = match part {
        1 => "ISO 19005-1, 6.2.3",
        4 => "ISO 19005-4, 6.2.4.4",
        _ => "ISO 19005-2, 6.2.4.4",
    };

    match first.as_bytes() {
        b"ICCBased" => {
            if let Some(arg) = arr.get(1) {
                let stream_ref = arg.as_reference();
                if stream_ref.is_none_or(|r| checked_icc_ids.insert(r.number))
                    && let Object::Stream(s) = file.resolve(arg)
                {
                    let bytes = file.stream_bytes(&s).data;
                    validate_icc_profile_bytes(
                        &bytes,
                        file.get(&s.dict, "N").as_int(),
                        false,
                        pdf_a,
                        stream_ref,
                        std_name,
                        report,
                    );
                }
            }
        }
        b"Indexed" | b"I" => {
            if let Some(base) = arr.get(1) {
                inspect_color_space_rules(
                    file,
                    base,
                    pdf_a,
                    std_name,
                    checked_icc_ids,
                    sep_tracker,
                    report,
                    depth + 1,
                );
            }
        }
        b"Separation" => {
            if let Some(alt) = arr.get(2) {
                inspect_color_space_rules(
                    file,
                    alt,
                    pdf_a,
                    std_name,
                    checked_icc_ids,
                    sep_tracker,
                    report,
                    depth + 1,
                );
            }
            if let (Some(cname_obj), Some(alt), Some(tint)) = (arr.get(1), arr.get(2), arr.get(3))
                && let Some(cname) = file.resolve(cname_obj).as_name()
            {
                let name = cname.to_text().into_owned();
                if name != "All" && name != "None" {
                    let sig = (
                        color_space_signature(file, alt, 0),
                        function_signature(file, tint),
                    );
                    if let Some(prev) = sep_tracker.seen.get(&name) {
                        if *prev != sig && sep_tracker.reported.insert(name.clone()) {
                            report.push(
                                std_name,
                                sep_clause,
                                format!(
                                    "Separation colorant '{name}' is defined with inconsistent alternate color space or tint transform"
                                ),
                                obj.as_reference(),
                            );
                        }
                    } else {
                        sep_tracker.seen.insert(name, sig);
                    }
                }
            }
        }
        b"DeviceN" => {
            if let Some(alt) = arr.get(2) {
                inspect_color_space_rules(
                    file,
                    alt,
                    pdf_a,
                    std_name,
                    checked_icc_ids,
                    sep_tracker,
                    report,
                    depth + 1,
                );
            }
            if let Some(attr_obj) = arr.get(4)
                && let Some(attrs) = file.resolve(attr_obj).as_dict()
            {
                let mut process_components: HashSet<String> = HashSet::new();
                if let Some(proc_dict) = file.get(attrs, "Process").as_dict() {
                    if let Some(proc_cs) = proc_dict.get("ColorSpace") {
                        inspect_color_space_rules(
                            file,
                            proc_cs,
                            pdf_a,
                            std_name,
                            checked_icc_ids,
                            sep_tracker,
                            report,
                            depth + 1,
                        );
                    }
                    if let Object::Array(comps) = file.get(proc_dict, "Components") {
                        for comp in comps.iter() {
                            if let Some(n) = file.resolve(comp).as_name() {
                                process_components.insert(n.to_text().into_owned());
                            }
                        }
                    }
                }
                let colorants_obj = file.get(attrs, "Colorants");
                let colorants_dict = colorants_obj.as_dict();
                if let Some(cdict) = colorants_dict {
                    for (key, val) in cdict.iter() {
                        inspect_color_space_rules(
                            file,
                            val,
                            pdf_a,
                            std_name,
                            checked_icc_ids,
                            sep_tracker,
                            report,
                            depth + 1,
                        );
                        let valid_sep = matches!(
                            file.resolve(val),
                            Object::Array(sep_arr)
                                if sep_arr.first().and_then(|o| file.resolve(o).as_name().cloned()).is_some_and(|n| n == "Separation")
                        );
                        if !valid_sep {
                            report.push(
                                std_name,
                                sep_clause,
                                format!(
                                    "DeviceN /Colorants entry '{}' must be a Separation color space",
                                    key.to_text()
                                ),
                                obj.as_reference(),
                            );
                        }
                    }
                }
                let is_nchannel = file
                    .get(attrs, "Subtype")
                    .as_name()
                    .is_some_and(|n| *n == "NChannel");
                if is_nchannel
                    && let Some(Object::Array(names)) = arr.get(1).map(|o| file.resolve(o))
                {
                    for item in names.iter() {
                        if let Some(cname) = file.resolve(item).as_name() {
                            let cname_str = cname.to_text();
                            let is_standard_or_process = matches!(
                                cname_str.as_ref(),
                                "Cyan"
                                    | "Magenta"
                                    | "Yellow"
                                    | "Black"
                                    | "Red"
                                    | "Green"
                                    | "Blue"
                                    | "Gray"
                                    | "None"
                                    | "All"
                            ) || process_components
                                .contains(cname_str.as_ref());
                            if !is_standard_or_process
                                && !colorants_dict
                                    .is_some_and(|cd| cd.contains_key(cname_str.as_ref()))
                            {
                                report.push(
                                    std_name,
                                    sep_clause,
                                    format!(
                                        "NChannel DeviceN spot colorant '{cname_str}' is missing from /Attributes /Colorants"
                                    ),
                                    obj.as_reference(),
                                );
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
struct DefaultColorSpaces {
    gray: bool,
    rgb: bool,
    cmyk: bool,
}

#[derive(Default)]
struct InlineImageFlags {
    interpolate: bool,
    lzw: bool,
    jpx_or_jbig2: bool,
    undefined_operator: Option<String>,
    invalid_ri: bool,
}

/// Returns whether `op` is a standard PDF content stream operator defined in ISO 32000-1 / -2.
fn is_standard_pdf_operator(op: &[u8]) -> bool {
    matches!(
        op,
        b"w" | b"J"
            | b"j"
            | b"M"
            | b"d"
            | b"ri"
            | b"i"
            | b"gs"
            | b"q"
            | b"Q"
            | b"cm"
            | b"m"
            | b"l"
            | b"c"
            | b"v"
            | b"y"
            | b"h"
            | b"re"
            | b"S"
            | b"s"
            | b"f"
            | b"F"
            | b"f*"
            | b"B"
            | b"B*"
            | b"b"
            | b"b*"
            | b"n"
            | b"W"
            | b"W*"
            | b"BT"
            | b"ET"
            | b"Tc"
            | b"Tw"
            | b"Tz"
            | b"TL"
            | b"Tf"
            | b"Tr"
            | b"Ts"
            | b"Td"
            | b"TD"
            | b"Tm"
            | b"T*"
            | b"Tj"
            | b"TJ"
            | b"'"
            | b"\""
            | b"d0"
            | b"d1"
            | b"CS"
            | b"cs"
            | b"SC"
            | b"SCN"
            | b"sc"
            | b"scn"
            | b"G"
            | b"g"
            | b"RG"
            | b"rg"
            | b"K"
            | b"k"
            | b"sh"
            | b"BI"
            | b"ID"
            | b"EI"
            | b"Do"
            | b"MP"
            | b"DP"
            | b"BMC"
            | b"BDC"
            | b"EMC"
            | b"BX"
            | b"EX"
    )
}

fn note_color_space_with_defaults(
    file: &File,
    obj: &Object,
    defaults: DefaultColorSpaces,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
) {
    let mut g = false;
    let mut r = false;
    let mut c = false;
    note_color_space(file, obj, &mut g, &mut r, &mut c);
    if g && !defaults.gray {
        *gray = true;
    }
    if r && !defaults.rgb {
        *rgb = true;
    }
    if c && !defaults.cmyk {
        *cmyk = true;
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive conformance scan threads file, page/resource context, PDF/A target, blending space, dedup sets, and color/transparency/inline flags"
)]
fn walk_page_and_nested_streams(
    file: &File,
    page: &Dict,
    page_res: Option<&Dict>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    effective_space: Option<IccSpace>,
    reported_color_spaces: &mut HashSet<&'static str>,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
    checked_icc_ids: &mut HashSet<u32>,
    sep_tracker: &mut SeparationTracker,
    mask_image_ids: &mut HashSet<u32>,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
    transparency: &mut bool,
    inline_flags: &mut InlineImageFlags,
    report: &mut ConformanceReport,
) {
    let contents = file.get(page, "Contents");
    let streams: Vec<_> = match contents {
        Object::Stream(s) => vec![s],
        Object::Array(arr) => arr
            .iter()
            .filter_map(|o| match file.resolve(o) {
                Object::Stream(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    for stream in &streams {
        let bytes = file.stream_bytes(stream).data;
        scan_content_bytes(file, &bytes, page_res, gray, rgb, cmyk, inline_flags);
    }
    if let Some(res) = page_res {
        walk_resources_recursively(
            file,
            res,
            pdf_a,
            std_name,
            effective_space,
            reported_color_spaces,
            visited,
            checked_extgstates,
            checked_icc_ids,
            sep_tracker,
            mask_image_ids,
            gray,
            rgb,
            cmyk,
            transparency,
            inline_flags,
            report,
            0,
        );
    }

    // Walk annotation `/AP` appearance streams (`/N`, `/R`, `/D`).
    if let Object::Array(annots) = file.get(page, "Annots") {
        for annot_item in annots.iter() {
            let resolved = file.resolve(annot_item);
            let Some(adict) = resolved.as_dict() else {
                continue;
            };
            if let Some(ca) = file.get(adict, "CA").as_f64()
                && ca < 1.0 - 1e-6
            {
                *transparency = true;
            }
            if let Some(bm) = file.get(adict, "BM").as_name()
                && *bm != "Normal"
                && *bm != "Compatible"
            {
                *transparency = true;
            }
            let Some(ap) = file.get(adict, "AP").as_dict().cloned() else {
                continue;
            };
            for key in ["N", "R", "D"] {
                let Some(entry) = ap.get(key) else {
                    continue;
                };
                walk_appearance_entry(
                    file,
                    entry,
                    page_res,
                    pdf_a,
                    std_name,
                    effective_space,
                    reported_color_spaces,
                    visited,
                    checked_extgstates,
                    checked_icc_ids,
                    sep_tracker,
                    mask_image_ids,
                    gray,
                    rgb,
                    cmyk,
                    transparency,
                    inline_flags,
                    report,
                );
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive appearance conformance scan threads file, entry/resources, PDF/A target, blending space, dedup sets, and flags"
)]
fn walk_appearance_entry(
    file: &File,
    entry: &Object,
    fallback_res: Option<&Dict>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    effective_space: Option<IccSpace>,
    reported_color_spaces: &mut HashSet<&'static str>,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
    checked_icc_ids: &mut HashSet<u32>,
    sep_tracker: &mut SeparationTracker,
    mask_image_ids: &mut HashSet<u32>,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
    transparency: &mut bool,
    inline_flags: &mut InlineImageFlags,
    report: &mut ConformanceReport,
) {
    if let Some(id) = entry.as_reference()
        && !visited.insert(id)
    {
        return;
    }
    match file.resolve(entry) {
        Object::Stream(stream) => {
            walk_form_or_pattern_stream(
                file,
                &stream,
                fallback_res,
                pdf_a,
                std_name,
                effective_space,
                false,
                reported_color_spaces,
                visited,
                checked_extgstates,
                checked_icc_ids,
                sep_tracker,
                mask_image_ids,
                gray,
                rgb,
                cmyk,
                transparency,
                inline_flags,
                report,
                0,
            );
        }
        Object::Dict(states) => {
            for (_, state_val) in states.iter() {
                if let Some(sid) = state_val.as_reference()
                    && !visited.insert(sid)
                {
                    continue;
                }
                if let Object::Stream(stream) = file.resolve(state_val) {
                    walk_form_or_pattern_stream(
                        file,
                        &stream,
                        fallback_res,
                        pdf_a,
                        std_name,
                        effective_space,
                        false,
                        reported_color_spaces,
                        visited,
                        checked_extgstates,
                        checked_icc_ids,
                        sep_tracker,
                        mask_image_ids,
                        gray,
                        rgb,
                        cmyk,
                        transparency,
                        inline_flags,
                        report,
                        0,
                    );
                }
            }
        }
        _ => {}
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive form/pattern conformance scan threads file, stream/resources, PDF/A target, blending space, alpha-mask flag, dedup sets, flags, report, and depth"
)]
fn walk_form_or_pattern_stream(
    file: &File,
    stream: &Stream,
    fallback_res: Option<&Dict>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    parent_space: Option<IccSpace>,
    ignore_device_colors: bool,
    reported_color_spaces: &mut HashSet<&'static str>,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
    checked_icc_ids: &mut HashSet<u32>,
    sep_tracker: &mut SeparationTracker,
    mask_image_ids: &mut HashSet<u32>,
    parent_gray: &mut bool,
    parent_rgb: &mut bool,
    parent_cmyk: &mut bool,
    transparency: &mut bool,
    inline_flags: &mut InlineImageFlags,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    let is_uncolored_pattern = file.get(&stream.dict, "PatternType").as_int() == Some(1)
        && file.get(&stream.dict, "PaintType").as_int() == Some(2);
    let skip_colors = ignore_device_colors || is_uncolored_pattern;

    let mut local_space = parent_space;
    let mut has_own_blending_space = false;
    if let Some(group) = file.get(&stream.dict, "Group").as_dict() {
        if file
            .get(group, "S")
            .as_name()
            .is_some_and(|n| *n == "Transparency")
        {
            *transparency = true;
        }
        if let Some(cs) = group.get("CS") {
            inspect_color_space_rules(
                file,
                cs,
                pdf_a,
                std_name,
                checked_icc_ids,
                sep_tracker,
                report,
                0,
            );
            if !skip_colors {
                let mut g = false;
                let mut r = false;
                let mut c = false;
                note_color_space(file, cs, &mut g, &mut r, &mut c);
                check_device_colors_dedup(
                    report,
                    reported_color_spaces,
                    std_name,
                    pdf_a,
                    g,
                    r,
                    c,
                    parent_space,
                );
            }
            if let Some(blend) = resolve_color_space_icc(file, cs) {
                local_space = Some(blend);
                has_own_blending_space = true;
            }
        }
    }

    let own_res = file.get(&stream.dict, "Resources").as_dict().cloned();
    let active_res = own_res.as_ref().or(fallback_res);
    let bytes = file.stream_bytes(stream).data;

    let mut local_gray = false;
    let mut local_rgb = false;
    let mut local_cmyk = false;
    scan_content_bytes(
        file,
        &bytes,
        active_res,
        &mut local_gray,
        &mut local_rgb,
        &mut local_cmyk,
        inline_flags,
    );
    if let Some(res) = own_res.as_ref() {
        walk_resources_recursively(
            file,
            res,
            pdf_a,
            std_name,
            local_space,
            reported_color_spaces,
            visited,
            checked_extgstates,
            checked_icc_ids,
            sep_tracker,
            mask_image_ids,
            &mut local_gray,
            &mut local_rgb,
            &mut local_cmyk,
            transparency,
            inline_flags,
            report,
            depth + 1,
        );
    }

    if !skip_colors {
        if has_own_blending_space && local_space != parent_space {
            // ISO 19005-2/4 6.2.4.3: device colors inside a transparency group with its own
            // blending color space validate against that blending color space rather than leaking
            // to the enclosing page's OutputIntent.
            check_device_colors_dedup(
                report,
                reported_color_spaces,
                std_name,
                pdf_a,
                local_gray,
                local_rgb,
                local_cmyk,
                local_space,
            );
        } else {
            *parent_gray |= local_gray;
            *parent_rgb |= local_rgb;
            *parent_cmyk |= local_cmyk;
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive resource conformance scan threads file, resources, PDF/A target, blending space, dedup sets, flags, report, and depth"
)]
fn walk_resources_recursively(
    file: &File,
    res: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    effective_space: Option<IccSpace>,
    reported_color_spaces: &mut HashSet<&'static str>,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
    checked_icc_ids: &mut HashSet<u32>,
    sep_tracker: &mut SeparationTracker,
    mask_image_ids: &mut HashSet<u32>,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
    transparency: &mut bool,
    inline_flags: &mut InlineImageFlags,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 64 || visited.len() > MAX_WALK {
        return;
    }
    let cs_obj = file.get(res, "ColorSpace");
    let cs_dict = cs_obj.as_dict();
    if let Some(cs_map) = cs_dict {
        for (_, cs_val) in cs_map.iter() {
            inspect_color_space_rules(
                file,
                cs_val,
                pdf_a,
                std_name,
                checked_icc_ids,
                sep_tracker,
                report,
                0,
            );
        }
    }
    let defaults = DefaultColorSpaces {
        gray: cs_dict.is_some_and(|d| d.contains_key("DefaultGray")),
        rgb: cs_dict.is_some_and(|d| d.contains_key("DefaultRGB")),
        cmyk: cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK")),
    };
    if let Some(gs_dict) = file.get(res, "ExtGState").as_dict() {
        for (_, gs_val) in gs_dict.iter() {
            let gs_ref = gs_val.as_reference();
            let should_check = gs_ref.is_none_or(|id| checked_extgstates.insert(id.number));
            if let Some(gs) = file.resolve(gs_val).as_dict() {
                if should_check {
                    check_extgstate_dict(file, gs_ref, gs, pdf_a, std_name, transparency, report);
                }
                if let Some(sm) = gs.get("SMask") {
                    let sm_res = file.resolve(sm);
                    if !sm_res.is_null() && sm_res.as_name().is_none_or(|n| *n != "None") {
                        *transparency = true;
                        if let Some(sm_dict) = sm_res.as_dict()
                            && let Some(g) = sm_dict.get("G")
                        {
                            let is_alpha_mask = file
                                .get(sm_dict, "S")
                                .as_name()
                                .is_some_and(|n| *n == "Alpha");
                            if let Some(gid) = g.as_reference()
                                && !visited.insert(gid)
                            {
                                continue;
                            }
                            if let Object::Stream(g_stream) = file.resolve(g) {
                                walk_form_or_pattern_stream(
                                    file,
                                    &g_stream,
                                    Some(res),
                                    pdf_a,
                                    std_name,
                                    effective_space,
                                    is_alpha_mask,
                                    reported_color_spaces,
                                    visited,
                                    checked_extgstates,
                                    checked_icc_ids,
                                    sep_tracker,
                                    mask_image_ids,
                                    gray,
                                    rgb,
                                    cmyk,
                                    transparency,
                                    inline_flags,
                                    report,
                                    depth + 1,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(sh_dict) = file.get(res, "Shading").as_dict() {
        for (_, sh_val) in sh_dict.iter() {
            if let Some(sd) = file.resolve(sh_val).as_dict()
                && let Some(cs) = sd.get("ColorSpace")
            {
                inspect_color_space_rules(
                    file,
                    cs,
                    pdf_a,
                    std_name,
                    checked_icc_ids,
                    sep_tracker,
                    report,
                    0,
                );
                note_color_space_with_defaults(file, cs, defaults, gray, rgb, cmyk);
            }
        }
    }
    if let Some(pat_dict) = file.get(res, "Pattern").as_dict() {
        for (_, pat_val) in pat_dict.iter() {
            if let Some(pid) = pat_val.as_reference()
                && !visited.insert(pid)
            {
                continue;
            }
            match file.resolve(pat_val) {
                Object::Stream(pat_stream) => {
                    walk_form_or_pattern_stream(
                        file,
                        &pat_stream,
                        Some(res),
                        pdf_a,
                        std_name,
                        effective_space,
                        false,
                        reported_color_spaces,
                        visited,
                        checked_extgstates,
                        checked_icc_ids,
                        sep_tracker,
                        mask_image_ids,
                        gray,
                        rgb,
                        cmyk,
                        transparency,
                        inline_flags,
                        report,
                        depth + 1,
                    );
                }
                Object::Dict(pat_d) => {
                    if let Some(sh) = pat_d.get("Shading")
                        && let Some(sd) = file.resolve(sh).as_dict()
                        && let Some(cs) = sd.get("ColorSpace")
                    {
                        inspect_color_space_rules(
                            file,
                            cs,
                            pdf_a,
                            std_name,
                            checked_icc_ids,
                            sep_tracker,
                            report,
                            0,
                        );
                        note_color_space_with_defaults(file, cs, defaults, gray, rgb, cmyk);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(font_dict) = file.get(res, "Font").as_dict() {
        for (_, fval) in font_dict.iter() {
            if let Some(fd) = file.resolve(fval).as_dict()
                && file
                    .get(fd, "Subtype")
                    .as_name()
                    .is_some_and(|n| *n == "Type3")
                && let Some(t3_res) = file.get(fd, "Resources").as_dict().cloned()
            {
                walk_resources_recursively(
                    file,
                    &t3_res,
                    pdf_a,
                    std_name,
                    effective_space,
                    reported_color_spaces,
                    visited,
                    checked_extgstates,
                    checked_icc_ids,
                    sep_tracker,
                    mask_image_ids,
                    gray,
                    rgb,
                    cmyk,
                    transparency,
                    inline_flags,
                    report,
                    depth + 1,
                );
            }
        }
    }
    if let Some(xobj_dict) = file.get(res, "XObject").as_dict() {
        for (_, xval) in xobj_dict.iter() {
            if let Some(xid) = xval.as_reference()
                && !visited.insert(xid)
            {
                continue;
            }
            if let Object::Stream(xstream) = file.resolve(xval) {
                match file.get(&xstream.dict, "Subtype").as_name() {
                    Some(n) if *n == "Form" => {
                        walk_form_or_pattern_stream(
                            file,
                            &xstream,
                            Some(res),
                            pdf_a,
                            std_name,
                            effective_space,
                            false,
                            reported_color_spaces,
                            visited,
                            checked_extgstates,
                            checked_icc_ids,
                            sep_tracker,
                            mask_image_ids,
                            gray,
                            rgb,
                            cmyk,
                            transparency,
                            inline_flags,
                            report,
                            depth + 1,
                        );
                    }
                    Some(n) if *n == "Image" => {
                        if xstream.dict.contains_key("SMask") {
                            *transparency = true;
                            if let Some(sm_ref) =
                                xstream.dict.get("SMask").and_then(Object::as_reference)
                            {
                                mask_image_ids.insert(sm_ref.number);
                            }
                        }
                        if let Some(mask_ref) =
                            xstream.dict.get("Mask").and_then(Object::as_reference)
                        {
                            mask_image_ids.insert(mask_ref.number);
                        }
                        if file.get(&xstream.dict, "ImageMask").as_bool() != Some(true)
                            && let Some(cs) = xstream.dict.get("ColorSpace")
                        {
                            inspect_color_space_rules(
                                file,
                                cs,
                                pdf_a,
                                std_name,
                                checked_icc_ids,
                                sep_tracker,
                                report,
                                0,
                            );
                            note_color_space_with_defaults(file, cs, defaults, gray, rgb, cmyk);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn note_inline_filter(obj: &Object, flags: &mut InlineImageFlags) {
    match obj {
        Object::Name(name) => match name.as_bytes() {
            b"LZW" | b"LZWDecode" => flags.lzw = true,
            b"JPXDecode" | b"JBIG2Decode" => flags.jpx_or_jbig2 = true,
            _ => {}
        },
        Object::Array(items) => {
            for item in items.iter() {
                note_inline_filter(item, flags);
            }
        }
        _ => {}
    }
}

fn scan_content_bytes(
    file: &File,
    bytes: &[u8],
    res: Option<&Dict>,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
    inline_flags: &mut InlineImageFlags,
) {
    let cs = res.map(|d| file.get(d, "ColorSpace"));
    let cs_dict = cs.as_ref().and_then(Object::as_dict);
    let defaults = DefaultColorSpaces {
        gray: cs_dict.is_some_and(|d| d.contains_key("DefaultGray")),
        rgb: cs_dict.is_some_and(|d| d.contains_key("DefaultRGB")),
        cmyk: cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK")),
    };

    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::Gray(_, _) if !defaults.gray => *gray = true,
            Operation::Rgb(_, _) if !defaults.rgb => *rgb = true,
            Operation::Cmyk(_, _) if !defaults.cmyk => *cmyk = true,
            Operation::ColorSpace(_, name) => match name.as_bytes() {
                b"DeviceGray" if !defaults.gray => *gray = true,
                b"DeviceRGB" if !defaults.rgb => *rgb = true,
                b"DeviceCMYK" if !defaults.cmyk => *cmyk = true,
                b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" => {}
                other => {
                    if let Some(cs_entry) = cs_dict.and_then(|d| d.get_bytes(other)) {
                        note_color_space_with_defaults(file, cs_entry, defaults, gray, rgb, cmyk);
                    }
                }
            },
            Operation::InlineImage(stream) => {
                if stream
                    .dict
                    .get("Interpolate")
                    .or_else(|| stream.dict.get("I"))
                    .and_then(Object::as_bool)
                    == Some(true)
                {
                    inline_flags.interpolate = true;
                }
                if let Some(filter) = stream.dict.get("Filter").or_else(|| stream.dict.get("F")) {
                    note_inline_filter(filter, inline_flags);
                }
                let is_mask = stream
                    .dict
                    .get("ImageMask")
                    .or_else(|| stream.dict.get("IM"))
                    .and_then(Object::as_bool)
                    == Some(true);
                if !is_mask
                    && let Some(img_cs) = stream
                        .dict
                        .get("ColorSpace")
                        .or_else(|| stream.dict.get("CS"))
                {
                    let resolved_cs = match img_cs.as_name() {
                        Some(name) => cs_dict
                            .and_then(|d| d.get_bytes(name.as_bytes()))
                            .unwrap_or(img_cs),
                        None => img_cs,
                    };
                    note_color_space_with_defaults(file, resolved_cs, defaults, gray, rgb, cmyk);
                }
            }
            Operation::RenderingIntent(name) => {
                if !matches!(
                    name.as_bytes(),
                    b"RelativeColorimetric"
                        | b"AbsoluteColorimetric"
                        | b"Perceptual"
                        | b"Saturation"
                ) {
                    inline_flags.invalid_ri = true;
                }
            }
            Operation::Other { operator, .. }
                if inline_flags.undefined_operator.is_none()
                    && !is_standard_pdf_operator(operator.as_bytes()) =>
            {
                inline_flags.undefined_operator = Some(operator.to_text().into_owned());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rupdf_codec::encode_flate;
    use rupdf_color::{IccVersion, ProfileModel, ProfileSpec, write_profile};

    use super::*;
    use crate::syntax::{Edit, OpenOptions};

    fn make_pdfa4_file(
        with_rev: bool,
        with_piece_info: bool,
        info_entries: &[(&str, &str)],
    ) -> File {
        let mut edit = Edit::new(&File::empty());
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        let content = edit.add(Stream::new(
            Dict::new(),
            b"/Artifact BMC 0 g 0 0 10 10 re f EMC".to_vec(),
        ));
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");

        let icc = write_profile(&ProfileSpec {
            version: IccVersion::V4,
            description: "sRGB",
            model: ProfileModel::srgb(),
        });
        let mut icc_dict = Dict::new();
        icc_dict.set("N", 3);
        icc_dict.set("Filter", Object::name("FlateDecode"));
        let icc_ref = edit.add(Stream::new(icc_dict, encode_flate(&icc, 6)));
        let mut oi = Dict::new();
        oi.set("Type", Object::name("OutputIntent"));
        oi.set("S", Object::name("GTS_PDFA1"));
        oi.set("OutputConditionIdentifier", PdfString::from_text("sRGB"));
        oi.set("DestOutputProfile", icc_ref);
        let oi_ref = edit.add(oi);

        edit.update_root(|root| {
            root.set("Version", Object::name("2.0"));
            root.set("OutputIntents", vec![Object::Reference(oi_ref)]);
            if with_piece_info {
                let mut pi = Dict::new();
                pi.set("App", Dict::new());
                root.set("PieceInfo", pi);
            }
        });

        let id_bytes = PdfString::new_hex([0xAB; 16]);
        edit.set_trailer_entry(
            "ID",
            Some(vec![Object::from(id_bytes.clone()), Object::from(id_bytes)].into()),
        );

        if !info_entries.is_empty() {
            let mut info = Dict::new();
            for &(k, v) in info_entries {
                info.set(k, PdfString::new(v.as_bytes()));
            }
            let info_ref = edit.add(info);
            edit.set_trailer_entry("Info", Some(info_ref.into()));
        }

        let mut xmp = XmpPacket::new();
        xmp.pdfa_part = Some(4);
        xmp.pdfa_rev = with_rev.then(|| "2020".to_owned());
        xmp.modify_date = Some("2026-03-15T10:20:30Z".to_owned());
        xmp.write_to_edit(&mut edit);

        let committed = edit.commit();
        let mut raw =
            crate::syntax::write::write(&committed, &crate::syntax::WriteOptions::default())
                .expect("writes");
        raw[5..8].copy_from_slice(b"2.0");
        File::open(Arc::from(raw), &OpenOptions::default()).expect("opens")
    }

    #[test]
    fn pdfa4_requires_rev_2020_and_enforces_iso_19005_4_info_rules() {
        // Missing pdfaid:rev = "2020" fails.
        let no_rev = make_pdfa4_file(false, false, &[]);
        let r = check_conformance(&no_rev, Conformance::pdf_a(PdfALevel::A4));
        assert!(!r.is_conformant());
        assert!(
            r.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.7.3")
        );

        // /Info present without /PieceInfo fails.
        let info_no_piece = make_pdfa4_file(true, false, &[("ModDate", "D:20260315102030Z")]);
        let r = check_conformance(&info_no_piece, Conformance::pdf_a(PdfALevel::A4));
        assert!(!r.is_conformant());
        assert!(
            r.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.1.3")
        );

        // /CreationDate in /Info fails even when /PieceInfo exists.
        let info_creation = make_pdfa4_file(
            true,
            true,
            &[
                ("CreationDate", "D:20260315102030Z"),
                ("ModDate", "D:20260315102030Z"),
            ],
        );
        let r = check_conformance(&info_creation, Conformance::pdf_a(PdfALevel::A4));
        assert!(!r.is_conformant());
        assert!(
            r.violations
                .iter()
                .any(|v| v.message.contains("CreationDate"))
        );

        // /PieceInfo + /Info containing ONLY matching /ModDate passes!
        let valid_piece = make_pdfa4_file(true, true, &[("ModDate", "D:20260315102030Z")]);
        let r = check_conformance(&valid_piece, Conformance::pdf_a(PdfALevel::A4));
        assert!(r.is_conformant(), "violations: {r}");
    }

    #[test]
    fn pdfa_detects_inline_image_device_colorspace() {
        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);
        let page_id = base.page(0).expect("page 0").id().expect("page id");
        // Inline image using /CS /CMYK against an sRGB OutputIntent must fail conformance.
        let content = b"BI /W 1 /H 1 /CS /CMYK /BPC 8 ID \x00\x00\x00\x00 EI".to_vec();
        let stm = edit.add(Stream::new(Dict::new(), content));
        edit.update_dict(page_id, |d| d.set("Contents", stm))
            .expect("updates contents");
        let with_inline_cmyk = edit.commit();
        let rep = check_conformance(&with_inline_cmyk, Conformance::pdf_a(PdfALevel::A4));
        assert!(!rep.is_conformant());
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("DeviceCMYK"))
        );
    }

    #[test]
    fn conformance_report_uses_honest_built_in_checks_wording() {
        let valid = make_pdfa4_file(true, false, &[]);
        let rep = check_conformance(&valid, Conformance::pdf_a(PdfALevel::A4));
        assert!(rep.is_conformant(), "violations: {rep}");
        let formatted = rep.to_string();
        assert!(
            formatted.contains("no issues detected by RuPDF's built-in checks"),
            "unexpected display wording: {formatted}"
        );
    }

    #[test]
    fn pdfa_catches_interpolate_transfer_functions_annotations_and_cidset() {
        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);
        let page_id = base.page(0).expect("page 0").id().expect("page id");

        // 1. Image with /Interpolate true.
        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 1);
        img_dict.set("Height", 1);
        img_dict.set("ColorSpace", Object::name("DeviceGray"));
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("Interpolate", true);
        let img_ref = edit.add(Stream::new(img_dict, vec![128]));

        // 2. ExtGState with /TR /Identity (forbidden) and /TR2 /Identity (forbidden).
        let mut gs = Dict::new();
        gs.set("Type", Object::name("ExtGState"));
        gs.set("TR", Object::name("Identity"));
        gs.set("TR2", Object::name("Identity"));
        let gs_ref = edit.add(gs);

        // 3. Text annotation missing /F and /AP with non-zero /Rect.
        let mut annot = Dict::new();
        annot.set("Type", Object::name("Annot"));
        annot.set("Subtype", Object::name("Text"));
        annot.set(
            "Rect",
            vec![
                Object::Int(10),
                Object::Int(10),
                Object::Int(30),
                Object::Int(30),
            ],
        );
        let annot_ref = edit.add(annot);

        // 4. CIDFont with empty/incomplete /CIDSet (missing CID 0).
        let cidset_ref = edit.add(Stream::new(Dict::new(), vec![0x00]));
        let font_file_ref = edit.add(Stream::new(Dict::new(), vec![0x00, 0x01, 0x00, 0x00]));
        let mut fd = Dict::new();
        fd.set("Type", Object::name("FontDescriptor"));
        fd.set("FontName", Object::name("TestCID"));
        fd.set("FontFile2", font_file_ref);
        fd.set("CIDSet", cidset_ref);
        let fd_ref = edit.add(fd);
        let mut cid_font = Dict::new();
        cid_font.set("Type", Object::name("Font"));
        cid_font.set("Subtype", Object::name("CIDFontType2"));
        cid_font.set("BaseFont", Object::name("TestCID"));
        cid_font.set("CIDToGIDMap", Object::name("Identity"));
        cid_font.set("FontDescriptor", fd_ref);
        let cid_ref = edit.add(cid_font);
        let mut type0 = Dict::new();
        type0.set("Type", Object::name("Font"));
        type0.set("Subtype", Object::name("Type0"));
        type0.set("BaseFont", Object::name("TestCID"));
        type0.set("Encoding", Object::name("Identity-H"));
        type0.set("DescendantFonts", vec![Object::Reference(cid_ref)]);
        let type0_ref = edit.add(type0);

        let mut xobjs = Dict::new();
        xobjs.set("Im0", img_ref);
        let mut gstates = Dict::new();
        gstates.set("GS0", gs_ref);
        let mut fonts = Dict::new();
        fonts.set("F0", type0_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        res.set("ExtGState", gstates);
        res.set("Font", fonts);
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Annots", vec![Object::Reference(annot_ref)]);
        })
        .expect("updates page");

        let broken = edit.commit();
        let rep = check_conformance(&broken, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("Interpolate")),
            "expected Interpolate violation: {rep}"
        );
        assert!(
            rep.violations.iter().any(|v| v.message.contains("(/TR)")),
            "expected /TR violation: {rep}"
        );
        assert!(
            rep.violations.iter().any(|v| v.message.contains("(/TR2)")),
            "expected /TR2 violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("/F flags")),
            "expected /F violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("/AP appearance")),
            "expected /AP violation: {rep}"
        );
        assert!(
            rep.violations.iter().any(|v| v.message.contains("/CIDSet")),
            "expected /CIDSet violation: {rep}"
        );
    }

    #[test]
    fn pdfua1_ignores_unused_acroform_dr_fonts_and_allows_headerless_tables_and_link_alt() {
        let mut edit = Edit::new(&File::empty());

        // Unused unembedded AcroForm /DR fonts (exact pattern in veraPDF PDF/UA-1 test files).
        let mut helv = Dict::new();
        helv.set("Type", Object::name("Font"));
        helv.set("Subtype", Object::name("Type1"));
        helv.set("BaseFont", Object::name("Helvetica"));
        let helv_ref = edit.add(helv);
        let mut dr_fonts = Dict::new();
        dr_fonts.set("Helv", helv_ref);
        let mut dr = Dict::new();
        dr.set("Font", dr_fonts);
        let mut acroform = Dict::new();
        acroform.set("DR", dr);
        acroform.set("Fields", Vec::<Object>::new());
        let acro_ref = edit.add(acroform);

        // Link annotation without /Contents, described via enclosing <Link> /Alt + OBJR.
        let mut link_annot = Dict::new();
        link_annot.set("Type", Object::name("Annot"));
        link_annot.set("Subtype", Object::name("Link"));
        link_annot.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(50),
                Object::Int(20),
            ],
        );
        let link_annot_ref = edit.add(link_annot);

        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page.set("Tabs", Object::name("S"));
        page.set("Annots", vec![Object::Reference(link_annot_ref)]);
        let content = edit.add(Stream::new(
            Dict::new(),
            b"/Artifact BMC 0 g 0 0 10 10 re f EMC".to_vec(),
        ));
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");

        // Headerless Table + <Link /Alt (...)> with OBJR pointing at link_annot_ref.
        let mut objr = Dict::new();
        objr.set("Type", Object::name("OBJR"));
        objr.set("Obj", link_annot_ref);
        let mut link_se = Dict::new();
        link_se.set("Type", Object::name("StructElem"));
        link_se.set("S", Object::name("Link"));
        link_se.set("Alt", PdfString::from_text("Visit homepage"));
        link_se.set("K", objr);
        let link_se_ref = edit.add(link_se);

        let mut td = Dict::new();
        td.set("Type", Object::name("StructElem"));
        td.set("S", Object::name("TD"));
        let td_ref = edit.add(td);
        let mut tr = Dict::new();
        tr.set("Type", Object::name("StructElem"));
        tr.set("S", Object::name("TR"));
        tr.set("K", td_ref);
        let tr_ref = edit.add(tr);
        let mut table = Dict::new();
        table.set("Type", Object::name("StructElem"));
        table.set("S", Object::name("Table"));
        table.set("K", tr_ref);
        let table_ref = edit.add(table);

        let mut doc_se = Dict::new();
        doc_se.set("Type", Object::name("StructElem"));
        doc_se.set("S", Object::name("Document"));
        doc_se.set(
            "K",
            vec![Object::Reference(table_ref), Object::Reference(link_se_ref)],
        );
        let doc_se_ref = edit.add(doc_se);
        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_se_ref);
        let sr_ref = edit.add(sr);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        let mut vp = Dict::new();
        vp.set("DisplayDocTitle", true);
        edit.update_root(|root| {
            root.set("AcroForm", acro_ref);
            root.set("MarkInfo", mark_info);
            root.set("ViewerPreferences", vp);
            root.set("Lang", PdfString::from_text("en-US"));
            root.set("StructTreeRoot", sr_ref);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("Accessible Doc".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let doc = edit.commit();
        let rep = check_conformance(&doc, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(rep.is_conformant(), "unexpected PDF/UA-1 violations: {rep}");
    }

    #[test]
    fn pdfa_catches_inline_lzw_and_pdfa4_non_2x_catalog_version() {
        // Inline image using `/F /LZW` in PDF/A-2b.
        let mut edit = Edit::new(&File::empty());
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        let content = edit.add(Stream::new(
            Dict::new(),
            b"q BI /W 1 /H 1 /CS /G /BPC 8 /F /LZW ID \x80\x00 EI Q".to_vec(),
        ));
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");
        let doc_lzw = edit.commit();
        let rep_lzw = check_conformance(&doc_lzw, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_lzw
                .violations
                .iter()
                .any(|v| v.message.contains("LZWDecode") && v.message.contains("inline image")),
            "expected inline LZW violation: {rep_lzw}"
        );

        // PDF/A-4 with `%PDF-2.0` header but catalog `/Version /1.7`.
        let base_a4 = make_pdfa4_file(true, false, &[]);
        let mut edit4 = Edit::new(&base_a4);
        edit4.update_root(|root| {
            root.set("Version", Object::name("1.7"));
        });
        let bad_ver = edit4.commit();
        let rep_ver = check_conformance(&bad_ver, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            rep_ver
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.1.12"),
            "expected ISO 19005-4 6.1.12 catalog /Version violation: {rep_ver}"
        );
    }

    #[test]
    fn pdfa4_honors_per_page_output_intent_and_catches_ocproperties_as_and_bad_blend_mode() {
        // Page 0 uses DeviceRGB with catalog sRGB OutputIntent; Page 1 has its own CMYK
        // OutputIntent and uses DeviceCMYK -> MUST PASS in PDF/A-4 (ISO 19005-4, 6.2.2 & 6.2.4.3).
        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);
        let cmyk_icc = write_profile(&ProfileSpec {
            version: IccVersion::V4,
            description: "CMYK",
            model: ProfileModel::Cmyk,
        });
        let mut cmyk_icc_dict = Dict::new();
        cmyk_icc_dict.set("N", 4);
        cmyk_icc_dict.set("Filter", Object::name("FlateDecode"));
        let cmyk_icc_ref = edit.add(Stream::new(cmyk_icc_dict, encode_flate(&cmyk_icc, 6)));
        let mut cmyk_oi = Dict::new();
        cmyk_oi.set("Type", Object::name("OutputIntent"));
        cmyk_oi.set("S", Object::name("GTS_PDFA1"));
        cmyk_oi.set("OutputConditionIdentifier", PdfString::from_text("CMYK"));
        cmyk_oi.set("DestOutputProfile", cmyk_icc_ref);
        let cmyk_oi_ref = edit.add(cmyk_oi);

        let mut p1 = Dict::new();
        p1.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        p1.set("OutputIntents", vec![Object::Reference(cmyk_oi_ref)]);
        let p1_content = edit.add(Stream::new(
            Dict::new(),
            b"0 0 0 1 k 0 0 10 10 re f".to_vec(),
        ));
        p1.set("Contents", p1_content);
        edit.insert_page(1, p1).expect("page 1");
        let per_page_ok = edit.commit();
        let rep_ok = check_conformance(&per_page_ok, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            rep_ok.is_conformant(),
            "PDF/A-4 per-page CMYK OutputIntent must pass: {rep_ok}"
        );

        // Now add /OCProperties /D /AS (forbidden by ISO 19005-4, 6.2.9) and invalid /BM /Bogus.
        let mut bad_edit = Edit::new(&per_page_ok);
        let mut d_cfg = Dict::new();
        d_cfg.set("AS", vec![Object::Dict(Arc::new(Dict::new()))]);
        let mut oc_props = Dict::new();
        oc_props.set("D", d_cfg);
        bad_edit.update_root(|root| root.set("OCProperties", oc_props));
        let mut bad_gs = Dict::new();
        bad_gs.set("Type", Object::name("ExtGState"));
        bad_gs.set("BM", Object::name("BogusBlend"));
        bad_edit.add(bad_gs);
        let bad_doc = bad_edit.commit();
        let rep_bad = check_conformance(&bad_doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            rep_bad
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.2.9"),
            "expected ISO 19005-4 6.2.9 OCProperties /AS violation: {rep_bad}"
        );
        assert!(
            rep_bad
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.2.8"),
            "expected ISO 19005-4 6.2.8 invalid /BM violation: {rep_bad}"
        );
    }

    #[test]
    fn pdfua1_catches_untagged_content_rolemap_cycle_and_unmapped_custom_tag() {
        let mut edit = Edit::new(&File::empty());
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        // Untagged painted path outside /Artifact and /MCID!
        let content = edit.add(Stream::new(Dict::new(), b"0 g 0 0 10 10 re f".to_vec()));
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");

        let mut custom_se = Dict::new();
        custom_se.set("Type", Object::name("StructElem"));
        custom_se.set("S", Object::name("MyCustomWidgetTag"));
        let custom_ref = edit.add(custom_se);

        let mut role_map = Dict::new();
        role_map.set("CycleA", Object::name("CycleB"));
        role_map.set("CycleB", Object::name("CycleA"));
        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("RoleMap", role_map);
        sr.set("K", custom_ref);
        let sr_ref = edit.add(sr);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        let mut vp = Dict::new();
        vp.set("DisplayDocTitle", true);
        edit.update_root(|root| {
            root.set("MarkInfo", mark_info);
            root.set("ViewerPreferences", vp);
            root.set("Lang", PdfString::from_text("en-US"));
            root.set("StructTreeRoot", sr_ref);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("Test Doc".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let doc = edit.commit();
        let rep = check_conformance(&doc, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            rep.violations.iter().any(|v| v
                .message
                .contains("neither tagged with /MCID nor marked as /Artifact")),
            "expected untagged real content violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("circular mapping")),
            "expected /RoleMap cycle violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("MyCustomWidgetTag")),
            "expected unmapped custom tag violation: {rep}"
        );
    }

    #[test]
    fn pdfa_levels_1a_2a_and_4e_validate_directly() {
        assert_eq!(PdfALevel::parse_label("1a"), Some(PdfALevel::A1a));
        assert_eq!(PdfALevel::parse_label("2a"), Some(PdfALevel::A2a));
        assert_eq!(PdfALevel::parse_label("4e"), Some(PdfALevel::A4e));

        // Plain untagged PDF/A-1b-like file fails PDF/A-1a on missing structure tree & MarkInfo.
        let base = make_pdfa4_file(true, false, &[]);
        let r1a = check_conformance(&base, Conformance::pdf_a(PdfALevel::A1a));
        assert!(
            r1a.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-1, 6.8.2"),
            "expected PDF/A-1a MarkInfo violation: {r1a}"
        );
        let r2a = check_conformance(&base, Conformance::pdf_a(PdfALevel::A2a));
        assert!(
            r2a.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.7.2"),
            "expected PDF/A-2a MarkInfo violation: {r2a}"
        );
        // PDF/A-4e checks exact conformance = "E".
        let r4e = check_conformance(&base, Conformance::pdf_a(PdfALevel::A4e));
        assert!(
            r4e.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.7.3"),
            "expected PDF/A-4e pdfaid:conformance='E' violation: {r4e}"
        );
    }

    #[test]
    fn unembedded_inline_ap_font_is_caught_in_pdfa_and_pdfua() {
        let base = make_pdfa4_file(false, false, &[]);
        let mut edit = Edit::new(&base);

        // Build an annotation with an inline (direct dictionary) unembedded Helvetica font inside
        // /AP /N /Resources /Font — previously invisible to indirect-only font collection.
        let mut inline_font = Dict::new();
        inline_font.set("Type", Object::name("Font"));
        inline_font.set("Subtype", Object::name("Type1"));
        inline_font.set("BaseFont", Object::name("Helvetica"));
        inline_font.set("Encoding", Object::name("WinAnsiEncoding"));

        let mut fonts = Dict::new();
        fonts.set("F1", inline_font);
        let mut res = Dict::new();
        res.set("Font", fonts);

        let mut ap_dict = Dict::new();
        ap_dict.set("Type", Object::name("XObject"));
        ap_dict.set("Subtype", Object::name("Form"));
        ap_dict.set("FormType", 1);
        ap_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(20),
            ],
        );
        ap_dict.set("Resources", res);
        let ap_ref = edit.add(Stream::new(
            ap_dict,
            b"BT /F1 10 Tf (Signed) Tj ET".to_vec(),
        ));

        let mut ap = Dict::new();
        ap.set("N", ap_ref);
        let mut annot = Dict::new();
        annot.set("Type", Object::name("Annot"));
        annot.set("Subtype", Object::name("Widget"));
        annot.set("F", 4);
        annot.set(
            "Rect",
            vec![
                Object::Int(10),
                Object::Int(10),
                Object::Int(110),
                Object::Int(30),
            ],
        );
        annot.set("AP", ap);
        let annot_ref = edit.add(annot);

        let page_id = base.page(0).expect("page 0").id().expect("page id");
        edit.update_dict(page_id, |d| {
            d.set("Annots", vec![Object::Reference(annot_ref)]);
        })
        .expect("attach annot");
        let doc = edit.commit();

        let pdfa_rep = check_conformance(&doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            pdfa_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.11.4" && v.message.contains("Helvetica")),
            "expected unembedded inline /AP font to fail PDF/A-2b: {pdfa_rep}"
        );

        let pdfua_rep = check_conformance(&doc, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            pdfua_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.21.4.1"),
            "expected unembedded inline /AP font to fail PDF/UA-1: {pdfua_rep}"
        );
    }

    #[test]
    fn transparency_blending_group_allows_matching_device_color_and_catches_missed_rules() {
        // 1. Page has CMYK OutputIntent, and a Form XObject inside has an RGB ICCBased
        // transparency blending group that draws DeviceRGB -> MUST PASS 6.2.4.3 in PDF/A-4!
        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);

        let cmyk_icc = write_profile(&ProfileSpec {
            version: IccVersion::V4,
            description: "CMYK",
            model: ProfileModel::Cmyk,
        });
        let mut cmyk_dict = Dict::new();
        cmyk_dict.set("N", 4);
        cmyk_dict.set("Filter", Object::name("FlateDecode"));
        let cmyk_ref = edit.add(Stream::new(cmyk_dict, encode_flate(&cmyk_icc, 6)));

        let mut cmyk_oi = Dict::new();
        cmyk_oi.set("Type", Object::name("OutputIntent"));
        cmyk_oi.set("S", Object::name("GTS_PDFA1"));
        cmyk_oi.set("OutputConditionIdentifier", PdfString::from_text("FOGRA39"));
        cmyk_oi.set("DestOutputProfile", cmyk_ref);
        let cmyk_oi_ref = edit.add(cmyk_oi);
        edit.update_root(|root| {
            root.set("OutputIntents", vec![Object::Reference(cmyk_oi_ref)]);
        });

        let srgb_icc = write_profile(&ProfileSpec {
            version: IccVersion::V4,
            description: "sRGB",
            model: ProfileModel::srgb(),
        });
        let mut srgb_dict = Dict::new();
        srgb_dict.set("N", 3);
        srgb_dict.set("Filter", Object::name("FlateDecode"));
        let srgb_ref = edit.add(Stream::new(srgb_dict, encode_flate(&srgb_icc, 6)));

        let mut group = Dict::new();
        group.set("Type", Object::name("Group"));
        group.set("S", Object::name("Transparency"));
        group.set(
            "CS",
            vec![Object::name("ICCBased"), Object::Reference(srgb_ref)],
        );

        let mut form_dict = Dict::new();
        form_dict.set("Type", Object::name("XObject"));
        form_dict.set("Subtype", Object::name("Form"));
        form_dict.set("FormType", 1);
        form_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(50),
                Object::Int(50),
            ],
        );
        form_dict.set("Group", group);
        let form_ref = edit.add(Stream::new(form_dict, b"1 0 0 rg 0 0 10 10 re f".to_vec()));

        let mut xobjs = Dict::new();
        xobjs.set("Fm1", form_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        let page_content = edit.add(Stream::new(Dict::new(), b"/Fm1 Do".to_vec()));
        let page_id = base.page(0).expect("page 0").id().expect("page id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", page_content);
        })
        .expect("update page");
        let ok_doc = edit.commit();
        let ok_rep = check_conformance(&ok_doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            !ok_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.2.4.3"),
            "DeviceRGB inside an RGB ICCBased transparency group must not false-alarm 6.2.4.3: {ok_rep}"
        );

        // 2. Undefined operator inside BX/EX (6.2.2) + inconsistent Separation definitions (6.2.4.4).
        let mut edit2 = Edit::new(&ok_doc);
        let mut tint1 = Dict::new();
        tint1.set("FunctionType", 2);
        tint1.set("Domain", vec![Object::Int(0), Object::Int(1)]);
        tint1.set(
            "C0",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(0),
                Object::Int(0),
            ],
        );
        tint1.set(
            "C1",
            vec![
                Object::Int(1),
                Object::Int(0),
                Object::Int(0),
                Object::Int(0),
            ],
        );
        tint1.set("N", 1);

        let mut tint2 = Dict::new();
        tint2.set("FunctionType", 2);
        tint2.set("Domain", vec![Object::Int(0), Object::Int(1)]);
        tint2.set(
            "C0",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(0),
                Object::Int(0),
            ],
        );
        tint2.set(
            "C1",
            vec![
                Object::Int(0),
                Object::Int(1),
                Object::Int(0),
                Object::Int(0),
            ],
        );
        tint2.set("N", 1);

        let mut cs_dict = Dict::new();
        cs_dict.set(
            "CS1",
            vec![
                Object::name("Separation"),
                Object::name("SpotRed"),
                Object::name("DeviceCMYK"),
                Object::from(tint1),
            ],
        );
        cs_dict.set(
            "CS2",
            vec![
                Object::name("Separation"),
                Object::name("SpotRed"),
                Object::name("DeviceCMYK"),
                Object::from(tint2),
            ],
        );
        let mut res2 = Dict::new();
        res2.set("ColorSpace", cs_dict);
        let bad_content = edit2.add(Stream::new(
            Dict::new(),
            b"BX /BadOp 1 2 bogus_op EX /NotAnIntent ri".to_vec(),
        ));
        edit2
            .update_dict(page_id, |d| {
                d.set("Resources", res2);
                d.set("Contents", bad_content);
            })
            .expect("update page 2");
        let bad_doc = edit2.commit();
        let bad_rep = check_conformance(&bad_doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            bad_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.2.2"),
            "expected undefined operator inside BX/EX to fail 6.2.2: {bad_rep}"
        );
        assert!(
            bad_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.2.4"),
            "expected invalid `ri` operator to fail 6.2.4: {bad_rep}"
        );
        assert!(
            bad_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.2.4.4"),
            "expected inconsistent Separation colorant to fail 6.2.4.4: {bad_rep}"
        );
    }

    #[test]
    fn pdfua_validates_bcp47_lang_and_table_containment() {
        assert!(is_valid_bcp47_lang("en-US"));
        assert!(is_valid_bcp47_lang("zh-Hans-CN"));
        assert!(is_valid_bcp47_lang("p"));
        assert!(is_valid_bcp47_lang("p-pt"));
        assert!(!is_valid_bcp47_lang("en_US"));
        assert!(!is_valid_bcp47_lang("123"));

        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);
        // Place a <TD> directly under <Document> (missing <TR> parent) and give Catalog an
        // invalid BCP 47 tag `en_US`.
        let mut td = Dict::new();
        td.set("Type", Object::name("StructElem"));
        td.set("S", Object::name("TD"));
        let td_ref = edit.add(td);

        let mut doc_el = Dict::new();
        doc_el.set("Type", Object::name("StructElem"));
        doc_el.set("S", Object::name("Document"));
        doc_el.set("K", vec![Object::Reference(td_ref)]);
        let doc_ref = edit.add(doc_el);

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", vec![Object::Reference(doc_ref)]);
        let sr_ref = edit.add(sr);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        edit.update_root(|root| {
            root.set("MarkInfo", mark_info);
            root.set("Lang", PdfString::from_text("en_US"));
            root.set("StructTreeRoot", sr_ref);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("Lang Test".to_owned());
        xmp.pdfua_part = Some(2);
        xmp.pdfua_rev = Some("2024".to_owned());
        xmp.write_to_edit(&mut edit);

        let doc = edit.commit();
        let rep = check_conformance(&doc, Conformance::pdf_ua(PdfUaLevel::Ua2));
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-2, 8.4.4"),
            "expected invalid BCP 47 catalog /Lang violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.message.contains("<TD>") && v.message.contains("invalid parent")),
            "expected <TD> containment violation: {rep}"
        );
    }

    #[test]
    fn image_xobject_with_smask_stream_passes_pdfa4_without_extgstate_fp() {
        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);

        let mut smask_dict = Dict::new();
        smask_dict.set("Type", Object::name("XObject"));
        smask_dict.set("Subtype", Object::name("Image"));
        smask_dict.set("Width", 1);
        smask_dict.set("Height", 1);
        smask_dict.set("BitsPerComponent", 8);
        smask_dict.set("ColorSpace", Object::name("DeviceGray"));
        let smask_ref = edit.add(Stream::new(smask_dict, vec![128]));

        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 1);
        img_dict.set("Height", 1);
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("ColorSpace", Object::name("DeviceRGB"));
        img_dict.set("SMask", smask_ref);
        let img_ref = edit.add(Stream::new(img_dict, vec![255, 0, 0]));

        let mut xobjs = Dict::new();
        xobjs.set("Im0", img_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        let content = edit.add(Stream::new(Dict::new(), b"/Im0 Do".to_vec()));
        let page_id = base.page(0).expect("page 0").id().expect("page id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content);
        })
        .expect("update page");
        let doc = edit.commit();

        let rep = check_conformance(&doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            rep.is_conformant(),
            "Image XObject with DeviceGray /SMask stream must pass PDF/A-4 cleanly: {rep}"
        );
    }

    #[test]
    fn pdfa4_allows_empty_or_permitted_aa_and_omitted_output_condition_id() {
        // 1. Omitted /OutputConditionIdentifier with /DestOutputProfile passes PDF/A-4, and
        //    empty /AA << >> on Catalog + permitted /AA keys (E/X/D/U/Fo/Bl) on a non-Widget
        //    annotation pass ISO 19005-4 §6.6.3.
        let base = make_pdfa4_file(true, false, &[]);
        let oi_ref = base
            .get(&base.root(), "OutputIntents")
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(Object::as_reference)
            .expect("OutputIntent ref");
        let page_id = base.page(0).expect("page 0").id().expect("page id");

        let mut edit = Edit::new(&base);
        edit.update_dict(oi_ref, |d| {
            d.remove("OutputConditionIdentifier");
        })
        .expect("update OutputIntent");

        let mut link_aa = Dict::new();
        let mut go_to = Dict::new();
        go_to.set("S", Object::name("GoTo"));
        link_aa.set("E", go_to);
        let mut link = Dict::new();
        link.set("Type", Object::name("Annot"));
        link.set("Subtype", Object::name("Link"));
        link.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
            ],
        );
        link.set("F", 4);
        link.set("AA", link_aa);
        let link_ref = edit.add(link);

        edit.update_dict(page_id, |d| {
            d.set("Annots", vec![Object::Reference(link_ref)]);
        })
        .expect("update page");
        edit.update_root(|root| {
            root.set("AA", Dict::new());
        });
        let pass_doc = edit.commit();

        let pass_rep = check_conformance(&pass_doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            pass_rep.is_conformant(),
            "PDF/A-4 must allow omitted OutputConditionIdentifier, empty Catalog /AA, and Link /AA /E: {pass_rep}"
        );
        // Earlier PDF/A parts (1-3) still reject any non-null /AA (including empty dict).
        let pass_root = pass_doc.root();
        assert!(has_forbidden_aa_for_pdfa(&pass_doc, &pass_root, false, 1));
        assert!(has_forbidden_aa_for_pdfa(&pass_doc, &pass_root, false, 2));

        // 2. Disallowed Catalog /AA key (/WC) and non-empty Widget /AA must fail ISO 19005-4 §6.6.3.
        let mut edit_bad_cat = Edit::new(&base);
        let mut bad_cat_aa = Dict::new();
        bad_cat_aa.set("WC", Dict::new());
        edit_bad_cat.update_root(|root| {
            root.set("AA", bad_cat_aa);
        });
        let bad_cat_doc = edit_bad_cat.commit();
        let bad_cat_rep = check_conformance(&bad_cat_doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            bad_cat_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.6.3"),
            "Catalog /AA with /WC must fail ISO 19005-4, 6.6.3: {bad_cat_rep}"
        );

        let mut edit_bad_widget = Edit::new(&base);
        let mut widget_aa = Dict::new();
        widget_aa.set("E", Dict::new());
        let mut widget = Dict::new();
        widget.set("Type", Object::name("Annot"));
        widget.set("Subtype", Object::name("Widget"));
        widget.set("AA", widget_aa);
        let widget_ref = edit_bad_widget.add(widget);
        edit_bad_widget
            .update_dict(page_id, |d| {
                d.set("Annots", vec![Object::Reference(widget_ref)]);
            })
            .expect("update page");
        let bad_widget_doc = edit_bad_widget.commit();
        let bad_widget_rep = check_conformance(&bad_widget_doc, Conformance::pdf_a(PdfALevel::A4));
        assert!(
            bad_widget_rep
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-4, 6.6.3"),
            "Widget non-empty /AA must fail ISO 19005-4, 6.6.3: {bad_widget_rep}"
        );
    }
}
