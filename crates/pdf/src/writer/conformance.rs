//! PDF/A (ISO 19005-1..4) and PDF/UA (ISO 14289-1..2) conformance validation.
//!
//! [`check_conformance`] inspects any [`File`] and reports every violated rule in plain words with
//! its standard clause. [`PdfWriter`](super::PdfWriter) also tracks features while streaming pages
//! and refuses to claim any conformance level whose requirements are not met.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use rupdf_color::{IccProfile, IccSpace};
use rupdf_display::StructureRole;
use rupdf_font::{Font, GlyphId};

use super::options::{Conformance, PdfALevel, PdfUaLevel, Trapped};
use super::xmp::{XmpPacket, parse_xmp_date, validate_xmp_for_pdfa};
use crate::content::{Operation, OperationParser};
use crate::syntax::{Dict, File, ObjRef, Object, PdfDate, PdfVersion, Stream, read_name_tree};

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
            if pdf_a == PdfALevel::A1b && version != PdfVersion::new(1, 4) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.2",
                    format!("PDF/A-1b requires PDF version 1.4, found {version}"),
                    None,
                );
            } else if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f)
                && version != PdfVersion::new(2, 0)
            {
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
                    "transparency (alpha < 1, non-normal blend modes, soft masks, or transparency groups) is forbidden in PDF/A-1b",
                    None,
                );
            }

            if !pdf_a.allows_jpeg2000() && (self.uses_jpx || self.uses_jbig2) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.10",
                    "JPEG 2000 (JPXDecode) and JBIG2 (JBIG2Decode) image streams are forbidden in PDF/A-1b",
                    None,
                );
            }

            if pdf_a == PdfALevel::A1b && (self.uses_icc_v4 || output_intent_v4) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.2.2",
                    "ICC v4 profiles are forbidden in PDF/A-1b; use ICC v2 profiles",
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
                    match pdf_a {
                        PdfALevel::A1b => "ISO 19005-1, 6.3.5",
                        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.2.10.4",
                        _ => "ISO 19005-2, 6.2.11.4",
                    },
                    format!("font '{font_name}' is not embedded"),
                    None,
                );
            }

            if pdf_a.requires_unicode() && self.missing_unicode_glyphs > 0 {
                report.push(
                    std_name,
                    if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f) {
                        "ISO 19005-4, 6.2.10.7"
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

            if self.has_attachments {
                match pdf_a {
                    PdfALevel::A1b => report.push(
                        std_name,
                        "ISO 19005-1, 6.1.11",
                        "embedded file attachments are forbidden in PDF/A-1b",
                        None,
                    ),
                    PdfALevel::A2b | PdfALevel::A2u => report.push(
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
                    PdfALevel::A3b | PdfALevel::A4f => {
                        let clause = if pdf_a == PdfALevel::A4f {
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
                    match pdf_a {
                        PdfALevel::A1b => "ISO 19005-1, 6.6.1",
                        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.6.1",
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

    // Encryption forbidden in all PDF/A parts.
    if file.access().is_some() || file.trailer().contains_key("Encrypt") {
        report.push(
            std_name,
            match pdf_a {
                PdfALevel::A1b => "ISO 19005-1, 6.1.3",
                PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.1.3",
                _ => "ISO 19005-2, 6.1.3",
            },
            "encryption is forbidden in PDF/A files",
            None,
        );
    }

    // Version check.
    match pdf_a {
        PdfALevel::A1b if version > PdfVersion::new(1, 4) => report.push(
            std_name,
            "ISO 19005-1, 6.1.2",
            format!("PDF/A-1b requires PDF version 1.4 or earlier, found {version}"),
            None,
        ),
        PdfALevel::A4 | PdfALevel::A4f if version != PdfVersion::new(2, 0) => report.push(
            std_name,
            "ISO 19005-4, 6.1.2",
            format!("{std_name} requires PDF version 2.0, found {version}"),
            None,
        ),
        PdfALevel::A2b | PdfALevel::A2u | PdfALevel::A3b if version > PdfVersion::new(1, 7) => {
            report.push(
                std_name,
                "ISO 19005-2, 6.1.2",
                format!("{std_name} requires PDF version 1.7 or earlier, found {version}"),
                None,
            );
        }
        _ => {}
    }
    if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f)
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

    // Trailer /ID is mandatory in PDF/A-2/3/4 (only recommended in PDF/A-1 per ISO 19005-1 6.1.3).
    if pdf_a != PdfALevel::A1b {
        let has_id = file
            .get(file.trailer(), "ID")
            .as_array()
            .is_some_and(|arr| arr.len() == 2);
        if !has_id {
            report.push(
                std_name,
                if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f) {
                    "ISO 19005-4, 6.1.3"
                } else {
                    "ISO 19005-2, 6.1.3"
                },
                "file trailer must contain a two-element /ID array",
                None,
            );
        }
    }

    // OutputIntent validation (catalog-level, plus page-level in PDF/A-4 per ISO 19005-4 6.2.2).
    let mut output_intent_space: Option<IccSpace> = None;
    let mut output_intent_v4 = false;
    let mut inspect_output_intents = |owner: &Dict| {
        if let Object::Array(intents) = file.get(owner, "OutputIntents") {
            for item in intents.iter() {
                let resolved = file.resolve(item);
                let Some(dict) = resolved.as_dict() else {
                    continue;
                };
                let is_pdfa_oi = file
                    .get(dict, "S")
                    .as_name()
                    .is_some_and(|n| *n == "GTS_PDFA1");
                if !is_pdfa_oi {
                    continue;
                }
                if let Object::Stream(profile_stream) = file.get(dict, "DestOutputProfile") {
                    let bytes = file.stream_bytes(&profile_stream).data;
                    match IccProfile::parse(&bytes) {
                        Ok(profile) => {
                            if output_intent_space.is_none() {
                                output_intent_space = Some(profile.space());
                            }
                            if profile.version().0 >= 4 {
                                output_intent_v4 = true;
                            }
                        }
                        Err(_) => {
                            report.push(
                                std_name,
                                "ISO 19005-1, 6.2.2",
                                "OutputIntent /DestOutputProfile is not a valid ICC profile",
                                item.as_reference(),
                            );
                        }
                    }
                }
            }
        }
    };
    inspect_output_intents(root);
    if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f) {
        for page_idx in 0..file.page_count() {
            if let Ok(page) = file.page(page_idx) {
                inspect_output_intents(page.dict());
            }
        }
    }
    if pdf_a == PdfALevel::A1b && output_intent_v4 {
        report.push(
            std_name,
            "ISO 19005-1, 6.2.2",
            "PDF/A-1b OutputIntent must use an ICC v2 profile, not ICC v4",
            None,
        );
    }

    // Scan rendered pages, resources, annotations, and objects for forbidden filters,
    // object streams, transparency, transfer functions, image interpolation, annotations,
    // fonts, CIDSet completeness, external files, ICC v4 profiles, and actions.
    let mut uses_device_gray = false;
    let mut uses_device_rgb = false;
    let mut uses_device_cmyk = false;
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

    let rendered_fonts = collect_rendered_font_ids(file);

    // Walk every page in the page tree first (honoring inherited `/Resources` and `/Default*`
    // color-space substitutions on nested Form XObjects, Images, Patterns, Shadings, `/AP`, and
    // inline images).
    for page_idx in 0..file.page_count() {
        if let Ok(page) = file.page(page_idx) {
            if let Some(pid) = page.id() {
                visited_pages.insert(pid);
            }
            if !file.get(page.dict(), "PieceInfo").is_null() {
                has_any_piece_info = true;
            }
            if let Some(group) = file.get(page.dict(), "Group").as_dict()
                && file
                    .get(group, "S")
                    .as_name()
                    .is_some_and(|n| *n == "Transparency")
            {
                found_transparency = true;
            }
            let inherited_res = page
                .attribute("Resources")
                .and_then(|o| file.resolve(o).as_dict().cloned());
            walk_page_and_nested_streams(
                file,
                page.dict(),
                inherited_res.as_ref(),
                pdf_a,
                std_name,
                &mut visited_substreams,
                &mut checked_extgstates,
                &mut mask_image_ids,
                &mut uses_device_gray,
                &mut uses_device_rgb,
                &mut uses_device_cmyk,
                &mut found_transparency,
                &mut inline_flags,
                report,
            );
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

    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        if let Object::Stream(stream) = &obj {
            let dict = &stream.dict;
            if pdf_a == PdfALevel::A1b && (dict.is_type("ObjStm") || dict.is_type("XRef")) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.4",
                    "object streams and cross-reference streams are forbidden in PDF/A-1b",
                    Some(id),
                );
            }
            if dict.contains_key("F") || dict.contains_key("FFilter") {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.7",
                    "external stream files (/F) are forbidden in PDF/A",
                    Some(id),
                );
            }
            for filter in file.stream_filters(stream) {
                if filter.name == "LZWDecode" {
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.1.10",
                        "LZWDecode filter is forbidden in PDF/A",
                        Some(id),
                    );
                }
                if pdf_a == PdfALevel::A1b
                    && (filter.name == "JPXDecode" || filter.name == "JBIG2Decode")
                {
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.1.10",
                        format!("{} filter is forbidden in PDF/A-1b", filter.name),
                        Some(id),
                    );
                }
            }
            if dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "Image")
            {
                if file.get(dict, "Interpolate").as_bool() == Some(true) {
                    report.push(
                        std_name,
                        interpolate_clause(pdf_a),
                        "image /Interpolate true is forbidden in PDF/A",
                        Some(id),
                    );
                }
                if dict.contains_key("SMask") {
                    found_transparency = true;
                    if let Some(sm_ref) = dict.get("SMask").and_then(Object::as_reference) {
                        mask_image_ids.insert(sm_ref.number);
                    }
                }
                if let Some(mask_ref) = dict.get("Mask").and_then(Object::as_reference) {
                    mask_image_ids.insert(mask_ref.number);
                }
                if !visited_substreams.contains(&id)
                    && !mask_image_ids.contains(&id.number)
                    && file.get(dict, "ImageMask").as_bool() != Some(true)
                {
                    note_color_space(
                        file,
                        &file.get(dict, "ColorSpace"),
                        &mut uses_device_gray,
                        &mut uses_device_rgb,
                        &mut uses_device_cmyk,
                    );
                }
            }
            if dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "Form")
            {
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
            }
            // ICC profile streams have /N in 1..=4 without /Subtype /Image.
            if pdf_a == PdfALevel::A1b
                && dict.contains_key("N")
                && !dict.contains_key("Subtype")
                && !dict.is_type("ObjStm")
            {
                let data = file.stream_bytes(stream).data;
                if let Ok(profile) = IccProfile::parse(&data)
                    && profile.version().0 >= 4
                {
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.2.2",
                        "embedded ICC profile uses ICC v4, which is forbidden in PDF/A-1b",
                        Some(id),
                    );
                }
            }
        }

        let Some(dict) = obj.as_dict() else {
            continue;
        };
        collect_af(dict);

        // Check ExtGState transparency & forbidden keys (/TR, /TR2, /HT).
        if (dict.is_type("ExtGState")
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

        // Check standalone Halftone dicts with forbidden /TransferFunction.
        if dict.is_type("Halftone")
            && let Some(tf) = dict.get("TransferFunction")
        {
            let resolved = file.resolve(tf);
            if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Default") {
                report.push(
                    std_name,
                    transfer_clause(pdf_a),
                    "non-Default /TransferFunction in halftone dictionary is forbidden in PDF/A",
                    Some(id),
                );
            }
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
            let own_res = file.get(dict, "Resources").as_dict().cloned();
            walk_page_and_nested_streams(
                file,
                dict,
                own_res.as_ref(),
                pdf_a,
                std_name,
                &mut visited_substreams,
                &mut checked_extgstates,
                &mut mask_image_ids,
                &mut uses_device_gray,
                &mut uses_device_rgb,
                &mut uses_device_cmyk,
                &mut found_transparency,
                &mut inline_flags,
                report,
            );
            check_page_annotations_pdfa(file, dict, pdf_a, std_name, &mut checked_annots, report);
        }

        // Check rendered fonts: embedding, CIDToGIDMap, CIDSet completeness, ToUnicode.
        if dict.is_type("Font") && rendered_fonts.contains(&id.number) {
            check_font_dict(file, id, dict, pdf_a, std_name, report);
        }

        // Check actions.
        if let Some(action_type) = file.get(dict, "S").as_name()
            && matches!(
                action_type.as_bytes(),
                b"Launch"
                    | b"Sound"
                    | b"Movie"
                    | b"ResetForm"
                    | b"ImportData"
                    | b"JavaScript"
                    | b"SetState"
                    | b"NOP"
            )
        {
            report.push(
                std_name,
                match pdf_a {
                    PdfALevel::A1b => "ISO 19005-1, 6.6.1",
                    PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.6.1",
                    _ => "ISO 19005-2, 6.6.1",
                },
                format!(
                    "action type /{} is forbidden in PDF/A",
                    action_type.to_text()
                ),
                Some(id),
            );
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
        let clause = match pdf_a {
            PdfALevel::A1b => "ISO 19005-1, 6.1.10",
            PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.1.10",
            _ => "ISO 19005-2, 6.1.10",
        };
        report.push(
            std_name,
            clause,
            "LZWDecode filter is forbidden in PDF/A (inline image)",
            None,
        );
    }
    if pdf_a == PdfALevel::A1b && inline_flags.jpx_or_jbig2 {
        report.push(
            std_name,
            "ISO 19005-1, 6.1.10",
            "JPXDecode/JBIG2Decode filter is forbidden in PDF/A-1b (inline image)",
            None,
        );
    }

    if !pdf_a.allows_transparency() && found_transparency {
        report.push(
            std_name,
            "ISO 19005-1, 6.4",
            "transparency (alpha < 1, non-normal blend modes, soft masks, or transparency groups) is forbidden in PDF/A-1b",
            None,
        );
    }

    check_device_colors(
        report,
        std_name,
        pdf_a,
        uses_device_gray,
        uses_device_rgb,
        uses_device_cmyk,
        output_intent_space,
    );

    // Check attachments in /Names /EmbeddedFiles.
    let attachments = file
        .get(root, "Names")
        .as_dict()
        .map(|names| read_name_tree(file, &file.get(names, "EmbeddedFiles")))
        .unwrap_or_default();
    if !attachments.is_empty() {
        match pdf_a {
            PdfALevel::A1b => report.push(
                std_name,
                "ISO 19005-1, 6.1.11",
                "embedded file attachments are forbidden in PDF/A-1b",
                None,
            ),
            PdfALevel::A2b | PdfALevel::A2u => report.push(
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
            PdfALevel::A3b | PdfALevel::A4f => {
                let clause = if pdf_a == PdfALevel::A4f {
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
    let meta_clause = match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.7.2",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.7.2",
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
            if pdf_a == PdfALevel::A1b && !file.stream_filters(stream).is_empty() {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.7.2",
                    "catalog /Metadata XMP stream must not be compressed or filtered in PDF/A-1b",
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
                    let part_ok = packet.pdfa_part == Some(pdf_a.part());
                    let conf_ok = match pdf_a.conformance_letter() {
                        Some(expected) => packet
                            .pdfa_conformance
                            .as_deref()
                            .is_some_and(|c| c.eq_ignore_ascii_case(expected)),
                        None => packet.pdfa_conformance.is_none(),
                    };
                    let rev_ok = match pdf_a.revision() {
                        Some(expected_rev) => packet.pdfa_rev.as_deref() == Some(expected_rev),
                        None => true,
                    };
                    if !part_ok || !conf_ok || !rev_ok {
                        let clause = if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f) {
                            "ISO 19005-4, 6.7.3"
                        } else {
                            "ISO 19005-1, 6.7.11"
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

const fn interpolate_clause(pdf_a: PdfALevel) -> &'static str {
    match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.2.4",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.2.7",
        _ => "ISO 19005-2, 6.2.8",
    }
}

const fn transfer_clause(pdf_a: PdfALevel) -> &'static str {
    match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.2.8",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.2.5",
        _ => "ISO 19005-2, 6.2.5",
    }
}

/// Checks an `ExtGState` dictionary (indirect or inline) for PDF/A-1 transparency and forbidden
/// transfer functions (`/TR`, non-Default `/TR2`, and `/HT /TransferFunction`).
fn check_extgstate_dict(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    found_transparency: &mut bool,
    report: &mut ConformanceReport,
) {
    if let Some(ca) = file.get(dict, "ca").as_f64()
        && ca < 1.0 - 1e-6
    {
        *found_transparency = true;
    }
    if let Some(ca) = file.get(dict, "CA").as_f64()
        && ca < 1.0 - 1e-6
    {
        *found_transparency = true;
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
    }
    if let Some(smask) = dict.get("SMask") {
        let resolved = file.resolve(smask);
        if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "None") {
            *found_transparency = true;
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
        if let Some(ht_dict) = resolved.as_dict()
            && let Some(tf) = ht_dict.get("TransferFunction")
        {
            let tf_res = file.resolve(tf);
            if !tf_res.is_null() && tf_res.as_name().is_none_or(|n| *n != "Default") {
                report.push(
                    std_name,
                    transfer_clause(pdf_a),
                    "non-Default halftone /TransferFunction is forbidden in PDF/A",
                    id,
                );
            }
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
    let clause_type = match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.5.2",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.3.1",
        _ => "ISO 19005-2, 6.3.1",
    };
    let clause_flags = match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.5.3",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.3.2",
        _ => "ISO 19005-2, 6.3.2",
    };
    let clause_ap = match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.5.3",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.3.3",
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
            "Watermark" => pdf_a == PdfALevel::A1b,
            "3D" | "RichMedia" => true,
            "FileAttachment" => !matches!(pdf_a, PdfALevel::A3b | PdfALevel::A4f),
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
                if !is_popup || pdf_a == PdfALevel::A1b {
                    report.push(
                        std_name,
                        clause_flags,
                        "annotation dictionary must contain the /F flags key",
                        annot_ref,
                    );
                }
            }
            Some(flags) => {
                let forbidden_mask = if pdf_a == PdfALevel::A1b {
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
                if pdf_a == PdfALevel::A1b && (ap.contains_key("R") || ap.contains_key("D")) {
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

fn check_font_dict(
    file: &File,
    id: ObjRef,
    dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let subtype = file.get(dict, "Subtype");
    let Some(subtype) = subtype.as_name() else {
        return;
    };
    if *subtype == "Type3" {
        if pdf_a.requires_unicode() && !dict.contains_key("ToUnicode") {
            report.push(
                std_name,
                "ISO 19005-2, 6.2.11.7.2",
                "Type 3 font must include a /ToUnicode CMap",
                Some(id),
            );
        }
        return;
    }
    if *subtype == "Type0" {
        if pdf_a.requires_unicode() && !dict.contains_key("ToUnicode") {
            report.push(
                std_name,
                "ISO 19005-2, 6.2.11.7.2",
                "composite Type0 font must include a /ToUnicode CMap",
                Some(id),
            );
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
            match pdf_a {
                PdfALevel::A1b => "ISO 19005-1, 6.3.5",
                PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.2.10.4",
                _ => "ISO 19005-2, 6.2.11.4",
            },
            format!("font '{name}' is not embedded"),
            Some(id),
        );
    }
    if *subtype == "CIDFontType2" && !dict.contains_key("CIDToGIDMap") {
        report.push(
            std_name,
            "ISO 19005-1, 6.3.3.2",
            "CIDFontType2 font must specify /CIDToGIDMap",
            Some(id),
        );
    }
    if matches!(subtype.as_bytes(), b"CIDFontType0" | b"CIDFontType2")
        && let Some(fd) = descriptor.as_dict()
        && fd.contains_key("CIDSet")
    {
        check_cid_set_completeness(file, id, dict, fd, pdf_a, std_name, report);
    }
    if pdf_a.requires_unicode()
        && matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1")
        && !dict.contains_key("ToUnicode")
    {
        let has_standard_enc = file
            .get(dict, "Encoding")
            .as_name()
            .is_some_and(|n| matches!(n.as_bytes(), b"WinAnsiEncoding" | b"MacRomanEncoding"));
        if !has_standard_enc {
            report.push(
                std_name,
                "ISO 19005-2, 6.2.11.7.2",
                "simple font without WinAnsi/MacRoman encoding must include /ToUnicode",
                Some(id),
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
    let clause = match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.2.3",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.2.4",
        _ => "ISO 19005-2, 6.2.4",
    };
    if uses_rgb && oi_space != Some(IccSpace::Rgb) {
        report.push(
            std_name,
            clause,
            "DeviceRGB is used without an RGB GTS_PDFA1 OutputIntent",
            None,
        );
    }
    if uses_cmyk && oi_space != Some(IccSpace::Cmyk) {
        report.push(
            std_name,
            clause,
            "DeviceCMYK is used without a CMYK GTS_PDFA1 OutputIntent",
            None,
        );
    }
    if uses_gray && oi_space.is_none() {
        report.push(
            std_name,
            clause,
            "DeviceGray is used without a GTS_PDFA1 OutputIntent",
            None,
        );
    }
}

fn check_cid_set_completeness(
    file: &File,
    font_id: ObjRef,
    font_dict: &Dict,
    fd: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let clause = match pdf_a {
        PdfALevel::A1b => "ISO 19005-1, 6.3.5",
        PdfALevel::A4 | PdfALevel::A4f => "ISO 19005-4, 6.2.10.4",
        _ => "ISO 19005-2, 6.2.11.4.2",
    };
    let Object::Stream(cidset_stream) = file.get(fd, "CIDSet") else {
        report.push(
            std_name,
            clause,
            "/CIDSet in CIDFont descriptor must be a stream",
            Some(font_id),
        );
        return;
    };
    let cidset_bytes = file.stream_bytes(&cidset_stream).data;
    if cidset_bytes.is_empty() {
        report.push(
            std_name,
            clause,
            "CIDFont /CIDSet stream is empty",
            Some(font_id),
        );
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
            Some(font_id),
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
                        Some(font_id),
                    );
                    return;
                }
            }
        }
        _ => {
            // Identity CIDToGIDMap (or CIDFontType0): every glyph present in the font file
            // (0..glyph_count) must be covered in /CIDSet if it carries an outline.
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
                        Some(font_id),
                    );
                    return;
                }
            }
        }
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
    if matches!(pdf_a, PdfALevel::A4 | PdfALevel::A4f) {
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
    if pdf_a != PdfALevel::A1b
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

    // XMP pdfuaid claim & dc:title.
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

    // /MarkInfo << /Marked true >>.
    let marked = file
        .get(root, "MarkInfo")
        .as_dict()
        .and_then(|d| file.get(d, "Marked").as_bool())
        == Some(true);
    if !marked {
        report.push(
            std_name,
            clause_main,
            "catalog /MarkInfo must set /Marked true",
            None,
        );
    }

    // /ViewerPreferences << /DisplayDocTitle true >>.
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

    // /StructTreeRoot inspection (also records structure-level /Lang and <Link> /Alt targets).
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
        Some(sr) => inspect_structure_tree(file, sr, std_name, report),
    };

    // /Lang required on Catalog or on structure elements (ISO 14289-1, 7.2).
    let has_catalog_lang = file
        .get(root, "Lang")
        .as_string()
        .is_some_and(|s| !s.to_text().trim().is_empty());
    if !has_catalog_lang && !struct_info.has_lang {
        report.push(
            std_name,
            if pdf_ua == PdfUaLevel::Ua2 {
                "ISO 14289-2, 8.2.1"
            } else {
                "ISO 14289-1, 7.2"
            },
            "document must specify a primary natural language (/Lang)",
            None,
        );
    }

    // Scope font embedding & Unicode checks to fonts actually referenced in rendered content
    // (pages, Form XObjects, Tiling Patterns, Type 3 resources, and annotation /AP streams),
    // excluding unused /AcroForm /DR default resource fonts (ISO 14289-1, 7.21.4.1).
    let rendered_fonts = collect_rendered_font_ids(file);
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if dict.is_type("Font") && rendered_fonts.contains(&id.number) {
            let subtype = file.get(dict, "Subtype");
            let Some(subtype) = subtype.as_name() else {
                continue;
            };
            if *subtype == "Type0" {
                let has_unicode_cmap = dict.contains_key("ToUnicode")
                    || file.get(dict, "Encoding").as_name().is_some_and(|enc| {
                        let name = enc.to_text();
                        (name.starts_with("Uni")
                            && (name.contains("UTF16") || name.contains("UTF8")))
                            || name.ends_with("-UCS2")
                    });
                if !has_unicode_cmap {
                    report.push(
                        std_name,
                        "ISO 14289-1, 7.21.7",
                        "Type0 font must provide a /ToUnicode CMap for PDF/UA",
                        Some(id),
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
                        Some(id),
                    );
                }
            }
        }
        // Check pages with annotations have /Tabs /S and link annotations have /Contents
        // or an enclosing <Link> structure element /Alt description (ISO 14289-1, 7.18.5).
        if dict.is_type("Page")
            && let Object::Array(annots) = file.get(dict, "Annots")
            && !annots.is_empty()
        {
            let tabs_s = file.get(dict, "Tabs").as_name().is_some_and(|n| *n == "S");
            if !tabs_s {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.18.3",
                    "pages with annotations must set /Tabs /S for structure tab order",
                    Some(id),
                );
            }
            for annot in annots.iter() {
                let annot_ref = annot.as_reference();
                let resolved = file.resolve(annot);
                if let Some(ad) = resolved.as_dict()
                    && file
                        .get(ad, "Subtype")
                        .as_name()
                        .is_some_and(|n| *n == "Link")
                {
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
}

fn inspect_structure_tree(
    file: &File,
    struct_root: &Dict,
    std_name: &'static str,
    report: &mut ConformanceReport,
) -> StructTreeFindings {
    let mut findings = StructTreeFindings::default();
    let role_map = file.get(struct_root, "RoleMap");
    let role_map = role_map.as_dict();
    let Some(k) = struct_root.get("K") else {
        report.push(
            std_name,
            "ISO 14289-1, 7.1",
            "/StructTreeRoot has no child elements (/K)",
            None,
        );
        return findings;
    };

    // Stack carries `(object, ancestor_has_alt, enclosing_link_has_alt)`.
    let mut stack: Vec<(Object, bool, bool)> = vec![(k.clone(), false, false)];
    let mut visited = HashSet::new();
    let mut last_heading: Option<u8> = None;
    let mut steps = 0usize;

    while let Some((item, ancestor_alt, in_link_with_alt)) = stack.pop() {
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
                    stack.push((kid.clone(), ancestor_alt, in_link_with_alt));
                }
            }
            Object::Dict(dict) => {
                if file
                    .get(&dict, "Lang")
                    .as_string()
                    .is_some_and(|s| !s.to_text().trim().is_empty())
                {
                    findings.has_lang = true;
                }
                // OBJR referencing an annotation inside a <Link> element that has /Alt or /ActualText.
                if dict.is_type("OBJR")
                    && in_link_with_alt
                    && let Some(obj_ref) = dict.get("Obj").and_then(Object::as_reference)
                {
                    findings.link_alt_annots.insert(obj_ref.number);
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

                if let Some(s_name) = file.get(&dict, "S").as_name() {
                    let role = resolve_role(file, role_map, s_name.to_text().as_ref());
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
                    if let Some(level) = heading_level(role) {
                        if let Some(prev) = last_heading
                            && level > prev + 1
                        {
                            report.push(
                                std_name,
                                "ISO 14289-1, 7.4.2",
                                format!("heading level skipped from H{prev} to H{level}"),
                                id,
                            );
                        }
                        last_heading = Some(level);
                    }
                }
                if let Some(kids) = dict.get("K") {
                    stack.push((kids.clone(), effective_alt, next_link_alt));
                }
            }
            _ => {}
        }
    }
    findings
}

fn resolve_role(file: &File, role_map: Option<&Dict>, name: &str) -> Option<StructureRole> {
    let mut current = name.to_owned();
    for _ in 0..16 {
        if let Some(role) = StructureRole::from_name(&current) {
            return Some(role);
        }
        let next = role_map.and_then(|map| {
            let val = file.get(map, &current);
            val.as_name().map(|n| n.to_text().into_owned())
        })?;
        current = next;
    }
    None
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

/// Collects indirect object numbers of every font referenced by rendered content (page
/// `/Resources`, Form `XObject`s, Tiling Patterns, Type 3 `/Resources`, and annotation `/AP`
/// appearance streams) together with their `/DescendantFonts`, intentionally excluding unused
/// `/AcroForm /DR` default resource fonts and orphan font objects.
fn collect_rendered_font_ids(file: &File) -> HashSet<u32> {
    let mut fonts = HashSet::new();
    let mut visited_streams: HashSet<u32> = HashSet::new();

    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        if let Some(res) = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned())
        {
            collect_fonts_in_resources(file, &res, &mut fonts, &mut visited_streams, 0);
        }
        if let Object::Array(annots) = file.get(page.dict(), "Annots") {
            for annot_item in annots.iter() {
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
                    collect_fonts_in_ap_entry(file, entry, &mut fonts, &mut visited_streams, 0);
                }
            }
        }
    }
    fonts
}

