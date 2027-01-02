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
use rupdf_font::cmap::{BundledCMaps, CMap};
use rupdf_font::encoding::{
    BaseEncoding, Encoding, glyph_name_to_unicode, glyph_name_to_unicode_lenient,
};
use rupdf_font::type1::Type1Font;
use rupdf_font::{CmapTable, Font, FontFormat, GlyphId, WritingMode};

use super::options::{Conformance, PdfALevel, PdfUaLevel, Trapped};
use super::xmp::{
    XmpPacket, parse_xmp_date, validate_xmp_for_pdfa_with_main, validate_xmp_for_pdfua,
};
use crate::content::{
    Operation, OperationParser, PaintTarget, PathPainting, Properties, TextItem, TextMode,
};
use crate::syntax::{
    ContentParser, ContentStep, Dict, File, Lexer, Name, ObjRef, Object, Parser, PdfDate,
    PdfString, PdfVersion, Stream, Token, is_delimiter, is_whitespace, read_name_tree,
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
    pub(super) private_use_glyphs: usize,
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
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.2.1"
                    } else {
                        base_clause
                    },
                    "document must be a tagged PDF with a non-empty structure tree (/StructTreeRoot)",
                    None,
                );
            }
            if self.has_untagged_content {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.2.2"
                    } else {
                        base_clause
                    },
                    "all real page content must be enclosed in structure tags or marked as /Artifact",
                    None,
                );
            }
            if title.is_none_or(|t| t.trim().is_empty()) {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.11.1"
                    } else {
                        base_clause
                    },
                    "document must have a non-empty title in XMP (dc:title)",
                    None,
                );
            }
            if !display_doc_title {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.11.2"
                    } else {
                        base_clause
                    },
                    "ViewerPreferences must set /DisplayDocTitle true",
                    None,
                );
            }
            if language.is_none_or(|l| l.trim().is_empty()) {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.4.4"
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
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.4.5.5"
                    } else {
                        "ISO 14289-1, 7.21.4.1"
                    },
                    format!("font '{font_name}' must be embedded for PDF/UA"),
                    None,
                );
            }
            if self.has_text && self.missing_unicode_glyphs > 0 {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.4.5.8"
                    } else {
                        "ISO 14289-1, 7.21.7"
                    },
                    format!(
                        "{} glyph(s) cannot be mapped to Unicode",
                        self.missing_unicode_glyphs
                    ),
                    None,
                );
            }
            if pdf_ua == PdfUaLevel::Ua2 && self.private_use_glyphs > 0 {
                report.push(
                    std_name,
                    "ISO 14289-2, 8.4.3",
                    format!(
                        "{} glyph(s) stand for private-use characters and need /ActualText",
                        self.private_use_glyphs
                    ),
                    None,
                );
            }
            if self.figures_missing_alt > 0 {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.2.5.28"
                    } else {
                        "ISO 14289-1, 7.3"
                    },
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
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.9.2"
                    } else {
                        "ISO 14289-1, 7.18.5"
                    },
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
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.2.5.12"
                    } else {
                        "ISO 14289-1, 7.4.2"
                    },
                    format!("heading level skipped from H{from} directly to H{to}"),
                    None,
                );
            }
            if self.tables_without_headers > 0 {
                report.push(
                    std_name,
                    if pdf_ua == PdfUaLevel::Ua2 {
                        "ISO 14289-2, 8.2.5.26"
                    } else {
                        "ISO 14289-1, 7.5"
                    },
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

    // File header, binary comment, xref table/stream syntax, and EOF marker checks
    // (ISO 19005-1/2/4, 6.1.2, 6.1.3, 6.1.4) on materialized, unmodified PDF bytes.
    // Skip when the file has uncommitted in-memory edits, whose `source()` still holds the
    // pre-edit bytes that `syntax::write` replaces on save.
    let raw_bytes_live = !file.is_changed() && !file.source().is_empty();
    let mut reported_xref_stream = false;
    if raw_bytes_live {
        check_pdfa_file_header(file.source(), pdf_a, std_name, report);
        check_pdfa_xref_and_eof(
            file.source(),
            pdf_a,
            std_name,
            &mut reported_xref_stream,
            report,
        );
    }
    let catalog_raw_xmp: Option<Vec<u8>> = xmp_stream.map(|s| file.stream_bytes(s).data);
    let mut visited_actions: HashSet<u32> = HashSet::new();
    let mut checked_field_a: HashSet<u32> = HashSet::new();
    let mut checked_field_aa: HashSet<u32> = HashSet::new();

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
            action_clause_pdfa(part),
            "document-level /Names /JavaScript scripts are forbidden in PDF/A",
            None,
        );
    }
    if let Some(open_action) = root.get("OpenAction")
        && file.resolve(open_action).as_dict().is_some()
    {
        check_action_tree_pdfa(
            file,
            open_action,
            None,
            pdf_a,
            std_name,
            &mut visited_actions,
            report,
            0,
        );
    }
    if let Some(outlines) = file.get(root, "Outlines").as_dict() {
        check_outline_actions_pdfa(
            file,
            outlines,
            pdf_a,
            std_name,
            &mut visited_actions,
            report,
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
        if let Object::Array(fields) = file.get(acro, "Fields") {
            let mut visited_fields = HashSet::new();
            check_acroform_fields_pdfa(
                file,
                &fields,
                pdf_a,
                std_name,
                &mut visited_fields,
                &mut checked_field_a,
                &mut checked_field_aa,
                &mut visited_actions,
                report,
                0,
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
                &mut checked_field_a,
                &mut visited_actions,
                report,
            );
        }
    }

    let mut limit_reported = false;
    let mut stream_syntax_reported = false;
    for id in all_ids.into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        if !limit_reported && part <= 3 {
            check_object_limits_pdfa(&obj, id, part, std_name, &mut limit_reported, report);
        }
        if let Object::Stream(stream) = &obj {
            let dict = &stream.dict;
            if raw_bytes_live && !stream_syntax_reported {
                check_stream_raw_syntax(
                    file,
                    id,
                    dict,
                    pdf_a,
                    std_name,
                    &mut stream_syntax_reported,
                    report,
                );
            }
            if part == 1
                && (dict.is_type("ObjStm") || (dict.is_type("XRef") && !reported_xref_stream))
            {
                if dict.is_type("XRef") {
                    reported_xref_stream = true;
                }
                report.push(
                    std_name,
                    "ISO 19005-1, 6.1.4",
                    format!(
                        "object streams and cross-reference streams are forbidden in {std_name}"
                    ),
                    Some(id),
                );
            }
            if dict.contains_key("F")
                || dict.contains_key("FFilter")
                || dict.contains_key("FDecodeParms")
            {
                report.push(
                    std_name,
                    match part {
                        1 => "ISO 19005-1, 6.1.7",
                        4 => "ISO 19005-4, 6.1.7.1",
                        _ => "ISO 19005-2, 6.1.7.1",
                    },
                    "external stream files (/F, /FFilter, /FDecodeParms) are forbidden in PDF/A",
                    Some(id),
                );
            }
            let filters = file.stream_filters(stream);
            let mut has_jpx = false;
            let filter_clause = match part {
                1 => "ISO 19005-1, 6.1.10",
                4 => "ISO 19005-4, 6.1.7.2",
                _ => "ISO 19005-2, 6.1.7.2",
            };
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
                } else if filter.name == "Crypt" {
                    let crypt_forbidden = if part == 1 {
                        true
                    } else {
                        filter.params.get("Name").is_some_and(|n| {
                            let resolved = file.resolve(n);
                            !resolved.is_null()
                                && resolved.as_name().is_none_or(|nm| *nm != "Identity")
                        })
                    };
                    if crypt_forbidden {
                        report.push(
                            std_name,
                            filter_clause,
                            "Crypt stream filter (non-Identity) is forbidden in PDF/A",
                            Some(id),
                        );
                    }
                } else if !is_standard_pdf_filter(filter.name.as_bytes()) {
                    report.push(
                        std_name,
                        filter_clause,
                        format!(
                            "non-standard stream filter /{} is forbidden in {std_name}",
                            filter.name
                        ),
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
                for issue in
                    validate_xmp_for_pdfa_with_main(&raw_xmp, catalog_raw_xmp.as_deref(), pdf_a)
                {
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
                if let Some(intent) = dict.get("Intent") {
                    let resolved_intent = file.resolve(intent);
                    if !resolved_intent.is_null() {
                        let valid_intent = resolved_intent.as_name().is_some_and(|n| {
                            matches!(
                                n.as_bytes(),
                                b"RelativeColorimetric"
                                    | b"AbsoluteColorimetric"
                                    | b"Perceptual"
                                    | b"Saturation"
                            )
                        });
                        if !valid_intent {
                            report.push(
                                std_name,
                                match part {
                                    1 => "ISO 19005-1, 6.2.9",
                                    4 => "ISO 19005-4, 6.2.4",
                                    _ => "ISO 19005-2, 6.2.4",
                                },
                                "image /Intent rendering intent must be one of the 4 standard PDF intents",
                                Some(id),
                            );
                        }
                    }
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
            && checked_field_aa.insert(id.number)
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
        if part >= 2
            && is_widget_or_field
            && !file.get(dict, "A").is_null()
            && checked_field_a.insert(id.number)
        {
            report.push(
                std_name,
                if part == 4 {
                    "ISO 19005-4, 6.4.1"
                } else {
                    "ISO 19005-2, 6.4.1"
                },
                "Widget annotation or form field must not contain an /A action in PDF/A",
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
            check_page_annotations_pdfa(
                file,
                dict,
                pdf_a,
                std_name,
                &mut checked_annots,
                &mut checked_field_a,
                &mut visited_actions,
                report,
            );
        }

        // Check rendered fonts: embedding, widths, .notdef, CIDToGIDMap, CIDSystemInfo, CIDSet, ToUnicode.
        if (dict.is_type("Font") || dict.contains_key("Subtype"))
            && rendered_fonts.indirect_ids.contains(&id.number)
        {
            check_font_dict(
                file,
                Some(id),
                dict,
                rendered_fonts.used_text.get(&FontKey::Indirect(id.number)),
                pdf_a,
                std_name,
                report,
            );
        }

        // Check indirect actions (skip non-action dictionaries that also carry an `/S` key).
        if !dict.is_type("StructElem")
            && !dict.is_type("OutputIntent")
            && !dict.is_type("Group")
            && !dict.is_type("Mask")
            && dict.contains_key("S")
            && visited_actions.insert(id.number)
        {
            check_action_dict_pdfa(
                file,
                dict,
                Some(id),
                pdf_a,
                std_name,
                &mut visited_actions,
                report,
                0,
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
    if let Some(bad_filter) = &inline_flags.nonstandard_filter {
        let clause = match part {
            1 => "ISO 19005-1, 6.1.10",
            4 => "ISO 19005-4, 6.1.7.2",
            _ => "ISO 19005-2, 6.1.7.2",
        };
        report.push(
            std_name,
            clause,
            format!("forbidden inline image filter /{bad_filter} in {std_name}"),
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
    if inline_flags.missing_own_resources {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.2.10",
                4 => "ISO 19005-4, 6.2.2",
                _ => "ISO 19005-2, 6.2.2",
            },
            "Form XObject or Pattern content stream referencing named resources must specify its own /Resources dictionary",
            None,
        );
    }
    if let Some(missing_res) = &inline_flags.undefined_resource {
        report.push(
            std_name,
            match part {
                1 => "ISO 19005-1, 6.2.10",
                4 => "ISO 19005-4, 6.2.2",
                _ => "ISO 19005-2, 6.2.2",
            },
            format!("content stream references undefined resource {missing_res}"),
            None,
        );
    }
    if part >= 2 && inline_flags.opm1_icc_cmyk {
        report.push(
            std_name,
            if part == 4 {
                "ISO 19005-4, 6.2.4.2"
            } else {
                "ISO 19005-2, 6.2.4.2"
            },
            "overprint mode OPM=1 is forbidden when overprinting is enabled with an ICCBased CMYK color space",
            None,
        );
    }
    if part <= 3 && inline_flags.q_depth_exceeded {
        report.push(
            std_name,
            if part == 1 {
                "ISO 19005-1, 6.1.12"
            } else {
                "ISO 19005-2, 6.1.13"
            },
            "graphics state q/Q nesting depth exceeds 28-level PDF/A implementation limit",
            None,
        );
    }
    if part <= 3
        && !limit_reported
        && let Some(msg) = &inline_flags.content_limit_msg
    {
        report.push(
            std_name,
            if part == 1 {
                "ISO 19005-1, 6.1.12"
            } else {
                "ISO 19005-2, 6.1.13"
            },
            msg.clone(),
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
    for (idx, (owner, inline_dict)) in rendered_fonts.inline_dicts.iter().enumerate() {
        check_font_dict(
            file,
            *owner,
            inline_dict,
            rendered_fonts.used_text.get(&FontKey::Inline(idx)),
            pdf_a,
            std_name,
            report,
        );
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
            let raw_xmp = catalog_raw_xmp.as_deref().unwrap_or_default();
            for issue in validate_xmp_for_pdfa_with_main(raw_xmp, None, pdf_a) {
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

const fn action_clause_pdfa(part: u8) -> &'static str {
    match part {
        1 => "ISO 19005-1, 6.6.1",
        4 => "ISO 19005-4, 6.5.1",
        _ => "ISO 19005-2, 6.5.1",
    }
}

fn is_standard_pdf_filter(name: &[u8]) -> bool {
    matches!(
        name,
        b"ASCIIHexDecode"
            | b"ASCII85Decode"
            | b"FlateDecode"
            | b"RunLengthDecode"
            | b"CCITTFaxDecode"
            | b"JBIG2Decode"
            | b"DCTDecode"
            | b"JPXDecode"
            | b"LZWDecode"
            | b"Crypt"
    )
}

fn check_pdfa_xref_and_eof(
    raw: &[u8],
    pdf_a: PdfALevel,
    std_name: &'static str,
    reported_xref_stream: &mut bool,
    report: &mut ConformanceReport,
) {
    let part = pdf_a.part();
    let eof_clause = match part {
        1 => "ISO 19005-1, 6.1.3",
        4 => "ISO 19005-4, 6.1.3",
        _ => "ISO 19005-2, 6.1.3",
    };
    let xref_clause = match part {
        1 => "ISO 19005-1, 6.1.4",
        4 => "ISO 19005-4, 6.1.4",
        _ => "ISO 19005-2, 6.1.4",
    };

    let Some(eof_pos) = raw.windows(5).rposition(|w| w == b"%%EOF") else {
        return;
    };
    let after_eof = &raw[eof_pos + 5..];
    if !after_eof
        .iter()
        .all(|b| matches!(b, b'\r' | b'\n' | b' ' | b'\t'))
    {
        report.push(
            std_name,
            eof_clause,
            "data must not follow the final %%EOF marker in PDF/A",
            None,
        );
    } else if part == 1 && !matches!(after_eof, b"" | b"\n" | b"\r" | b"\r\n") {
        report.push(
            std_name,
            "ISO 19005-1, 6.1.3",
            "only a single optional EOL marker may follow %%EOF in PDF/A-1",
            None,
        );
    }

    let search_start = eof_pos.saturating_sub(128);
    let Some(rel_sx) = raw[search_start..eof_pos]
        .windows(9)
        .rposition(|w| w == b"startxref")
    else {
        return;
    };
    let sx_pos = search_start + rel_sx + 9;
    let mut sx_lex = Lexer::new(raw, sx_pos);
    let Token::Int(start_off) = sx_lex.next_token() else {
        return;
    };
    if start_off <= 0 {
        return;
    }
    let Ok(mut offset) = usize::try_from(start_off) else {
        return;
    };

    let mut seen_offsets: HashSet<usize> = HashSet::new();
    let mut reported_xref_fmt = false;
    for _ in 0..64 {
        if offset == 0 || offset >= raw.len() || !seen_offsets.insert(offset) {
            break;
        }
        if raw[offset..].starts_with(b"xref") {
            let after_kw = offset + 4;
            let mut pos = match (raw.get(after_kw), raw.get(after_kw + 1)) {
                (Some(b'\r'), Some(b'\n')) => after_kw + 2,
                (Some(b'\r' | b'\n'), _) => after_kw + 1,
                _ => {
                    if !reported_xref_fmt {
                        report.push(
                            std_name,
                            xref_clause,
                            "cross-reference 'xref' keyword must be followed immediately by a single EOL marker",
                            None,
                        );
                    }
                    break;
                }
            };
            if matches!(raw.get(pos), Some(b'\r' | b'\n')) && !reported_xref_fmt {
                report.push(
                    std_name,
                    xref_clause,
                    "cross-reference 'xref' keyword and subsection header must be separated by a single EOL marker",
                    None,
                );
                break;
            }
            let mut section_ok = true;
            while pos < raw.len() && !raw[pos..].starts_with(b"trailer") {
                let Some(rel_eol) = raw[pos..].iter().position(|&b| b == b'\r' || b == b'\n')
                else {
                    section_ok = false;
                    break;
                };
                let line = &raw[pos..pos + rel_eol];
                let parsed_sub = (|| -> Option<(u64, usize)> {
                    let sp = line.iter().position(|&b| b == b' ')?;
                    let first_b = &line[..sp];
                    let count_b = &line[sp + 1..];
                    if first_b.is_empty()
                        || count_b.is_empty()
                        || !first_b.iter().all(u8::is_ascii_digit)
                        || !count_b.iter().all(u8::is_ascii_digit)
                    {
                        return None;
                    }
                    let first = std::str::from_utf8(first_b).ok()?.parse::<u64>().ok()?;
                    let count = std::str::from_utf8(count_b).ok()?.parse::<usize>().ok()?;
                    Some((first, count))
                })();
                let Some((first_obj, count)) = parsed_sub else {
                    if !reported_xref_fmt {
                        report.push(
                            std_name,
                            xref_clause,
                            "cross-reference subsection header must contain two integers separated by a single SPACE and terminated by an EOL marker",
                            None,
                        );
                        reported_xref_fmt = true;
                    }
                    section_ok = false;
                    break;
                };
                pos += rel_eol;
                if raw.get(pos) == Some(&b'\r') && raw.get(pos + 1) == Some(&b'\n') {
                    pos += 2;
                } else {
                    pos += 1;
                }
                let valid_range = count <= 10_000_000
                    && count
                        .checked_mul(20)
                        .and_then(|bytes| pos.checked_add(bytes))
                        .is_some_and(|end| end <= raw.len());
                if !valid_range {
                    if !reported_xref_fmt {
                        report.push(
                            std_name,
                            xref_clause,
                            "cross-reference subsection entry count exceeds remaining file bytes",
                            None,
                        );
                        reported_xref_fmt = true;
                    }
                    section_ok = false;
                    break;
                }
                for idx in 0..count {
                    let entry = &raw[pos..pos + 20];
                    let valid_entry = entry[0..10].iter().all(u8::is_ascii_digit)
                        && entry[10] == b' '
                        && entry[11..16].iter().all(u8::is_ascii_digit)
                        && entry[16] == b' '
                        && matches!(entry[17], b'n' | b'f')
                        && matches!(&entry[18..20], b" \n" | b" \r" | b"\r\n");
                    if !valid_entry {
                        if !reported_xref_fmt {
                            report.push(
                                std_name,
                                xref_clause,
                                "cross-reference table entry does not conform to exact 20-byte PDF/A format",
                                None,
                            );
                            reported_xref_fmt = true;
                        }
                        section_ok = false;
                        break;
                    }
                    if first_obj == 0
                        && idx == 0
                        && (entry[17] != b'f' || &entry[11..16] != b"65535")
                        && !reported_xref_fmt
                    {
                        report.push(
                            std_name,
                            xref_clause,
                            "cross-reference table entry 0 must be free ('f') with generation 65535",
                            None,
                        );
                        reported_xref_fmt = true;
                    }
                    pos += 20;
                }
                if !section_ok {
                    break;
                }
                while pos < raw.len() && matches!(raw[pos], b' ' | b'\t' | b'\r' | b'\n') {
                    pos += 1;
                }
            }
            if !section_ok || !raw[pos..].starts_with(b"trailer") {
                break;
            }
            let mut parser = Parser::new(raw, pos + 7, 16);
            if let Some(Object::Dict(td)) = parser.parse_object() {
                if part == 1 && td.contains_key("XRefStm") && !*reported_xref_stream {
                    *reported_xref_stream = true;
                    report.push(
                        std_name,
                        "ISO 19005-1, 6.1.4",
                        "hybrid cross-reference stream (/XRefStm) is forbidden in PDF/A-1",
                        None,
                    );
                }
                if let Some(prev) = td.get("Prev").and_then(Object::as_int)
                    && prev > 0
                    && let Ok(next_off) = usize::try_from(prev)
                {
                    offset = next_off;
                    continue;
                }
            }
            break;
        }
        if raw[offset].is_ascii_digit() {
            let mut lex = Lexer::new(raw, offset);
            if matches!(lex.next_token(), Token::Int(_))
                && matches!(lex.next_token(), Token::Int(_))
                && matches!(lex.next_token(), Token::Keyword(b"obj"))
            {
                let mut parser = Parser::new(raw, lex.position(), 16);
                if let Some(Object::Dict(xd)) = parser.parse_object()
                    && xd.is_type("XRef")
                {
                    if part == 1 && !*reported_xref_stream {
                        *reported_xref_stream = true;
                        report.push(
                            std_name,
                            "ISO 19005-1, 6.1.4",
                            "cross-reference streams are forbidden in PDF/A-1",
                            None,
                        );
                    }
                    if let Some(prev) = xd.get("Prev").and_then(Object::as_int)
                        && prev > 0
                        && let Ok(next_off) = usize::try_from(prev)
                    {
                        offset = next_off;
                        continue;
                    }
                }
            }
        }
        break;
    }
}

fn starts_with_endstream_token(bytes: &[u8]) -> bool {
    bytes.starts_with(b"endstream")
        && bytes
            .get(9)
            .is_none_or(|&b| is_whitespace(b) || is_delimiter(b))
}

fn check_stream_raw_syntax(
    file: &File,
    id: ObjRef,
    dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    reported: &mut bool,
    report: &mut ConformanceReport,
) {
    let raw = file.source();
    let (obj_off, comp_idx) = file.file_position(id.number);
    if obj_off == usize::MAX || comp_idx != 0 || obj_off >= raw.len() {
        return;
    }
    let mut lex = Lexer::new(raw, obj_off);
    if !matches!(lex.next_token(), Token::Int(_))
        || !matches!(lex.next_token(), Token::Int(_))
        || !matches!(lex.next_token(), Token::Keyword(b"obj"))
    {
        return;
    }
    let mut parser = Parser::new(raw, lex.position(), 64);
    if !matches!(parser.parse_object(), Some(Object::Dict(_))) {
        return;
    }
    let mut kw_lex = Lexer::new(raw, parser.position());
    if !matches!(kw_lex.next_token(), Token::Keyword(b"stream")) {
        return;
    }
    let after_stream = kw_lex.position();
    let clause = match pdf_a.part() {
        1 => "ISO 19005-1, 6.1.7",
        4 => "ISO 19005-4, 6.1.7.1",
        _ => "ISO 19005-2, 6.1.7.1",
    };

    let data_start = match (raw.get(after_stream), raw.get(after_stream + 1)) {
        (Some(b'\r'), Some(b'\n')) => after_stream + 2,
        (Some(b'\n'), _) => after_stream + 1,
        _ => {
            report.push(
                std_name,
                clause,
                "stream keyword must be followed immediately by LF or CRLF in PDF/A",
                Some(id),
            );
            *reported = true;
            return;
        }
    };

    let Some(len_i64) = file.get(dict, "Length").as_int() else {
        report.push(
            std_name,
            clause,
            "stream dictionary must contain an integer /Length entry",
            Some(id),
        );
        *reported = true;
        return;
    };
    let Ok(len) = usize::try_from(len_i64) else {
        report.push(
            std_name,
            clause,
            "stream /Length must be non-negative",
            Some(id),
        );
        *reported = true;
        return;
    };
    let Some(data_end) = data_start.checked_add(len).filter(|&end| end <= raw.len()) else {
        report.push(
            std_name,
            clause,
            "stream /Length exceeds remaining file size",
            Some(id),
        );
        *reported = true;
        return;
    };
    let tail = &raw[data_end..];
    let end_ok = (tail.starts_with(b"\r\n") && starts_with_endstream_token(&tail[2..]))
        || (tail.starts_with(b"\n") && starts_with_endstream_token(&tail[1..]))
        || (tail.starts_with(b"\r") && starts_with_endstream_token(&tail[1..]))
        || (len == 0 && starts_with_endstream_token(tail));
    if !end_ok {
        report.push(
            std_name,
            clause,
            "stream /Length does not match exact byte count between stream EOL and endstream EOL",
            Some(id),
        );
        *reported = true;
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "action tree walker threads file, object, owner, target level, visited set, report, and depth"
)]
fn check_action_tree_pdfa(
    file: &File,
    obj: &Object,
    owner: Option<ObjRef>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited_actions: &mut HashSet<u32>,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 32 {
        return;
    }
    let id = obj.as_reference().or(owner);
    if let Some(r) = obj.as_reference()
        && !visited_actions.insert(r.number)
    {
        return;
    }
    match file.resolve(obj) {
        Object::Dict(dict) => {
            check_action_dict_pdfa(
                file,
                &dict,
                id,
                pdf_a,
                std_name,
                visited_actions,
                report,
                depth,
            );
        }
        Object::Array(items) => {
            for item in items.iter() {
                check_action_tree_pdfa(
                    file,
                    item,
                    id,
                    pdf_a,
                    std_name,
                    visited_actions,
                    report,
                    depth + 1,
                );
            }
        }
        _ => {}
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "action dictionary validator threads file, dict, owner, target level, visited set, report, and depth"
)]
fn check_action_dict_pdfa(
    file: &File,
    dict: &Dict,
    id: Option<ObjRef>,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited_actions: &mut HashSet<u32>,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 32 {
        return;
    }
    let part = pdf_a.part();
    let clause = action_clause_pdfa(part);
    if let Some(action_type) = file.get(dict, "S").as_name() {
        let forbidden = match action_type.as_bytes() {
            b"Launch" | b"Sound" | b"Movie" | b"ResetForm" | b"ImportData" | b"JavaScript"
            | b"SetState" | b"set-state" | b"NOP" | b"no-op" => true,
            b"Hide" | b"SetOCGState" | b"Rendition" | b"Trans" if part >= 2 => true,
            b"GoTo3DView" | b"RichMediaExecute" if pdf_a != PdfALevel::A4e => true,
            _ => false,
        };
        if forbidden {
            report.push(
                std_name,
                clause,
                format!(
                    "action type /{} is forbidden in {std_name}",
                    action_type.to_text()
                ),
                id,
            );
        } else if *action_type == "Named" {
            let named_ok = file.get(dict, "N").as_name().is_some_and(|n| {
                matches!(
                    n.as_bytes(),
                    b"NextPage" | b"PrevPage" | b"FirstPage" | b"LastPage"
                )
            });
            if !named_ok {
                let bad_name = file
                    .get(dict, "N")
                    .as_name()
                    .map_or_else(|| "missing".to_owned(), |n| n.to_text().into_owned());
                report.push(
                    std_name,
                    clause,
                    format!(
                        "Named action /{bad_name} is forbidden in {std_name} (only NextPage, PrevPage, FirstPage, LastPage are permitted)"
                    ),
                    id,
                );
            }
        }
    }
    if let Some(next) = dict.get("Next") {
        check_action_tree_pdfa(
            file,
            next,
            id,
            pdf_a,
            std_name,
            visited_actions,
            report,
            depth + 1,
        );
    }
}

fn check_outline_actions_pdfa(
    file: &File,
    outlines: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited_actions: &mut HashSet<u32>,
    report: &mut ConformanceReport,
) {
    let mut stack: Vec<Object> = Vec::new();
    if let Some(first) = outlines.get("First") {
        stack.push(first.clone());
    }
    let mut visited_items: HashSet<u32> = HashSet::new();
    let mut steps = 0usize;
    while let Some(item) = stack.pop() {
        steps += 1;
        if steps > 10_000 {
            break;
        }
        let item_ref = item.as_reference();
        if let Some(r) = item_ref
            && !visited_items.insert(r.number)
        {
            continue;
        }
        let resolved = file.resolve(&item);
        let Some(dict) = resolved.as_dict() else {
            continue;
        };
        if let Some(action) = dict.get("A") {
            check_action_tree_pdfa(
                file,
                action,
                item_ref,
                pdf_a,
                std_name,
                visited_actions,
                report,
                0,
            );
        }
        if let Some(next) = dict.get("Next") {
            stack.push(next.clone());
        }
        if let Some(child) = dict.get("First") {
            stack.push(child.clone());
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "AcroForm field tree check threads file, fields, profile, dedup sets, and report"
)]
fn check_acroform_fields_pdfa(
    file: &File,
    fields: &[Object],
    pdf_a: PdfALevel,
    std_name: &'static str,
    visited_fields: &mut HashSet<u32>,
    checked_field_a: &mut HashSet<u32>,
    checked_field_aa: &mut HashSet<u32>,
    visited_actions: &mut HashSet<u32>,
    report: &mut ConformanceReport,
    depth: usize,
) {
    if depth > 64 || visited_fields.len() > MAX_WALK {
        return;
    }
    let part = pdf_a.part();
    let clause_form = match part {
        1 => "ISO 19005-1, 6.9",
        4 => "ISO 19005-4, 6.4.1",
        _ => "ISO 19005-2, 6.4.1",
    };
    for item in fields {
        let field_ref = item.as_reference();
        if let Some(r) = field_ref
            && !visited_fields.insert(r.number)
        {
            continue;
        }
        let resolved = file.resolve(item);
        let Some(fdict) = resolved.as_dict() else {
            continue;
        };
        let check_aa = field_ref.is_none_or(|r| checked_field_aa.insert(r.number));
        if check_aa && has_forbidden_aa_for_pdfa(file, fdict, true, part) {
            report.push(
                std_name,
                match part {
                    1 => "ISO 19005-1, 6.6.2",
                    4 => "ISO 19005-4, 6.6.3",
                    _ => "ISO 19005-2, 6.4.2",
                },
                "form field additional actions (/AA) are forbidden in PDF/A",
                field_ref,
            );
        }
        if part >= 2 && !file.get(fdict, "A").is_null() {
            let check_a = field_ref.is_none_or(|r| checked_field_a.insert(r.number));
            if check_a {
                report.push(
                    std_name,
                    clause_form,
                    "form field must not contain an /A action in PDF/A",
                    field_ref,
                );
            }
        }
        if let Some(action) = fdict.get("A")
            && !file.resolve(action).is_null()
        {
            check_action_tree_pdfa(
                file,
                action,
                field_ref,
                pdf_a,
                std_name,
                visited_actions,
                report,
                0,
            );
        }
        if let Object::Array(kids) = file.get(fdict, "Kids") {
            check_acroform_fields_pdfa(
                file,
                &kids,
                pdf_a,
                std_name,
                visited_fields,
                checked_field_a,
                checked_field_aa,
                visited_actions,
                report,
                depth + 1,
            );
        }
    }
}

/// Resolves a form field or Widget annotation's `/FT` field type, walking `/Parent` up to 16 hops.
fn resolve_field_ft(file: &File, dict: &Dict) -> Option<String> {
    if let Some(ft) = file.get(dict, "FT").as_name() {
        return Some(ft.to_text().into_owned());
    }
    let mut cur = dict.get("Parent").cloned();
    let mut seen: HashSet<u32> = HashSet::new();
    for _ in 0..16 {
        let Some(parent_obj) = cur else {
            break;
        };
        if let Some(r) = parent_obj.as_reference()
            && !seen.insert(r.number)
        {
            break;
        }
        let resolved = file.resolve(&parent_obj);
        let Some(pdict) = resolved.as_dict() else {
            break;
        };
        if let Some(ft) = file.get(pdict, "FT").as_name() {
            return Some(ft.to_text().into_owned());
        }
        cur = pdict.get("Parent").cloned();
    }
    None
}

/// Resolves a form field or Widget annotation's `/TU` tooltip text, walking `/Parent` up to 16 hops.
fn resolve_field_tu(file: &File, dict: &Dict) -> Option<String> {
    if let Some(tu) = file
        .get(dict, "TU")
        .as_string()
        .map(|s| s.to_text().trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        return Some(tu);
    }
    let mut cur = dict.get("Parent").cloned();
    let mut seen: HashSet<u32> = HashSet::new();
    for _ in 0..16 {
        let Some(parent_obj) = cur else {
            break;
        };
        if let Some(r) = parent_obj.as_reference()
            && !seen.insert(r.number)
        {
            break;
        }
        let resolved = file.resolve(&parent_obj);
        let Some(pdict) = resolved.as_dict() else {
            break;
        };
        if let Some(tu) = file
            .get(pdict, "TU")
            .as_string()
            .map(|s| s.to_text().trim().to_owned())
            .filter(|s| !s.is_empty())
        {
            return Some(tu);
        }
        cur = pdict.get("Parent").cloned();
    }
    None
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
                    if prev_ref != dest_ref {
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
            let dest_obj = file.get(dict, "DestOutputProfile");
            if let Object::Stream(profile_stream) = dest_obj {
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
            } else if !dest_obj.is_null() {
                report.push(
                    std_name,
                    clause,
                    "OutputIntent /DestOutputProfile must be a valid ICC profile stream",
                    item.as_reference(),
                );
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

    let declared_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    if declared_size < 128 || declared_size > bytes.len() {
        report.push(
            std_name,
            clause,
            format!(
                "embedded ICC profile declared header size ({declared_size}) is invalid for stream length ({})",
                bytes.len()
            ),
            id,
        );
    }

    let rendering_intent = u32::from_be_bytes([bytes[64], bytes[65], bytes[66], bytes[67]]);
    if rendering_intent > 3 {
        report.push(
            std_name,
            clause,
            format!(
                "embedded ICC profile header has invalid rendering intent ({rendering_intent})"
            ),
            id,
        );
    }

    if !is_output_intent && !matches!(declared_n, Some(1 | 3 | 4)) {
        report.push(
            std_name,
            clause,
            "ICCBased color space profile stream must specify /N as 1, 3, or 4",
            id,
        );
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
            if file
                .get(cfg_dict, "BaseState")
                .as_name()
                .is_some_and(|n| *n == "Unchanged")
            {
                report.push(
                    std_name,
                    clause,
                    "/OCProperties /Configs /BaseState must not be /Unchanged",
                    cfg.as_reference(),
                );
            }
            if let Object::Array(cfg_order) = file.get(cfg_dict, "Order")
                && let Object::Array(ocgs) = file.get(oc, "OCGs")
            {
                let mut ordered_refs: HashSet<u32> = HashSet::new();
                collect_order_refs(file, &cfg_order, &mut ordered_refs, 0);
                for ocg in ocgs.iter() {
                    if let Some(ocg_ref) = ocg.as_reference()
                        && !ordered_refs.contains(&ocg_ref.number)
                    {
                        report.push(
                            std_name,
                            clause,
                            "every OCG in /OCProperties /OCGs must appear in /Configs /Order",
                            Some(ocg_ref),
                        );
                    }
                }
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
        if steps > 16_384 || depth > 48 || *reported {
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
            Object::Real(r) => {
                let v = r.value();
                let real_bad = if part == 1 {
                    !v.is_finite() || v.abs() > 32_767.0
                } else {
                    !v.is_finite() || v.abs() > 3.403e38
                };
                if real_bad {
                    report.push(
                        std_name,
                        clause,
                        format!("real number {v} exceeds PDF/A implementation limit"),
                        Some(id),
                    );
                    *reported = true;
                }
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
                for item in items.iter().take(8_192) {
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
                for (k, v) in dict.iter().take(4_096) {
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
                if part == 1 && stream.dict.len() > 4_095 {
                    report.push(
                        std_name,
                        clause,
                        "PDF stream dictionary exceeds 4095-entry PDF/A-1 implementation limit",
                        Some(id),
                    );
                    *reported = true;
                }
                for (k, v) in stream.dict.iter().take(4_096) {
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

fn check_content_operand_limit(obj: &Object, part: u8) -> Option<String> {
    let max_str = if part == 1 { 65_535 } else { 32_767 };
    let mut stack = vec![(obj, 0usize)];
    let mut steps = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        steps += 1;
        if steps > 2_048 || depth > 24 {
            break;
        }
        match cur {
            Object::Int(n) if *n < i64::from(i32::MIN) || *n > i64::from(i32::MAX) => {
                return Some(format!(
                    "content stream integer {n} exceeds PDF/A 32-bit implementation limit"
                ));
            }
            Object::Real(r) => {
                let v = r.value();
                let real_bad = if part == 1 {
                    !v.is_finite() || v.abs() > 32_767.0
                } else {
                    !v.is_finite() || v.abs() > 3.403e38
                };
                if real_bad {
                    return Some(format!(
                        "content stream real number {v} exceeds PDF/A implementation limit"
                    ));
                }
            }
            Object::Name(name) if name.as_bytes().len() > 127 => {
                return Some(
                    "content stream PDF name exceeds 127-byte implementation limit".to_owned(),
                );
            }
            Object::String(s) if s.as_bytes().len() > max_str => {
                return Some(format!(
                    "content stream PDF string exceeds {max_str}-byte implementation limit"
                ));
            }
            Object::Array(items) => {
                if part == 1 && items.len() > 8_191 {
                    return Some(
                        "content stream array exceeds 8191-element PDF/A-1 implementation limit"
                            .to_owned(),
                    );
                }
                for item in items.iter().take(1_024) {
                    stack.push((item, depth + 1));
                }
            }
            Object::Dict(dict) => {
                if part == 1 && dict.len() > 4_095 {
                    return Some(
                        "content stream dictionary exceeds 4095-entry PDF/A-1 implementation limit"
                            .to_owned(),
                    );
                }
                for (k, v) in dict.iter().take(1_024) {
                    if k.as_bytes().len() > 127 {
                        return Some(
                            "content stream dictionary key exceeds 127-byte implementation limit"
                                .to_owned(),
                        );
                    }
                    stack.push((v, depth + 1));
                }
            }
            _ => {}
        }
    }
    None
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

/// Validates PDF/A annotation subtypes, `/F` flags, `/AP` appearance dictionaries, Widget `/A`
/// restrictions, and inline/indirect `/A` actions on a page.
#[expect(
    clippy::too_many_arguments,
    reason = "page annotation check threads file, page dict, target level, dedup sets, and report"
)]
fn check_page_annotations_pdfa(
    file: &File,
    page_dict: &Dict,
    pdf_a: PdfALevel,
    std_name: &'static str,
    checked_annots: &mut HashSet<u32>,
    checked_field_a: &mut HashSet<u32>,
    visited_actions: &mut HashSet<u32>,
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
        let is_btn_widget =
            subtype == "Widget" && resolve_field_ft(file, adict).as_deref() == Some("Btn");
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
                if ap.contains_key("R") || ap.contains_key("D") {
                    report.push(
                        std_name,
                        clause_ap,
                        format!(
                            "{std_name} annotation /AP dictionary must contain only /N (no /R or /D)"
                        ),
                        annot_ref,
                    );
                }
                if ap.contains_key("N") {
                    match file.get(ap, "N") {
                        Object::Stream(_) => {}
                        Object::Dict(n_subdict) => {
                            if part >= 2 && !is_btn_widget && !zero_area && !is_popup {
                                report.push(
                                    std_name,
                                    clause_ap,
                                    "for non-Btn annotations, /AP /N must be an appearance stream rather than a subdictionary",
                                    annot_ref,
                                );
                            }
                            let all_streams = !n_subdict.is_empty()
                                && n_subdict
                                    .iter()
                                    .all(|(_, v)| matches!(file.resolve(v), Object::Stream(_)));
                            if !all_streams {
                                report.push(
                                    std_name,
                                    clause_ap,
                                    "annotation /AP /N subdictionary must contain only valid appearance streams",
                                    annot_ref,
                                );
                            }
                            if !zero_area && !is_popup {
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
                        _ => {
                            report.push(
                                std_name,
                                clause_ap,
                                "annotation /AP /N must be an appearance stream or state subdictionary",
                                annot_ref,
                            );
                        }
                    }
                }
            }
        }

        // 4. Widget /A action forbidden in PDF/A-2/3/4 (ISO 19005-2/4, 6.4.1), plus inline/indirect
        // /A action checks on all annotations (ISO 19005-1 6.6.1 / ISO 19005-2/4 6.5.1).
        if part >= 2 && subtype == "Widget" && !file.get(adict, "A").is_null() {
            let check_a = annot_ref.is_none_or(|r| checked_field_a.insert(r.number));
            if check_a {
                report.push(
                    std_name,
                    if part == 4 {
                        "ISO 19005-4, 6.4.1"
                    } else {
                        "ISO 19005-2, 6.4.1"
                    },
                    "Widget annotation must not contain an /A action in PDF/A",
                    annot_ref,
                );
            }
        }
        if let Some(action) = adict.get("A")
            && !file.resolve(action).is_null()
        {
            check_action_tree_pdfa(
                file,
                action,
                annot_ref,
                pdf_a,
                std_name,
                visited_actions,
                report,
                0,
            );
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

/// Returns whether a font's `/ToUnicode` CMap maps any glyph to a Unicode Private Use Area scalar
/// (`U+E000..=U+F8FF`, `U+F0000..=U+FFFFD`, `U+100000..=U+10FFFD`), which ISO 14289-2 clause 8.4.3
/// forbids unless covered by `/ActualText`.
fn tounicode_has_private_use_codepoints(file: &File, dict: &Dict) -> bool {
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
        let hex_tokens: Vec<&str> = trimmed
            .split('<')
            .skip(1)
            .filter_map(|part| part.split('>').next())
            .collect();
        let dest_start = if in_bfchar { 1 } else { 2 };
        for hex in hex_tokens.iter().skip(dest_start) {
            let clean: String = hex.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if clean.len() < 4 || !clean.len().is_multiple_of(4) {
                continue;
            }
            for chunk in clean.as_bytes().chunks_exact(4) {
                let Ok(s) = std::str::from_utf8(chunk) else {
                    continue;
                };
                let Ok(unit) = u16::from_str_radix(s, 16) else {
                    continue;
                };
                // BMP Private Use Area (`U+E000..=U+F8FF`) or UTF-16BE high surrogate for
                // Supplementary Private Use Areas A/B (`U+F0000..=U+10FFFF` => `0xDB80..=0xDBFF`).
                if (0xE000..=0xF8FF).contains(&unit) || (0xDB80..=0xDBFF).contains(&unit) {
                    return true;
                }
            }
        }
    }
    false
}

struct EmbeddedProgram {
    font: Font,
    type1: Option<Type1Font>,
}

fn load_embedded_program(file: &File, fd: &Dict) -> Option<EmbeddedProgram> {
    for key in ["FontFile", "FontFile2", "FontFile3"] {
        let Object::Stream(stream) = file.get(fd, key) else {
            continue;
        };
        let bytes = file.stream_bytes(&stream).data;
        if let Ok(font) = Font::from_bytes(Arc::from(bytes.as_slice()), 0) {
            let type1 = (font.format() == FontFormat::Type1)
                .then(|| Type1Font::parse(&bytes).ok())
                .flatten();
            return Some(EmbeddedProgram { font, type1 });
        }
    }
    None
}

fn embedded_glyph_width_1000(prog: &EmbeddedProgram, gid: GlyphId) -> Option<f64> {
    if gid.0 >= prog.font.glyph_count() {
        return None;
    }
    let adv_em = prog.font.advance(gid, WritingMode::Horizontal);
    if !adv_em.is_finite() {
        return None;
    }
    if prog.font.format() == FontFormat::Type1 && adv_em == 0.0 && prog.font.outline(gid).is_none()
    {
        return None;
    }
    Some(f64::from(adv_em) * 1000.0)
}

fn parse_pdf_simple_encoding(file: &File, dict: &Dict) -> (Encoding, bool) {
    let enc_obj = file.get(dict, "Encoding");
    match enc_obj {
        Object::Name(n) => (
            Encoding::new(BaseEncoding::from_pdf_name(&n.to_text())),
            true,
        ),
        Object::Dict(enc_dict) => {
            let base = file
                .get(&enc_dict, "BaseEncoding")
                .as_name()
                .and_then(|n| BaseEncoding::from_pdf_name(&n.to_text()));
            let mut enc = Encoding::new(base);
            if let Object::Array(diffs) = file.get(&enc_dict, "Differences") {
                let mut code: u32 = 0;
                for item in diffs.iter() {
                    match file.resolve(item) {
                        Object::Int(n) if (0..=255).contains(&n) => {
                            code = n as u32;
                        }
                        Object::Name(name) => {
                            if let Ok(c) = u8::try_from(code) {
                                enc.set_difference(c, &name.to_text());
                            }
                            code = code.saturating_add(1);
                        }
                        _ => {}
                    }
                }
            }
            (enc, true)
        }
        _ => (Encoding::new(None), false),
    }
}

fn built_in_named_glyphs(prog: &EmbeddedProgram) -> Vec<Option<GlyphId>> {
    match prog.font.format() {
        FontFormat::Type1 => {
            let Some(t1) = &prog.type1 else {
                return Vec::new();
            };
            (0..=u8::MAX)
                .map(|c| t1.encoding(c).and_then(|n| prog.font.glyph_for_name(n)))
                .collect()
        }
        FontFormat::Cff | FontFormat::OpenTypeCff => {
            let table = match prog.font.table(b"CFF ") {
                Some(t) => Some(t.to_vec()),
                None => prog.font.to_bytes(),
            };
            let table = table.unwrap_or_default();
            let encoding = read_fonts::ps::cff::CffFontRef::new_cff(&table, 0, None)
                .ok()
                .and_then(|f| f.encoding());
            let Some(enc) = encoding else {
                return Vec::new();
            };
            (0..=u8::MAX)
                .map(|c| {
                    enc.map(c)
                        .map(|g| GlyphId(g.to_u32()))
                        .filter(|&g| g != GlyphId::NOTDEF)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn single_char_of(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn resolve_simple_font_glyph(
    prog: &EmbeddedProgram,
    code: u8,
    encoding: &Encoding,
    has_encoding: bool,
    is_symbolic: bool,
    built_in: &[Option<GlyphId>],
) -> Option<GlyphId> {
    let enc_name = encoding.name(code);
    match prog.font.format() {
        FontFormat::Type1 | FontFormat::Cff | FontFormat::OpenTypeCff => {
            if let Some(name) = enc_name {
                if name == ".notdef" {
                    return Some(GlyphId::NOTDEF);
                }
                if let Some(g) = prog.font.glyph_for_name(name) {
                    return Some(g);
                }
                if prog.font.format() == FontFormat::OpenTypeCff
                    && let Some(ch) =
                        glyph_name_to_unicode_lenient(name).and_then(|s| single_char_of(&s))
                    && let Some(g) = prog.font.glyph_for_char(ch)
                {
                    return Some(g);
                }
                return Some(GlyphId::NOTDEF);
            }
            if let Some(Some(g)) = built_in.get(usize::from(code)) {
                return Some(*g);
            }
            if !built_in.is_empty() {
                return Some(GlyphId::NOTDEF);
            }
            None
        }
        FontFormat::TrueType => {
            const UNICODE: [CmapTable; 3] = [
                CmapTable::WindowsUnicodeFull,
                CmapTable::WindowsUnicode,
                CmapTable::Unicode,
            ];
            let has_any_cmap = [
                CmapTable::WindowsSymbol,
                CmapTable::MacRoman,
                CmapTable::WindowsUnicodeFull,
                CmapTable::WindowsUnicode,
                CmapTable::Unicode,
            ]
            .into_iter()
            .any(|t| prog.font.has_cmap(t));
            if !has_any_cmap && !has_encoding {
                return None;
            }
            let non_notdef = |g: Option<GlyphId>| g.filter(|&gid| gid != GlyphId::NOTDEF);
            let in_unicode = |ch: char| {
                let cp = u32::from(ch);
                UNICODE
                    .into_iter()
                    .find_map(|t| non_notdef(prog.font.cmap_glyph(t, cp)))
            };
            let raw = u32::from(code);
            if is_symbolic {
                if let Some(g) = non_notdef(prog.font.cmap_glyph(CmapTable::WindowsSymbol, raw))
                    .or_else(|| non_notdef(prog.font.cmap_glyph(CmapTable::MacRoman, raw)))
                    .or_else(|| {
                        UNICODE
                            .into_iter()
                            .find_map(|t| non_notdef(prog.font.cmap_glyph(t, raw)))
                    })
                {
                    return Some(g);
                }
                return Some(GlyphId::NOTDEF);
            }
            let eff_name = enc_name.or_else(|| {
                (!has_encoding)
                    .then(|| BaseEncoding::Standard.name(code))
                    .flatten()
            });
            if let Some(name) = eff_name {
                if name == ".notdef" {
                    return Some(GlyphId::NOTDEF);
                }
                let by_name = glyph_name_to_unicode_lenient(name)
                    .and_then(|s| single_char_of(&s))
                    .and_then(in_unicode)
                    .or_else(|| {
                        let mac = BaseEncoding::MacOsRoman.code_for_name(name)?;
                        non_notdef(prog.font.cmap_glyph(CmapTable::MacRoman, u32::from(mac)))
                    })
                    .or_else(|| non_notdef(prog.font.glyph_for_name(name)));
                if let Some(g) = by_name {
                    return Some(g);
                }
            }
            if !has_encoding
                && let Some(g) =
                    non_notdef(prog.font.cmap_glyph(CmapTable::MacRoman, raw)).or_else(|| {
                        UNICODE
                            .into_iter()
                            .find_map(|t| non_notdef(prog.font.cmap_glyph(t, raw)))
                    })
            {
                return Some(g);
            }
            Some(GlyphId::NOTDEF)
        }
        _ => None,
    }
}

fn is_subset_font_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(u8::is_ascii_uppercase)
}

fn is_predefined_pdf_cmap_name(name: &str) -> bool {
    matches!(name, "Identity-H" | "Identity-V") || CMap::predefined(name, &BundledCMaps).is_ok()
}

fn cmap_stream_uses_usecmap(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.split(|c: char| c.is_ascii_whitespace() || matches!(c, '(' | ')' | '<' | '>' | '[' | ']'))
        .any(|tok| tok == "usecmap")
}

fn check_type0_cmap_rules(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    std_name: &'static str,
    csi_clause: &'static str,
    cmap_clause: &'static str,
    report: &mut ConformanceReport,
) {
    check_type0_cmap_cidsysteminfo(file, id, dict, std_name, csi_clause, report);
    match file.get(dict, "Encoding") {
        Object::Name(name) => {
            let text = name.to_text();
            if !is_predefined_pdf_cmap_name(text.as_ref()) {
                report.push(
                    std_name,
                    cmap_clause,
                    format!(
                        "Type0 font references non-predefined CMap /{text} without embedding it"
                    ),
                    id,
                );
            }
        }
        Object::Stream(cmap_stream) => {
            let bytes = file.stream_bytes(&cmap_stream).data;
            let dict_wmode = file.get(&cmap_stream.dict, "WMode").as_int().unwrap_or(0);
            if let Ok(parsed) = CMap::parse(&bytes, &BundledCMaps) {
                let stream_wmode = if parsed.writing_mode() == WritingMode::Vertical {
                    1
                } else {
                    0
                };
                if dict_wmode != stream_wmode {
                    report.push(
                        std_name,
                        cmap_clause,
                        format!(
                            "embedded CMap dictionary /WMode ({dict_wmode}) disagrees with stream WMode ({stream_wmode})"
                        ),
                        id,
                    );
                }
                let dict_csi_obj = file.get(&cmap_stream.dict, "CIDSystemInfo");
                if let (Some(dict_csi), Some(stream_csi)) =
                    (dict_csi_obj.as_dict(), parsed.system_info())
                {
                    let dict_reg = file
                        .get(dict_csi, "Registry")
                        .as_string()
                        .map(PdfString::to_text);
                    let dict_ord = file
                        .get(dict_csi, "Ordering")
                        .as_string()
                        .map(PdfString::to_text);
                    let dict_sup = file.get(dict_csi, "Supplement").as_int();
                    if dict_reg
                        .as_deref()
                        .is_some_and(|r| r != stream_csi.registry)
                        || dict_ord
                            .as_deref()
                            .is_some_and(|o| o != stream_csi.ordering)
                        || dict_sup.is_some_and(|s| s != i64::from(stream_csi.supplement))
                    {
                        report.push(
                            std_name,
                            cmap_clause,
                            "embedded CMap dictionary /CIDSystemInfo disagrees with CMap stream CIDSystemInfo",
                            id,
                        );
                    }
                }
            }
            match file.get(&cmap_stream.dict, "UseCMap") {
                Object::Name(use_name) => {
                    let text = use_name.to_text();
                    if !is_predefined_pdf_cmap_name(text.as_ref()) {
                        report.push(
                            std_name,
                            cmap_clause,
                            format!(
                                "embedded CMap /UseCMap references non-predefined CMap /{text} without embedding it"
                            ),
                            id,
                        );
                    }
                }
                Object::Stream(_) => {}
                Object::Null => {
                    if cmap_stream_uses_usecmap(&bytes) {
                        report.push(
                            std_name,
                            cmap_clause,
                            "embedded CMap invokes usecmap without a /UseCMap dictionary entry",
                            id,
                        );
                    }
                }
                _ => {
                    report.push(
                        std_name,
                        cmap_clause,
                        "embedded CMap /UseCMap entry must be a predefined CMap name or stream",
                        id,
                    );
                }
            }
        }
        _ => {}
    }
}

struct CharSetCheck<'a> {
    font_id: Option<ObjRef>,
    font_dict: &'a Dict,
    fd: &'a Dict,
    used_texts: Option<&'a [Vec<u8>]>,
    require_exact: bool,
    clause: &'static str,
    std_name: &'static str,
}

fn check_charset_completeness(
    file: &File,
    check: &CharSetCheck<'_>,
    report: &mut ConformanceReport,
) {
    let cs_obj = file.get(check.fd, "CharSet");
    let Some(cs_str) = cs_obj.as_string() else {
        report.push(
            check.std_name,
            check.clause,
            "/CharSet in FontDescriptor must be a string",
            check.font_id,
        );
        return;
    };
    let raw_text = cs_str.to_text();
    let listed: HashSet<String> = raw_text
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let Some(prog) = load_embedded_program(file, check.fd) else {
        return;
    };

    // ISO 19005-1:2005/Cor.2 §6.3.5 (PDF/A-1): `/CharSet` must list every glyph used for
    // rendering in the font subset, and may include extra names not present in the subset.
    if !check.require_exact
        && let Some(texts) = check.used_texts
        && !texts.is_empty()
    {
        let (encoding, has_encoding) = parse_pdf_simple_encoding(file, check.font_dict);
        let flags = file.get(check.fd, "Flags").as_int().unwrap_or(0);
        let is_symbolic = (flags & 4 != 0) && (flags & 32 == 0);
        let built_in = built_in_named_glyphs(&prog);
        let mut seen_codes = [false; 256];
        for s in texts {
            for &code in s {
                if seen_codes[usize::from(code)] {
                    continue;
                }
                seen_codes[usize::from(code)] = true;
                let Some(gid) = resolve_simple_font_glyph(
                    &prog,
                    code,
                    &encoding,
                    has_encoding,
                    is_symbolic,
                    &built_in,
                ) else {
                    continue;
                };
                if gid == GlyphId::NOTDEF {
                    continue;
                }
                let glyph_name: Option<String> = match prog.font.format() {
                    FontFormat::Type1 => prog
                        .type1
                        .as_ref()
                        .and_then(|t1| t1.glyph_name(gid.0).map(str::to_owned)),
                    FontFormat::Cff | FontFormat::OpenTypeCff => prog.font.glyph_name(gid),
                    _ => None,
                }
                .or_else(|| encoding.name(code).map(str::to_owned));
                if let Some(name) = glyph_name
                    && name != ".notdef"
                    && !listed.contains(&name)
                {
                    report.push(
                        check.std_name,
                        check.clause,
                        format!("font /CharSet is incomplete (missing glyph '/{name}')"),
                        check.font_id,
                    );
                    return;
                }
            }
        }
        return;
    }

    let mut font_names: HashSet<String> = HashSet::new();
    match prog.font.format() {
        FontFormat::Type1 => {
            let Some(t1) = &prog.type1 else {
                return;
            };
            for gid in 0..t1.glyph_count().min(8_192) {
                if let Some(name) = t1.glyph_name(gid)
                    && name != ".notdef"
                {
                    if !listed.contains(name) {
                        report.push(
                            check.std_name,
                            check.clause,
                            format!("font /CharSet is incomplete (missing glyph '/{name}')"),
                            check.font_id,
                        );
                        return;
                    }
                    font_names.insert(name.to_owned());
                }
            }
        }
        FontFormat::Cff | FontFormat::OpenTypeCff => {
            for gid in 0..prog.font.glyph_count().min(8_192) {
                if let Some(name) = prog.font.glyph_name(GlyphId(gid))
                    && name != ".notdef"
                {
                    if !listed.contains(&name) {
                        report.push(
                            check.std_name,
                            check.clause,
                            format!("font /CharSet is incomplete (missing glyph '/{name}')"),
                            check.font_id,
                        );
                        return;
                    }
                    font_names.insert(name);
                }
            }
        }
        _ => return,
    }
    if check.require_exact && !font_names.is_empty() {
        for name in &listed {
            if name != ".notdef" && !name.contains('#') && !font_names.contains(name) {
                report.push(
                    check.std_name,
                    check.clause,
                    format!("font /CharSet lists glyph '/{name}' not present in embedded font"),
                    check.font_id,
                );
                return;
            }
        }
    }
}

fn check_truetype_encoding_rules(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    fd: &Dict,
    clause: &'static str,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let flags = file.get(fd, "Flags").as_int().unwrap_or(0);
    let is_symbolic = (flags & 4 != 0) && (flags & 32 == 0);
    let is_nonsymbolic = (flags & 32 != 0) && (flags & 4 == 0);
    let enc = file.get(dict, "Encoding");

    if is_symbolic {
        if !enc.is_null() {
            report.push(
                std_name,
                clause,
                "symbolic TrueType font must not specify an /Encoding entry",
                id,
            );
        }
        return;
    }

    if is_nonsymbolic {
        match enc {
            Object::Null => {
                report.push(
                    std_name,
                    clause,
                    "non-symbolic TrueType font must specify /WinAnsiEncoding or /MacRomanEncoding",
                    id,
                );
            }
            Object::Name(n) => {
                if !matches!(n.as_bytes(), b"WinAnsiEncoding" | b"MacRomanEncoding") {
                    report.push(
                        std_name,
                        clause,
                        format!(
                            "non-symbolic TrueType font /Encoding /{} must be /WinAnsiEncoding or /MacRomanEncoding",
                            n.to_text()
                        ),
                        id,
                    );
                }
            }
            Object::Dict(enc_dict) => {
                let base_obj = file.get(&enc_dict, "BaseEncoding");
                if !base_obj.is_null() {
                    let base_ok = base_obj.as_name().is_some_and(|n| {
                        matches!(n.as_bytes(), b"WinAnsiEncoding" | b"MacRomanEncoding")
                    });
                    if !base_ok {
                        report.push(
                            std_name,
                            clause,
                            "non-symbolic TrueType /Encoding /BaseEncoding must be /WinAnsiEncoding or /MacRomanEncoding",
                            id,
                        );
                    }
                }
                if let Object::Array(diffs) = file.get(&enc_dict, "Differences") {
                    for item in diffs.iter() {
                        let resolved_item = file.resolve(item);
                        if let Some(name) = resolved_item.as_name() {
                            let text = name.to_text();
                            if text.as_ref() != ".notdef"
                                && glyph_name_to_unicode(text.as_ref()).is_none()
                            {
                                report.push(
                                    std_name,
                                    clause,
                                    format!(
                                        "non-symbolic TrueType /Differences glyph name '/{text}' is not in the Adobe Glyph List"
                                    ),
                                    id,
                                );
                                break;
                            }
                        }
                    }
                }
            }
            _ => {
                report.push(
                    std_name,
                    clause,
                    "non-symbolic TrueType font has an invalid /Encoding entry",
                    id,
                );
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "simple font width and .notdef check needs file, id, font dict, descriptor, used strings, clauses, standard name, and report"
)]
fn check_simple_font_widths_and_notdef_with_clauses(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    fd: &Dict,
    used_texts: &[Vec<u8>],
    width_clause: &'static str,
    notdef_clause: Option<&'static str>,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    if used_texts.is_empty() {
        return;
    }
    let Some(prog) = load_embedded_program(file, fd) else {
        return;
    };

    let (encoding, has_encoding) = parse_pdf_simple_encoding(file, dict);
    let flags = file.get(fd, "Flags").as_int().unwrap_or(0);
    let is_symbolic = (flags & 4 != 0) && (flags & 32 == 0);
    let built_in = built_in_named_glyphs(&prog);

    let first_char = file.get(dict, "FirstChar").as_int();
    let widths_vec: Option<Vec<f64>> = match file.get(dict, "Widths") {
        Object::Array(arr) => Some(
            arr.iter()
                .map(|o| file.resolve(o).as_f64().unwrap_or(0.0))
                .collect(),
        ),
        _ => None,
    };
    let missing_width = file.get(fd, "MissingWidth").as_f64().unwrap_or(0.0);

    let mut seen_codes = [false; 256];
    for bytes in used_texts {
        for &code in bytes {
            seen_codes[usize::from(code)] = true;
        }
    }

    let mut reported_width = false;
    let mut reported_notdef = false;
    for (code_idx, &used) in seen_codes.iter().enumerate() {
        if !used {
            continue;
        }
        let code = code_idx as u8;
        let Some(gid) =
            resolve_simple_font_glyph(&prog, code, &encoding, has_encoding, is_symbolic, &built_in)
        else {
            continue;
        };
        if gid == GlyphId::NOTDEF {
            if let Some(clause) = notdef_clause
                && !reported_notdef
            {
                report.push(
                    std_name,
                    clause,
                    format!("rendered text references .notdef glyph (character code 0x{code:02X})"),
                    id,
                );
                reported_notdef = true;
            }
            continue;
        }
        if !reported_width && let (Some(fc), Some(widths)) = (first_char, widths_vec.as_ref()) {
            let pdf_w = if let Some(rel) = i64::from(code).checked_sub(fc)
                && let Ok(idx) = usize::try_from(rel)
                && let Some(&w) = widths.get(idx)
            {
                w
            } else {
                missing_width
            };
            if let Some(font_w) = embedded_glyph_width_1000(&prog, gid)
                && (pdf_w - font_w).abs() > 1.01
            {
                report.push(
                    std_name,
                    width_clause,
                    format!(
                        "font glyph width mismatch for code 0x{code:02X} (PDF width {pdf_w:.1}, embedded font width {font_w:.1})"
                    ),
                    id,
                );
                reported_width = true;
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "PDF/A simple font wrapper threads file, id, font dict, descriptor, used strings, level, standard name, and report"
)]
fn check_simple_font_widths_and_notdef(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    fd: &Dict,
    used_texts: &[Vec<u8>],
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let part = pdf_a.part();
    let width_clause = match part {
        1 => "ISO 19005-1, 6.3.6",
        4 => "ISO 19005-4, 6.2.10.5",
        _ => "ISO 19005-2, 6.2.11.5",
    };
    let notdef_clause = if part == 4 {
        Some("ISO 19005-4, 6.2.10.8")
    } else if part >= 2 {
        Some("ISO 19005-2, 6.2.11.8")
    } else {
        None
    };
    check_simple_font_widths_and_notdef_with_clauses(
        file,
        id,
        dict,
        fd,
        used_texts,
        width_clause,
        notdef_clause,
        std_name,
        report,
    );
}

fn load_type0_cmap(file: &File, dict: &Dict) -> Option<CMap> {
    match file.get(dict, "Encoding") {
        Object::Name(name) => {
            let n = name.to_text();
            match n.as_ref() {
                "Identity-H" => Some(CMap::identity(WritingMode::Horizontal)),
                "Identity-V" => Some(CMap::identity(WritingMode::Vertical)),
                other => CMap::predefined(other, &BundledCMaps).ok(),
            }
        }
        Object::Stream(stream) => {
            let bytes = file.stream_bytes(&stream).data;
            let mut cmap = CMap::parse(&bytes, &BundledCMaps).ok()?;
            match file.get(&stream.dict, "UseCMap") {
                Object::Name(base_name) => {
                    if let Ok(base) = CMap::predefined(&base_name.to_text(), &BundledCMaps) {
                        cmap = cmap.with_base(base);
                    }
                }
                Object::Stream(base_stream) => {
                    let base_bytes = file.stream_bytes(&base_stream).data;
                    if let Ok(base) = CMap::parse(&base_bytes, &BundledCMaps) {
                        cmap = cmap.with_base(base);
                    }
                }
                _ => {}
            }
            Some(cmap)
        }
        _ => None,
    }
}

fn parse_cid_widths(file: &File, cid_dict: &Dict) -> HashMap<u32, f64> {
    let mut map = HashMap::new();
    let Object::Array(arr) = file.get(cid_dict, "W") else {
        return map;
    };
    let mut i = 0usize;
    while i + 1 < arr.len() && map.len() < 131_072 {
        let Some(first) = file
            .resolve(&arr[i])
            .as_int()
            .and_then(|v| u32::try_from(v).ok())
        else {
            i += 1;
            continue;
        };
        match file.resolve(&arr[i + 1]) {
            Object::Array(widths) => {
                for (offset, w_obj) in widths.iter().enumerate() {
                    if map.len() >= 131_072 {
                        break;
                    }
                    if let (Ok(off_u32), Some(w)) =
                        (u32::try_from(offset), file.resolve(w_obj).as_f64())
                        && let Some(cid) = first.checked_add(off_u32)
                    {
                        map.insert(cid, w);
                    }
                }
                i += 2;
            }
            Object::Int(last_i) if i + 2 < arr.len() => {
                if let (Ok(last), Some(w)) =
                    (u32::try_from(last_i), file.resolve(&arr[i + 2]).as_f64())
                {
                    let end = last.min(first.saturating_add(65_535));
                    for cid in first..=end {
                        if map.len() >= 131_072 {
                            break;
                        }
                        map.insert(cid, w);
                    }
                }
                i += 3;
            }
            _ => {
                i += 1;
            }
        }
    }
    map
}

#[expect(
    clippy::too_many_arguments,
    reason = "Type0 width, .notdef, and CIDSet check needs file, id, font dict, used strings, clauses, standard name, and report"
)]
fn check_type0_widths_notdef_and_cidset_with_clauses(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    used_texts: &[Vec<u8>],
    width_clause: &'static str,
    notdef_clause: Option<&'static str>,
    cidset_clause: &'static str,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    if used_texts.is_empty() {
        return;
    }
    let Some(cmap) = load_type0_cmap(file, dict) else {
        return;
    };
    let Object::Array(descendants) = file.get(dict, "DescendantFonts") else {
        return;
    };
    let Some(first_desc) = descendants.first() else {
        return;
    };
    let desc_ref = first_desc.as_reference().or(id);
    let resolved_desc = file.resolve(first_desc);
    let Some(cid_dict) = resolved_desc.as_dict() else {
        return;
    };
    let Some(cid_subtype) = file.get(cid_dict, "Subtype").as_name().cloned() else {
        return;
    };
    let fd_obj = file.get(cid_dict, "FontDescriptor");
    let Some(fd) = fd_obj.as_dict() else {
        return;
    };

    // Decode all used CIDs from rendered text byte strings.
    let mut used_cids: HashSet<u32> = HashSet::new();
    for raw_text in used_texts {
        let mut slice = raw_text.as_slice();
        while !slice.is_empty() {
            let (code, len) = cmap.next_code(slice);
            if len == 0 {
                break;
            }
            let cid = cmap.cid_with_len(code, len).unwrap_or(0);
            used_cids.insert(cid);
            slice = slice.get(len..).unwrap_or_default();
        }
    }
    if used_cids.is_empty() {
        return;
    }

    // Verify that all used CIDs are present in /CIDSet when /CIDSet is supplied.
    if fd.contains_key("CIDSet")
        && let Object::Stream(cidset_stream) = file.get(fd, "CIDSet")
    {
        let cidset_bytes = file.stream_bytes(&cidset_stream).data;
        if !cidset_bytes.is_empty() {
            for &cid in &used_cids {
                let c = cid as usize;
                let has_bit = cidset_bytes
                    .get(c / 8)
                    .is_some_and(|&byte| byte & (0x80_u8 >> (c % 8)) != 0);
                if !has_bit {
                    report.push(
                        std_name,
                        cidset_clause,
                        format!("CIDFont /CIDSet is incomplete (missing used CID {cid})"),
                        desc_ref,
                    );
                    break;
                }
            }
        }
    }

    let Some(prog) = load_embedded_program(file, fd) else {
        return;
    };
    let is_cid_type2 = cid_subtype == "CIDFontType2";
    let cid_to_gid_bytes: Option<Vec<u8>> = match file.get(cid_dict, "CIDToGIDMap") {
        Object::Stream(s) => Some(file.stream_bytes(&s).data),
        _ => None,
    };
    let has_identity_map = file
        .get(cid_dict, "CIDToGIDMap")
        .as_name()
        .is_some_and(|n| *n == "Identity");
    if is_cid_type2 && cid_to_gid_bytes.is_none() && !has_identity_map {
        // Missing CIDToGIDMap is already flagged under the CIDToGIDMap rule.
        return;
    }

    let dw = file.get(cid_dict, "DW").as_f64().unwrap_or(1000.0);
    let w_map = parse_cid_widths(file, cid_dict);
    let is_horizontal = cmap.writing_mode() == WritingMode::Horizontal;

    let glyph_count = prog.font.glyph_count();
    let mut reported_width = false;
    let mut reported_notdef = false;
    for &cid in &used_cids {
        let gid_opt = if is_cid_type2 {
            if let Some(map_bytes) = &cid_to_gid_bytes {
                let off = (cid as usize).saturating_mul(2);
                let g = map_bytes.get(off..off + 2).map_or(0_u32, |pair| {
                    u32::from(u16::from_be_bytes([pair[0], pair[1]]))
                });
                if g < glyph_count {
                    Some(GlyphId(g))
                } else {
                    Some(GlyphId::NOTDEF)
                }
            } else if cid < glyph_count {
                Some(GlyphId(cid))
            } else {
                Some(GlyphId::NOTDEF)
            }
        } else {
            u16::try_from(cid)
                .ok()
                .and_then(|c| prog.font.glyph_for_cid(c))
                .or(Some(GlyphId::NOTDEF))
        };
        let Some(gid) = gid_opt else {
            continue;
        };
        if gid == GlyphId::NOTDEF {
            if let Some(clause) = notdef_clause
                && !reported_notdef
            {
                report.push(
                    std_name,
                    clause,
                    format!("rendered composite text references .notdef glyph (CID {cid})"),
                    desc_ref,
                );
                reported_notdef = true;
            }
            continue;
        }
        if is_horizontal && !reported_width {
            let pdf_w = w_map.get(&cid).copied().unwrap_or(dw);
            if let Some(font_w) = embedded_glyph_width_1000(&prog, gid)
                && (pdf_w - font_w).abs() > 1.01
            {
                report.push(
                    std_name,
                    width_clause,
                    format!(
                        "CIDFont glyph width mismatch for CID {cid} (PDF width {pdf_w:.1}, embedded font width {font_w:.1})"
                    ),
                    desc_ref,
                );
                reported_width = true;
            }
        }
    }
}

fn check_type0_widths_notdef_and_cidset(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    used_texts: &[Vec<u8>],
    pdf_a: PdfALevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let part = pdf_a.part();
    let width_clause = match part {
        1 => "ISO 19005-1, 6.3.6",
        4 => "ISO 19005-4, 6.2.10.5",
        _ => "ISO 19005-2, 6.2.11.5",
    };
    let notdef_clause = if part == 4 {
        Some("ISO 19005-4, 6.2.10.8")
    } else if part >= 2 {
        Some("ISO 19005-2, 6.2.11.8")
    } else {
        None
    };
    let cidset_clause = match part {
        1 => "ISO 19005-1, 6.3.5",
        4 => "ISO 19005-4, 6.2.10.4",
        _ => "ISO 19005-2, 6.2.11.4.2",
    };
    check_type0_widths_notdef_and_cidset_with_clauses(
        file,
        id,
        dict,
        used_texts,
        width_clause,
        notdef_clause,
        cidset_clause,
        std_name,
        report,
    );
}

fn check_font_dict(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    used_texts: Option<&Vec<Vec<u8>>>,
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
    if pdf_ua == PdfUaLevel::Ua2
        && !has_actual_text
        && dict.contains_key("ToUnicode")
        && tounicode_has_private_use_codepoints(file, dict)
    {
        report.push(
            std_name,
            "ISO 14289-2, 8.4.3",
            "font /ToUnicode CMap maps glyphs to Unicode Private Use Area codepoints without /ActualText",
            id,
        );
    }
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
        if let Some(texts) = used_texts {
            check_type0_widths_notdef_and_cidset(file, id, dict, texts, pdf_a, std_name, report);
        }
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
    } else if matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1")
        && let (Some(fd), Some(texts)) = (descriptor.as_dict(), used_texts)
    {
        check_simple_font_widths_and_notdef(file, id, dict, fd, texts, pdf_a, std_name, report);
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
    if part <= 3
        && matches!(subtype.as_bytes(), b"Type1" | b"MMType1")
        && let Some(fd) = descriptor.as_dict()
    {
        let base_font = file
            .get(dict, "BaseFont")
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();
        let fd_font_name = file
            .get(fd, "FontName")
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();
        let is_subset = is_subset_font_name(&base_font) || is_subset_font_name(&fd_font_name);
        if is_subset {
            if fd.contains_key("CharSet") {
                let cs_clause = if part == 1 {
                    "ISO 19005-1, 6.3.5"
                } else {
                    "ISO 19005-2, 6.2.11.4.2"
                };
                check_charset_completeness(
                    file,
                    &CharSetCheck {
                        font_id: id,
                        font_dict: dict,
                        fd,
                        used_texts: used_texts.map(Vec::as_slice),
                        require_exact: part >= 2,
                        clause: cs_clause,
                        std_name,
                    },
                    report,
                );
            } else if part == 1 && embedded {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.3.5",
                    format!("subset Type1/CFF font '{base_font}' in PDF/A-1 must specify /CharSet"),
                    id,
                );
            }
        }
    }
    if matches!(subtype.as_bytes(), b"CIDFontType0" | b"CIDFontType2")
        && let Some(fd) = descriptor.as_dict()
    {
        if fd.contains_key("CIDSet") {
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
        } else if part == 1 && embedded {
            let base_font = file
                .get(dict, "BaseFont")
                .as_name()
                .map(|n| n.to_text().into_owned())
                .unwrap_or_default();
            if is_subset_font_name(&base_font) {
                report.push(
                    std_name,
                    "ISO 19005-1, 6.3.5",
                    format!("subset CIDFont '{base_font}' in PDF/A-1 must specify /CIDSet"),
                    id,
                );
            }
        }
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
    reason = "CIDSet completeness check needs file, font id/dict/subtype, descriptor, clause, standard name, and report"
)]
fn check_cid_set_completeness_with_clause(
    file: &File,
    font_id: Option<ObjRef>,
    font_dict: &Dict,
    subtype: &[u8],
    fd: &Dict,
    clause: &'static str,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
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
        _ if subtype == b"CIDFontType0" => {
            // CID-keyed CFF font: every present CID in the embedded font must be set in /CIDSet.
            for cid in 1..=u16::MAX {
                if font.glyph_for_cid(cid).is_some() && !has_cid_bit(usize::from(cid)) {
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
        _ => {}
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
    check_cid_set_completeness_with_clause(
        file, font_id, font_dict, subtype, fd, clause, std_name, report,
    );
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
            if info_parsed.is_none() {
                report.push(
                    std_name,
                    "ISO 19005-4, 6.1.3",
                    "/Info /ModDate is not a valid PDF date string",
                    None,
                );
            } else if info_parsed.map(|d| d.to_unix()) != xmp_parsed.map(|d| d.to_unix()) {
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

    let info_raw_text = |key: &str| {
        file.get(info, key)
            .as_string()
            .map(|s| s.to_text().trim().to_owned())
    };
    let sync_clause = if pdf_a.part() == 1 {
        "ISO 19005-1, 6.7.3"
    } else {
        "ISO 19005-2, 6.6.3"
    };
    let pairs: [(&str, Option<&str>); 5] = [
        ("Title", xmp.title.as_deref()),
        ("Subject", xmp.description.as_deref()),
        ("Keywords", xmp.keywords.as_deref()),
        ("Creator", xmp.creator_tool.as_deref()),
        ("Producer", xmp.producer.as_deref()),
    ];
    for (info_key, xmp_val) in pairs {
        if let Some(info_val) = info_raw_text(info_key) {
            let xmp_trimmed = xmp_val.map(str::trim).filter(|s| !s.is_empty());
            let mismatch = if info_val.is_empty() {
                xmp_trimmed.is_some()
            } else {
                xmp_trimmed != Some(info_val.as_str())
            };
            if mismatch {
                report.push(
                    std_name,
                    sync_clause,
                    format!(
                        "/Info /{info_key} does not match the corresponding XMP metadata property"
                    ),
                    None,
                );
            }
        }
    }
    if let Some(info_author) = info_raw_text("Author") {
        let joined_semi = xmp.creators.join("; ");
        let joined_comma = xmp.creators.join(", ");
        let matches_author = if info_author.is_empty() {
            xmp.creators.is_empty()
        } else {
            xmp.creators.len() == 1 && xmp.creators[0].trim() == info_author
                || joined_semi == info_author
                || joined_comma == info_author
        };
        if !matches_author {
            report.push(
                std_name,
                sync_clause,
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
        if let Some(info_str) = info_raw_text(info_key).filter(|s| !s.is_empty()) {
            let info_parsed = PdfDate::parse(&info_str);
            let xmp_parsed = xmp_date.and_then(parse_xmp_date);
            if info_parsed.is_none() {
                report.push(
                    std_name,
                    sync_clause,
                    format!("/Info /{info_key} is not a valid PDF date string"),
                    None,
                );
            } else if info_parsed.map(|d| d.to_unix()) != xmp_parsed.map(|d| d.to_unix()) {
                report.push(
                    std_name,
                    sync_clause,
                    format!("/Info /{info_key} timestamp disagrees with XMP date"),
                    None,
                );
            }
        }
    }
}

const NS_PDF17_SSN: &str = "http://iso.org/pdf/ssn";
const NS_PDF20_SSN: &str = "http://iso.org/pdf2/ssn";
const NS_MATHML: &str = "http://www.w3.org/1998/Math/MathML";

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
        "ISO 14289-2, 8.2.1"
    } else {
        "ISO 14289-1, 7.1"
    };
    let clause_id = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 5"
    } else {
        "ISO 14289-1, 5"
    };
    let clause_title = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.11.1"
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

    // XMP metadata stream dictionary, Clause 5 pdfuaid prefix/part/rev check, and dc:title.
    match xmp_stream {
        None => report.push(
            std_name,
            clause_id,
            "catalog must contain a valid XMP /Metadata stream with pdfuaid identification",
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
                    clause_title,
                    "catalog /Metadata stream must specify /Type /Metadata and /Subtype /XML",
                    None,
                );
            }
            let raw_xmp = file.stream_bytes(stream).data;
            for issue in validate_xmp_for_pdfua(&raw_xmp, pdf_ua) {
                report.push(std_name, issue.clause, issue.message, None);
            }
            if let Some(packet) = xmp
                && packet.title.as_deref().is_none_or(|t| t.trim().is_empty())
            {
                report.push(
                    std_name,
                    clause_title,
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

    // /ViewerPreferences << /DisplayDocTitle true >> is mandatory in both PDF/UA-1
    // (ISO 14289-1, 7.1) and PDF/UA-2 (ISO 14289-2, 8.11.2).
    let display_title = file
        .get(root, "ViewerPreferences")
        .as_dict()
        .and_then(|d| file.get(d, "DisplayDocTitle").as_bool())
        == Some(true);
    if !display_title {
        report.push(
            std_name,
            if pdf_ua == PdfUaLevel::Ua2 {
                "ISO 14289-2, 8.11.2"
            } else {
                "ISO 14289-1, 7.1"
            },
            "catalog /ViewerPreferences must set /DisplayDocTitle true",
            None,
        );
    }

    // Dynamic XFA (ISO 14289-1, 7.15) / any XFA (ISO 14289-2, 8.10.1), checked before fonts so
    // XFA violations are reported under their exact clause rather than fallback font errors.
    check_xfa_pdfua(file, root, pdf_ua, std_name, report);

    // Optional content configurations (ISO 14289-1, 7.10; ISO 14289-2, 8.7).
    check_optional_content_pdfua(file, root, pdf_ua, std_name, report);

    // Embedded file specifications (ISO 14289-1, 7.11; ISO 14289-2, 8.14.1).
    check_embedded_files_pdfua(file, root, pdf_ua, std_name, report);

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

    // /StructTreeRoot inspection (also records structure-level /Lang inheritance, per-MCID /Lang,
    // enclosing annotation tag roles, <Link>/<Form>/<Annot> /Alt targets, OBJR annotations,
    // artifact MCIDs, and deferred Figure/Formula alt checks).
    let struct_root = file.get(root, "StructTreeRoot");
    let has_struct_tree = struct_root.as_dict().is_some();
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
        Some(sr) => inspect_structure_tree(file, sr, pdf_ua, has_catalog_lang, std_name, report),
    };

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
        check_destinations_pdfua2(file, root, std_name, report);
    } else if !has_catalog_lang && (!struct_info.has_lang || has_outline_items) {
        report.push(
            std_name,
            "ISO 14289-1, 7.2",
            "document must specify a primary natural language (/Lang)",
            None,
        );
    }

    // Check every page for untagged real content outside `/Artifact` or `/MCID`, nested
    // `/Artifact`/`/MCID`, orphan MCIDs, invalid marked-content `/Lang`, text painted without a
    // determinable natural language, marked-content `/Alt`/`/ActualText`, and Form XObject reuse.
    let mut reported_untagged_content = false;
    let mut reported_bad_mc_lang = false;
    let mut reported_nested_mc = false;
    let mut reported_orphan_mcid = false;
    let mut reported_text_missing_lang = false;
    let mut page_scan = UaPageScanState::default();
    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let page_res = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned());
        let issues = inspect_page_ua_content(
            file,
            page.dict(),
            page.id(),
            page_res.as_ref(),
            has_struct_tree,
            has_catalog_lang,
            pdf_ua,
            &struct_info,
            &mut page_scan,
        );
        if !reported_untagged_content && issues.untagged_real_content {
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
        if !reported_nested_mc && issues.nested_artifact_or_mcid {
            report.push(
                std_name,
                if pdf_ua == PdfUaLevel::Ua2 {
                    "ISO 14289-2, 8.2.2"
                } else {
                    "ISO 14289-1, 7.1"
                },
                format!(
                    "page {} nests /Artifact inside tagged /MCID content or /MCID inside /Artifact",
                    page_idx + 1
                ),
                page.id(),
            );
            reported_nested_mc = true;
        }
        if !reported_orphan_mcid && issues.orphan_mcid_real_content {
            report.push(
                std_name,
                if pdf_ua == PdfUaLevel::Ua2 {
                    "ISO 14289-2, 8.2.2"
                } else {
                    "ISO 14289-1, 7.1"
                },
                format!(
                    "page {} paints content with an /MCID not referenced in /StructTreeRoot",
                    page_idx + 1
                ),
                page.id(),
            );
            reported_orphan_mcid = true;
        }
        if !reported_bad_mc_lang && let Some(bad_lang) = issues.invalid_mc_lang {
            report.push(
                std_name,
                lang_clause,
                format!("marked-content /Lang '{bad_lang}' is not a valid BCP 47 language tag"),
                page.id(),
            );
            reported_bad_mc_lang = true;
        }
        if pdf_ua == PdfUaLevel::Ua1 && !reported_text_missing_lang && issues.text_missing_lang {
            report.push(
                std_name,
                "ISO 14289-1, 7.2",
                format!(
                    "natural language for text in page {} content cannot be determined (missing /Lang)",
                    page_idx + 1
                ),
                page.id(),
            );
            reported_text_missing_lang = true;
        }
    }

    // Resolve deferred Figure / Formula description checks using marked-content `/Alt`/`/ActualText`
    // (or `/AF` on drawn XObjects in PDF/UA-2).
    for pending in &struct_info.pending_alt_checks {
        let covered_by_mc = !pending.mcids.is_empty()
            && pending.mcids.iter().all(|&(pg, mcid)| {
                page_scan.mcids_with_alt.contains(&(pg, mcid))
                    || page_scan.mcids_with_alt.contains(&(None, mcid))
                    || (pending.is_formula
                        && pdf_ua == PdfUaLevel::Ua2
                        && (page_scan.mcids_with_af.contains(&(pg, mcid))
                            || page_scan.mcids_with_af.contains(&(None, mcid))))
            });
        if covered_by_mc {
            continue;
        }
        if pending.is_formula {
            report.push(
                std_name,
                if pdf_ua == PdfUaLevel::Ua2 {
                    "ISO 14289-2, 8.2.5.29"
                } else {
                    "ISO 14289-1, 7.7"
                },
                if pdf_ua == PdfUaLevel::Ua2 {
                    "Formula structure element must provide /Alt, /ActualText, MathML structure, or associated /AF"
                } else {
                    "Formula structure element must provide /Alt or /ActualText"
                },
                pending.id,
            );
        } else {
            report.push(
                std_name,
                if pdf_ua == PdfUaLevel::Ua2 {
                    "ISO 14289-2, 8.2.5.28"
                } else {
                    "ISO 14289-1, 7.3"
                },
                "Figure structure element must provide /Alt or /ActualText",
                pending.id,
            );
        }
    }

    // ISO 14289-1, 7.20 / ISO 14289-2, 8.2.2: Form XObjects with tagged content must be invoked
    // at most once across the document.
    let xobj_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.2.2"
    } else {
        "ISO 14289-1, 7.20"
    };
    for (&form_num, &count) in &page_scan.form_invocations {
        if count > 1 && page_scan.tagged_forms.contains(&form_num) {
            report.push(
                std_name,
                xobj_clause,
                format!(
                    "Form XObject containing tagged content (/MCID or /StructParents) is invoked {count} times (must be invoked at most once)"
                ),
                Some(ObjRef::new(form_num, 0)),
            );
            break;
        }
    }

    // Scope font embedding, widths, encoding, CMap, CIDSet/CharSet, .notdef, and Unicode checks to
    // fonts actually referenced in rendered content (excluding unused /AcroForm /DR fonts).
    let font_ctx = UaFontCtx {
        pdf_ua,
        has_actual_text: struct_info.has_any_actual_text || !page_scan.mcids_with_alt.is_empty(),
        std_name,
    };
    let rendered_fonts = collect_rendered_fonts(file);
    for (idx, (owner, inline_dict)) in rendered_fonts.inline_dicts.iter().enumerate() {
        check_font_dict_pdfua(
            file,
            *owner,
            inline_dict,
            rendered_fonts.used_text.get(&FontKey::Inline(idx)),
            font_ctx,
            report,
        );
    }
    let mut checked_media_clips: HashSet<u32> = HashSet::new();
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        if let Object::Stream(stream) = &obj
            && file
                .get(&stream.dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Form")
            && !file.get(&stream.dict, "Ref").is_null()
        {
            report.push(
                std_name,
                xobj_clause,
                "reference Form XObject (/Ref) is forbidden in PDF/UA",
                Some(id),
            );
        }
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if (dict.is_type("Font") || dict.contains_key("Subtype"))
            && rendered_fonts.indirect_ids.contains(&id.number)
        {
            check_font_dict_pdfua(
                file,
                Some(id),
                dict,
                rendered_fonts.used_text.get(&FontKey::Indirect(id.number)),
                font_ctx,
                report,
            );
        }
        // Media clip data checks (ISO 14289-1, 7.18.6.2; ISO 14289-2, 8.9.2.4.7).
        if file.get(dict, "S").as_name().is_some_and(|n| *n == "MCD")
            && checked_media_clips.insert(id.number)
        {
            check_media_clip_pdfua(file, Some(id), dict, pdf_ua, std_name, report);
        } else if file.get(dict, "S").as_name().is_some_and(|n| *n == "MR")
            && let Some(c_obj) = dict.get("C")
            && c_obj.as_reference().is_none()
        {
            let c_resolved = file.resolve(c_obj);
            if let Some(c_dict) = c_resolved.as_dict()
                && file.get(c_dict, "S").as_name().is_some_and(|n| *n == "MCD")
            {
                check_media_clip_pdfua(file, Some(id), c_dict, pdf_ua, std_name, report);
            }
        }
        // Check pages with annotations have /Tabs /S (PDF/UA-1), TrapNet prohibition, PrinterMark
        // & artifact annotation rules, OBJR nesting under Link/Form/Annot, descriptions, and /Lang.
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
                let annot_ctx = annot_ref.and_then(|r| struct_info.annot_context.get(&r.number));

                if subtype == "TrapNet" {
                    report.push(
                        std_name,
                        if pdf_ua == PdfUaLevel::Ua2 {
                            "ISO 14289-2, 8.9.2.1"
                        } else {
                            "ISO 14289-1, 7.18.2"
                        },
                        "TrapNet annotations are forbidden in PDF/UA",
                        annot_ref,
                    );
                    continue;
                }
                if subtype == "PrinterMark" {
                    if annot_ctx.is_some_and(|c| c.in_non_artifact) {
                        report.push(
                            std_name,
                            if pdf_ua == PdfUaLevel::Ua2 {
                                "ISO 14289-2, 8.9.2.2"
                            } else {
                                "ISO 14289-1, 7.18.8"
                            },
                            "PrinterMark annotation must not be tagged as real content in /StructTreeRoot",
                            annot_ref,
                        );
                    }
                    continue;
                }
                if pdf_ua == PdfUaLevel::Ua2 {
                    let is_hidden_artifact = (flags & 2 != 0)
                        || ((flags & 32 != 0) && (flags & 256 == 0))
                        || subtype == "Watermark";
                    if is_hidden_artifact && annot_ctx.is_some_and(|c| c.in_non_artifact) {
                        report.push(
                            std_name,
                            "ISO 14289-2, 8.9.2.2",
                            format!(
                                "hidden, NoView, or Watermark /{subtype} annotation must be treated as an artifact, not tagged as real content"
                            ),
                            annot_ref,
                        );
                    }
                    if subtype == "FileAttachment" {
                        let has_af_rel = file
                            .get(ad, "FS")
                            .as_dict()
                            .is_some_and(|fs| !file.get(fs, "AFRelationship").is_null());
                        if !has_af_rel {
                            report.push(
                                std_name,
                                "ISO 14289-2, 8.9.2.4.10",
                                "FileAttachment annotation /FS must specify /AFRelationship in PDF/UA-2",
                                annot_ref,
                            );
                        }
                    }
                }

                let is_hidden = flags & (1 | 2 | 32) != 0 || is_zero_area_rect(file, ad);
                let exempt_from_tagging =
                    is_hidden || matches!(subtype.as_str(), "Popup" | "Watermark");
                if !exempt_from_tagging && let Some(r) = annot_ref {
                    if !struct_info.referenced_annots.contains(&r.number) {
                        let untagged_clause = match (pdf_ua, subtype.as_str()) {
                            (PdfUaLevel::Ua1, "Link") => "ISO 14289-1, 7.18.5",
                            (PdfUaLevel::Ua1, "Widget") => "ISO 14289-1, 7.18.4",
                            (PdfUaLevel::Ua1, _) => "ISO 14289-1, 7.18.1",
                            (PdfUaLevel::Ua2, "Link") => "ISO 14289-2, 8.2.5.20",
                            (PdfUaLevel::Ua2, "Widget") => "ISO 14289-2, 8.10.1",
                            (PdfUaLevel::Ua2, _) => "ISO 14289-2, 8.9.2.1",
                        };
                        report.push(
                            std_name,
                            untagged_clause,
                            format!(
                                "visible /{subtype} annotation must be tagged via an /OBJR in /StructTreeRoot"
                            ),
                            annot_ref,
                        );
                    } else if let Some(ctx) = annot_ctx {
                        match (pdf_ua, subtype.as_str()) {
                            (PdfUaLevel::Ua1, "Link") if !ctx.in_link => report.push(
                                std_name,
                                "ISO 14289-1, 7.18.5",
                                "Link annotation must be nested inside a <Link> structure element",
                                annot_ref,
                            ),
                            (PdfUaLevel::Ua2, "Link") if !ctx.in_link && !ctx.in_reference => {
                                report.push(
                                    std_name,
                                    "ISO 14289-2, 8.2.5.20",
                                    "Link annotation must be nested inside a <Link> or <Reference> structure element",
                                    annot_ref,
                                );
                            }
                            (PdfUaLevel::Ua1, "Widget") if !ctx.in_form => report.push(
                                std_name,
                                "ISO 14289-1, 7.18.4",
                                "Widget annotation must be nested inside a <Form> structure element",
                                annot_ref,
                            ),
                            (PdfUaLevel::Ua2, "Widget") if !ctx.in_form => report.push(
                                std_name,
                                "ISO 14289-2, 8.10.1",
                                "Widget annotation must be nested inside a <Form> structure element",
                                annot_ref,
                            ),
                            (PdfUaLevel::Ua1, other)
                                if other != "Link" && other != "Widget" && !ctx.in_annot =>
                            {
                                report.push(
                                    std_name,
                                    "ISO 14289-1, 7.18.1",
                                    format!(
                                        "visible /{other} annotation must be nested inside an <Annot> structure element"
                                    ),
                                    annot_ref,
                                );
                            }
                            _ => {}
                        }
                    }
                }
                let has_contents = file
                    .get(ad, "Contents")
                    .as_string()
                    .is_some_and(|s| !s.to_text().trim().is_empty());
                let has_tu = resolve_field_tu(file, ad).is_some();
                if pdf_ua == PdfUaLevel::Ua1 && !exempt_from_tagging {
                    if subtype == "Link" {
                        let has_struct_alt = annot_ref
                            .is_some_and(|r| struct_info.link_alt_annots.contains(&r.number));
                        if !has_contents && !has_struct_alt {
                            report.push(
                                std_name,
                                "ISO 14289-1, 7.18.5",
                                "Link annotation must have a /Contents or <Link> /Alt alternate description",
                                annot_ref,
                            );
                        }
                    } else if subtype == "Widget" {
                        // ISO 14289-1, 7.18.1: Widget annotations associated with an interactive
                        // form field must provide /TU, /Contents, or an enclosing <Form> /Alt.
                        let is_form_widget = resolve_field_ft(file, ad).is_some();
                        let has_form_alt = annot_ctx.is_some_and(|c| c.has_alt);
                        if is_form_widget && !has_tu && !has_contents && !has_form_alt {
                            report.push(
                                std_name,
                                "ISO 14289-1, 7.18.1",
                                "Widget form field annotation must provide /TU, /Contents, or an enclosing <Form> /Alt description",
                                annot_ref,
                            );
                        }
                    } else {
                        let has_annot_alt = annot_ctx.is_some_and(|c| c.has_alt);
                        if !has_contents && !has_annot_alt {
                            report.push(
                                std_name,
                                "ISO 14289-1, 7.18.1",
                                format!(
                                    "visible /{subtype} annotation must provide /Contents or an enclosing <Annot> /Alt description"
                                ),
                                annot_ref,
                            );
                        }
                    }
                }
                if pdf_ua == PdfUaLevel::Ua1
                    && !has_catalog_lang
                    && (has_contents || has_tu)
                    && !annot_ctx.is_some_and(|c| c.has_lang)
                {
                    report.push(
                        std_name,
                        "ISO 14289-1, 7.2",
                        "natural language for annotation /Contents or /TU cannot be determined (missing /Lang)",
                        annot_ref,
                    );
                }
            }
        }
    }
}

fn xfa_bytes_require_dynamic_render(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let mut rest = text.as_ref();
    while let Some(pos) = rest.find("dynamicRender") {
        let after = &rest[pos + "dynamicRender".len()..];
        if let Some(gt) = after.find('>') {
            let body = &after[gt + 1..];
            if let Some(lt) = body.find('<')
                && body[..lt].trim().eq_ignore_ascii_case("required")
            {
                return true;
            }
        }
        rest = after;
    }
    false
}

fn check_xfa_pdfua(
    file: &File,
    root: &Dict,
    pdf_ua: PdfUaLevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.10.1"
    } else {
        "ISO 14289-1, 7.15"
    };
    if file.get(root, "NeedsRendering").as_bool() == Some(true) {
        report.push(
            std_name,
            clause,
            "dynamic XFA rendering (/NeedsRendering true) is forbidden in PDF/UA",
            None,
        );
        return;
    }
    let acro_obj = file.get(root, "AcroForm");
    let Some(acro) = acro_obj.as_dict() else {
        return;
    };
    let xfa = file.get(acro, "XFA");
    if xfa.is_null() {
        return;
    }
    if pdf_ua == PdfUaLevel::Ua2 {
        report.push(
            std_name,
            clause,
            "/AcroForm /XFA forms are forbidden in PDF/UA-2",
            None,
        );
        return;
    }
    let is_dynamic = match xfa {
        Object::Stream(stream) => {
            xfa_bytes_require_dynamic_render(&file.stream_bytes(&stream).data)
        }
        Object::Array(items) => items.iter().any(|item| {
            matches!(file.resolve(item), Object::Stream(stream)
                if xfa_bytes_require_dynamic_render(&file.stream_bytes(&stream).data))
        }),
        _ => false,
    };
    if is_dynamic {
        report.push(
            std_name,
            clause,
            "dynamic XFA forms (<dynamicRender>required</dynamicRender>) are forbidden in PDF/UA-1",
            None,
        );
    }
}

fn check_optional_content_pdfua(
    file: &File,
    root: &Dict,
    pdf_ua: PdfUaLevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let oc_obj = file.get(root, "OCProperties");
    if oc_obj.is_null() {
        return;
    }
    let Some(oc) = oc_obj.as_dict() else {
        return;
    };
    let clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.7"
    } else {
        "ISO 14289-1, 7.10"
    };
    let has_configs = matches!(file.get(oc, "Configs"), Object::Array(arr) if !arr.is_empty());

    if let Some(d_dict) = file.get(oc, "D").as_dict() {
        if !file.get(d_dict, "AS").is_null() {
            report.push(
                std_name,
                clause,
                "/OCProperties /D configuration must not contain an /AS entry in PDF/UA",
                oc.get("D").and_then(Object::as_reference),
            );
        }
        let has_d_name = file
            .get(d_dict, "Name")
            .as_string()
            .is_some_and(|s| !s.to_text().trim().is_empty());
        if !has_d_name && (pdf_ua == PdfUaLevel::Ua1 || has_configs) {
            report.push(
                std_name,
                clause,
                "/OCProperties /D configuration must specify a non-empty /Name in PDF/UA",
                oc.get("D").and_then(Object::as_reference),
            );
        }
    }

    if let Object::Array(configs) = file.get(oc, "Configs") {
        for cfg in configs.iter() {
            let cfg_resolved = file.resolve(cfg);
            let Some(cfg_dict) = cfg_resolved.as_dict() else {
                continue;
            };
            if !file.get(cfg_dict, "AS").is_null() {
                report.push(
                    std_name,
                    clause,
                    "/OCProperties /Configs entry must not contain an /AS entry in PDF/UA",
                    cfg.as_reference(),
                );
            }
            let has_name = file
                .get(cfg_dict, "Name")
                .as_string()
                .is_some_and(|s| !s.to_text().trim().is_empty());
            if !has_name {
                report.push(
                    std_name,
                    clause,
                    "every /OCProperties /Configs entry must specify a non-empty /Name in PDF/UA",
                    cfg.as_reference(),
                );
            }
        }
    }
}

fn check_embedded_files_pdfua(
    file: &File,
    root: &Dict,
    pdf_ua: PdfUaLevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let mut seen_fs: HashSet<u32> = HashSet::new();
    let check_fs = |fs_dict: &Dict,
                    fs_ref: Option<ObjRef>,
                    from_embedded_tree: bool,
                    report: &mut ConformanceReport| {
        if pdf_ua == PdfUaLevel::Ua1 {
            let has_f = file
                .get(fs_dict, "F")
                .as_string()
                .is_some_and(|s| !s.to_text().trim().is_empty());
            let has_uf = file
                .get(fs_dict, "UF")
                .as_string()
                .is_some_and(|s| !s.to_text().trim().is_empty());
            if !has_f || !has_uf {
                report.push(
                    std_name,
                    "ISO 14289-1, 7.11",
                    "embedded file specification dictionary must contain both /F and /UF entries",
                    fs_ref,
                );
            }
        } else if from_embedded_tree {
            let has_desc = file
                .get(fs_dict, "Desc")
                .as_string()
                .is_some_and(|s| !s.to_text().trim().is_empty());
            if !has_desc {
                report.push(
                    std_name,
                    "ISO 14289-2, 8.14.1",
                    "embedded file specification in /EmbeddedFiles must contain a non-empty /Desc entry",
                    fs_ref,
                );
            }
        }
    };

    if let Some(names) = file.get(root, "Names").as_dict() {
        for (_, val) in read_name_tree(file, &file.get(names, "EmbeddedFiles")) {
            let fs_ref = val.as_reference();
            if let Some(r) = fs_ref {
                seen_fs.insert(r.number);
            }
            if let Some(fs_dict) = file.resolve(&val).as_dict() {
                check_fs(fs_dict, fs_ref, true, report);
            }
        }
    }

    if pdf_ua == PdfUaLevel::Ua1 {
        for id in file.object_ids().into_iter().take(MAX_WALK) {
            if !seen_fs.insert(id.number) {
                continue;
            }
            let obj = file.object(id);
            let Some(dict) = obj.as_dict() else {
                continue;
            };
            if dict.contains_key("EF")
                && (dict.is_type("Filespec") || dict.contains_key("F") || dict.contains_key("UF"))
            {
                check_fs(dict, Some(id), false, report);
            }
        }
    }
}

fn check_media_clip_pdfua(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    pdf_ua: PdfUaLevel,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.9.2.4.7"
    } else {
        "ISO 14289-1, 7.18.6.2"
    };
    let has_ct = file
        .get(dict, "CT")
        .as_string()
        .is_some_and(|s| !s.to_text().trim().is_empty());
    if !has_ct {
        report.push(
            std_name,
            clause,
            "media clip data dictionary must specify a non-empty /CT MIME content type",
            id,
        );
    }
    let has_alt = if let Object::Array(arr) = file.get(dict, "Alt") {
        arr.len() >= 2
            && arr.iter().skip(1).step_by(2).any(|item| {
                file.resolve(item)
                    .as_string()
                    .is_some_and(|s| !s.to_text().trim().is_empty())
            })
    } else {
        false
    };
    if !has_alt {
        report.push(
            std_name,
            clause,
            "media clip data dictionary must specify a non-empty /Alt multi-language text array",
            id,
        );
    }
}

fn is_structure_dest_array(file: &File, obj: &Object) -> bool {
    let Object::Array(arr) = file.resolve(obj) else {
        return false;
    };
    let Some(first) = arr.first() else {
        return false;
    };
    file.resolve(first)
        .as_dict()
        .is_some_and(|d| !d.is_type("Page") && (d.is_type("StructElem") || d.contains_key("S")))
}

fn named_dest_has_sd(file: &File, root: &Dict, dest_key: &Object) -> bool {
    let key_bytes: Vec<u8> = match file.resolve(dest_key) {
        Object::String(s) => s.as_bytes().to_vec(),
        Object::Name(n) => n.as_bytes().to_vec(),
        _ => return false,
    };
    let target = file
        .get(root, "Dests")
        .as_dict()
        .and_then(|d| d.get_bytes(&key_bytes).cloned())
        .or_else(|| {
            file.get(root, "Names").as_dict().and_then(|names| {
                read_name_tree(file, &file.get(names, "Dests"))
                    .into_iter()
                    .find_map(|(k, v)| (k.as_bytes() == key_bytes.as_slice()).then_some(v))
            })
        });
    let Some(val) = target else {
        return false;
    };
    match file.resolve(&val) {
        Object::Dict(d) => {
            !file.get(&d, "SD").is_null() || is_structure_dest_array(file, &file.get(&d, "D"))
        }
        Object::Array(_) => is_structure_dest_array(file, &val),
        _ => false,
    }
}

fn dest_or_goto_has_structure_dest(file: &File, root: &Dict, owner: &Dict) -> Option<bool> {
    if !file.get(owner, "SE").is_null() || !file.get(owner, "SD").is_null() {
        return Some(true);
    }
    let dest = file.get(owner, "Dest");
    if !dest.is_null() {
        return Some(match &dest {
            Object::Array(_) => is_structure_dest_array(file, &dest),
            Object::String(_) | Object::Name(_) => named_dest_has_sd(file, root, &dest),
            _ => false,
        });
    }
    if let Some(act) = file.get(owner, "A").as_dict()
        && file.get(act, "S").as_name().is_some_and(|n| *n == "GoTo")
    {
        if !file.get(act, "SD").is_null() {
            return Some(true);
        }
        let d = file.get(act, "D");
        return Some(match &d {
            Object::Array(_) => is_structure_dest_array(file, &d),
            Object::String(_) | Object::Name(_) => named_dest_has_sd(file, root, &d),
            _ => false,
        });
    }
    None
}

fn check_destinations_pdfua2(
    file: &File,
    root: &Dict,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    // 1. Bookmarks (/Outlines) must carry /SD or /SE structure destinations (ISO 14289-2, 8.8).
    if let Some(outlines) = file.get(root, "Outlines").as_dict() {
        let mut stack: Vec<Object> = Vec::new();
        if let Some(first) = outlines.get("First") {
            stack.push(first.clone());
        }
        let mut visited: HashSet<u32> = HashSet::new();
        let mut reported_outline = false;
        while let Some(item_obj) = stack.pop() {
            if let Some(r) = item_obj.as_reference()
                && !visited.insert(r.number)
            {
                continue;
            }
            let item_ref = item_obj.as_reference();
            let item_resolved = file.resolve(&item_obj);
            let Some(item_dict) = item_resolved.as_dict() else {
                continue;
            };
            if !reported_outline
                && dest_or_goto_has_structure_dest(file, root, item_dict) == Some(false)
            {
                report.push(
                    std_name,
                    "ISO 14289-2, 8.8",
                    "outline item targeting an internal destination must specify a structure destination (/SD or /SE)",
                    item_ref,
                );
                reported_outline = true;
            }
            if let Some(next) = item_dict.get("Next") {
                stack.push(next.clone());
            }
            if let Some(child) = item_dict.get("First") {
                stack.push(child.clone());
            }
        }
    }

    // 2. Internal Link annotations (/Dest or /A /GoTo) must carry /SD structure destinations.
    let mut reported_link = false;
    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let Object::Array(annots) = file.get(page.dict(), "Annots") else {
            continue;
        };
        for annot in annots.iter() {
            if reported_link {
                return;
            }
            let annot_ref = annot.as_reference();
            let annot_resolved = file.resolve(annot);
            let Some(ad) = annot_resolved.as_dict() else {
                continue;
            };
            if !file
                .get(ad, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Link")
            {
                continue;
            }
            if dest_or_goto_has_structure_dest(file, root, ad) == Some(false) {
                report.push(
                    std_name,
                    "ISO 14289-2, 8.8",
                    "internal Link annotation destination must specify a structure destination (/SD)",
                    annot_ref,
                );
                reported_link = true;
            }
        }
    }
}

#[derive(Default)]
struct AnnotStructContext {
    in_link: bool,
    in_reference: bool,
    in_form: bool,
    in_annot: bool,
    in_non_artifact: bool,
    has_alt: bool,
    has_lang: bool,
}

struct PendingAltCheck {
    is_formula: bool,
    id: Option<ObjRef>,
    mcids: Vec<(Option<u32>, i64)>,
}

#[derive(Default)]
struct StructTreeFindings {
    has_lang: bool,
    has_any_actual_text: bool,
    link_alt_annots: HashSet<u32>,
    referenced_annots: HashSet<u32>,
    annot_context: HashMap<u32, AnnotStructContext>,
    referenced_mcids: HashSet<(Option<u32>, i64)>,
    artifact_mcids: HashSet<(Option<u32>, i64)>,
    mcids_without_lang: HashSet<(Option<u32>, i64)>,
    has_unpaged_mcids: bool,
    pending_alt_checks: Vec<PendingAltCheck>,
}

#[derive(Default)]
struct UaPageScanState {
    mcids_with_alt: HashSet<(Option<u32>, i64)>,
    mcids_with_af: HashSet<(Option<u32>, i64)>,
    form_invocations: HashMap<u32, usize>,
    tagged_forms: HashSet<u32>,
}

#[derive(Clone, Copy, Default)]
struct StructWalkState {
    ancestor_alt: bool,
    inherited_lang: bool,
    inherited_pg: Option<u32>,
    in_link: bool,
    in_link_alt: bool,
    in_reference: bool,
    in_form: bool,
    in_annot: bool,
    in_artifact: bool,
    parent_node_id: usize,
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

enum Ua2RoleResolution {
    Standard { role: String, ns: String },
    Cycle,
    Unmapped,
}

fn resolve_role_ua2(
    file: &File,
    role_map: Option<&Dict>,
    elem_dict: &Dict,
    raw_name: &str,
) -> Ua2RoleResolution {
    let mut cur_name = raw_name.to_owned();
    let mut cur_ns_dict: Option<Dict> = file.get(elem_dict, "NS").as_dict().cloned();
    let mut cur_ns_uri: Option<String> = cur_ns_dict
        .as_ref()
        .and_then(|d| file.get(d, "NS").as_string().map(PdfString::to_text));
    let mut seen: HashSet<(Option<String>, String)> = HashSet::new();

    for _ in 0..16 {
        match cur_ns_uri.as_deref() {
            None | Some(NS_PDF17_SSN) => {
                if is_standard_pdf17_role(&cur_name) {
                    return Ua2RoleResolution::Standard {
                        role: cur_name,
                        ns: NS_PDF17_SSN.to_owned(),
                    };
                }
            }
            Some(NS_PDF20_SSN) => {
                if is_standard_pdf20_role(&cur_name) {
                    return Ua2RoleResolution::Standard {
                        role: cur_name,
                        ns: NS_PDF20_SSN.to_owned(),
                    };
                }
            }
            Some(uri) if uri.trim_end_matches('/') == NS_MATHML => {
                return Ua2RoleResolution::Standard {
                    role: cur_name,
                    ns: NS_MATHML.to_owned(),
                };
            }
            Some(_) => {}
        }

        if !seen.insert((cur_ns_uri.clone(), cur_name.clone())) {
            return Ua2RoleResolution::Cycle;
        }

        // Follow `/RoleMapNS` on the current namespace dictionary first (ISO 32000-2, 14.7.4.3).
        let mapped_ns_entry = cur_ns_dict.as_ref().and_then(|ns_d| {
            let rm_obj = file.get(ns_d, "RoleMapNS");
            rm_obj.as_dict()?.get(&cur_name).cloned()
        });
        if let Some(mapped) = mapped_ns_entry {
            match file.resolve(&mapped) {
                Object::Array(arr) => {
                    let Some(target_name) = arr
                        .first()
                        .and_then(|o| file.resolve(o).as_name().map(|n| n.to_text().into_owned()))
                    else {
                        return Ua2RoleResolution::Unmapped;
                    };
                    let target_ns = arr.get(1).and_then(|o| file.resolve(o).as_dict().cloned());
                    let target_uri = target_ns
                        .as_ref()
                        .and_then(|d| file.get(d, "NS").as_string().map(PdfString::to_text));
                    cur_name = target_name;
                    cur_ns_dict = target_ns;
                    cur_ns_uri = target_uri;
                    continue;
                }
                Object::Name(target_name) => {
                    cur_name = target_name.to_text().into_owned();
                    cur_ns_dict = None;
                    cur_ns_uri = None;
                    continue;
                }
                _ => return Ua2RoleResolution::Unmapped,
            }
        }

        // Fall back to `/StructTreeRoot /RoleMap` when in the default PDF 1.7 namespace.
        if cur_ns_uri.as_deref().is_none_or(|u| u == NS_PDF17_SSN)
            && let Some(next) = role_map.and_then(|rm| {
                file.get(rm, &cur_name)
                    .as_name()
                    .map(|n| n.to_text().into_owned())
            })
        {
            cur_name = next;
            continue;
        }

        return Ua2RoleResolution::Unmapped;
    }
    Ua2RoleResolution::Cycle
}

fn find_struct_attribute(
    file: &File,
    struct_root: &Dict,
    elem_dict: &Dict,
    owner: &str,
    key: &str,
) -> Option<Object> {
    let check_attr_obj = |obj: &Object| -> Option<Object> {
        match file.resolve(obj) {
            Object::Dict(d) => {
                if file.get(&d, "O").as_name().is_some_and(|n| *n == owner) && d.contains_key(key) {
                    return Some(file.get(&d, key));
                }
                None
            }
            Object::Array(items) => {
                for item in items.iter() {
                    if let Some(d) = file.resolve(item).as_dict()
                        && file.get(d, "O").as_name().is_some_and(|n| *n == owner)
                        && d.contains_key(key)
                    {
                        return Some(file.get(d, key));
                    }
                }
                None
            }
            _ => None,
        }
    };

    if let Some(a_obj) = elem_dict.get("A")
        && let Some(val) = check_attr_obj(a_obj)
    {
        return Some(val);
    }

    if let Some(c_obj) = elem_dict.get("C")
        && let Some(class_map) = file.get(struct_root, "ClassMap").as_dict()
    {
        match file.resolve(c_obj) {
            Object::Name(cname) => {
                if let Some(entry) = class_map.get_bytes(cname.as_bytes())
                    && let Some(val) = check_attr_obj(entry)
                {
                    return Some(val);
                }
            }
            Object::Array(classes) => {
                for item in classes.iter() {
                    if let Some(cname) = file.resolve(item).as_name()
                        && let Some(entry) = class_map.get_bytes(cname.as_bytes())
                        && let Some(val) = check_attr_obj(entry)
                    {
                        return Some(val);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn collect_semantic_child_elems(
    file: &File,
    role_map: Option<&Dict>,
    parent_dict: &Dict,
    pdf_ua: PdfUaLevel,
    out: &mut Vec<(Option<ObjRef>, Dict, String)>,
    depth: usize,
) {
    if depth > 16 || out.len() > 8_192 {
        return;
    }
    let Some(k_obj) = parent_dict.get("K") else {
        return;
    };
    let mut items: Vec<Object> = Vec::new();
    match file.resolve(k_obj) {
        Object::Array(arr) => items.extend(arr.iter().cloned()),
        _ => items.push(k_obj.clone()),
    }
    for item in items {
        let child_ref = item.as_reference();
        let Some(child_dict) = file.resolve(&item).as_dict().cloned() else {
            continue;
        };
        let s_obj = file.get(&child_dict, "S");
        let Some(s_name) = s_obj.as_name() else {
            continue;
        };
        let std_name =
            resolve_effective_role_name(file, role_map, &child_dict, &s_name.to_text(), pdf_ua);
        let Some(role) = std_name else {
            continue;
        };
        if matches!(role.as_str(), "NonStruct" | "Private") {
            collect_semantic_child_elems(file, role_map, &child_dict, pdf_ua, out, depth + 1);
        } else {
            out.push((child_ref, child_dict, role));
        }
    }
}

fn resolve_effective_role_name(
    file: &File,
    role_map: Option<&Dict>,
    elem_dict: &Dict,
    raw_name: &str,
    pdf_ua: PdfUaLevel,
) -> Option<String> {
    match pdf_ua {
        PdfUaLevel::Ua1 => resolve_role_name(file, role_map, raw_name, PdfUaLevel::Ua1),
        PdfUaLevel::Ua2 => match resolve_role_ua2(file, role_map, elem_dict, raw_name) {
            Ua2RoleResolution::Standard { role, .. } => Some(role),
            Ua2RoleResolution::Cycle | Ua2RoleResolution::Unmapped => None,
        },
    }
}

struct UaTreeCtx<'a> {
    file: &'a File,
    struct_root: &'a Dict,
    role_map: Option<&'a Dict>,
    pdf_ua: PdfUaLevel,
    std_name: &'static str,
}

fn validate_table_element(
    ctx: &UaTreeCtx<'_>,
    table_dict: &Dict,
    table_id: Option<ObjRef>,
    report: &mut ConformanceReport,
) {
    let clause_grid = if ctx.pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.2.5.26"
    } else {
        "ISO 14289-1, 7.2"
    };
    let clause_headers = if ctx.pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.2.5.26"
    } else {
        "ISO 14289-1, 7.5"
    };

    let mut top_kids = Vec::new();
    collect_semantic_child_elems(
        ctx.file,
        ctx.role_map,
        table_dict,
        ctx.pdf_ua,
        &mut top_kids,
        0,
    );

    let mut thead_count = 0usize;
    let mut tfoot_count = 0usize;
    let mut tbody_count = 0usize;
    let mut row_groups: Vec<Vec<(Option<ObjRef>, Dict)>> = Vec::new();
    let mut direct_rows: Vec<(Option<ObjRef>, Dict)> = Vec::new();

    for (kid_ref, kid_dict, role) in top_kids {
        match role.as_str() {
            "THead" | "TBody" | "TFoot" => {
                if !direct_rows.is_empty() {
                    row_groups.push(std::mem::take(&mut direct_rows));
                }
                match role.as_str() {
                    "THead" => thead_count += 1,
                    "TBody" => tbody_count += 1,
                    _ => tfoot_count += 1,
                }
                let mut group_kids = Vec::new();
                collect_semantic_child_elems(
                    ctx.file,
                    ctx.role_map,
                    &kid_dict,
                    ctx.pdf_ua,
                    &mut group_kids,
                    0,
                );
                let mut group_rows = Vec::new();
                for (r_ref, r_dict, r_role) in group_kids {
                    if r_role == "TR" {
                        group_rows.push((r_ref, r_dict));
                    }
                }
                if !group_rows.is_empty() {
                    row_groups.push(group_rows);
                }
            }
            "TR" => direct_rows.push((kid_ref, kid_dict)),
            _ => {}
        }
    }
    if !direct_rows.is_empty() {
        row_groups.push(direct_rows);
    }

    if thead_count > 1 {
        report.push(
            ctx.std_name,
            clause_grid,
            "Table element must contain at most one THead section",
            table_id,
        );
    }
    if tfoot_count > 1 {
        report.push(
            ctx.std_name,
            clause_grid,
            "Table element must contain at most one TFoot section",
            table_id,
        );
    }
    if (thead_count > 0 || tfoot_count > 0) && tbody_count == 0 {
        report.push(
            ctx.std_name,
            clause_grid,
            "Table element with THead or TFoot must also contain at least one TBody section",
            table_id,
        );
    }

    // 2D occupancy grid per row group + consistent column count across the entire table.
    struct ThCellInfo {
        cell_ref: Option<ObjRef>,
        cell_dict: Dict,
        global_row: usize,
        col: usize,
        row_span: usize,
        col_span: usize,
        has_headers_attr: bool,
    }
    let mut expected_cols: Option<usize> = None;
    let mut irregular = false;
    let mut th_cells: Vec<ThCellInfo> = Vec::new();
    let mut td_count = 0usize;
    let mut td_with_headers_count = 0usize;
    let mut referenced_header_ids: HashSet<Vec<u8>> = HashSet::new();
    let mut global_row_offset = 0usize;

    for group in &row_groups {
        let mut occupied: HashSet<(usize, usize)> = HashSet::new();
        let num_rows = group.len();
        for (row_idx, (_, tr_dict)) in group.iter().enumerate() {
            let mut cells = Vec::new();
            collect_semantic_child_elems(
                ctx.file,
                ctx.role_map,
                tr_dict,
                ctx.pdf_ua,
                &mut cells,
                0,
            );
            let mut col = 0usize;
            for (cell_ref, cell_dict, cell_role) in cells {
                if !matches!(cell_role.as_str(), "TH" | "TD") {
                    continue;
                }
                while occupied.contains(&(row_idx, col)) {
                    col += 1;
                }
                let cell_col = col;
                let col_span = find_struct_attribute(
                    ctx.file,
                    ctx.struct_root,
                    &cell_dict,
                    "Table",
                    "ColSpan",
                )
                .and_then(|o| o.as_int())
                .and_then(|v| usize::try_from(v).ok())
                .filter(|&v| v >= 1)
                .unwrap_or(1)
                .min(1_000);
                let row_span = find_struct_attribute(
                    ctx.file,
                    ctx.struct_root,
                    &cell_dict,
                    "Table",
                    "RowSpan",
                )
                .and_then(|o| o.as_int())
                .and_then(|v| usize::try_from(v).ok())
                .filter(|&v| v >= 1)
                .unwrap_or(1)
                .min(1_000);

                if row_idx + row_span > num_rows {
                    irregular = true;
                } else {
                    for dr in 0..row_span {
                        for dc in 0..col_span {
                            if !occupied.insert((row_idx + dr, col + dc)) {
                                irregular = true;
                            }
                        }
                    }
                }
                col += col_span;

                let mut cell_has_headers = false;
                if let Some(Object::Array(headers)) =
                    find_struct_attribute(ctx.file, ctx.struct_root, &cell_dict, "Table", "Headers")
                {
                    for h in headers.iter() {
                        if let Some(s) = ctx.file.resolve(h).as_string() {
                            referenced_header_ids.insert(s.as_bytes().to_vec());
                            cell_has_headers = true;
                        }
                    }
                }
                if cell_role == "TD" {
                    td_count += 1;
                    if cell_has_headers {
                        td_with_headers_count += 1;
                    }
                }
                if cell_role == "TH" {
                    th_cells.push(ThCellInfo {
                        cell_ref,
                        cell_dict,
                        global_row: global_row_offset + row_idx,
                        col: cell_col,
                        row_span,
                        col_span,
                        has_headers_attr: cell_has_headers,
                    });
                }
            }
            while occupied.contains(&(row_idx, col)) {
                col += 1;
            }
            match expected_cols {
                None => expected_cols = Some(col),
                Some(prev) if prev != col => irregular = true,
                Some(_) => {}
            }
        }
        global_row_offset += num_rows;
    }

    if irregular {
        report.push(
            ctx.std_name,
            clause_grid,
            "Table grid is irregular (rows have mismatched column counts or overlapping/out-of-bounds RowSpan/ColSpan)",
            table_id,
        );
    }

    // In a regular table where every TH lies unambiguously in the first row alone or in the first
    // column alone, or where every TD cell explicitly uses /Headers ID association, explicit
    // /Scope on TH cells is unnecessary (ISO 14289-1 7.5 / ISO 14289-2 8.2.5.26).
    let single_first_row_headers = !irregular
        && !th_cells.is_empty()
        && th_cells
            .iter()
            .all(|th| th.global_row == 0 && th.row_span == 1);
    let single_first_col_headers = !irregular
        && !th_cells.is_empty()
        && th_cells.iter().all(|th| th.col == 0 && th.col_span == 1);
    let all_tds_use_headers = !irregular && td_count > 0 && td_with_headers_count == td_count;
    let exempt_missing_scope =
        single_first_row_headers || single_first_col_headers || all_tds_use_headers;
    let table_uses_headers = !referenced_header_ids.is_empty();

    // Every TH cell must have a valid /Scope (/Row, /Column, /Both) when specified, and ambiguous
    // TH cells must specify /Scope or associate via /ID + /Headers.
    for th in &th_cells {
        let scope_obj =
            find_struct_attribute(ctx.file, ctx.struct_root, &th.cell_dict, "Table", "Scope");
        let valid_scope = matches!(
            &scope_obj,
            Some(Object::Name(n)) if matches!(n.as_bytes(), b"Row" | b"Column" | b"Both")
        );
        if valid_scope {
            continue;
        }
        if scope_obj.is_some() {
            report.push(
                ctx.std_name,
                clause_headers,
                "TH cell /Scope attribute must be /Row, /Column, or /Both",
                th.cell_ref,
            );
            break;
        }
        if exempt_missing_scope || th.has_headers_attr {
            continue;
        }
        let has_id = ctx.file.get(&th.cell_dict, "ID").as_string().is_some();
        let linked_by_headers = ctx
            .file
            .get(&th.cell_dict, "ID")
            .as_string()
            .is_some_and(|s| referenced_header_ids.contains(s.as_bytes()))
            || (table_uses_headers && has_id);
        if !linked_by_headers {
            report.push(
                ctx.std_name,
                clause_headers,
                "TH table header cell must specify a /Scope attribute (/Row, /Column, or /Both) or be referenced via /Headers",
                th.cell_ref,
            );
            break;
        }
    }
}

fn validate_list_numbering_ua2(
    ctx: &UaTreeCtx<'_>,
    list_dict: &Dict,
    list_id: Option<ObjRef>,
    report: &mut ConformanceReport,
) {
    let mut kids = Vec::new();
    collect_semantic_child_elems(ctx.file, ctx.role_map, list_dict, ctx.pdf_ua, &mut kids, 0);
    let mut has_lbl = false;
    for (_, kid_dict, role) in &kids {
        if role != "LI" {
            continue;
        }
        let mut li_kids = Vec::new();
        collect_semantic_child_elems(
            ctx.file,
            ctx.role_map,
            kid_dict,
            ctx.pdf_ua,
            &mut li_kids,
            0,
        );
        if li_kids.iter().any(|(_, _, r)| r == "Lbl") {
            has_lbl = true;
            break;
        }
    }
    if !has_lbl {
        return;
    }
    let list_num = find_struct_attribute(
        ctx.file,
        ctx.struct_root,
        list_dict,
        "List",
        "ListNumbering",
    );
    let valid = matches!(list_num, Some(Object::Name(n)) if n.as_bytes() != b"None");
    if !valid {
        report.push(
            ctx.std_name,
            "ISO 14289-2, 8.2.5.25",
            "labeled List (<L> containing <Lbl>) must specify a non-None /O /List /ListNumbering attribute in PDF/UA-2",
            list_id,
        );
    }
}

fn link_annot_target_signature(file: &File, annot: &Dict) -> Option<String> {
    let dest = file.get(annot, "Dest");
    if !dest.is_null() {
        return Some(format!("Dest:{dest:?}"));
    }
    if let Some(act) = file.get(annot, "A").as_dict() {
        let s = file
            .get(act, "S")
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();
        if s == "URI" {
            return file
                .get(act, "URI")
                .as_string()
                .map(|u| format!("URI:{}", u.to_text()));
        }
        if s == "GoTo" {
            let sd = file.get(act, "SD");
            let d = file.get(act, "D");
            return Some(format!("GoTo:{sd:?}:{d:?}"));
        }
        if !s.is_empty() {
            return Some(format!("Action:{s}:{act:?}"));
        }
    }
    None
}

fn validate_link_group_targets_ua2(
    file: &File,
    link_dict: &Dict,
    link_id: Option<ObjRef>,
    std_name: &'static str,
    report: &mut ConformanceReport,
) {
    let mut stack: Vec<Object> = Vec::new();
    if let Some(k) = link_dict.get("K") {
        stack.push(k.clone());
    }
    let mut visited: HashSet<u32> = HashSet::new();
    let mut first_target: Option<String> = None;
    let mut steps = 0usize;
    while let Some(item) = stack.pop() {
        steps += 1;
        if steps > 256 {
            break;
        }
        if let Some(r) = item.as_reference()
            && !visited.insert(r.number)
        {
            continue;
        }
        match file.resolve(&item) {
            Object::Array(arr) => {
                for el in arr.iter() {
                    stack.push(el.clone());
                }
            }
            Object::Dict(d) => {
                if d.is_type("OBJR") || (!d.contains_key("S") && d.contains_key("Obj")) {
                    if let Some(obj_val) = d.get("Obj")
                        && let Some(ad) = file.resolve(obj_val).as_dict()
                        && file
                            .get(ad, "Subtype")
                            .as_name()
                            .is_some_and(|n| *n == "Link")
                        && let Some(sig) = link_annot_target_signature(file, ad)
                    {
                        if let Some(prev) = &first_target {
                            if *prev != sig {
                                report.push(
                                    std_name,
                                    "ISO 14289-2, 8.2.5.20",
                                    "multiple Link annotations inside one <Link>/<Reference> element must target the same destination",
                                    link_id,
                                );
                                return;
                            }
                        } else {
                            first_target = Some(sig);
                        }
                    }
                } else if let Some(k) = d.get("K") {
                    stack.push(k.clone());
                }
            }
            _ => {}
        }
    }
}

struct SubtreeAltInfo {
    has_descendant_alt: bool,
    has_mathml_or_af: bool,
    mcids: Vec<(Option<u32>, i64)>,
}

fn collect_subtree_alt_and_mcids(
    file: &File,
    role_map: Option<&Dict>,
    elem_dict: &Dict,
    inherited_pg: Option<u32>,
) -> SubtreeAltInfo {
    let is_mathml_ns = |d: &Dict| {
        let direct = file.get(d, "NS").as_dict().is_some_and(|ns| {
            file.get(ns, "NS")
                .as_string()
                .is_some_and(|s| s.to_text().trim_end_matches('/') == NS_MATHML)
        });
        if direct {
            return true;
        }
        file.get(d, "S").as_name().is_some_and(|s_name| {
            matches!(
                resolve_role_ua2(file, role_map, d, s_name.to_text().as_ref()),
                Ua2RoleResolution::Standard { ref ns, .. } if ns == NS_MATHML
            )
        })
    };
    let mut info = SubtreeAltInfo {
        has_descendant_alt: false,
        has_mathml_or_af: !file.get(elem_dict, "AF").is_null() || is_mathml_ns(elem_dict),
        mcids: Vec::new(),
    };
    let elem_pg = elem_dict
        .get("Pg")
        .and_then(Object::as_reference)
        .map(|r| r.number)
        .or(inherited_pg);
    let Some(k) = elem_dict.get("K") else {
        return info;
    };
    let mut stack: Vec<(Object, Option<u32>)> = vec![(k.clone(), elem_pg)];
    let mut visited: HashSet<u32> = HashSet::new();
    let mut steps = 0usize;
    while let Some((item, pg)) = stack.pop() {
        steps += 1;
        if steps > 512 {
            break;
        }
        if let Some(r) = item.as_reference()
            && !visited.insert(r.number)
        {
            continue;
        }
        match file.resolve(&item) {
            Object::Int(mcid) => info.mcids.push((pg, mcid)),
            Object::Array(arr) => {
                for child in arr.iter().rev() {
                    stack.push((child.clone(), pg));
                }
            }
            Object::Dict(d) => {
                if d.is_type("MCR") || (!d.contains_key("S") && d.contains_key("MCID")) {
                    if let Some(mcid) = file.get(&d, "MCID").as_int() {
                        let mcr_pg = d
                            .get("Pg")
                            .and_then(Object::as_reference)
                            .map(|r| r.number)
                            .or(pg);
                        info.mcids.push((mcr_pg, mcid));
                    }
                    continue;
                }
                if d.is_type("OBJR") || (!d.contains_key("S") && d.contains_key("Obj")) {
                    continue;
                }
                if !file.get(&d, "AF").is_null() || is_mathml_ns(&d) {
                    info.has_mathml_or_af = true;
                }
                if file
                    .get(&d, "Alt")
                    .as_string()
                    .is_some_and(|s| !s.to_text().is_empty())
                    || file.get(&d, "ActualText").as_string().is_some()
                {
                    info.has_descendant_alt = true;
                }
                let child_pg = d
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .map(|r| r.number)
                    .or(pg);
                if let Some(ck) = d.get("K") {
                    stack.push((ck.clone(), child_pg));
                }
            }
            _ => {}
        }
    }
    info
}

fn inspect_structure_tree(
    file: &File,
    struct_root: &Dict,
    pdf_ua: PdfUaLevel,
    has_catalog_lang: bool,
    std_name: &'static str,
    report: &mut ConformanceReport,
) -> StructTreeFindings {
    let mut findings = StructTreeFindings::default();
    let role_map_obj = file.get(struct_root, "RoleMap");
    let role_map = role_map_obj.as_dict();
    let rolemap_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.2.4"
    } else {
        "ISO 14289-1, 7.1"
    };

    // Validate /RoleMap for circular mappings and remapping standard PDF 1.7 structure types.
    if let Some(map) = role_map {
        let mut reported_cycle = false;
        let mut reported_std_remap = false;
        for (key, val) in map.iter() {
            let start = key.to_text().into_owned();
            let target = file
                .resolve(val)
                .as_name()
                .map(|n| n.to_text().into_owned());
            if !reported_std_remap
                && is_standard_pdf17_role(&start)
                && target.as_deref().is_some_and(|t| t != start)
            {
                report.push(
                    std_name,
                    rolemap_clause,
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
                            rolemap_clause,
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

    // In PDF/UA-2, also validate `/Namespaces` `/RoleMapNS` entries (ISO 14289-2, 8.2.4).
    if pdf_ua == PdfUaLevel::Ua2
        && let Object::Array(namespaces) = file.get(struct_root, "Namespaces")
    {
        let mut reported_ns_remap = false;
        for ns_item in namespaces.iter() {
            let ns_ref = ns_item.as_reference();
            let ns_resolved = file.resolve(ns_item);
            let Some(ns_dict) = ns_resolved.as_dict() else {
                continue;
            };
            let ns_uri = file.get(ns_dict, "NS").as_string().map(PdfString::to_text);
            let rm_ns_obj = file.get(ns_dict, "RoleMapNS");
            let Some(rm_ns) = rm_ns_obj.as_dict() else {
                continue;
            };
            let is_std_ns = matches!(ns_uri.as_deref(), Some(NS_PDF17_SSN | NS_PDF20_SSN));
            for (k, v) in rm_ns.iter() {
                let key_name = k.to_text();
                let maps_to_same = match file.resolve(v) {
                    Object::Name(tn) => tn.to_text().as_ref() == key_name.as_ref(),
                    Object::Array(arr) => {
                        let same_name = arr.first().is_some_and(|o| {
                            file.resolve(o)
                                .as_name()
                                .is_some_and(|tn| tn.to_text().as_ref() == key_name.as_ref())
                        });
                        let same_ns = arr.get(1).is_some_and(|o| {
                            file.resolve(o)
                                .as_dict()
                                .and_then(|d| file.get(d, "NS").as_string().map(PdfString::to_text))
                                == ns_uri
                        });
                        same_name && same_ns
                    }
                    _ => false,
                };
                if is_std_ns && !maps_to_same && !reported_ns_remap {
                    let is_std_key = if ns_uri.as_deref() == Some(NS_PDF20_SSN) {
                        is_standard_pdf20_role(key_name.as_ref())
                    } else {
                        is_standard_pdf17_role(key_name.as_ref())
                    };
                    if is_std_key {
                        report.push(
                            std_name,
                            "ISO 14289-2, 8.2.4",
                            format!(
                                "/RoleMapNS in standard namespace must not remap standard type /{key_name}"
                            ),
                            ns_ref,
                        );
                        reported_ns_remap = true;
                    }
                }
            }
        }
    }

    let Some(k) = struct_root.get("K") else {
        report.push(
            std_name,
            if pdf_ua == PdfUaLevel::Ua2 {
                "ISO 14289-2, 8.2.1"
            } else {
                "ISO 14289-1, 7.1"
            },
            "/StructTreeRoot has no child elements (/K)",
            None,
        );
        return findings;
    };

    // ISO 14289-2, 8.2.5.2 (test 2): root `Document` element under `/StructTreeRoot /K` must
    // belong to the PDF 2.0 standard structure namespace (`http://iso.org/pdf2/ssn`).
    if pdf_ua == PdfUaLevel::Ua2 {
        let top_items: Vec<Object> = match file.resolve(k) {
            Object::Array(arr) => arr.iter().cloned().collect(),
            _ => vec![k.clone()],
        };
        let mut reported_root_ns = false;
        for top in &top_items {
            let top_ref = top.as_reference();
            let top_resolved = file.resolve(top);
            let Some(top_dict) = top_resolved.as_dict() else {
                continue;
            };
            let s_obj = file.get(top_dict, "S");
            let Some(s_name) = s_obj.as_name() else {
                continue;
            };
            if let Ua2RoleResolution::Standard { role, ns } =
                resolve_role_ua2(file, role_map, top_dict, &s_name.to_text())
                && role == "Document"
                && ns != NS_PDF20_SSN
                && !reported_root_ns
            {
                report.push(
                    std_name,
                    "ISO 14289-2, 8.2.5.2",
                    format!(
                        "PDF/UA-2 root Document structure element must belong to PDF 2.0 namespace ({NS_PDF20_SSN}), found '{ns}'"
                    ),
                    top_ref,
                );
                reported_root_ns = true;
            }
        }
    }

    let ctx = UaTreeCtx {
        file,
        struct_root,
        role_map,
        pdf_ua,
        std_name,
    };

    let init_state = StructWalkState {
        inherited_lang: has_catalog_lang,
        parent_node_id: 0,
        ..StructWalkState::default()
    };
    let mut stack: Vec<(Object, StructWalkState, Option<String>)> =
        vec![(k.clone(), init_state, None)];
    let mut visited = HashSet::new();
    let mut last_heading: Option<u8> = None;
    let mut saw_unnumbered_h = false;
    let mut saw_numbered_h = false;
    let mut h_count_by_parent: HashMap<usize, usize> = HashMap::new();
    let mut seen_note_ids: HashSet<Vec<u8>> = HashSet::new();
    let mut reported_mixed_headings = false;
    let mut reported_multiple_h = false;
    let mut reported_ua2_unnumbered_h = false;
    let mut reported_unmapped_role = false;
    let mut reported_role_cycle = false;
    let mut reported_bad_lang = false;
    let mut reported_bad_containment = false;
    let mut reported_missing_attr_lang = false;
    let mut next_node_id = 1usize;
    let mut steps = 0usize;

    while let Some((item, state, parent_role)) = stack.pop() {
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
            Object::Int(mcid) => {
                findings.referenced_mcids.insert((state.inherited_pg, mcid));
                if pdf_ua == PdfUaLevel::Ua2
                    && parent_role.as_deref() == Some("Document")
                    && !state.in_artifact
                    && !reported_bad_containment
                {
                    report.push(
                        std_name,
                        "ISO 14289-2, 8.2.5.2",
                        "PDF/UA-2 content item must not appear directly under <Document> without an enclosing block element",
                        id,
                    );
                    reported_bad_containment = true;
                }
                if state.in_artifact {
                    findings.artifact_mcids.insert((state.inherited_pg, mcid));
                }
                if state.inherited_pg.is_none() {
                    findings.has_unpaged_mcids = true;
                }
                if !state.inherited_lang {
                    findings
                        .mcids_without_lang
                        .insert((state.inherited_pg, mcid));
                }
            }
            Object::Array(kids) => {
                for kid in kids.iter().rev() {
                    stack.push((kid.clone(), state, parent_role.clone()));
                }
            }
            Object::Dict(dict) => {
                // Marked-content reference dictionary (/Type /MCR; /Type is optional per ISO 32000).
                if dict.is_type("MCR") || (!dict.contains_key("S") && dict.contains_key("MCID")) {
                    if let Some(mcid) = file.get(&dict, "MCID").as_int() {
                        let mcr_pg = dict
                            .get("Pg")
                            .and_then(Object::as_reference)
                            .map(|r| r.number)
                            .or(state.inherited_pg);
                        findings.referenced_mcids.insert((mcr_pg, mcid));
                        if state.in_artifact {
                            findings.artifact_mcids.insert((mcr_pg, mcid));
                        }
                        if mcr_pg.is_none() {
                            findings.has_unpaged_mcids = true;
                        }
                        if !state.inherited_lang {
                            findings.mcids_without_lang.insert((mcr_pg, mcid));
                        }
                    }
                    continue;
                }
                // OBJR referencing an annotation in the structure tree (/Type is optional).
                if dict.is_type("OBJR") || (!dict.contains_key("S") && dict.contains_key("Obj")) {
                    if let Some(obj_ref) = dict.get("Obj").and_then(Object::as_reference) {
                        findings.referenced_annots.insert(obj_ref.number);
                        if state.in_link_alt {
                            findings.link_alt_annots.insert(obj_ref.number);
                        }
                        let entry = findings.annot_context.entry(obj_ref.number).or_default();
                        entry.in_link |= state.in_link;
                        entry.in_reference |= state.in_reference;
                        entry.in_form |= state.in_form;
                        entry.in_annot |= state.in_annot;
                        entry.in_non_artifact |= !state.in_artifact;
                        entry.has_alt |= state.ancestor_alt;
                        entry.has_lang |= state.inherited_lang;
                    }
                    continue;
                }

                let this_node_id = next_node_id;
                next_node_id += 1;

                let mut own_lang = false;
                if let Some(lang_s) = file.get(&dict, "Lang").as_string() {
                    let trimmed = lang_s.to_text();
                    let trimmed = trimmed.trim();
                    if !trimmed.is_empty() {
                        findings.has_lang = true;
                        own_lang = true;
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

                let effective_lang = state.inherited_lang || own_lang;
                let elem_pg = dict
                    .get("Pg")
                    .and_then(Object::as_reference)
                    .map(|r| r.number)
                    .or(state.inherited_pg);

                let has_own_alt = file
                    .get(&dict, "Alt")
                    .as_string()
                    .is_some_and(|s| !s.to_text().is_empty());
                let has_own_actual_present = file.get(&dict, "ActualText").as_string().is_some();
                if has_own_actual_present {
                    findings.has_any_actual_text = true;
                }
                let has_own_actual_nonempty = file
                    .get(&dict, "ActualText")
                    .as_string()
                    .is_some_and(|s| !s.to_text().is_empty());
                let has_own_expansion = file
                    .get(&dict, "E")
                    .as_string()
                    .is_some_and(|s| !s.to_text().trim().is_empty());
                let own_alt = has_own_alt || has_own_actual_present;
                let effective_alt = state.ancestor_alt || own_alt;

                if pdf_ua == PdfUaLevel::Ua1
                    && !effective_lang
                    && !reported_missing_attr_lang
                    && (has_own_alt || has_own_actual_nonempty || has_own_expansion)
                {
                    report.push(
                        std_name,
                        "ISO 14289-1, 7.2",
                        "natural language for structure element /Alt, /ActualText, or /E cannot be determined (missing /Lang)",
                        id,
                    );
                    reported_missing_attr_lang = true;
                }

                let mut next_state = StructWalkState {
                    ancestor_alt: effective_alt,
                    inherited_lang: effective_lang,
                    inherited_pg: elem_pg,
                    parent_node_id: this_node_id,
                    ..state
                };
                let mut next_parent_role = parent_role.clone();

                if let Some(s_name) = file.get(&dict, "S").as_name() {
                    let raw_name = s_name.to_text();
                    let resolved_name = match pdf_ua {
                        PdfUaLevel::Ua1 => {
                            let rn = resolve_role_name(file, role_map, raw_name.as_ref(), pdf_ua);
                            if rn.as_deref().is_none_or(|n| !is_standard_pdf17_role(n))
                                && !reported_unmapped_role
                            {
                                report.push(
                                    std_name,
                                    "ISO 14289-1, 7.1",
                                    format!(
                                        "custom structure element type /{raw_name} is not mapped to a standard structure type in /RoleMap"
                                    ),
                                    id,
                                );
                                reported_unmapped_role = true;
                            }
                            rn
                        }
                        PdfUaLevel::Ua2 => {
                            match resolve_role_ua2(file, role_map, &dict, raw_name.as_ref()) {
                                Ua2RoleResolution::Standard { role, .. } => Some(role),
                                Ua2RoleResolution::Cycle => {
                                    if !reported_role_cycle {
                                        report.push(
                                            std_name,
                                            "ISO 14289-2, 8.2.4",
                                            format!(
                                                "structure element type /{raw_name} has a circular role mapping"
                                            ),
                                            id,
                                        );
                                        reported_role_cycle = true;
                                    }
                                    None
                                }
                                Ua2RoleResolution::Unmapped => {
                                    if !reported_unmapped_role {
                                        report.push(
                                            std_name,
                                            "ISO 14289-2, 8.2.4",
                                            format!(
                                                "custom structure element type /{raw_name} is not mapped to a standard structure type in /RoleMap or /RoleMapNS"
                                            ),
                                            id,
                                        );
                                        reported_unmapped_role = true;
                                    }
                                    None
                                }
                            }
                        }
                    };
                    let role = resolved_name
                        .as_deref()
                        .and_then(StructureRole::from_name)
                        .or_else(|| resolve_role(file, role_map, raw_name.as_ref()));

                    // Validate strict Table, List, TOC, Ruby, Warichu containment hierarchy,
                    // skipping transparent `NonStruct` and `Private` wrappers.
                    // Note: nested `L` directly inside `L` IS valid under PDF/UA-1 (7.2-t17-pass-g).
                    if !reported_bad_containment
                        && let Some(std_role) = resolved_name.as_deref()
                        && !matches!(std_role, "NonStruct" | "Private")
                    {
                        let bad_child_parent = match std_role {
                            "TH" | "TD" => parent_role.as_deref() != Some("TR"),
                            "TR" => !matches!(
                                parent_role.as_deref(),
                                Some("Table" | "THead" | "TBody" | "TFoot")
                            ),
                            "THead" | "TBody" | "TFoot" => parent_role.as_deref() != Some("Table"),
                            "LI" => parent_role.as_deref() != Some("L"),
                            "LBody" => parent_role.as_deref() != Some("LI"),
                            "TOCI" if pdf_ua == PdfUaLevel::Ua1 => {
                                parent_role.as_deref() != Some("TOC")
                            }
                            "RB" | "RT" | "RP" if pdf_ua == PdfUaLevel::Ua1 => {
                                parent_role.as_deref() != Some("Ruby")
                            }
                            "WT" | "WP" if pdf_ua == PdfUaLevel::Ua1 => {
                                parent_role.as_deref() != Some("Warichu")
                            }
                            _ => false,
                        };
                        let bad_parent_child = if pdf_ua == PdfUaLevel::Ua1 {
                            match parent_role.as_deref() {
                                Some("Table") => !matches!(
                                    std_role,
                                    "TR" | "THead" | "TBody" | "TFoot" | "Caption"
                                ),
                                Some("THead" | "TBody" | "TFoot") => std_role != "TR",
                                Some("TR") => !matches!(std_role, "TH" | "TD"),
                                Some("L") => !matches!(std_role, "L" | "LI" | "Caption"),
                                Some("LI") => !matches!(std_role, "Lbl" | "LBody"),
                                Some("TOC") => !matches!(std_role, "TOCI" | "TOC" | "Caption"),
                                Some("Ruby") => !matches!(std_role, "RB" | "RT" | "RP"),
                                Some("Warichu") => !matches!(std_role, "WT" | "WP"),
                                _ => false,
                            }
                        } else {
                            // ISO 32005 Table 5 (PDF/UA-2): paragraph and heading elements cannot
                            // contain block-level grouping, paragraph, heading, table, or list
                            // elements directly.
                            matches!(
                                parent_role.as_deref(),
                                Some("P" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6")
                            ) && matches!(
                                std_role,
                                "P" | "H1"
                                    | "H2"
                                    | "H3"
                                    | "H4"
                                    | "H5"
                                    | "H6"
                                    | "Div"
                                    | "Sect"
                                    | "Part"
                                    | "Art"
                                    | "Table"
                                    | "L"
                            )
                        };
                        if bad_child_parent || bad_parent_child {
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

                    if let Some(std_role) = resolved_name.as_deref() {
                        if !matches!(std_role, "NonStruct" | "Private") {
                            next_parent_role = Some(std_role.to_owned());
                        } else {
                            next_state.parent_node_id = state.parent_node_id;
                        }
                        match std_role {
                            "Link" => {
                                next_state.in_link = true;
                                if effective_alt {
                                    next_state.in_link_alt = true;
                                }
                                if pdf_ua == PdfUaLevel::Ua2 {
                                    validate_link_group_targets_ua2(
                                        file, &dict, id, std_name, report,
                                    );
                                }
                            }
                            "Reference" => {
                                next_state.in_reference = true;
                                if pdf_ua == PdfUaLevel::Ua2 {
                                    validate_link_group_targets_ua2(
                                        file, &dict, id, std_name, report,
                                    );
                                }
                            }
                            "Form" => next_state.in_form = true,
                            "Annot" => next_state.in_annot = true,
                            "Artifact" => next_state.in_artifact = true,
                            "Table" => validate_table_element(&ctx, &dict, id, report),
                            "L" if pdf_ua == PdfUaLevel::Ua2 => {
                                validate_list_numbering_ua2(&ctx, &dict, id, report);
                            }
                            "Note" if pdf_ua == PdfUaLevel::Ua1 => {
                                match file.get(&dict, "ID").as_string() {
                                    Some(id_s) if !id_s.as_bytes().is_empty() => {
                                        if !seen_note_ids.insert(id_s.as_bytes().to_vec()) {
                                            report.push(
                                                std_name,
                                                "ISO 14289-1, 7.9",
                                                "Note structure element /ID must be unique across the document",
                                                id,
                                            );
                                        }
                                    }
                                    _ => {
                                        report.push(
                                            std_name,
                                            "ISO 14289-1, 7.9",
                                            "Note structure element must specify a non-empty /ID",
                                            id,
                                        );
                                    }
                                }
                            }
                            _ => {}
                        }
                    }

                    if role == Some(StructureRole::Link) {
                        next_state.in_link = true;
                        if effective_alt {
                            next_state.in_link_alt = true;
                        }
                    }

                    // Figure (ISO 14289-1, 7.3; ISO 14289-2, 8.2.5.28) and Formula (ISO 14289-1,
                    // 7.7; ISO 14289-2, 8.2.5.29) description checks, deferring marked-content
                    // /Alt or /ActualText verification until after page content scanning.
                    if role == Some(StructureRole::Figure)
                        && !effective_alt
                        && !(pdf_ua == PdfUaLevel::Ua2 && next_state.in_artifact)
                    {
                        let sub = collect_subtree_alt_and_mcids(file, role_map, &dict, elem_pg);
                        if !sub.has_descendant_alt {
                            findings.pending_alt_checks.push(PendingAltCheck {
                                is_formula: false,
                                id,
                                mcids: sub.mcids,
                            });
                        }
                    }
                    if role == Some(StructureRole::Formula)
                        && !effective_alt
                        && !(pdf_ua == PdfUaLevel::Ua2 && next_state.in_artifact)
                    {
                        let sub = collect_subtree_alt_and_mcids(file, role_map, &dict, elem_pg);
                        let satisfied = sub.has_descendant_alt
                            || (pdf_ua == PdfUaLevel::Ua2 && sub.has_mathml_or_af);
                        if !satisfied {
                            findings.pending_alt_checks.push(PendingAltCheck {
                                is_formula: true,
                                id,
                                mcids: sub.mcids,
                            });
                        }
                    }

                    // Headings: UA-1 7.4.2 (numbered skips), UA-1 7.4.4 (H multiplicity and no
                    // mixing H with H1..H6), and UA-2 8.2.5.12 (no unnumbered H).
                    if role == Some(StructureRole::Heading) {
                        saw_unnumbered_h = true;
                        if pdf_ua == PdfUaLevel::Ua2 {
                            if !reported_ua2_unnumbered_h {
                                report.push(
                                    std_name,
                                    "ISO 14289-2, 8.2.5.12",
                                    "unnumbered <H> heading is forbidden in PDF/UA-2; use numbered <H1>..<Hn>",
                                    id,
                                );
                                reported_ua2_unnumbered_h = true;
                            }
                        } else {
                            let h_count =
                                h_count_by_parent.entry(state.parent_node_id).or_insert(0);
                            *h_count += 1;
                            if *h_count > 1 && !reported_multiple_h {
                                report.push(
                                    std_name,
                                    "ISO 14289-1, 7.4.4",
                                    "parent structure element must contain at most one unnumbered <H> heading",
                                    id,
                                );
                                reported_multiple_h = true;
                            }
                        }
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
                            "ISO 14289-1, 7.4.4",
                            "PDF/UA-1 forbids mixing unnumbered <H> with numbered <H1>..<H6> headings",
                            id,
                        );
                        reported_mixed_headings = true;
                    }
                }
                if let Some(kids) = dict.get("K") {
                    stack.push((kids.clone(), next_state, next_parent_role));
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

#[derive(Default)]
struct PageUaIssues {
    untagged_real_content: bool,
    invalid_mc_lang: Option<String>,
    nested_artifact_or_mcid: bool,
    orphan_mcid_real_content: bool,
    text_missing_lang: bool,
}

#[derive(Clone, Copy)]
struct UaMarkFrame {
    is_artifact: bool,
    mcid: Option<i64>,
    has_lang: bool,
    has_alt: bool,
}

/// Scans a page's content streams (and Form `XObject`s invoked outside an active tag/artifact) for
/// `PDF/UA` marked-content issues: untagged real content, nested `/Artifact` and `/MCID`, orphan
/// `/MCID` values not referenced by `/StructTreeRoot`, malformed BCP 47 `/Lang` properties, text
/// painted without a determinable natural language, marked-content `/Alt`/`/ActualText`, and
/// tagged Form `XObject` reuse.
#[expect(
    clippy::too_many_arguments,
    reason = "page PDF/UA scan threads file, page dict/id/resources, structure flags, level, findings, and shared scan state"
)]
fn inspect_page_ua_content(
    file: &File,
    page: &Dict,
    page_id: Option<ObjRef>,
    page_res: Option<&Dict>,
    has_struct_tree: bool,
    has_catalog_lang: bool,
    pdf_ua: PdfUaLevel,
    struct_info: &StructTreeFindings,
    page_scan: &mut UaPageScanState,
) -> PageUaIssues {
    let mut issues = PageUaIssues::default();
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
        return issues;
    }
    let mut combined = Vec::new();
    for (idx, stream) in streams.iter().enumerate() {
        if idx > 0 {
            combined.push(b'\n');
        }
        combined.extend_from_slice(&file.stream_bytes(stream).data);
    }
    let mut visited_forms = HashSet::new();
    let mut stream_has_mcid = false;
    inspect_stream_ua_content(
        file,
        &combined,
        page_id,
        page_res,
        has_struct_tree,
        has_catalog_lang,
        pdf_ua,
        struct_info,
        page_scan,
        &mut visited_forms,
        0,
        0,
        0,
        0,
        None,
        &mut stream_has_mcid,
        &mut issues,
        0,
    );
    issues
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive PDF/UA content scan threads file, stream bytes, page/resources, level, structure info, shared scan state, inherited mark state, issues, and depth"
)]
fn inspect_stream_ua_content(
    file: &File,
    bytes: &[u8],
    page_id: Option<ObjRef>,
    res: Option<&Dict>,
    has_struct_tree: bool,
    has_catalog_lang: bool,
    pdf_ua: PdfUaLevel,
    struct_info: &StructTreeFindings,
    page_scan: &mut UaPageScanState,
    visited_forms: &mut HashSet<u32>,
    init_artifact_depth: usize,
    init_mcid_depth: usize,
    init_lang_depth: usize,
    init_alt_depth: usize,
    init_active_mcid: Option<i64>,
    stream_has_mcid: &mut bool,
    issues: &mut PageUaIssues,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    let props_obj = res.map(|d| file.get(d, "Properties"));
    let props_dict = props_obj.as_ref().and_then(Object::as_dict);
    let xobj_obj = res.map(|d| file.get(d, "XObject"));
    let xobj_dict = xobj_obj.as_ref().and_then(Object::as_dict);

    let mut mark_stack: Vec<UaMarkFrame> = Vec::new();
    let mut artifact_depth = init_artifact_depth;
    let mut mcid_depth = init_mcid_depth;
    let mut lang_depth = init_lang_depth;
    let mut alt_depth = init_alt_depth;
    let mut active_mcid = init_active_mcid;
    let page_num = page_id.map(|r| r.number);
    let can_check_orphan = has_struct_tree
        && depth == 0
        && !struct_info.has_unpaged_mcids
        && !struct_info.referenced_mcids.is_empty()
        && page_num.is_some();

    let note_paint = |issues: &mut PageUaIssues,
                      artifact_depth: usize,
                      mcid_depth: usize,
                      active_mcid: Option<i64>,
                      is_text: bool,
                      lang_depth: usize| {
        if artifact_depth == 0 && mcid_depth == 0 {
            issues.untagged_real_content = true;
            return;
        }
        if artifact_depth == 0
            && mcid_depth > 0
            && let Some(cur_mcid) = active_mcid
        {
            if can_check_orphan && !struct_info.referenced_mcids.contains(&(page_num, cur_mcid)) {
                issues.orphan_mcid_real_content = true;
            }
            if is_text && !has_catalog_lang && lang_depth == 0 {
                let missing = struct_info
                    .mcids_without_lang
                    .contains(&(page_num, cur_mcid))
                    || struct_info.mcids_without_lang.contains(&(None, cur_mcid));
                if missing {
                    issues.text_missing_lang = true;
                }
            }
        }
    };

    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::BeginMarked { tag, properties } => {
                let is_artifact_tag = tag.as_bytes() == b"Artifact";
                let resolved_prop = match properties {
                    Some(Properties::Inline(d)) => Some(Dict::clone(&d)),
                    Some(Properties::Named(name)) => props_dict
                        .and_then(|pd| pd.get_bytes(name.as_bytes()))
                        .and_then(|o| file.resolve(o).as_dict().cloned()),
                    None => None,
                };
                let mcid = resolved_prop
                    .as_ref()
                    .and_then(|d| file.get(d, "MCID").as_int());
                if mcid.is_some() {
                    *stream_has_mcid = true;
                }
                // Record marked-content `/Alt` or `/ActualText` for Figure/Formula validation.
                let has_mc_alt = resolved_prop.as_ref().is_some_and(|d| {
                    file.get(d, "Alt")
                        .as_string()
                        .is_some_and(|s| !s.to_text().is_empty())
                        || file.get(d, "ActualText").as_string().is_some()
                });
                if (has_mc_alt || alt_depth > 0)
                    && let Some(m) = mcid.or(active_mcid)
                {
                    page_scan.mcids_with_alt.insert((page_num, m));
                    page_scan.mcids_with_alt.insert((None, m));
                }
                let mut has_lang = false;
                if let Some(d) = resolved_prop.as_ref()
                    && let Some(lang) = file.get(d, "Lang").as_string()
                {
                    let text = lang.to_text();
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        has_lang = true;
                        if issues.invalid_mc_lang.is_none() && !is_valid_bcp47_lang(trimmed) {
                            issues.invalid_mc_lang = Some(trimmed.to_owned());
                        }
                    }
                }
                // In PDF 2.0 / PDF/UA-2, `<Artifact>` can be a structure element with an `/MCID`.
                let is_ua2_struct_artifact = pdf_ua == PdfUaLevel::Ua2
                    && is_artifact_tag
                    && mcid.is_some_and(|m| {
                        struct_info.artifact_mcids.contains(&(page_num, m))
                            || struct_info.artifact_mcids.contains(&(None, m))
                    });
                let is_artifact = is_artifact_tag && !is_ua2_struct_artifact;
                if (is_artifact && mcid_depth > 0)
                    || (mcid.is_some() && artifact_depth > 0)
                    || (is_artifact && mcid.is_some())
                {
                    issues.nested_artifact_or_mcid = true;
                }
                mark_stack.push(UaMarkFrame {
                    is_artifact,
                    mcid,
                    has_lang,
                    has_alt: has_mc_alt,
                });
                if is_artifact {
                    artifact_depth += 1;
                }
                if let Some(m) = mcid {
                    mcid_depth += 1;
                    active_mcid = Some(m);
                }
                if has_lang {
                    lang_depth += 1;
                }
                if has_mc_alt {
                    alt_depth += 1;
                }
            }
            Operation::EndMarked => {
                if let Some(frame) = mark_stack.pop() {
                    if frame.is_artifact {
                        artifact_depth = artifact_depth.saturating_sub(1);
                    }
                    if frame.mcid.is_some() {
                        mcid_depth = mcid_depth.saturating_sub(1);
                        active_mcid = mark_stack
                            .iter()
                            .rev()
                            .find_map(|f| f.mcid)
                            .or(init_active_mcid);
                    }
                    if frame.has_lang {
                        lang_depth = lang_depth.saturating_sub(1);
                    }
                    if frame.has_alt {
                        alt_depth = alt_depth.saturating_sub(1);
                    }
                }
            }
            Operation::PaintPath(painting) if painting != PathPainting::Discard => {
                note_paint(
                    issues,
                    artifact_depth,
                    mcid_depth,
                    active_mcid,
                    false,
                    lang_depth,
                );
            }
            Operation::ShowText(s)
            | Operation::NextLineShow(s)
            | Operation::NextLineShowSpaced { text: s, .. } => {
                if !s.as_bytes().is_empty() {
                    note_paint(
                        issues,
                        artifact_depth,
                        mcid_depth,
                        active_mcid,
                        true,
                        lang_depth,
                    );
                }
            }
            Operation::ShowAdjusted(items) => {
                let has_bytes = items.iter().any(|item| match item {
                    TextItem::Text(s) => !s.as_bytes().is_empty(),
                    TextItem::Adjust(_) => false,
                });
                if has_bytes {
                    note_paint(
                        issues,
                        artifact_depth,
                        mcid_depth,
                        active_mcid,
                        true,
                        lang_depth,
                    );
                }
            }
            Operation::InlineImage(_) | Operation::Shading(_) => {
                note_paint(
                    issues,
                    artifact_depth,
                    mcid_depth,
                    active_mcid,
                    false,
                    lang_depth,
                );
            }
            Operation::XObject(name) => {
                if let Some(xval) = xobj_dict.and_then(|xd| xd.get_bytes(name.as_bytes()))
                    && let Object::Stream(stream) = file.resolve(xval)
                {
                    match file.get(&stream.dict, "Subtype").as_name() {
                        Some(sub) if *sub == "Image" => {
                            if let Some(m) = active_mcid
                                && !file.get(&stream.dict, "AF").is_null()
                            {
                                page_scan.mcids_with_af.insert((page_num, m));
                                page_scan.mcids_with_af.insert((None, m));
                            }
                            note_paint(
                                issues,
                                artifact_depth,
                                mcid_depth,
                                active_mcid,
                                false,
                                lang_depth,
                            );
                        }
                        Some(sub) if *sub == "Form" => {
                            if let Some(m) = active_mcid
                                && !file.get(&stream.dict, "AF").is_null()
                            {
                                page_scan.mcids_with_af.insert((page_num, m));
                                page_scan.mcids_with_af.insert((None, m));
                            }
                            if let Some(fid) = xval.as_reference() {
                                *page_scan.form_invocations.entry(fid.number).or_insert(0) += 1;
                                if stream.dict.contains_key("StructParents") {
                                    page_scan.tagged_forms.insert(fid.number);
                                }
                            }
                            let proceed = xval
                                .as_reference()
                                .is_none_or(|id| visited_forms.insert(id.number));
                            if proceed {
                                let form_res =
                                    file.get(&stream.dict, "Resources").as_dict().cloned();
                                let active_res = form_res.as_ref().or(res);
                                let form_bytes = file.stream_bytes(&stream).data;
                                let mut child_has_mcid = false;
                                inspect_stream_ua_content(
                                    file,
                                    &form_bytes,
                                    page_id,
                                    active_res,
                                    has_struct_tree,
                                    has_catalog_lang,
                                    pdf_ua,
                                    struct_info,
                                    page_scan,
                                    visited_forms,
                                    artifact_depth,
                                    mcid_depth,
                                    lang_depth,
                                    alt_depth,
                                    active_mcid,
                                    &mut child_has_mcid,
                                    issues,
                                    depth + 1,
                                );
                                if child_has_mcid {
                                    *stream_has_mcid = true;
                                    if let Some(fid) = xval.as_reference() {
                                        page_scan.tagged_forms.insert(fid.number);
                                    }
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

#[derive(Clone, Copy)]
struct UaFontCtx {
    pdf_ua: PdfUaLevel,
    has_actual_text: bool,
    std_name: &'static str,
}

fn check_font_dict_pdfua(
    file: &File,
    id: Option<ObjRef>,
    dict: &Dict,
    used_texts: Option<&Vec<Vec<u8>>>,
    ctx: UaFontCtx,
    report: &mut ConformanceReport,
) {
    let UaFontCtx {
        pdf_ua,
        has_actual_text,
        std_name,
    } = ctx;
    let csi_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.3"
    } else {
        "ISO 14289-1, 7.21.3.1"
    };
    let cidtogid_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.3"
    } else {
        "ISO 14289-1, 7.21.3.2"
    };
    let cmap_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.4"
    } else {
        "ISO 14289-1, 7.21.3.3"
    };
    let embed_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.5"
    } else {
        "ISO 14289-1, 7.21.4.1"
    };
    let subset_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.5"
    } else {
        "ISO 14289-1, 7.21.4.2"
    };
    let width_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.6"
    } else {
        "ISO 14289-1, 7.21.5"
    };
    let tt_enc_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.7"
    } else {
        "ISO 14289-1, 7.21.6"
    };
    let unicode_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.8"
    } else {
        "ISO 14289-1, 7.21.7"
    };
    let notdef_clause = if pdf_ua == PdfUaLevel::Ua2 {
        "ISO 14289-2, 8.4.5.9"
    } else {
        "ISO 14289-1, 7.21.8"
    };

    let subtype = file.get(dict, "Subtype");
    let Some(subtype) = subtype.as_name() else {
        return;
    };
    if pdf_ua == PdfUaLevel::Ua2
        && !has_actual_text
        && dict.contains_key("ToUnicode")
        && tounicode_has_private_use_codepoints(file, dict)
    {
        report.push(
            std_name,
            "ISO 14289-2, 8.4.3",
            "font /ToUnicode CMap maps glyphs to Unicode Private Use Area codepoints without /ActualText",
            id,
        );
    }
    if *subtype == "Type0" {
        check_type0_cmap_rules(file, id, dict, std_name, csi_clause, cmap_clause, report);
        if let Some(texts) = used_texts {
            check_type0_widths_notdef_and_cidset_with_clauses(
                file,
                id,
                dict,
                texts,
                width_clause,
                Some(notdef_clause),
                subset_clause,
                std_name,
                report,
            );
        }
        if !dict.contains_key("ToUnicode") && !type0_has_predefined_unicode_mapping(file, dict) {
            report.push(
                std_name,
                unicode_clause,
                "Type0 font must provide a /ToUnicode CMap for PDF/UA",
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
    } else if matches!(
        subtype.as_bytes(),
        b"Type1" | b"TrueType" | b"MMType1" | b"CIDFontType0" | b"CIDFontType2"
    ) {
        let descriptor = file.get(dict, "FontDescriptor");
        let fd = descriptor.as_dict();
        let embedded = fd.is_some_and(|d| {
            d.contains_key("FontFile") || d.contains_key("FontFile2") || d.contains_key("FontFile3")
        });
        if !embedded {
            report.push(
                std_name,
                embed_clause,
                "all fonts must be embedded in PDF/UA",
                id,
            );
        } else if matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1")
            && let (Some(fd_dict), Some(texts)) = (fd, used_texts)
        {
            check_simple_font_widths_and_notdef_with_clauses(
                file,
                id,
                dict,
                fd_dict,
                texts,
                width_clause,
                Some(notdef_clause),
                std_name,
                report,
            );
        }
        if *subtype == "TrueType"
            && let Some(fd_dict) = fd
        {
            check_truetype_encoding_rules(file, id, dict, fd_dict, tt_enc_clause, std_name, report);
        }
        if pdf_ua == PdfUaLevel::Ua1
            && matches!(subtype.as_bytes(), b"Type1" | b"MMType1")
            && let Some(fd_dict) = fd
            && fd_dict.contains_key("CharSet")
        {
            let base_font = file
                .get(dict, "BaseFont")
                .as_name()
                .map(|n| n.to_text().into_owned())
                .unwrap_or_default();
            let fd_font_name = file
                .get(fd_dict, "FontName")
                .as_name()
                .map(|n| n.to_text().into_owned())
                .unwrap_or_default();
            if is_subset_font_name(&base_font) || is_subset_font_name(&fd_font_name) {
                check_charset_completeness(
                    file,
                    &CharSetCheck {
                        font_id: id,
                        font_dict: dict,
                        fd: fd_dict,
                        used_texts: used_texts.map(Vec::as_slice),
                        require_exact: true,
                        clause: subset_clause,
                        std_name,
                    },
                    report,
                );
            }
        }
        if *subtype == "CIDFontType2" {
            let cid_map = file.get(dict, "CIDToGIDMap");
            let valid_cid_map = matches!(cid_map, Object::Stream(_))
                || cid_map.as_name().is_some_and(|n| *n == "Identity");
            if !valid_cid_map {
                report.push(
                    std_name,
                    cidtogid_clause,
                    "CIDFontType2 font must specify /CIDToGIDMap as /Identity or a stream",
                    id,
                );
            }
        }
        if matches!(subtype.as_bytes(), b"CIDFontType0" | b"CIDFontType2")
            && let Some(fd_dict) = fd
            && fd_dict.contains_key("CIDSet")
        {
            check_cid_set_completeness_with_clause(
                file,
                id,
                dict,
                subtype.as_bytes(),
                fd_dict,
                subset_clause,
                std_name,
                report,
            );
        }
        if matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1") {
            if dict.contains_key("ToUnicode") {
                if tounicode_has_forbidden_codepoints(file, dict) {
                    report.push(
                        std_name,
                        unicode_clause,
                        "font /ToUnicode CMap must not map glyphs to U+0000, U+FEFF, or U+FFFE",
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
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FontKey {
    Indirect(u32),
    Inline(usize),
}

/// Indirect font object numbers, direct inline font dictionaries, and rendered text byte strings
/// drawn with each font.
struct RenderedFonts {
    indirect_ids: HashSet<u32>,
    inline_dicts: Vec<(Option<ObjRef>, Dict)>,
    used_text: HashMap<FontKey, Vec<Vec<u8>>>,
}

fn record_used_font_text(
    used_text: &mut HashMap<FontKey, Vec<Vec<u8>>>,
    budgets: &mut HashMap<FontKey, usize>,
    key: FontKey,
    bytes: &[u8],
) {
    if bytes.is_empty() {
        return;
    }
    let used_bytes = budgets.entry(key).or_insert(0);
    if *used_bytes >= 65_536 {
        return;
    }
    let take_len = bytes.len().min(65_536 - *used_bytes);
    if take_len == 0 {
        return;
    }
    let chunk = &bytes[..take_len];
    let list = used_text.entry(key).or_default();
    if list.len() < 1_024 && !list.iter().any(|existing| existing.as_slice() == chunk) {
        *used_bytes += take_len;
        list.push(chunk.to_vec());
    }
}

fn scan_used_text_in_stream(
    bytes: &[u8],
    font_map: &HashMap<Name, FontKey>,
    used_text: &mut HashMap<FontKey, Vec<Vec<u8>>>,
    budgets: &mut HashMap<FontKey, usize>,
) {
    if font_map.is_empty() || bytes.is_empty() {
        return;
    }
    let mut stack: Vec<Option<FontKey>> = Vec::new();
    let mut active: Option<FontKey> = None;
    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::Save => stack.push(active),
            Operation::Restore => {
                if let Some(prev) = stack.pop() {
                    active = prev;
                }
            }
            Operation::Font { name, .. } => {
                active = font_map.get(&name).copied();
            }
            Operation::ShowText(s)
            | Operation::NextLineShow(s)
            | Operation::NextLineShowSpaced { text: s, .. } => {
                if let Some(fk) = active {
                    record_used_font_text(used_text, budgets, fk, s.as_bytes());
                }
            }
            Operation::ShowAdjusted(items) => {
                if let Some(fk) = active {
                    for item in items.iter() {
                        if let TextItem::Text(s) = item {
                            record_used_font_text(used_text, budgets, fk, s.as_bytes());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Collects indirect object numbers, direct inline dictionaries, and rendered text byte strings
/// of every font referenced by rendered content (page `/Resources`, Form `XObject`s, Tiling
/// Patterns, Type 3 `/Resources`, `ExtGState` `/SMask` groups, and annotation `/AP` appearance
/// streams) together with their `/DescendantFonts`, intentionally excluding unused
/// `/AcroForm /DR` default resource fonts and orphan font objects.
fn collect_rendered_fonts(file: &File) -> RenderedFonts {
    let mut fonts = RenderedFonts {
        indirect_ids: HashSet::new(),
        inline_dicts: Vec::new(),
        used_text: HashMap::new(),
    };
    let mut visited_streams: HashSet<u32> = HashSet::new();
    let mut budgets: HashMap<FontKey, usize> = HashMap::new();

    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let page_id = page.id();
        let page_font_map = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned())
            .map(|res| {
                collect_fonts_in_resources(
                    file,
                    &res,
                    page_id,
                    &mut fonts,
                    &mut visited_streams,
                    &mut budgets,
                    0,
                )
            })
            .unwrap_or_default();

        if !page_font_map.is_empty() {
            let contents = file.get(page.dict(), "Contents");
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
            if !streams.is_empty() {
                let mut combined = Vec::new();
                for (idx, stream) in streams.iter().enumerate() {
                    if idx > 0 {
                        combined.push(b'\n');
                    }
                    combined.extend_from_slice(&file.stream_bytes(stream).data);
                }
                scan_used_text_in_stream(
                    &combined,
                    &page_font_map,
                    &mut fonts.used_text,
                    &mut budgets,
                );
            }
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
                        &page_font_map,
                        &mut fonts,
                        &mut visited_streams,
                        &mut budgets,
                        0,
                    );
                }
            }
        }
    }
    fonts
}

#[expect(
    clippy::too_many_arguments,
    reason = "appearance font collector threads file, entry, owner, parent font map, output, visited set, budgets, and depth"
)]
fn collect_fonts_in_ap_entry(
    file: &File,
    entry: &Object,
    fallback_owner: Option<ObjRef>,
    parent_font_map: &HashMap<Name, FontKey>,
    fonts: &mut RenderedFonts,
    visited_streams: &mut HashSet<u32>,
    budgets: &mut HashMap<FontKey, usize>,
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
            let own_map = file
                .get(&stream.dict, "Resources")
                .as_dict()
                .cloned()
                .map(|res| {
                    collect_fonts_in_resources(
                        file,
                        &res,
                        owner,
                        fonts,
                        visited_streams,
                        budgets,
                        depth + 1,
                    )
                });
            let active_map = own_map.as_ref().unwrap_or(parent_font_map);
            let bytes = file.stream_bytes(&stream).data;
            scan_used_text_in_stream(&bytes, active_map, &mut fonts.used_text, budgets);
        }
        Object::Dict(states) => {
            for (_, state_val) in states.iter() {
                collect_fonts_in_ap_entry(
                    file,
                    state_val,
                    owner,
                    parent_font_map,
                    fonts,
                    visited_streams,
                    budgets,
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
    budgets: &mut HashMap<FontKey, usize>,
    depth: usize,
) -> HashMap<Name, FontKey> {
    let mut local_map = HashMap::new();
    if depth > 64 || visited_streams.len() > MAX_WALK {
        return local_map;
    }
    if let Some(font_dict) = file.get(res, "Font").as_dict() {
        for (fname, fval) in font_dict.iter() {
            let should_recurse = if let Some(fid) = fval.as_reference() {
                local_map.insert(fname.clone(), FontKey::Indirect(fid.number));
                fonts.indirect_ids.insert(fid.number)
            } else if let Object::Dict(inline_fd) = fval {
                let idx = fonts.inline_dicts.len();
                fonts.inline_dicts.push((owner, Dict::clone(inline_fd)));
                local_map.insert(fname.clone(), FontKey::Inline(idx));
                true
            } else {
                false
            };
            if !should_recurse {
                continue;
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
                    let _ = collect_fonts_in_resources(
                        file,
                        &t3_res,
                        fval.as_reference().or(owner),
                        fonts,
                        visited_streams,
                        budgets,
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
            {
                let own_map = file
                    .get(&xstream.dict, "Resources")
                    .as_dict()
                    .cloned()
                    .map(|xres| {
                        collect_fonts_in_resources(
                            file,
                            &xres,
                            xval.as_reference().or(owner),
                            fonts,
                            visited_streams,
                            budgets,
                            depth + 1,
                        )
                    });
                let active_map = own_map.as_ref().unwrap_or(&local_map);
                let bytes = file.stream_bytes(&xstream).data;
                scan_used_text_in_stream(&bytes, active_map, &mut fonts.used_text, budgets);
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
            if let Object::Stream(pstream) = file.resolve(pval) {
                let own_map = file
                    .get(&pstream.dict, "Resources")
                    .as_dict()
                    .cloned()
                    .map(|pres| {
                        collect_fonts_in_resources(
                            file,
                            &pres,
                            pval.as_reference().or(owner),
                            fonts,
                            visited_streams,
                            budgets,
                            depth + 1,
                        )
                    });
                let active_map = own_map.as_ref().unwrap_or(&local_map);
                let bytes = file.stream_bytes(&pstream).data;
                scan_used_text_in_stream(&bytes, active_map, &mut fonts.used_text, budgets);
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
                if let Object::Stream(g_stream) = file.resolve(g) {
                    let own_map = file
                        .get(&g_stream.dict, "Resources")
                        .as_dict()
                        .cloned()
                        .map(|gres| {
                            collect_fonts_in_resources(
                                file,
                                &gres,
                                g.as_reference().or(owner),
                                fonts,
                                visited_streams,
                                budgets,
                                depth + 1,
                            )
                        });
                    let active_map = own_map.as_ref().unwrap_or(&local_map);
                    let bytes = file.stream_bytes(&g_stream).data;
                    scan_used_text_in_stream(&bytes, active_map, &mut fonts.used_text, budgets);
                }
            }
        }
    }
    local_map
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
            let icc_clause = match part {
                1 => "ISO 19005-1, 6.2.2",
                4 => "ISO 19005-4, 6.2.4.2",
                _ => "ISO 19005-2, 6.2.4.2",
            };
            if arr.len() != 2 {
                report.push(
                    std_name,
                    icc_clause,
                    "ICCBased color space array must have exactly 2 elements",
                    obj.as_reference(),
                );
            } else if let Some(arg) = arr.get(1) {
                let stream_ref = arg.as_reference();
                match file.resolve(arg) {
                    Object::Stream(s) => {
                        if stream_ref.is_none_or(|r| checked_icc_ids.insert(r.number)) {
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
                    _ => {
                        report.push(
                            std_name,
                            icc_clause,
                            "ICCBased color space second element must be a valid ICC profile stream",
                            obj.as_reference(),
                        );
                    }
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
    nonstandard_filter: Option<String>,
    undefined_operator: Option<String>,
    invalid_ri: bool,
    missing_own_resources: bool,
    undefined_resource: Option<String>,
    opm1_icc_cmyk: bool,
    q_depth_exceeded: bool,
    content_limit_msg: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct ContentGState {
    fill_icc_cmyk: bool,
    stroke_icc_cmyk: bool,
    op_fill: bool,
    op_stroke: bool,
    opm: i64,
    text_mode: TextMode,
}

fn is_icc_based_cmyk(file: &File, obj: &Object) -> bool {
    let Object::Array(arr) = file.resolve(obj) else {
        return false;
    };
    let is_icc = arr
        .first()
        .and_then(|o| file.resolve(o).as_name().cloned())
        .is_some_and(|n| n == "ICCBased");
    if !is_icc {
        return false;
    }
    let Some(Object::Stream(stream)) = arr.get(1).map(|o| file.resolve(o)) else {
        return false;
    };
    if let Some(n) = file.get(&stream.dict, "N").as_int() {
        return n == 4;
    }
    let data = file.stream_bytes(&stream).data;
    data.len() >= 20 && &data[16..20] == b"CMYK"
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
    let mut combined = Vec::new();
    for (idx, stream) in streams.iter().enumerate() {
        if idx > 0 {
            combined.push(b'\n');
        }
        combined.extend_from_slice(&file.stream_bytes(stream).data);
    }
    let invoked_forms = scan_content_bytes(
        file,
        &combined,
        page_res,
        false,
        page_res.is_some(),
        pdf_a.part(),
        0,
        ContentGState::default(),
        gray,
        rgb,
        cmyk,
        inline_flags,
    );
    if let Some(res) = page_res {
        walk_resources_recursively(
            file,
            res,
            Some(&invoked_forms),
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
                0,
                ContentGState::default(),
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
                        0,
                        ContentGState::default(),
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
    reason = "recursive form/pattern conformance scan threads file, stream/resources, inherited graphics state, PDF/A target, blending space, alpha-mask flag, dedup sets, flags, report, and depth"
)]
fn walk_form_or_pattern_stream(
    file: &File,
    stream: &Stream,
    fallback_res: Option<&Dict>,
    initial_q_depth: usize,
    initial_gstate: ContentGState,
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
    let invoked_forms = scan_content_bytes(
        file,
        &bytes,
        active_res,
        true,
        own_res.is_some(),
        pdf_a.part(),
        initial_q_depth,
        initial_gstate,
        &mut local_gray,
        &mut local_rgb,
        &mut local_cmyk,
        inline_flags,
    );
    if let Some(res) = own_res.as_ref() {
        walk_resources_recursively(
            file,
            res,
            Some(&invoked_forms),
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
    reason = "recursive resource conformance scan threads file, resources, caller form invocation state, PDF/A target, blending space, dedup sets, flags, report, and depth"
)]
fn walk_resources_recursively(
    file: &File,
    res: &Dict,
    invoked_forms: Option<&HashMap<Name, (usize, ContentGState)>>,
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
                                    0,
                                    ContentGState::default(),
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
                        0,
                        ContentGState::default(),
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
                    None,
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
        for (xname, xval) in xobj_dict.iter() {
            if let Some(xid) = xval.as_reference()
                && !visited.insert(xid)
            {
                continue;
            }
            if let Object::Stream(xstream) = file.resolve(xval) {
                match file.get(&xstream.dict, "Subtype").as_name() {
                    Some(n) if *n == "Form" => {
                        let (base_q, base_gs) = invoked_forms
                            .and_then(|m| m.get(xname).copied())
                            .unwrap_or((0, ContentGState::default()));
                        walk_form_or_pattern_stream(
                            file,
                            &xstream,
                            Some(res),
                            base_q,
                            base_gs,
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
            b"AHx" | b"ASCIIHexDecode" | b"A85" | b"ASCII85Decode" | b"Fl" | b"FlateDecode"
            | b"RL" | b"RunLengthDecode" | b"CCF" | b"CCITTFaxDecode" | b"DCT" | b"DCTDecode" => {}
            _ => {
                if flags.nonstandard_filter.is_none() {
                    flags.nonstandard_filter = Some(name.to_text().into_owned());
                }
            }
        },
        Object::Array(items) => {
            for item in items.iter() {
                note_inline_filter(item, flags);
            }
        }
        _ => {}
    }
}

fn check_named_resource(
    is_substream: bool,
    has_own_res: bool,
    cat: &str,
    name: &Name,
    dict: Option<&Dict>,
    inline_flags: &mut InlineImageFlags,
) {
    if is_substream && !has_own_res {
        inline_flags.missing_own_resources = true;
    } else if !dict.is_some_and(|d| d.get_bytes(name.as_bytes()).is_some())
        && inline_flags.undefined_resource.is_none()
    {
        inline_flags.undefined_resource = Some(format!("/{cat} /{}", name.to_text()));
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "content scanner tracks resources, substream status, PDF/A part, inherited graphics state, color flags, and inline flags"
)]
fn scan_content_bytes(
    file: &File,
    bytes: &[u8],
    res: Option<&Dict>,
    is_substream: bool,
    has_own_res: bool,
    part: u8,
    initial_q_depth: usize,
    initial_gstate: ContentGState,
    gray: &mut bool,
    rgb: &mut bool,
    cmyk: &mut bool,
    inline_flags: &mut InlineImageFlags,
) -> HashMap<Name, (usize, ContentGState)> {
    let mut invoked_forms: HashMap<Name, (usize, ContentGState)> = HashMap::new();
    if bytes.is_empty() {
        return invoked_forms;
    }

    // Check raw content stream operands against PDF/A-1/2/3 implementation limits (6.1.12/6.1.13).
    if part <= 3 && inline_flags.content_limit_msg.is_none() {
        let mut cp = ContentParser::new(bytes, 32);
        let mut operands = Vec::new();
        while let Some(step) = cp.next_into(&mut operands) {
            match step {
                ContentStep::Operation(_) => {
                    for operand in &operands {
                        if let Some(msg) = check_content_operand_limit(operand, part) {
                            inline_flags.content_limit_msg = Some(msg);
                            break;
                        }
                    }
                }
                ContentStep::InlineImage { dict, .. } => {
                    for (_, v) in dict.iter() {
                        if let Some(msg) = check_content_operand_limit(v, part) {
                            inline_flags.content_limit_msg = Some(msg);
                            break;
                        }
                    }
                }
            }
            if inline_flags.content_limit_msg.is_some() {
                break;
            }
        }
    }

    let cs_obj = res.map(|d| file.get(d, "ColorSpace"));
    let cs_dict = cs_obj.as_ref().and_then(Object::as_dict);
    let font_obj = res.map(|d| file.get(d, "Font"));
    let font_dict = font_obj.as_ref().and_then(Object::as_dict);
    let gs_obj = res.map(|d| file.get(d, "ExtGState"));
    let gs_dict = gs_obj.as_ref().and_then(Object::as_dict);
    let xobj_obj = res.map(|d| file.get(d, "XObject"));
    let xobj_dict = xobj_obj.as_ref().and_then(Object::as_dict);
    let sh_obj = res.map(|d| file.get(d, "Shading"));
    let sh_dict = sh_obj.as_ref().and_then(Object::as_dict);
    let pat_obj = res.map(|d| file.get(d, "Pattern"));
    let pat_dict = pat_obj.as_ref().and_then(Object::as_dict);
    let props_obj = res.map(|d| file.get(d, "Properties"));
    let props_dict = props_obj.as_ref().and_then(Object::as_dict);

    let defaults = DefaultColorSpaces {
        gray: cs_dict.is_some_and(|d| d.contains_key("DefaultGray")),
        rgb: cs_dict.is_some_and(|d| d.contains_key("DefaultRGB")),
        cmyk: cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK")),
    };
    let default_cmyk_is_icc = cs_dict
        .and_then(|d| d.get("DefaultCMYK"))
        .is_some_and(|entry| is_icc_based_cmyk(file, entry));

    let mut q_depth = initial_q_depth;
    let mut gs_stack: Vec<ContentGState> = Vec::new();
    let mut gstate = initial_gstate;

    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::Save => {
                q_depth = q_depth.saturating_add(1);
                if q_depth > 28 {
                    inline_flags.q_depth_exceeded = true;
                }
                gs_stack.push(gstate);
            }
            Operation::Restore => {
                q_depth = q_depth.saturating_sub(1);
                if let Some(prev) = gs_stack.pop() {
                    gstate = prev;
                }
            }
            Operation::Gray(target, _) => {
                if !defaults.gray {
                    *gray = true;
                }
                match target {
                    PaintTarget::Fill => gstate.fill_icc_cmyk = false,
                    PaintTarget::Stroke => gstate.stroke_icc_cmyk = false,
                }
            }
            Operation::Rgb(target, _) => {
                if !defaults.rgb {
                    *rgb = true;
                }
                match target {
                    PaintTarget::Fill => gstate.fill_icc_cmyk = false,
                    PaintTarget::Stroke => gstate.stroke_icc_cmyk = false,
                }
            }
            Operation::Cmyk(target, _) => {
                if !defaults.cmyk {
                    *cmyk = true;
                }
                match target {
                    PaintTarget::Fill => gstate.fill_icc_cmyk = default_cmyk_is_icc,
                    PaintTarget::Stroke => gstate.stroke_icc_cmyk = default_cmyk_is_icc,
                }
            }
            Operation::ColorSpace(target, name) => {
                let is_cmyk = match name.as_bytes() {
                    b"DeviceGray" => {
                        if !defaults.gray {
                            *gray = true;
                        }
                        false
                    }
                    b"DeviceRGB" => {
                        if !defaults.rgb {
                            *rgb = true;
                        }
                        false
                    }
                    b"DeviceCMYK" => {
                        if !defaults.cmyk {
                            *cmyk = true;
                        }
                        default_cmyk_is_icc
                    }
                    b"Pattern" => false,
                    other => {
                        check_named_resource(
                            is_substream,
                            has_own_res,
                            "ColorSpace",
                            &name,
                            cs_dict,
                            inline_flags,
                        );
                        if let Some(cs_entry) = cs_dict.and_then(|d| d.get_bytes(other)) {
                            note_color_space_with_defaults(
                                file, cs_entry, defaults, gray, rgb, cmyk,
                            );
                            is_icc_based_cmyk(file, cs_entry)
                        } else {
                            false
                        }
                    }
                };
                match target {
                    PaintTarget::Fill => gstate.fill_icc_cmyk = is_cmyk,
                    PaintTarget::Stroke => gstate.stroke_icc_cmyk = is_cmyk,
                }
            }
            Operation::Color {
                pattern: Some(pat), ..
            } => {
                check_named_resource(
                    is_substream,
                    has_own_res,
                    "Pattern",
                    &pat,
                    pat_dict,
                    inline_flags,
                );
            }
            Operation::Font { name, .. } => {
                check_named_resource(
                    is_substream,
                    has_own_res,
                    "Font",
                    &name,
                    font_dict,
                    inline_flags,
                );
            }
            Operation::ExtGState(name) => {
                check_named_resource(
                    is_substream,
                    has_own_res,
                    "ExtGState",
                    &name,
                    gs_dict,
                    inline_flags,
                );
                if let Some(gs_val) = gs_dict.and_then(|d| d.get_bytes(name.as_bytes()))
                    && let Some(gs) = file.resolve(gs_val).as_dict()
                {
                    if let Some(op_s) = file.get(gs, "OP").as_bool() {
                        gstate.op_stroke = op_s;
                        if file.get(gs, "op").is_null() {
                            gstate.op_fill = op_s;
                        }
                    }
                    if let Some(op_f) = file.get(gs, "op").as_bool() {
                        gstate.op_fill = op_f;
                    }
                    if let Some(opm) = file.get(gs, "OPM").as_int() {
                        gstate.opm = opm;
                    }
                }
            }
            Operation::TextMode(mode) => {
                gstate.text_mode = mode;
            }
            Operation::PaintPath(painting) => {
                if gstate.opm == 1 {
                    if painting.fill().is_some() && gstate.op_fill && gstate.fill_icc_cmyk {
                        inline_flags.opm1_icc_cmyk = true;
                    }
                    if painting.strokes() && gstate.op_stroke && gstate.stroke_icc_cmyk {
                        inline_flags.opm1_icc_cmyk = true;
                    }
                }
            }
            Operation::ShowText(_)
            | Operation::ShowAdjusted(_)
            | Operation::NextLineShow(_)
            | Operation::NextLineShowSpaced { .. } => {
                if gstate.opm == 1 {
                    if gstate.text_mode.fills() && gstate.op_fill && gstate.fill_icc_cmyk {
                        inline_flags.opm1_icc_cmyk = true;
                    }
                    if gstate.text_mode.strokes() && gstate.op_stroke && gstate.stroke_icc_cmyk {
                        inline_flags.opm1_icc_cmyk = true;
                    }
                }
            }
            Operation::Shading(name) => {
                check_named_resource(
                    is_substream,
                    has_own_res,
                    "Shading",
                    &name,
                    sh_dict,
                    inline_flags,
                );
                if gstate.opm == 1
                    && gstate.op_fill
                    && let Some(sh_val) = sh_dict.and_then(|d| d.get_bytes(name.as_bytes()))
                    && let Some(sd) = file.resolve(sh_val).as_dict()
                    && let Some(cs) = sd.get("ColorSpace")
                {
                    let sh_cmyk = is_icc_based_cmyk(file, cs)
                        || (default_cmyk_is_icc
                            && file
                                .resolve(cs)
                                .as_name()
                                .is_some_and(|n| *n == "DeviceCMYK"));
                    if sh_cmyk {
                        inline_flags.opm1_icc_cmyk = true;
                    }
                }
            }
            Operation::XObject(name) => {
                check_named_resource(
                    is_substream,
                    has_own_res,
                    "XObject",
                    &name,
                    xobj_dict,
                    inline_flags,
                );
                if let Some(xval) = xobj_dict.and_then(|d| d.get_bytes(name.as_bytes()))
                    && let Object::Stream(stream) = file.resolve(xval)
                {
                    match file.get(&stream.dict, "Subtype").as_name() {
                        Some(sub) if *sub == "Form" => {
                            invoked_forms
                                .entry(name)
                                .and_modify(|(max_q, prev_gs)| {
                                    *max_q = (*max_q).max(q_depth);
                                    if gstate.opm == 1 && (gstate.op_fill || gstate.op_stroke) {
                                        *prev_gs = gstate;
                                    }
                                })
                                .or_insert((q_depth, gstate));
                        }
                        Some(sub) if *sub == "Image" && gstate.opm == 1 && gstate.op_fill => {
                            let is_mask =
                                file.get(&stream.dict, "ImageMask").as_bool() == Some(true);
                            let img_icc_cmyk = if is_mask {
                                gstate.fill_icc_cmyk
                            } else {
                                stream.dict.get("ColorSpace").is_some_and(|cs| {
                                    is_icc_based_cmyk(file, cs)
                                        || (default_cmyk_is_icc
                                            && file
                                                .resolve(cs)
                                                .as_name()
                                                .is_some_and(|n| *n == "DeviceCMYK"))
                                })
                            };
                            if img_icc_cmyk {
                                inline_flags.opm1_icc_cmyk = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Operation::BeginMarked {
                properties: Some(Properties::Named(name)),
                ..
            }
            | Operation::MarkPoint {
                properties: Some(Properties::Named(name)),
                ..
            } => {
                check_named_resource(
                    is_substream,
                    has_own_res,
                    "Properties",
                    &name,
                    props_dict,
                    inline_flags,
                );
            }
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
                if is_mask {
                    if gstate.opm == 1 && gstate.op_fill && gstate.fill_icc_cmyk {
                        inline_flags.opm1_icc_cmyk = true;
                    }
                } else if let Some(img_cs) = stream
                    .dict
                    .get("ColorSpace")
                    .or_else(|| stream.dict.get("CS"))
                {
                    let resolved_cs = match img_cs.as_name() {
                        Some(name) => {
                            if !matches!(
                                name.as_bytes(),
                                b"DeviceGray"
                                    | b"DeviceRGB"
                                    | b"DeviceCMYK"
                                    | b"G"
                                    | b"RGB"
                                    | b"CMYK"
                                    | b"Indexed"
                                    | b"I"
                                    | b"Pattern"
                            ) {
                                check_named_resource(
                                    is_substream,
                                    has_own_res,
                                    "ColorSpace",
                                    name,
                                    cs_dict,
                                    inline_flags,
                                );
                            }
                            cs_dict
                                .and_then(|d| d.get_bytes(name.as_bytes()))
                                .unwrap_or(img_cs)
                        }
                        None => img_cs,
                    };
                    note_color_space_with_defaults(file, resolved_cs, defaults, gray, rgb, cmyk);
                    if gstate.opm == 1 && gstate.op_fill {
                        let inline_cmyk = is_icc_based_cmyk(file, resolved_cs)
                            || (default_cmyk_is_icc
                                && file.resolve(resolved_cs).as_name().is_some_and(|n| {
                                    matches!(n.as_bytes(), b"DeviceCMYK" | b"CMYK")
                                }));
                        if inline_cmyk {
                            inline_flags.opm1_icc_cmyk = true;
                        }
                    }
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
    invoked_forms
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

    fn make_pdfa2b_file(content: &[u8]) -> File {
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
        let content_ref = edit.add(Stream::new(Dict::new(), content.to_vec()));
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("page");

        let icc = write_profile(&ProfileSpec {
            version: IccVersion::V2,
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
            root.set("OutputIntents", vec![Object::Reference(oi_ref)]);
        });

        let id_bytes = PdfString::new_hex([0x42; 16]);
        edit.set_trailer_entry(
            "ID",
            Some(vec![Object::from(id_bytes.clone()), Object::from(id_bytes)].into()),
        );

        let mut xmp = XmpPacket::new();
        xmp.pdfa_part = Some(2);
        xmp.pdfa_conformance = Some("B".to_owned());
        xmp.write_to_edit(&mut edit);

        let committed = edit.commit();
        let raw = crate::syntax::write::write(&committed, &crate::syntax::WriteOptions::default())
            .expect("writes");
        File::open(Arc::from(raw), &OpenOptions::default()).expect("opens")
    }

    #[test]
    fn pdfa_validates_xref_eof_stream_length_and_filters() {
        let valid = make_pdfa2b_file(b"0 g 0 0 10 10 re f");
        let rep_ok = check_conformance(&valid, Conformance::pdf_a(PdfALevel::A2b));
        assert!(rep_ok.is_conformant(), "clean PDF/A-2b failed: {rep_ok}");

        // 1. Trailing garbage after %%EOF fails 6.1.3.
        let mut trailing_bytes = valid.source().to_vec();
        trailing_bytes.extend_from_slice(b"junk");
        let trailing_doc =
            File::open(Arc::from(trailing_bytes), &OpenOptions::default()).expect("opens");
        let rep_eof = check_conformance(&trailing_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_eof
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.3"),
            "expected trailing %%EOF violation: {rep_eof}"
        );

        // 2. Malformed `xref` keyword line (`xref \n` instead of `xref\n`) fails 6.1.4.
        let mut bad_xref = valid.source().to_vec();
        let xref_pos = bad_xref
            .windows(6)
            .rposition(|w| w == b"\nxref\n")
            .expect("xref keyword")
            + 1;
        bad_xref.insert(xref_pos + 4, b' ');
        let bad_xref_doc = File::open(Arc::from(bad_xref), &OpenOptions::default()).expect("opens");
        let rep_xref = check_conformance(&bad_xref_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_xref
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.4"),
            "expected malformed xref violation: {rep_xref}"
        );

        // 2b. Blank line between the last xref entry and `trailer` is valid PDF/A (matches
        //     passing veraPDF fixtures such as `pdfa1a-6-8-2-2-t01-pass-a.pdf`).
        let mut blank_before_trailer = valid.source().to_vec();
        let trailer_pos = blank_before_trailer
            .windows(9)
            .rposition(|w| w == b"\ntrailer\n")
            .expect("trailer keyword")
            + 1;
        blank_before_trailer.splice(trailer_pos..trailer_pos, *b"\r\n");
        let blank_before_trailer_doc =
            File::open(Arc::from(blank_before_trailer), &OpenOptions::default()).expect("opens");
        let rep_blank = check_conformance(
            &blank_before_trailer_doc,
            Conformance::pdf_a(PdfALevel::A2b),
        );
        assert!(
            rep_blank.is_conformant(),
            "blank line before trailer must pass PDF/A-2b 6.1.4: {rep_blank}"
        );

        // 3. Bare CR after `stream` keyword fails 6.1.7.1 without shifting byte offsets.
        let mut bad_stm = valid.source().to_vec();
        let stm_pos = bad_stm
            .windows(7)
            .position(|w| w == b"stream\n")
            .expect("stream keyword");
        bad_stm[stm_pos + 6] = b'\r';
        let bad_stm_doc = File::open(Arc::from(bad_stm), &OpenOptions::default()).expect("opens");
        let rep_stm = check_conformance(&bad_stm_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_stm
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.7.1"),
            "expected stream EOL violation: {rep_stm}"
        );

        // 4. Non-standard stream filter + Identity vs non-Identity Crypt filter.
        let mut edit = Edit::new(&valid);
        let mut brotli_d = Dict::new();
        brotli_d.set("Filter", Object::name("BrotliDecode"));
        edit.add(Stream::new(brotli_d, b"abc".to_vec()));
        let mut bad_crypt_d = Dict::new();
        bad_crypt_d.set("Filter", Object::name("Crypt"));
        let mut bad_parms = Dict::new();
        bad_parms.set("Name", Object::name("StdCF"));
        bad_crypt_d.set("DecodeParms", bad_parms);
        edit.add(Stream::new(bad_crypt_d, b"abc".to_vec()));
        let bad_filters_doc = edit.commit();
        let rep_flt = check_conformance(&bad_filters_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_flt
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.7.2" && v.message.contains("BrotliDecode")),
            "expected non-standard filter violation: {rep_flt}"
        );
        assert!(
            rep_flt
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.7.2" && v.message.contains("Crypt")),
            "expected non-Identity Crypt filter violation: {rep_flt}"
        );

        // Identity Crypt filter is allowed in PDF/A-2b.
        let mut ok_crypt_edit = Edit::new(&valid);
        let mut id_crypt_d = Dict::new();
        id_crypt_d.set("Filter", Object::name("Crypt"));
        let mut id_parms = Dict::new();
        id_parms.set("Name", Object::name("Identity"));
        id_crypt_d.set("DecodeParms", id_parms);
        ok_crypt_edit.add(Stream::new(id_crypt_d, b"abc".to_vec()));
        let ok_crypt_doc = ok_crypt_edit.commit();
        let rep_ok_crypt = check_conformance(&ok_crypt_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_ok_crypt.is_conformant(),
            "Identity Crypt filter must be allowed in PDF/A-2b: {rep_ok_crypt}"
        );
    }

    #[test]
    fn pdfa_validates_q_depth_and_real_number_implementation_limits() {
        // 28 nested q/Q pairs must pass PDF/A-2b; 29 must fail ISO 19005-2, 6.1.13.
        let mut q28 = Vec::new();
        for _ in 0..28 {
            q28.extend_from_slice(b"q ");
        }
        for _ in 0..28 {
            q28.extend_from_slice(b"Q ");
        }
        let doc28 = make_pdfa2b_file(&q28);
        let rep28 = check_conformance(&doc28, Conformance::pdf_a(PdfALevel::A2b));
        assert!(rep28.is_conformant(), "28 nested q/Q must pass: {rep28}");

        let mut q29 = Vec::new();
        for _ in 0..29 {
            q29.extend_from_slice(b"q ");
        }
        for _ in 0..29 {
            q29.extend_from_slice(b"Q ");
        }
        let doc29 = make_pdfa2b_file(&q29);
        let rep29 = check_conformance(&doc29, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep29
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.13" && v.message.contains("q/Q")),
            "29 nested q/Q must fail 6.1.13: {rep29}"
        );

        // Real > 32767.0 in content stream fails PDF/A-1b (6.1.12) but passes PDF/A-2b.
        let big_real_doc = make_pdfa2b_file(b"1 0 0 1 40000.5 0 cm");
        let rep_a1 = check_conformance(&big_real_doc, Conformance::pdf_a(PdfALevel::A1b));
        assert!(
            rep_a1
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-1, 6.1.12" && v.message.contains("real")),
            "real > 32767 must fail PDF/A-1b 6.1.12: {rep_a1}"
        );
        let rep_a2 = check_conformance(&big_real_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            !rep_a2
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.1.13"),
            "40000.5 real must pass PDF/A-2b 6.1.13: {rep_a2}"
        );
    }

    #[test]
    fn pdfa_validates_content_resources_and_opm1_with_icc_cmyk() {
        let base = make_pdfa2b_file(b"0 g 0 0 10 10 re f");
        let page_id = base.page(0).expect("page 0").id().expect("page id");

        // 1. Page referencing undefined /GS99 fails 6.2.2.
        let mut edit_undef = Edit::new(&base);
        let stm_undef = edit_undef.add(Stream::new(Dict::new(), b"/GS99 gs".to_vec()));
        edit_undef
            .update_dict(page_id, |d| d.set("Contents", stm_undef))
            .expect("update");
        let rep_undef = check_conformance(&edit_undef.commit(), Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_undef
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.2" && v.message.contains("GS99")),
            "expected undefined resource 6.2.2 violation: {rep_undef}"
        );

        // 2. Form XObject without own /Resources referencing /GS1 fails 6.2.2.
        let mut edit_form = Edit::new(&base);
        let mut gs_ok = Dict::new();
        gs_ok.set("Type", Object::name("ExtGState"));
        gs_ok.set("OPM", 0);
        let gs_ok_ref = edit_form.add(gs_ok);
        let mut form_dict = Dict::new();
        form_dict.set("Type", Object::name("XObject"));
        form_dict.set("Subtype", Object::name("Form"));
        form_dict.set("FormType", 1);
        form_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
            ],
        );
        let form_ref = edit_form.add(Stream::new(form_dict, b"/GS1 gs".to_vec()));
        let mut xobjs = Dict::new();
        xobjs.set("Fm1", form_ref);
        let mut gstates = Dict::new();
        gstates.set("GS1", gs_ok_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        res.set("ExtGState", gstates);
        let page_stm = edit_form.add(Stream::new(Dict::new(), b"/Fm1 Do".to_vec()));
        edit_form
            .update_dict(page_id, |d| {
                d.set("Resources", res);
                d.set("Contents", page_stm);
            })
            .expect("update");
        let rep_form = check_conformance(&edit_form.commit(), Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_form
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.2" && v.message.contains("own /Resources")),
            "expected missing Form /Resources 6.2.2 violation: {rep_form}"
        );

        // 3. OPM=1 with overprinting and ICCBased CMYK (via DefaultCMYK) fails 6.2.4.2; OPM=0 passes.
        let build_opm_doc = |opm: i64| -> File {
            let mut edit = Edit::new(&base);
            let cmyk_icc = write_profile(&ProfileSpec {
                version: IccVersion::V2,
                description: "CMYK",
                model: ProfileModel::Cmyk,
            });
            let mut icc_d = Dict::new();
            icc_d.set("N", 4);
            icc_d.set("Filter", Object::name("FlateDecode"));
            let icc_ref = edit.add(Stream::new(icc_d, encode_flate(&cmyk_icc, 6)));
            let mut cs_map = Dict::new();
            cs_map.set(
                "DefaultCMYK",
                vec![Object::name("ICCBased"), Object::Reference(icc_ref)],
            );
            let mut gs = Dict::new();
            gs.set("Type", Object::name("ExtGState"));
            gs.set("OP", true);
            gs.set("op", true);
            gs.set("OPM", opm);
            let gs_ref = edit.add(gs);
            let mut gs_map = Dict::new();
            gs_map.set("GS1", gs_ref);
            let mut res = Dict::new();
            res.set("ColorSpace", cs_map);
            res.set("ExtGState", gs_map);
            let stm = edit.add(Stream::new(
                Dict::new(),
                b"/GS1 gs 0 0 0 1 k 0 0 20 20 re f".to_vec(),
            ));
            edit.update_dict(page_id, |d| {
                d.set("Resources", res);
                d.set("Contents", stm);
            })
            .expect("update");
            edit.commit()
        };
        let rep_opm1 = check_conformance(&build_opm_doc(1), Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_opm1
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.4.2" && v.message.contains("OPM=1")),
            "expected OPM=1 6.2.4.2 violation: {rep_opm1}"
        );
        let rep_opm0 = check_conformance(&build_opm_doc(0), Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_opm0.is_conformant(),
            "OPM=0 with ICCBased CMYK must pass 6.2.4.2: {rep_opm0}"
        );
    }

    #[test]
    fn pdfa_validates_ap_r_d_non_btn_subdict_widget_a_and_named_actions() {
        let base = make_pdfa2b_file(b"0 g 0 0 10 10 re f");
        let page_id = base.page(0).expect("page 0").id().expect("page id");
        let mut edit = Edit::new(&base);

        let mut form_dict = Dict::new();
        form_dict.set("Type", Object::name("XObject"));
        form_dict.set("Subtype", Object::name("Form"));
        form_dict.set("FormType", 1);
        form_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
            ],
        );
        form_dict.set("Resources", Dict::new());
        let ap_stream = edit.add(Stream::new(form_dict, Vec::new()));

        // Non-Btn Widget with /AP /R, /AP /N subdictionary, and forbidden /A action.
        let mut n_sub = Dict::new();
        n_sub.set("On", ap_stream);
        let mut ap = Dict::new();
        ap.set("N", n_sub);
        ap.set("R", ap_stream);
        let mut go_to = Dict::new();
        go_to.set("S", Object::name("GoTo"));
        let mut widget = Dict::new();
        widget.set("Type", Object::name("Annot"));
        widget.set("Subtype", Object::name("Widget"));
        widget.set("FT", Object::name("Tx"));
        widget.set("F", 4);
        widget.set("AS", Object::name("On"));
        widget.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(40),
                Object::Int(20),
            ],
        );
        widget.set("AP", ap);
        widget.set("A", go_to);
        let widget_ref = edit.add(widget);

        // Link with inline forbidden Named action (/Print) and SetOCGState.
        let mut bad_named = Dict::new();
        bad_named.set("S", Object::name("Named"));
        bad_named.set("N", Object::name("Print"));
        let mut link = Dict::new();
        link.set("Type", Object::name("Annot"));
        link.set("Subtype", Object::name("Link"));
        link.set("F", 4);
        link.set(
            "Rect",
            vec![
                Object::Int(50),
                Object::Int(0),
                Object::Int(90),
                Object::Int(20),
            ],
        );
        link.set("A", bad_named);
        let link_ref = edit.add(link);

        edit.update_dict(page_id, |d| {
            d.set(
                "Annots",
                vec![Object::Reference(widget_ref), Object::Reference(link_ref)],
            );
        })
        .expect("update page");
        let rep = check_conformance(&edit.commit(), Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.3.3" && v.message.contains("no /R or /D")),
            "expected /AP /R violation in PDF/A-2b: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.3.3" && v.message.contains("non-Btn")),
            "expected non-Btn /AP /N subdict violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.4.1" && v.message.contains("/A action")),
            "expected Widget /A 6.4.1 violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.5.1" && v.message.contains("Print")),
            "expected Named /Print 6.5.1 violation: {rep}"
        );

        // Clean Btn Widget with /AP /N subdict + /AS and Link with /Named /NextPage must pass.
        let mut edit_ok = Edit::new(&base);
        let ap_ok = edit_ok.add(Stream::new(
            {
                let mut d = Dict::new();
                d.set("Type", Object::name("XObject"));
                d.set("Subtype", Object::name("Form"));
                d.set("FormType", 1);
                d.set(
                    "BBox",
                    vec![
                        Object::Int(0),
                        Object::Int(0),
                        Object::Int(20),
                        Object::Int(20),
                    ],
                );
                d.set("Resources", Dict::new());
                d
            },
            Vec::new(),
        ));
        let mut btn_n = Dict::new();
        btn_n.set("Yes", ap_ok);
        btn_n.set("Off", ap_ok);
        let mut btn_ap = Dict::new();
        btn_ap.set("N", btn_n);
        let mut btn = Dict::new();
        btn.set("Type", Object::name("Annot"));
        btn.set("Subtype", Object::name("Widget"));
        btn.set("FT", Object::name("Btn"));
        btn.set("F", 4);
        btn.set("AS", Object::name("Yes"));
        btn.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
            ],
        );
        btn.set("AP", btn_ap);
        let btn_ref = edit_ok.add(btn);

        let mut ok_named = Dict::new();
        ok_named.set("S", Object::name("Named"));
        ok_named.set("N", Object::name("NextPage"));
        let mut ok_link = Dict::new();
        ok_link.set("Type", Object::name("Annot"));
        ok_link.set("Subtype", Object::name("Link"));
        ok_link.set("F", 4);
        ok_link.set(
            "Rect",
            vec![
                Object::Int(50),
                Object::Int(0),
                Object::Int(90),
                Object::Int(20),
            ],
        );
        ok_link.set("A", ok_named);
        let ok_link_ref = edit_ok.add(ok_link);

        edit_ok
            .update_dict(page_id, |d| {
                d.set(
                    "Annots",
                    vec![Object::Reference(btn_ref), Object::Reference(ok_link_ref)],
                );
            })
            .expect("update ok page");
        let rep_ok = check_conformance(&edit_ok.commit(), Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_ok.is_conformant(),
            "Btn /AP /N subdict and Named /NextPage must pass PDF/A-2b: {rep_ok}"
        );
    }

    #[test]
    fn pdfa_validates_font_glyph_widths_and_notdef() {
        let fonts_lib = rupdf_font::FontLibrary::bundled();
        let font = fonts_lib
            .standard14_without_system("Helvetica")
            .expect("bundled Helvetica");
        let font_bytes = font.to_bytes().expect("embeddable font bytes");
        let gid_a = font.glyph_for_name("A").expect("glyph A");
        let exact_w = (f64::from(font.advance(gid_a, WritingMode::Horizontal)) * 1000.0).round();

        let build_font_doc = |declared_w: f64, text_cmd: &[u8]| -> File {
            let base = make_pdfa2b_file(b"0 g");
            let page_id = base.page(0).expect("page 0").id().expect("page id");
            let mut edit = Edit::new(&base);

            let mut fstream_d = Dict::new();
            fstream_d.set("Subtype", Object::name("OpenType"));
            fstream_d.set("Filter", Object::name("FlateDecode"));
            let fstream_ref = edit.add(Stream::new(fstream_d, encode_flate(&font_bytes, 6)));

            let mut fd = Dict::new();
            fd.set("Type", Object::name("FontDescriptor"));
            fd.set("FontName", Object::name("TestHelv"));
            fd.set("Flags", 32);
            fd.set("FontFile3", fstream_ref);
            let fd_ref = edit.add(fd);

            let mut enc = Dict::new();
            enc.set("Type", Object::name("Encoding"));
            enc.set("BaseEncoding", Object::name("WinAnsiEncoding"));
            enc.set("Differences", vec![Object::Int(1), Object::name(".notdef")]);

            let mut font_d = Dict::new();
            font_d.set("Type", Object::name("Font"));
            font_d.set("Subtype", Object::name("Type1"));
            font_d.set("BaseFont", Object::name("TestHelv"));
            font_d.set("Encoding", enc);
            font_d.set("FirstChar", 65);
            font_d.set("LastChar", 65);
            font_d.set("Widths", vec![Object::Int(declared_w as i64)]);
            font_d.set("FontDescriptor", fd_ref);
            let font_ref = edit.add(font_d);

            let mut f_res = Dict::new();
            f_res.set("F1", font_ref);
            let mut res = Dict::new();
            res.set("Font", f_res);
            let content_ref = edit.add(Stream::new(Dict::new(), text_cmd.to_vec()));
            edit.update_dict(page_id, |d| {
                d.set("Resources", res);
                d.set("Contents", content_ref);
            })
            .expect("update page");
            edit.commit()
        };

        // Matching width passes cleanly.
        let ok_doc = build_font_doc(exact_w, b"BT /F1 12 Tf (A) Tj ET");
        let rep_ok = check_conformance(&ok_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_ok.is_conformant(),
            "exact font width must pass PDF/A-2b: {rep_ok}"
        );

        // Mismatched width fails 6.2.11.5.
        let bad_w_doc = build_font_doc(exact_w + 150.0, b"BT /F1 12 Tf (A) Tj ET");
        let rep_w = check_conformance(&bad_w_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_w
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.11.5"),
            "mismatched glyph width must fail 6.2.11.5: {rep_w}"
        );

        // Rendering .notdef glyph fails 6.2.11.8 in PDF/A-2b.
        let notdef_doc = build_font_doc(exact_w, b"BT /F1 12 Tf <01> Tj ET");
        let rep_nd = check_conformance(&notdef_doc, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            rep_nd
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.11.8"),
            ".notdef reference must fail 6.2.11.8: {rep_nd}"
        );
    }

    #[test]
    fn pdfua1_validates_7_2_lang_and_containment_and_7_18_1_widget_annot() {
        let mut edit = Edit::new(&File::empty());

        // Visible Widget form field inside <P> (wrong tag, needs <Form>) and missing /TU & /Contents.
        let mut widget = Dict::new();
        widget.set("Type", Object::name("Annot"));
        widget.set("Subtype", Object::name("Widget"));
        widget.set("FT", Object::name("Tx"));
        widget.set("F", 4);
        widget.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(50),
                Object::Int(20),
            ],
        );
        let widget_ref = edit.add(widget);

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
        page.set("Annots", vec![Object::Reference(widget_ref)]);
        // Nested Artifact inside MCID + text painted in MCID 0 without /Lang.
        let content = edit.add(Stream::new(
            Dict::new(),
            b"/P << /MCID 0 >> BDC /Artifact BMC EMC BT (hi) Tj ET EMC".to_vec(),
        ));
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");

        let mut objr = Dict::new();
        objr.set("Type", Object::name("OBJR"));
        objr.set("Obj", widget_ref);

        // <P> carrying MCID 0 (no /Lang on Catalog or <P>) and OBJR to Widget.
        let mut p_se = Dict::new();
        p_se.set("Type", Object::name("StructElem"));
        p_se.set("S", Object::name("P"));
        p_se.set("Pg", page_id);
        p_se.set("K", vec![Object::Int(0), Object::from(objr)]);
        let p_ref = edit.add(p_se);

        // Sibling <Span> with /Lang so struct_info.has_lang is true, isolating per-MCID 7.2 check!
        let mut span_se = Dict::new();
        span_se.set("Type", Object::name("StructElem"));
        span_se.set("S", Object::name("Span"));
        span_se.set("Lang", PdfString::from_text("en-US"));
        let span_ref = edit.add(span_se);

        // Invalid parent-child: <Table> directly containing <P> (missing <TR>/<TD>).
        let mut bad_p = Dict::new();
        bad_p.set("Type", Object::name("StructElem"));
        bad_p.set("S", Object::name("P"));
        let bad_p_ref = edit.add(bad_p);
        let mut table_se = Dict::new();
        table_se.set("Type", Object::name("StructElem"));
        table_se.set("S", Object::name("Table"));
        table_se.set("K", bad_p_ref);
        let table_ref = edit.add(table_se);

        let mut doc_se = Dict::new();
        doc_se.set("Type", Object::name("StructElem"));
        doc_se.set("S", Object::name("Document"));
        doc_se.set(
            "K",
            vec![
                Object::Reference(p_ref),
                Object::Reference(span_ref),
                Object::Reference(table_ref),
            ],
        );
        let doc_ref = edit.add(doc_se);

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        let sr_ref = edit.add(sr);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        let mut vp = Dict::new();
        vp.set("DisplayDocTitle", true);
        edit.update_root(|root| {
            root.set("MarkInfo", mark_info);
            root.set("ViewerPreferences", vp);
            root.set("StructTreeRoot", sr_ref);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("UA Test".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let rep = check_conformance(&edit.commit(), Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.2" && v.message.contains("natural language")),
            "expected per-MCID missing /Lang 7.2 violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.2" && v.message.contains("invalid parent")),
            "expected <Table> -> <P> containment 7.2 violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.1" && v.message.contains("nests /Artifact")),
            "expected nested /Artifact inside /MCID violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.18.4" && v.message.contains("<Form>")),
            "expected Widget inside <Form> 7.18.4 violation: {rep}"
        );
        assert!(
            rep.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.18.1" && v.message.contains("/TU")),
            "expected Widget missing /TU 7.18.1 violation: {rep}"
        );
    }

    #[test]
    fn pdfua1_accepts_nested_list_and_marked_content_alt_for_figure_and_formula() {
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
            b"/Figure << /MCID 0 /Alt (Bar chart) >> BDC 0 g 0 0 10 10 re f EMC\n\
              /Formula << /MCID 1 /ActualText (E = mc^2) >> BDC 0 g 15 0 10 10 re f EMC"
                .to_vec(),
        ));
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");

        // 7.3-t01-pass-c / 7.7-t01-pass-c: Figure & Formula with marked-content /Alt & /ActualText.
        let mut fig = Dict::new();
        fig.set("Type", Object::name("StructElem"));
        fig.set("S", Object::name("Figure"));
        fig.set("Pg", page_id);
        fig.set("K", 0);
        let fig_ref = edit.add(fig);

        let mut formula = Dict::new();
        formula.set("Type", Object::name("StructElem"));
        formula.set("S", Object::name("Formula"));
        formula.set("Pg", page_id);
        formula.set("K", 1);
        let formula_ref = edit.add(formula);

        // 7.2-t17-pass-g: nested <L> directly inside <L>.
        let mut inner_lbody = Dict::new();
        inner_lbody.set("Type", Object::name("StructElem"));
        inner_lbody.set("S", Object::name("LBody"));
        let inner_lbody_ref = edit.add(inner_lbody);
        let mut inner_li = Dict::new();
        inner_li.set("Type", Object::name("StructElem"));
        inner_li.set("S", Object::name("LI"));
        inner_li.set("K", inner_lbody_ref);
        let inner_li_ref = edit.add(inner_li);
        let mut inner_l = Dict::new();
        inner_l.set("Type", Object::name("StructElem"));
        inner_l.set("S", Object::name("L"));
        inner_l.set("K", inner_li_ref);
        let inner_l_ref = edit.add(inner_l);
        let mut outer_l = Dict::new();
        outer_l.set("Type", Object::name("StructElem"));
        outer_l.set("S", Object::name("L"));
        outer_l.set("K", inner_l_ref);
        let outer_l_ref = edit.add(outer_l);

        let mut doc_se = Dict::new();
        doc_se.set("Type", Object::name("StructElem"));
        doc_se.set("S", Object::name("Document"));
        doc_se.set(
            "K",
            vec![
                Object::Reference(fig_ref),
                Object::Reference(formula_ref),
                Object::Reference(outer_l_ref),
            ],
        );
        let doc_ref = edit.add(doc_se);

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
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
        xmp.title = Some("Valid Nested List & Descriptions".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let rep = check_conformance(&edit.commit(), Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            rep.is_conformant(),
            "nested L inside L and Figure/Formula with BDC Alt/ActualText must pass PDF/UA-1: {rep}"
        );
    }

    #[test]
    fn pdfua1_catches_new_clauses_table_grid_note_ocg_filespec_annots_xfa_and_xobject() {
        let mut edit = Edit::new(&File::empty());

        // Form XObject with MCID invoked twice (7.20) + a second Reference Form XObject with /Ref.
        let mut tagged_form_d = Dict::new();
        tagged_form_d.set("Type", Object::name("XObject"));
        tagged_form_d.set("Subtype", Object::name("Form"));
        tagged_form_d.set("FormType", 1);
        tagged_form_d.set("StructParents", 1);
        tagged_form_d.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
            ],
        );
        let tagged_form_ref = edit.add(Stream::new(
            tagged_form_d,
            b"/P << /MCID 0 >> BDC 0 g 0 0 5 5 re f EMC".to_vec(),
        ));

        let mut ref_form_d = Dict::new();
        ref_form_d.set("Type", Object::name("XObject"));
        ref_form_d.set("Subtype", Object::name("Form"));
        ref_form_d.set("FormType", 1);
        ref_form_d.set("Ref", Dict::new());
        let _ref_form_ref = edit.add(Stream::new(ref_form_d, Vec::new()));

        // TrapNet annotation (7.18.2) and PrinterMark annotation tagged via OBJR (7.18.8).
        let mut trapnet = Dict::new();
        trapnet.set("Type", Object::name("Annot"));
        trapnet.set("Subtype", Object::name("TrapNet"));
        trapnet.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(10),
                Object::Int(10),
            ],
        );
        let trapnet_ref = edit.add(trapnet);

        let mut pmark = Dict::new();
        pmark.set("Type", Object::name("Annot"));
        pmark.set("Subtype", Object::name("PrinterMark"));
        pmark.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(10),
                Object::Int(10),
            ],
        );
        let pmark_ref = edit.add(pmark);

        // MediaClipData missing /CT and /Alt (7.18.6.2).
        let mut mcd = Dict::new();
        mcd.set("Type", Object::name("MediaClip"));
        mcd.set("S", Object::name("MCD"));
        let _mcd_ref = edit.add(mcd);

        let mut xobjs = Dict::new();
        xobjs.set("Fm1", tagged_form_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        let content = edit.add(Stream::new(Dict::new(), b"/Fm1 Do /Fm1 Do".to_vec()));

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
        page.set("Resources", res);
        page.set("Contents", content);
        page.set(
            "Annots",
            vec![Object::Reference(trapnet_ref), Object::Reference(pmark_ref)],
        );
        edit.insert_page(0, page).expect("page");
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");

        // Irregular table (row 0 has 1 TH without /Scope, row 1 has 2 TDs) + THead without TBody.
        let mut th = Dict::new();
        th.set("Type", Object::name("StructElem"));
        th.set("S", Object::name("TH"));
        let th_ref = edit.add(th);
        let mut tr1 = Dict::new();
        tr1.set("Type", Object::name("StructElem"));
        tr1.set("S", Object::name("TR"));
        tr1.set("K", th_ref);
        let tr1_ref = edit.add(tr1);
        let mut thead = Dict::new();
        thead.set("Type", Object::name("StructElem"));
        thead.set("S", Object::name("THead"));
        thead.set("K", tr1_ref);
        let thead_ref = edit.add(thead);

        let mut td1 = Dict::new();
        td1.set("Type", Object::name("StructElem"));
        td1.set("S", Object::name("TD"));
        let td1_ref = edit.add(td1);
        let mut td2 = Dict::new();
        td2.set("Type", Object::name("StructElem"));
        td2.set("S", Object::name("TD"));
        let td2_ref = edit.add(td2);
        let mut tr2 = Dict::new();
        tr2.set("Type", Object::name("StructElem"));
        tr2.set("S", Object::name("TR"));
        tr2.set(
            "K",
            vec![Object::Reference(td1_ref), Object::Reference(td2_ref)],
        );
        let tr2_ref = edit.add(tr2);

        let mut table = Dict::new();
        table.set("Type", Object::name("StructElem"));
        table.set("S", Object::name("Table"));
        table.set(
            "K",
            vec![Object::Reference(thead_ref), Object::Reference(tr2_ref)],
        );
        let table_ref = edit.add(table);

        // Two unnumbered <H> siblings under <Document> (7.4.4).
        let mut h_a = Dict::new();
        h_a.set("Type", Object::name("StructElem"));
        h_a.set("S", Object::name("H"));
        let h_a_ref = edit.add(h_a);
        let mut h_b = Dict::new();
        h_b.set("Type", Object::name("StructElem"));
        h_b.set("S", Object::name("H"));
        let h_b_ref = edit.add(h_b);

        // Two <Note> elements: one missing /ID, two sharing duplicate /ID (7.9).
        let mut note_no_id = Dict::new();
        note_no_id.set("Type", Object::name("StructElem"));
        note_no_id.set("S", Object::name("Note"));
        let note_no_id_ref = edit.add(note_no_id);

        let mut objr_pm = Dict::new();
        objr_pm.set("Type", Object::name("OBJR"));
        objr_pm.set("Obj", pmark_ref);
        let mut p_pm = Dict::new();
        p_pm.set("Type", Object::name("StructElem"));
        p_pm.set("S", Object::name("P"));
        p_pm.set("Pg", page_id);
        p_pm.set("K", vec![Object::Int(0), Object::from(objr_pm)]);
        let p_pm_ref = edit.add(p_pm);

        let mut doc_se = Dict::new();
        doc_se.set("Type", Object::name("StructElem"));
        doc_se.set("S", Object::name("Document"));
        doc_se.set(
            "K",
            vec![
                Object::Reference(table_ref),
                Object::Reference(h_a_ref),
                Object::Reference(h_b_ref),
                Object::Reference(note_no_id_ref),
                Object::Reference(p_pm_ref),
            ],
        );
        let doc_ref = edit.add(doc_se);
        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        let sr_ref = edit.add(sr);

        // Dynamic XFA (7.15).
        let xfa_stream = edit.add(Stream::new(
            Dict::new(),
            b"<xdp><config><acrobat><acrobat7><dynamicRender>required</dynamicRender></acrobat7></acrobat></config></xdp>".to_vec(),
        ));
        let mut acro = Dict::new();
        acro.set("XFA", xfa_stream);

        // OCG /OCProperties /D missing /Name and carrying /AS (7.10).
        let mut oc_d = Dict::new();
        oc_d.set("AS", Vec::<Object>::new());
        let mut oc_props = Dict::new();
        oc_props.set("D", oc_d);

        // Embedded Filespec missing /UF (7.11).
        let ef_stream = edit.add(Stream::new(Dict::new(), b"hi".to_vec()));
        let mut ef = Dict::new();
        ef.set("F", ef_stream);
        let mut fs_dict = Dict::new();
        fs_dict.set("Type", Object::name("Filespec"));
        fs_dict.set("F", PdfString::from_text("note.txt"));
        fs_dict.set("EF", ef);
        let fs_ref = edit.add(fs_dict);
        let mut ef_tree = Dict::new();
        ef_tree.set(
            "Names",
            vec![
                Object::from(PdfString::from_text("note.txt")),
                Object::Reference(fs_ref),
            ],
        );
        let mut names_dict = Dict::new();
        names_dict.set("EmbeddedFiles", ef_tree);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        let mut vp = Dict::new();
        vp.set("DisplayDocTitle", true);
        edit.update_root(|root| {
            root.set("MarkInfo", mark_info);
            root.set("ViewerPreferences", vp);
            root.set("Lang", PdfString::from_text("en-US"));
            root.set("StructTreeRoot", sr_ref);
            root.set("AcroForm", acro);
            root.set("OCProperties", oc_props);
            root.set("Names", names_dict);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("Clause Coverage Test".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let rep = check_conformance(&edit.commit(), Conformance::pdf_ua(PdfUaLevel::Ua1));
        for expected_clause in [
            "ISO 14289-1, 7.2",
            "ISO 14289-1, 7.4.4",
            "ISO 14289-1, 7.5",
            "ISO 14289-1, 7.9",
            "ISO 14289-1, 7.10",
            "ISO 14289-1, 7.11",
            "ISO 14289-1, 7.15",
            "ISO 14289-1, 7.18.2",
            "ISO 14289-1, 7.18.6.2",
            "ISO 14289-1, 7.18.8",
            "ISO 14289-1, 7.20",
        ] {
            assert!(
                rep.violations.iter().any(|v| v.clause == expected_clause),
                "expected {expected_clause} violation in report: {rep}"
            );
        }
    }

    #[test]
    fn pdfua2_uses_only_iso_14289_2_clauses_and_catches_namespace_h_list_formula_and_sd_rules() {
        let base = make_pdfa4_file(true, false, &[]);
        let mut edit = Edit::new(&base);
        let page_id = base.page(0).expect("page 0").id().expect("page id");

        // Internal GoTo link missing /SD (8.8) + bookmark missing /SD (8.8) + FileAttachment missing /AFRelationship (8.9.2.4.10).
        let mut goto_act = Dict::new();
        goto_act.set("S", Object::name("GoTo"));
        goto_act.set("D", vec![Object::Reference(page_id), Object::name("Fit")]);
        let mut link_annot = Dict::new();
        link_annot.set("Type", Object::name("Annot"));
        link_annot.set("Subtype", Object::name("Link"));
        link_annot.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(50),
                Object::Int(15),
            ],
        );
        link_annot.set("A", goto_act.clone());
        let link_ref = edit.add(link_annot);

        let mut fa_fs = Dict::new();
        fa_fs.set("Type", Object::name("Filespec"));
        fa_fs.set("UF", PdfString::from_text("a.txt"));
        let mut fa_annot = Dict::new();
        fa_annot.set("Type", Object::name("Annot"));
        fa_annot.set("Subtype", Object::name("FileAttachment"));
        fa_annot.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
                Object::Int(40),
            ],
        );
        fa_annot.set("FS", fa_fs);
        let fa_ref = edit.add(fa_annot);

        edit.update_dict(page_id, |d| {
            d.set(
                "Annots",
                vec![Object::Reference(link_ref), Object::Reference(fa_ref)],
            );
        })
        .expect("page annots");

        let mut outline_item = Dict::new();
        outline_item.set("Title", PdfString::from_text("Intro"));
        outline_item.set("A", goto_act);
        let outline_item_ref = edit.add(outline_item);
        let mut outlines = Dict::new();
        outlines.set("First", outline_item_ref);
        outlines.set("Last", outline_item_ref);
        let outlines_ref = edit.add(outlines);

        // Unnumbered <H> (8.2.5.12), labeled <L> without /ListNumbering (8.2.5.25),
        // <Formula> without /Alt or MathML /AF (8.2.5.29), and <Document> missing PDF 2.0 /NS (8.2.5.2).
        let mut h_el = Dict::new();
        h_el.set("Type", Object::name("StructElem"));
        h_el.set("S", Object::name("H"));
        let h_ref = edit.add(h_el);

        let mut lbl_el = Dict::new();
        lbl_el.set("Type", Object::name("StructElem"));
        lbl_el.set("S", Object::name("Lbl"));
        let lbl_ref = edit.add(lbl_el);
        let mut li_el = Dict::new();
        li_el.set("Type", Object::name("StructElem"));
        li_el.set("S", Object::name("LI"));
        li_el.set("K", lbl_ref);
        let li_ref = edit.add(li_el);
        let mut l_el = Dict::new();
        l_el.set("Type", Object::name("StructElem"));
        l_el.set("S", Object::name("L"));
        l_el.set("K", li_ref);
        let l_ref = edit.add(l_el);

        let mut formula_el = Dict::new();
        formula_el.set("Type", Object::name("StructElem"));
        formula_el.set("S", Object::name("Formula"));
        let formula_ref = edit.add(formula_el);

        let mut doc_el = Dict::new();
        doc_el.set("Type", Object::name("StructElem"));
        doc_el.set("S", Object::name("Document"));
        doc_el.set(
            "K",
            vec![
                Object::Reference(h_ref),
                Object::Reference(l_ref),
                Object::Reference(formula_ref),
            ],
        );
        let doc_ref = edit.add(doc_el);

        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        let sr_ref = edit.add(sr);

        let mut mark_info = Dict::new();
        mark_info.set("Marked", true);
        edit.update_root(|root| {
            root.set("MarkInfo", mark_info);
            root.set("Lang", PdfString::from_text("en-US"));
            root.set("StructTreeRoot", sr_ref);
            root.set("Outlines", outlines_ref);
        });
        let mut xmp = XmpPacket::new();
        xmp.title = Some("UA-2 Checks".to_owned());
        xmp.pdfua_part = Some(2);
        xmp.pdfua_rev = Some("2024".to_owned());
        xmp.write_to_edit(&mut edit);

        let rep = check_conformance(&edit.commit(), Conformance::pdf_ua(PdfUaLevel::Ua2));
        assert!(
            rep.violations
                .iter()
                .all(|v| v.clause.starts_with("ISO 14289-2,")),
            "PDF/UA-2 mode must NEVER emit ISO 14289-1 clauses: {rep}"
        );
        for expected_clause in [
            "ISO 14289-2, 8.2.5.2",
            "ISO 14289-2, 8.2.5.12",
            "ISO 14289-2, 8.2.5.25",
            "ISO 14289-2, 8.2.5.29",
            "ISO 14289-2, 8.8",
            "ISO 14289-2, 8.9.2.4.10",
            "ISO 14289-2, 8.11.2",
        ] {
            assert!(
                rep.violations.iter().any(|v| v.clause == expected_clause),
                "expected {expected_clause} violation in PDF/UA-2 report: {rep}"
            );
        }
    }

    #[test]
    fn pdfa1_and_pdfua_validate_charset_cidset_cmap_and_truetype_encoding() {
        let mut edit = Edit::new(&File::empty());

        // 1. Minimal embedded Type 1 subset font with incomplete /CharSet (missing /B).
        let raw_t1 = b"%!PS-AdobeFont-1.0: SubT1 001.000\n\
            /FontName /SubT1 def\n\
            /FontType 1 def\n\
            /FontMatrix [0.001 0 0 0.001 0 0] def\n\
            /FontBBox [0 0 500 700] def\n\
            /lenIV -1 def\n\
            /CharStrings 3 dict dup begin\n\
            /.notdef 1 RD \x0e ND\n\
            /A 1 RD \x0e ND\n\
            /B 1 RD \x0e ND\n\
            end\n"
            .to_vec();
        let mut t1_stream_dict = Dict::new();
        t1_stream_dict.set("Length1", raw_t1.len() as i64);
        t1_stream_dict.set("Length2", 0);
        t1_stream_dict.set("Length3", 0);
        let t1_file_ref = edit.add(Stream::new(t1_stream_dict, raw_t1));
        let mut t1_fd = Dict::new();
        t1_fd.set("Type", Object::name("FontDescriptor"));
        t1_fd.set("FontName", Object::name("ABCDEF+SubT1"));
        t1_fd.set("Flags", 32);
        t1_fd.set("FontFile", t1_file_ref);
        t1_fd.set("CharSet", PdfString::from_text("/A"));
        let t1_fd_ref = edit.add(t1_fd);
        let mut t1_font = Dict::new();
        t1_font.set("Type", Object::name("Font"));
        t1_font.set("Subtype", Object::name("Type1"));
        t1_font.set("BaseFont", Object::name("ABCDEF+SubT1"));
        t1_font.set("Encoding", Object::name("WinAnsiEncoding"));
        t1_font.set("FontDescriptor", t1_fd_ref);
        let t1_font_ref = edit.add(t1_font);

        // 2. Non-symbolic TrueType font with forbidden /Encoding /StandardEncoding (7.21.6 / 8.4.5.7).
        let dummy_ttf_ref = edit.add(Stream::new(Dict::new(), b"not-a-ttf".to_vec()));
        let mut tt_fd = Dict::new();
        tt_fd.set("Type", Object::name("FontDescriptor"));
        tt_fd.set("FontName", Object::name("BadTT"));
        tt_fd.set("Flags", 32);
        tt_fd.set("FontFile2", dummy_ttf_ref);
        let tt_fd_ref = edit.add(tt_fd);
        let mut tt_font = Dict::new();
        tt_font.set("Type", Object::name("Font"));
        tt_font.set("Subtype", Object::name("TrueType"));
        tt_font.set("BaseFont", Object::name("BadTT"));
        tt_font.set("Encoding", Object::name("StandardEncoding"));
        tt_font.set("FontDescriptor", tt_fd_ref);
        let tt_font_ref = edit.add(tt_font);

        // 3. Type0 font referencing non-predefined CMap /CustomCMap without embedding it (7.21.3.3).
        let mut t0_font = Dict::new();
        t0_font.set("Type", Object::name("Font"));
        t0_font.set("Subtype", Object::name("Type0"));
        t0_font.set("BaseFont", Object::name("BadT0"));
        t0_font.set("Encoding", Object::name("CustomCMap"));
        let t0_font_ref = edit.add(t0_font);

        let mut fonts = Dict::new();
        fonts.set("F1", t1_font_ref);
        fonts.set("F2", tt_font_ref);
        fonts.set("F3", t0_font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content = edit.add(Stream::new(
            Dict::new(),
            b"/P << /MCID 0 >> BDC BT /F1 12 Tf (AB) Tj /F2 12 Tf (A) Tj /F3 12 Tf <0041> Tj ET EMC"
                .to_vec(),
        ));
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
        page.set("Resources", res);
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");

        let doc = edit.commit();
        let ua1 = check_conformance(&doc, Conformance::pdf_ua(PdfUaLevel::Ua1));
        for clause in [
            "ISO 14289-1, 7.21.3.3",
            "ISO 14289-1, 7.21.4.2",
            "ISO 14289-1, 7.21.6",
        ] {
            assert!(
                ua1.violations.iter().any(|v| v.clause == clause),
                "expected {clause} violation in PDF/UA-1 report: {ua1}"
            );
        }
        let pdfa1 = check_conformance(&doc, Conformance::pdf_a(PdfALevel::A1b));
        assert!(
            pdfa1
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-1, 6.3.5" && v.message.contains("/CharSet")),
            "expected incomplete /CharSet to fail ISO 19005-1, 6.3.5: {pdfa1}"
        );
    }

    #[test]
    fn verapdf_fp_guards_cover_nonsubset_charset_single_axis_tables_and_outer_mc_alt() {
        // 1. Non-subset Type 1 font with extra/missing /CharSet must NOT fail ISO 19005-1 6.3.5.
        let mut edit = Edit::new(&File::empty());
        let raw_t1 = b"%!PS-AdobeFont-1.0: FullT1 001.000\n\
            /FontName /FullT1 def\n\
            /FontType 1 def\n\
            /FontMatrix [0.001 0 0 0.001 0 0] def\n\
            /FontBBox [0 0 500 700] def\n\
            /lenIV -1 def\n\
            /CharStrings 3 dict dup begin\n\
            /.notdef 1 RD \x0e ND\n\
            /A 1 RD \x0e ND\n\
            /x 1 RD \x0e ND\n\
            end\n"
            .to_vec();
        let mut t1_sd = Dict::new();
        t1_sd.set("Length1", raw_t1.len() as i64);
        t1_sd.set("Length2", 0);
        t1_sd.set("Length3", 0);
        let t1_file_ref = edit.add(Stream::new(t1_sd, raw_t1));
        let mut t1_fd = Dict::new();
        t1_fd.set("Type", Object::name("FontDescriptor"));
        t1_fd.set("FontName", Object::name("FullT1"));
        t1_fd.set("Flags", 32);
        t1_fd.set("FontFile", t1_file_ref);
        t1_fd.set("CharSet", PdfString::from_text("/A/z"));
        let t1_fd_ref = edit.add(t1_fd);
        let mut t1_font = Dict::new();
        t1_font.set("Type", Object::name("Font"));
        t1_font.set("Subtype", Object::name("Type1"));
        t1_font.set("BaseFont", Object::name("FullT1"));
        t1_font.set("Encoding", Object::name("WinAnsiEncoding"));
        t1_font.set("FontDescriptor", t1_fd_ref);
        let t1_font_ref = edit.add(t1_font);
        let mut fonts = Dict::new();
        fonts.set("F1", t1_font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content = edit.add(Stream::new(
            Dict::new(),
            b"/Span << /ActualText (Diagram) >> BDC /Figure << /MCID 0 >> BDC BT /F1 12 Tf (A) Tj ET EMC EMC"
                .to_vec(),
        ));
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
        page.set("Resources", res);
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");

        // Regular first-row TH table without /Scope + Figure without /Pg covered by outer /Span /ActualText.
        let make_cell = |e: &mut Edit, tag: &str| {
            let mut d = Dict::new();
            d.set("Type", Object::name("StructElem"));
            d.set("S", Object::name(tag));
            e.add(d)
        };
        let th1 = make_cell(&mut edit, "TH");
        let th2 = make_cell(&mut edit, "TH");
        let td1 = make_cell(&mut edit, "TD");
        let td2 = make_cell(&mut edit, "TD");
        let mut tr1 = Dict::new();
        tr1.set("Type", Object::name("StructElem"));
        tr1.set("S", Object::name("TR"));
        tr1.set("K", vec![Object::Reference(th1), Object::Reference(th2)]);
        let tr1_ref = edit.add(tr1);
        let mut tr2 = Dict::new();
        tr2.set("Type", Object::name("StructElem"));
        tr2.set("S", Object::name("TR"));
        tr2.set("K", vec![Object::Reference(td1), Object::Reference(td2)]);
        let tr2_ref = edit.add(tr2);
        let mut tbl = Dict::new();
        tbl.set("Type", Object::name("StructElem"));
        tbl.set("S", Object::name("Table"));
        tbl.set(
            "K",
            vec![Object::Reference(tr1_ref), Object::Reference(tr2_ref)],
        );
        let tbl_ref = edit.add(tbl);

        // Figure omitting /Pg, covered by outer /Span << /ActualText (Diagram) >> BDC on page 0.
        let mut fig = Dict::new();
        fig.set("Type", Object::name("StructElem"));
        fig.set("S", Object::name("Figure"));
        fig.set("K", Object::Int(0));
        let fig_ref = edit.add(fig);

        let mut doc_el = Dict::new();
        doc_el.set("Type", Object::name("StructElem"));
        doc_el.set("S", Object::name("Document"));
        doc_el.set(
            "K",
            vec![Object::Reference(tbl_ref), Object::Reference(fig_ref)],
        );
        let doc_ref = edit.add(doc_el);
        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        let sr_ref = edit.add(sr);
        edit.update_root(|r| r.set("StructTreeRoot", sr_ref));

        let doc = edit.commit();
        let pdfa1 = check_conformance(&doc, Conformance::pdf_a(PdfALevel::A1b));
        assert!(
            !pdfa1
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-1, 6.3.5" && v.message.contains("/CharSet")),
            "non-subset Type 1 font must not trigger 6.3.5 /CharSet FP: {pdfa1}"
        );
        let ua1 = check_conformance(&doc, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            !ua1.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.5"),
            "regular first-row TH table must not trigger 7.5 FP: {ua1}"
        );
        assert!(
            !ua1.violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.3"),
            "Figure covered by outer /Span /ActualText must not trigger 7.3 FP: {ua1}"
        );

        // 2. Two-axis (row 0 + col 0) TH table without /Scope MUST still fail ISO 14289-1 7.5.
        let mut edit2 = Edit::new(&doc);
        let th_r0c0 = make_cell(&mut edit2, "TH");
        let th_r0c1 = make_cell(&mut edit2, "TH");
        let th_r1c0 = make_cell(&mut edit2, "TH");
        let td_r1c1 = make_cell(&mut edit2, "TD");
        let mut r0 = Dict::new();
        r0.set("Type", Object::name("StructElem"));
        r0.set("S", Object::name("TR"));
        r0.set(
            "K",
            vec![Object::Reference(th_r0c0), Object::Reference(th_r0c1)],
        );
        let r0_ref = edit2.add(r0);
        let mut r1 = Dict::new();
        r1.set("Type", Object::name("StructElem"));
        r1.set("S", Object::name("TR"));
        r1.set(
            "K",
            vec![Object::Reference(th_r1c0), Object::Reference(td_r1c1)],
        );
        let r1_ref = edit2.add(r1);
        let mut ambig_tbl = Dict::new();
        ambig_tbl.set("Type", Object::name("StructElem"));
        ambig_tbl.set("S", Object::name("Table"));
        ambig_tbl.set(
            "K",
            vec![Object::Reference(r0_ref), Object::Reference(r1_ref)],
        );
        let ambig_ref = edit2.add(ambig_tbl);
        let mut doc2_el = Dict::new();
        doc2_el.set("Type", Object::name("StructElem"));
        doc2_el.set("S", Object::name("Document"));
        doc2_el.set("K", ambig_ref);
        let doc2_ref = edit2.add(doc2_el);
        let mut sr2 = Dict::new();
        sr2.set("Type", Object::name("StructTreeRoot"));
        sr2.set("K", doc2_ref);
        let sr2_ref = edit2.add(sr2);
        edit2.update_root(|r| r.set("StructTreeRoot", sr2_ref));

        let ua1_ambig = check_conformance(&edit2.commit(), Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            ua1_ambig
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.5"),
            "two-axis TH table without /Scope must still fail ISO 14289-1 7.5: {ua1_ambig}"
        );

        // 3. Subset Type 1 with extra /z & unused /x passes PDF/A-1 6.3.5; all-TD /Headers table
        //    passes 7.5/8.2.5.26; Figure with empty /ActualText () passes 7.3/8.2.5.28; Formula
        //    with RoleMapNS -> MathML passes 8.2.5.29.
        let mut edit3 = Edit::new(&doc);
        edit3
            .update_dict(t1_fd_ref, |d| {
                d.set("FontName", Object::name("ABCDEF+FullT1"));
            })
            .expect("fd");
        edit3
            .update_dict(t1_font_ref, |d| {
                d.set("BaseFont", Object::name("ABCDEF+FullT1"));
            })
            .expect("font");

        let th_corner = make_cell(&mut edit3, "TH");
        let th_col = make_cell(&mut edit3, "TH");
        let th_row = make_cell(&mut edit3, "TH");
        let mut td_hdr_attr = Dict::new();
        td_hdr_attr.set("O", Object::name("Table"));
        td_hdr_attr.set("Headers", vec![Object::from(PdfString::from_text("Row"))]);
        let mut td_hdr = Dict::new();
        td_hdr.set("Type", Object::name("StructElem"));
        td_hdr.set("S", Object::name("TD"));
        td_hdr.set("A", td_hdr_attr);
        let td_hdr_ref = edit3.add(td_hdr);
        let mut hr0 = Dict::new();
        hr0.set("Type", Object::name("StructElem"));
        hr0.set("S", Object::name("TR"));
        hr0.set(
            "K",
            vec![Object::Reference(th_corner), Object::Reference(th_col)],
        );
        let hr0_ref = edit3.add(hr0);
        let mut hr1 = Dict::new();
        hr1.set("Type", Object::name("StructElem"));
        hr1.set("S", Object::name("TR"));
        hr1.set(
            "K",
            vec![Object::Reference(th_row), Object::Reference(td_hdr_ref)],
        );
        let hr1_ref = edit3.add(hr1);
        let mut hdr_tbl = Dict::new();
        hdr_tbl.set("Type", Object::name("StructElem"));
        hdr_tbl.set("S", Object::name("Table"));
        hdr_tbl.set(
            "K",
            vec![Object::Reference(hr0_ref), Object::Reference(hr1_ref)],
        );
        let hdr_tbl_ref = edit3.add(hdr_tbl);

        let mut fig_empty_actual = Dict::new();
        fig_empty_actual.set("Type", Object::name("StructElem"));
        fig_empty_actual.set("S", Object::name("Figure"));
        fig_empty_actual.set("ActualText", PdfString::from_text(""));
        let fig_empty_ref = edit3.add(fig_empty_actual);

        let mut mathml_ns = Dict::new();
        mathml_ns.set("Type", Object::name("Namespace"));
        mathml_ns.set("NS", PdfString::from_text(NS_MATHML));
        let mathml_ns_ref = edit3.add(mathml_ns);
        let mut rm_ns = Dict::new();
        rm_ns.set(
            "Math",
            vec![Object::name("math"), Object::Reference(mathml_ns_ref)],
        );
        let mut custom_ns = Dict::new();
        custom_ns.set("Type", Object::name("Namespace"));
        custom_ns.set("NS", PdfString::from_text("http://example.com/custom"));
        custom_ns.set("RoleMapNS", rm_ns);
        let custom_ns_ref = edit3.add(custom_ns);
        let mut math_child = Dict::new();
        math_child.set("Type", Object::name("StructElem"));
        math_child.set("S", Object::name("Math"));
        math_child.set("NS", custom_ns_ref);
        let math_child_ref = edit3.add(math_child);
        let mut formula = Dict::new();
        formula.set("Type", Object::name("StructElem"));
        formula.set("S", Object::name("Formula"));
        formula.set("K", math_child_ref);
        let formula_ref = edit3.add(formula);

        let mut doc3_el = Dict::new();
        doc3_el.set("Type", Object::name("StructElem"));
        doc3_el.set("S", Object::name("Document"));
        doc3_el.set(
            "K",
            vec![
                Object::Reference(hdr_tbl_ref),
                Object::Reference(fig_empty_ref),
                Object::Reference(formula_ref),
            ],
        );
        let doc3_ref = edit3.add(doc3_el);
        let mut sr3 = Dict::new();
        sr3.set("Type", Object::name("StructTreeRoot"));
        sr3.set("K", doc3_ref);
        let sr3_ref = edit3.add(sr3);
        edit3.update_root(|r| r.set("StructTreeRoot", sr3_ref));

        let doc3 = edit3.commit();
        let pdfa1_sub = check_conformance(&doc3, Conformance::pdf_a(PdfALevel::A1b));
        assert!(
            !pdfa1_sub
                .violations
                .iter()
                .any(|v| v.clause == "ISO 19005-1, 6.3.5" && v.message.contains("/CharSet")),
            "PDF/A-1 6.3.5 must allow extra names & unused glyphs in /CharSet: {pdfa1_sub}"
        );
        let ua1_3 = check_conformance(&doc3, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            !ua1_3
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.5"),
            "all-TD /Headers table must pass 7.5: {ua1_3}"
        );
        assert!(
            !ua1_3
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-1, 7.3"),
            "Figure with empty /ActualText () must pass 7.3: {ua1_3}"
        );
        let ua2_3 = check_conformance(&doc3, Conformance::pdf_ua(PdfUaLevel::Ua2));
        assert!(
            !ua2_3
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-2, 8.2.5.26"),
            "all-TD /Headers table must pass 8.2.5.26: {ua2_3}"
        );
        assert!(
            !ua2_3
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-2, 8.2.5.28"),
            "Figure with empty /ActualText () must pass 8.2.5.28: {ua2_3}"
        );
        assert!(
            !ua2_3
                .violations
                .iter()
                .any(|v| v.clause == "ISO 14289-2, 8.2.5.29"),
            "Formula mapped via RoleMapNS to MathML must pass 8.2.5.29: {ua2_3}"
        );
    }
}