fn collect_fonts_in_ap_entry(
    file: &File,
    entry: &Object,
    fonts: &mut HashSet<u32>,
    visited_streams: &mut HashSet<u32>,
    depth: usize,
) {
    if depth > 64 || visited_streams.len() > MAX_WALK {
        return;
    }
    if let Some(id) = entry.as_reference()
        && !visited_streams.insert(id.number)
    {
        return;
    }
    match file.resolve(entry) {
        Object::Stream(stream) => {
            if let Some(res) = file.get(&stream.dict, "Resources").as_dict().cloned() {
                collect_fonts_in_resources(file, &res, fonts, visited_streams, depth + 1);
            }
        }
        Object::Dict(states) => {
            for (_, state_val) in states.iter() {
                collect_fonts_in_ap_entry(file, state_val, fonts, visited_streams, depth + 1);
            }
        }
        _ => {}
    }
}

fn collect_fonts_in_resources(
    file: &File,
    res: &Dict,
    fonts: &mut HashSet<u32>,
    visited_streams: &mut HashSet<u32>,
    depth: usize,
) {
    if depth > 64 || visited_streams.len() > MAX_WALK {
        return;
    }
    if let Some(font_dict) = file.get(res, "Font").as_dict() {
        for (_, fval) in font_dict.iter() {
            if let Some(fid) = fval.as_reference()
                && !fonts.insert(fid.number)
            {
                continue;
            }
            if let Some(fd) = file.resolve(fval).as_dict() {
                if let Object::Array(descendants) = file.get(fd, "DescendantFonts") {
                    for desc in descendants.iter() {
                        if let Some(did) = desc.as_reference() {
                            fonts.insert(did.number);
                        }
                    }
                }
                if file
                    .get(fd, "Subtype")
                    .as_name()
                    .is_some_and(|n| *n == "Type3")
                    && let Some(t3_res) = file.get(fd, "Resources").as_dict().cloned()
                {
                    collect_fonts_in_resources(file, &t3_res, fonts, visited_streams, depth + 1);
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
                collect_fonts_in_resources(file, &xres, fonts, visited_streams, depth + 1);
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
                collect_fonts_in_resources(file, &pres, fonts, visited_streams, depth + 1);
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
                    collect_fonts_in_resources(file, &gres, fonts, visited_streams, depth + 1);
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
    reason = "recursive conformance scan threads file, page/resource context, PDF/A target, visited sets, and color/transparency/interpolate flags"
)]
fn walk_page_and_nested_streams(
    file: &File,
    page: &Dict,
    page_res: Option<&Dict>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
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
            visited,
            checked_extgstates,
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
                    visited,
                    checked_extgstates,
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
    reason = "recursive appearance conformance scan threads file, entry/resources, PDF/A target, visited sets, and color/transparency/inline flags"
)]
fn walk_appearance_entry(
    file: &File,
    entry: &Object,
    fallback_res: Option<&Dict>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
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
                visited,
                checked_extgstates,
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
                        visited,
                        checked_extgstates,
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
    reason = "recursive form/pattern conformance scan threads file, stream/resources, PDF/A target, visited sets, flags, report, and depth"
)]
fn walk_form_or_pattern_stream(
    file: &File,
    stream: &Stream,
    fallback_res: Option<&Dict>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
    mask_image_ids: &mut HashSet<u32>,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
    transparency: &mut bool,
    inline_flags: &mut InlineImageFlags,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    if let Some(group) = file.get(&stream.dict, "Group").as_dict() {
        if file
            .get(group, "S")
            .as_name()
            .is_some_and(|n| *n == "Transparency")
        {
            *transparency = true;
        }
        if let Some(cs) = group.get("CS") {
            note_color_space(file, cs, gray, rgb, cmyk);
        }
    }
    let own_res = file.get(&stream.dict, "Resources").as_dict().cloned();
    let active_res = own_res.as_ref().or(fallback_res);
    let bytes = file.stream_bytes(stream).data;
    scan_content_bytes(file, &bytes, active_res, gray, rgb, cmyk, inline_flags);
    if let Some(res) = own_res.as_ref() {
        walk_resources_recursively(
            file,
            res,
            pdf_a,
            std_name,
            visited,
            checked_extgstates,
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

#[expect(
    clippy::too_many_arguments,
    reason = "recursive resource conformance scan threads file, resources, PDF/A target, visited sets, flags, report, and depth"
)]
fn walk_resources_recursively(
    file: &File,
    res: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited: &mut HashSet<ObjRef>,
    checked_extgstates: &mut HashSet<u32>,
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
    let defaults = DefaultColorSpaces {
        gray: cs_dict.is_some_and(|d| d.contains_key("DefaultGray")),
        rgb: cs_dict.is_some_and(|d| d.contains_key("DefaultRGB")),
        cmyk: cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK")),
    };
    if let Some(cs_map) = cs_dict {
        for (_, cs) in cs_map.iter() {
            note_color_space(file, cs, gray, rgb, cmyk);
        }
    }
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
                                    visited,
                                    checked_extgstates,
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
                        visited,
                        checked_extgstates,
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
                        note_color_space_with_defaults(file, cs, defaults, gray, rgb, cmyk);
                    }
                }
                _ => {}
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
                            visited,
                            checked_extgstates,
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
                _ => {}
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
    use crate::syntax::{Edit, OpenOptions, PdfString};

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
        let content = edit.add(Stream::new(Dict::new(), b"0 g 0 0 10 10 re f".to_vec()));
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
        let content = edit.add(Stream::new(Dict::new(), b"0 g 0 0 10 10 re f".to_vec()));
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
}
