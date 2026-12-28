//! Extended `PDF/A`, `WTPDF`, and `PDF/X` conformance validation and `PDF/X` preparation
//! (ISO 19005-1..4, ISO 15930-1/6/7, `WTPDF` 1.0 / ISO 32000-2).
//!
//! - [`ExtendedProfile`] and [`check_extended_conformance`] validate `PDF/A` level `a`/`u`/`e`/`f`
//!   profiles, Well-Tagged PDF (`WTPDF` 1.0 Accessibility and Reuse), and `PDF/X-1a`, `PDF/X-3`,
//!   and `PDF/X-4`.
//! - [`PdfXLevel`], [`PdfXOptions`], and [`prepare_pdfx`] prepare an existing [`File`] for
//!   `PDF/X-1a`, `PDF/X-3`, or `PDF/X-4` output by embedding `GTS_PDFX` `/OutputIntents`,
//!   `/Trapped`, `/TrimBox`, and `pdfxid:GTS_PDFXVersion` `XMP` metadata, then validating color
//!   spaces and transparency rules.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use rupdf_codec::crypto::sha256;
use rupdf_codec::encode_flate;
use rupdf_color::{IccProfile, IccSpace, IccVersion, ProfileModel, ProfileSpec, write_profile};
use rupdf_display::StructureRole;

use super::conformance::{ConformanceReport, ConformanceViolation, check_conformance};
use super::error::WritePdfError;
use super::options::{Conformance, PdfALevel, Trapped};
use super::xmp::XmpPacket;
use crate::content::{Operation, OperationParser};
use crate::syntax::write::{WriteMode, WriteOptions, write as write_pdf_bytes};
use crate::syntax::{
    Dict, Edit, File, ObjRef, Object, OpenOptions, PdfString, PdfVersion, Stream, read_name_tree,
};

/// Maximum indirect objects walked while validating extended conformance rules.
const MAX_WALK: usize = 100_000;

/// Compression level for newly embedded `ICC` profile streams.
const FLATE_LEVEL: u8 = 6;

/// `XMP` namespace URI for `PDF/X` identification (`pdfxid`).
const NS_PDFX_ID: &str = "http://www.npes.org/pdfx/ns/id/";

/// `XMP` namespace URI for legacy `PDF/X` properties (`pdfx`).
const NS_PDFX: &str = "http://ns.adobe.com/pdfx/1.3/";

/// Extended archival, accessibility, reuse, and prepress conformance profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ExtendedProfile {
    /// `PDF/A-1a` (ISO 19005-1 level A: archival PDF 1.4 with full tagging and Unicode).
    PdfA1a,
    /// `PDF/A-2a` (ISO 19005-2 level A: archival PDF 1.7 with full tagging and Unicode).
    PdfA2a,
    /// `PDF/A-3a` (ISO 19005-3 level A: archival PDF 1.7 with associated files, tagging, Unicode).
    PdfA3a,
    /// `PDF/A-3u` (ISO 19005-3 level U: archival PDF 1.7 with associated files and Unicode).
    PdfA3u,
    /// `PDF/A-4e` (ISO 19005-4 engineering profile: PDF 2.0 with 3D / `RichMedia` support).
    PdfA4e,
    /// `PDF/A-4f` (ISO 19005-4 embedded files profile: PDF 2.0 with `/AF` attachments).
    PdfA4f,
    /// Well-Tagged PDF 1.0 (`WTPDF`) Accessibility profile (ISO 32000-2 / PDF 2.0).
    WtpdfAccessibility,
    /// Well-Tagged PDF 1.0 (`WTPDF`) Reuse profile (ISO 32000-2 / PDF 2.0).
    WtpdfReuse,
    /// `PDF/X-1a:2003` (ISO 15930-4: `CMYK`/spot only, no transparency, PDF 1.4).
    PdfX1a,
    /// `PDF/X-3:2002` (ISO 15930-6: color-managed `RGB`/`Lab`/`CMYK`, no transparency).
    PdfX3,
    /// `PDF/X-4` (ISO 15930-7: color-managed with transparency and layers allowed).
    PdfX4,
}

impl ExtendedProfile {
    /// Returns the human-readable standard identifier for this profile.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PdfA1a => "PDF/A-1a",
            Self::PdfA2a => "PDF/A-2a",
            Self::PdfA3a => "PDF/A-3a",
            Self::PdfA3u => "PDF/A-3u",
            Self::PdfA4e => "PDF/A-4e",
            Self::PdfA4f => "PDF/A-4f",
            Self::WtpdfAccessibility => "WTPDF-1.0-Accessibility",
            Self::WtpdfReuse => "WTPDF-1.0-Reuse",
            Self::PdfX1a => "PDF/X-1a",
            Self::PdfX3 => "PDF/X-3",
            Self::PdfX4 => "PDF/X-4",
        }
    }
}

impl fmt::Display for ExtendedProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Target `PDF/X` prepress conformance level (ISO 15930).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PdfXLevel {
    /// `PDF/X-1a:2003` (`CMYK`/gray/spot only, no transparency, PDF 1.4).
    X1a,
    /// `PDF/X-3:2002` (calibrated color allowed, no uncalibrated `DeviceRGB`, no transparency).
    X3,
    /// `PDF/X-4` (calibrated color and transparency allowed, PDF 1.6).
    #[default]
    X4,
}

impl PdfXLevel {
    /// Returns the canonical `GTS_PDFXVersion` string for `/Info` and `XMP`.
    #[must_use]
    pub const fn pdfx_version_string(self) -> &'static str {
        match self {
            Self::X1a => "PDF/X-1a:2003",
            Self::X3 => "PDF/X-3:2002",
            Self::X4 => "PDF/X-4",
        }
    }

    /// Returns the optional `GTS_PDFXConformance` string used by `PDF/X-3`.
    #[must_use]
    pub const fn pdfx_conformance_string(self) -> Option<&'static str> {
        match self {
            Self::X1a | Self::X4 => None,
            Self::X3 => Some("PDF/X-3:2002"),
        }
    }

    /// Returns the corresponding [`ExtendedProfile`].
    #[must_use]
    pub const fn extended_profile(self) -> ExtendedProfile {
        match self {
            Self::X1a => ExtendedProfile::PdfX1a,
            Self::X3 => ExtendedProfile::PdfX3,
            Self::X4 => ExtendedProfile::PdfX4,
        }
    }

    /// Returns the short standard label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        self.extended_profile().label()
    }
}

impl fmt::Display for PdfXLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Configuration for preparing a document for `PDF/X` output via [`prepare_pdfx`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfXOptions {
    /// Target `PDF/X` standard (`X1a`, `X3`, or `X4`).
    pub level: PdfXLevel,
    /// Output condition identifier written to `/OutputConditionIdentifier` (for example
    /// `"CGATS TR 001"` or `"FOGRA39"`).
    pub output_condition_identifier: String,
    /// Characterized printing condition registry URI (for example `"http://www.color.org"`).
    pub registry_name: String,
    /// Optional raw `ICC` profile bytes for `/DestOutputProfile`. When `None`, a built-in `CMYK`
    /// `ICC` profile is generated automatically.
    pub icc_profile: Option<Vec<u8>>,
    /// Trapping flag written to `/Info /Trapped` and `XMP` `pdf:Trapped`. Must be
    /// [`Trapped::True`] or [`Trapped::False`].
    pub trapped: Trapped,
    /// Optional human-readable `/OutputCondition` text.
    pub output_condition: Option<String>,
    /// Optional `/Info` description inside the `/OutputIntents` dictionary.
    pub info: Option<String>,
}

impl PdfXOptions {
    /// Creates default `PDF/X` preparation options for `level`.
    #[must_use]
    pub fn new(level: PdfXLevel) -> Self {
        Self {
            level,
            output_condition_identifier: "CGATS TR 001".to_owned(),
            registry_name: "http://www.color.org".to_owned(),
            icc_profile: None,
            trapped: Trapped::False,
            output_condition: Some("SWOP (Coated) CMYK".to_owned()),
            info: Some("CGATS TR 001 (SWOP)".to_owned()),
        }
    }
}

impl Default for PdfXOptions {
    fn default() -> Self {
        Self::new(PdfXLevel::X4)
    }
}

/// Inspects `file` against an [`ExtendedProfile`] and returns a detailed [`ConformanceReport`].
#[must_use]
pub fn check_extended_conformance(file: &File, profile: ExtendedProfile) -> ConformanceReport {
    match profile {
        ExtendedProfile::PdfA1a => {
            check_pdfa_extended(file, profile, PdfALevel::A1b, 1, "A", true, true)
        }
        ExtendedProfile::PdfA2a => {
            check_pdfa_extended(file, profile, PdfALevel::A2u, 2, "A", true, true)
        }
        ExtendedProfile::PdfA3a => {
            check_pdfa_extended(file, profile, PdfALevel::A3b, 3, "A", true, true)
        }
        ExtendedProfile::PdfA3u => {
            check_pdfa_extended(file, profile, PdfALevel::A3b, 3, "U", false, true)
        }
        ExtendedProfile::PdfA4e => check_pdfa4e(file),
        ExtendedProfile::PdfA4f => check_conformance(file, Conformance::pdf_a(PdfALevel::A4f)),
        ExtendedProfile::WtpdfAccessibility => check_wtpdf(file, profile, WtpdfGoal::Accessibility),
        ExtendedProfile::WtpdfReuse => check_wtpdf(file, profile, WtpdfGoal::Reuse),
        ExtendedProfile::PdfX1a => check_pdfx_file(file, PdfXLevel::X1a),
        ExtendedProfile::PdfX3 => check_pdfx_file(file, PdfXLevel::X3),
        ExtendedProfile::PdfX4 => check_pdfx_file(file, PdfXLevel::X4),
    }
}

/// Prepares `file` for `PDF/X-1a`, `PDF/X-3`, or `PDF/X-4` output and validates color spaces,
/// transparency, boxes, trapping, and output intent rules.
///
/// Writes:
/// - `GTS_PDFX` `/OutputIntents` with an embedded `/DestOutputProfile` `ICC` stream,
/// - `/Info` `/GTS_PDFXVersion` (and `/GTS_PDFXConformance` for `X1a`/`X3`), `/Trapped`, and `/Title`,
/// - `/TrimBox` on every page lacking both `/TrimBox` and `/ArtBox`,
/// - trailer `/ID` when absent,
/// - uncompressed `XMP` `/Metadata` stream carrying `pdfxid:GTS_PDFXVersion` and `pdf:Trapped`.
///
/// # Errors
///
/// Returns [`WritePdfError::InvalidOption`] if `options.trapped` is [`Trapped::Unknown`] or
/// `options.output_condition_identifier` is empty, [`WritePdfError::Color`] if a caller-supplied
/// `ICC` profile is invalid, [`WritePdfError::InvalidInput`] if `X1a` is given a non-`CMYK`
/// profile, or [`WritePdfError::Conformance`] if the document violates `PDF/X` color space,
/// transparency, encryption, or font-embedding rules.
pub fn prepare_pdfx(file: &File, options: &PdfXOptions) -> Result<File, WritePdfError> {
    if options.trapped == Trapped::Unknown {
        return Err(WritePdfError::InvalidOption(
            "PDF/X requires /Trapped to be True or False, not Unknown",
        ));
    }
    if options.output_condition_identifier.trim().is_empty() {
        return Err(WritePdfError::InvalidOption(
            "PDF/X requires a non-empty OutputConditionIdentifier",
        ));
    }

    let icc_version = match options.level {
        PdfXLevel::X1a | PdfXLevel::X3 => IccVersion::V2,
        PdfXLevel::X4 => IccVersion::V4,
    };
    let icc_bytes = match &options.icc_profile {
        Some(bytes) => bytes.clone(),
        None => write_profile(&ProfileSpec {
            version: icc_version,
            description: &options.output_condition_identifier,
            model: ProfileModel::Cmyk,
        }),
    };
    let parsed_icc = IccProfile::parse(&icc_bytes)?;
    if options.level == PdfXLevel::X1a && parsed_icc.space() != IccSpace::Cmyk {
        return Err(WritePdfError::InvalidInput(
            "PDF/X-1a requires a CMYK DestOutputProfile ICC profile",
        ));
    }
    if matches!(options.level, PdfXLevel::X1a | PdfXLevel::X3) && parsed_icc.version().0 >= 4 {
        return Err(WritePdfError::InvalidInput(
            "PDF/X-1a and PDF/X-3 require an ICC v2 DestOutputProfile",
        ));
    }

    let mut edit = Edit::new(file);

    // 1. Embed ICC DestOutputProfile stream and write GTS_PDFX /OutputIntents.
    let mut icc_dict = Dict::new();
    icc_dict.set("N", parsed_icc.components() as i64);
    icc_dict.set("Filter", Object::name("FlateDecode"));
    let icc_stream = Stream::new(icc_dict, encode_flate(&icc_bytes, FLATE_LEVEL));
    let icc_ref = edit.add(icc_stream);

    let mut oi = Dict::new();
    oi.set("Type", Object::name("OutputIntent"));
    oi.set("S", Object::name("GTS_PDFX"));
    oi.set(
        "OutputConditionIdentifier",
        PdfString::from_text(&options.output_condition_identifier),
    );
    if !options.registry_name.trim().is_empty() {
        oi.set("RegistryName", PdfString::from_text(&options.registry_name));
    }
    if let Some(cond) = &options.output_condition {
        oi.set("OutputCondition", PdfString::from_text(cond));
    }
    oi.set(
        "Info",
        PdfString::from_text(
            options
                .info
                .as_deref()
                .unwrap_or(&options.output_condition_identifier),
        ),
    );
    oi.set("DestOutputProfile", icc_ref);
    let oi_ref = edit.add(oi);
    edit.update_root(|root| {
        root.set("OutputIntents", vec![Object::Reference(oi_ref)]);
    });

    // 2. Ensure every page has /TrimBox (or /ArtBox, never both simultaneously).
    let page_count = edit.file().page_count();
    for idx in 0..page_count {
        let page = edit.file().page(idx)?;
        let Some(page_id) = page.id() else {
            continue;
        };
        let has_trim = page.dict().contains_key("TrimBox");
        let has_art = page.dict().contains_key("ArtBox");
        if has_trim && has_art {
            edit.update_dict(page_id, |dict| {
                dict.remove("ArtBox");
            })?;
        } else if !has_trim && !has_art {
            let box_rect = page.crop_box(edit.file());
            let trim_arr = vec![
                Object::from(f64::from(box_rect.x0)),
                Object::from(f64::from(box_rect.y0)),
                Object::from(f64::from(box_rect.x1)),
                Object::from(f64::from(box_rect.y1)),
            ];
            edit.update_dict(page_id, |dict| {
                dict.set("TrimBox", trim_arr);
            })?;
        }
    }

    // 3. Update /Info with GTS_PDFXVersion, optional GTS_PDFXConformance, /Trapped, /Title, and
    // dates (needed by PDF/X-4 XMP requirements).
    let mut info = match edit.file().get(edit.file().trailer(), "Info") {
        Object::Dict(dict) => Dict::clone(&dict),
        _ => Dict::new(),
    };
    info.set(
        "GTS_PDFXVersion",
        PdfString::from_text(options.level.pdfx_version_string()),
    );
    if let Some(conf) = options.level.pdfx_conformance_string() {
        info.set("GTS_PDFXConformance", PdfString::from_text(conf));
    } else {
        info.remove("GTS_PDFXConformance");
    }
    info.set("Trapped", Object::name(options.trapped.pdf_name()));
    if !info.contains_key("Title") {
        info.set("Title", PdfString::from_text("Untitled"));
    }
    if options.level == PdfXLevel::X4 {
        if !info.contains_key("CreationDate") {
            info.set("CreationDate", PdfString::new(b"D:20260101000000Z"));
        }
        if !info.contains_key("ModDate") {
            let mod_val = info
                .get("CreationDate")
                .cloned()
                .unwrap_or_else(|| PdfString::new(b"D:20260101000000Z").into());
            info.set("ModDate", mod_val);
        }
    }
    let title_for_xmp = edit
        .file()
        .get(&info, "Title")
        .as_string()
        .map_or_else(|| "Untitled".to_owned(), PdfString::to_text);
    let info_created_iso = edit
        .file()
        .get(&info, "CreationDate")
        .as_string()
        .and_then(|s| crate::syntax::PdfDate::parse(&s.to_text()))
        .map(format_xmp_iso8601);
    let info_modified_iso = edit
        .file()
        .get(&info, "ModDate")
        .as_string()
        .and_then(|s| crate::syntax::PdfDate::parse(&s.to_text()))
        .map(format_xmp_iso8601);
    let info_ref = edit.add(info);
    edit.set_trailer_entry("Info", Some(info_ref.into()));

    // 4. Ensure trailer /ID is a two-element array.
    let digest = sha256(&icc_bytes);
    let has_id = edit
        .file()
        .get(edit.file().trailer(), "ID")
        .as_array()
        .is_some_and(|arr| arr.len() == 2);
    if !has_id {
        let id_bytes = PdfString::new_hex(&digest[..16]);
        edit.set_trailer_entry(
            "ID",
            Some(vec![Object::from(id_bytes.clone()), Object::from(id_bytes)].into()),
        );
    }

    // 5. Write uncompressed XMP packet with pdfxid:GTS_PDFXVersion, pdf:Trapped, and for X-4
    // mandatory xmpMM:DocumentID, xmpMM:InstanceID, xmp:CreateDate, and xmp:ModifyDate.
    let mut xmp = XmpPacket::from_file(edit.file()).unwrap_or_default();
    if xmp.title.as_deref().is_none_or(|t| t.trim().is_empty()) {
        xmp.title = Some(title_for_xmp);
    }
    xmp.trapped = Some(options.trapped);
    xmp.format = Some("application/pdf".to_owned());
    if options.level == PdfXLevel::X4 {
        if xmp
            .document_id
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            xmp.document_id = Some(format_uuid_urn(&digest[..16]));
        }
        if xmp
            .instance_id
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            xmp.instance_id = Some(format_uuid_urn(&digest[16..32]));
        }
        if xmp
            .create_date
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            xmp.create_date =
                Some(info_created_iso.unwrap_or_else(|| "2026-01-01T00:00:00Z".to_owned()));
        }
        if xmp
            .modify_date
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            xmp.modify_date = Some(
                info_modified_iso
                    .or_else(|| xmp.create_date.clone())
                    .unwrap_or_else(|| "2026-01-01T00:00:00Z".to_owned()),
            );
        }
    }
    xmp.custom.insert(
        (
            NS_PDFX_ID.to_owned(),
            "pdfxid".to_owned(),
            "GTS_PDFXVersion".to_owned(),
        ),
        options.level.pdfx_version_string().to_owned(),
    );
    if let Some(conf) = options.level.pdfx_conformance_string() {
        xmp.custom.insert(
            (
                NS_PDFX.to_owned(),
                "pdfx".to_owned(),
                "GTS_PDFXConformance".to_owned(),
            ),
            conf.to_owned(),
        );
    }
    xmp.write_to_edit(&mut edit);

    let mut prepared = edit.commit();

    // Enforce exact target PDF version: 1.4 (no object streams) for X-1a / X-3 when > 1.4,
    // and PDF 1.6 for X-4 (ISO 15930-7, 6.1).
    let target_rewrite: Option<(&[u8; 3], bool)> = match options.level {
        PdfXLevel::X1a | PdfXLevel::X3 if prepared.version() > PdfVersion::new(1, 4) => {
            Some((b"1.4", false))
        }
        PdfXLevel::X4 if prepared.version() != PdfVersion::new(1, 6) => Some((b"1.6", false)),
        _ => None,
    };
    if let Some((ver_bytes, obj_stms)) = target_rewrite {
        let mut ver_edit = Edit::new(&prepared);
        ver_edit.update_root(|root| {
            root.remove("Version");
        });
        let committed = ver_edit.commit();
        let mut raw = write_pdf_bytes(
            &committed,
            &WriteOptions {
                mode: WriteMode::Rewrite,
                object_streams: obj_stms,
                ..WriteOptions::default()
            },
        )?;
        if raw.starts_with(b"%PDF-") && raw.len() >= 8 {
            raw[5..8].copy_from_slice(ver_bytes);
        }
        prepared = File::open(Arc::from(raw), &OpenOptions::default())?;
    }

    // 6. Validate resulting file against the target PDF/X profile.
    let report = check_pdfx_file(&prepared, options.level);
    if !report.is_conformant() {
        return Err(WritePdfError::Conformance(report));
    }

    Ok(prepared)
}

// =========================================================================
// Extended PDF/A validators (E-47)
// =========================================================================

fn push_violation(
    report: &mut ConformanceReport,
    standard: &'static str,
    clause: &'static str,
    message: impl Into<String>,
    object: Option<ObjRef>,
) {
    report.violations.push(ConformanceViolation {
        standard,
        clause,
        message: message.into(),
        object,
    });
}

fn check_pdfa_extended(
    file: &File,
    profile: ExtendedProfile,
    base_level: PdfALevel,
    expected_part: u8,
    expected_conf: &'static str,
    require_tagged: bool,
    require_unicode: bool,
) -> ConformanceReport {
    let std_name = profile.label();
    let mut report = check_conformance(file, Conformance::pdf_a(base_level));

    // Re-tag base violations with the extended standard label and replace the base XMP pdfaid
    // mismatch with the exact extended conformance letter check.
    report.violations.retain(|v| {
        !(v.clause == "ISO 19005-1, 6.7.11" && v.message.contains("XMP pdfaid identification"))
    });
    for v in &mut report.violations {
        v.standard = std_name;
    }

    // Verify exact XMP pdfaid:part and pdfaid:conformance.
    if let Some(packet) = XmpPacket::from_file(file) {
        let part_ok = packet.pdfa_part == Some(expected_part);
        let conf_ok = packet
            .pdfa_conformance
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(expected_conf));
        if !part_ok || !conf_ok {
            push_violation(
                &mut report,
                std_name,
                match expected_part {
                    1 => "ISO 19005-1, 6.7.11",
                    2 => "ISO 19005-2, 6.6.4",
                    _ => "ISO 19005-3, 6.6.4",
                },
                format!(
                    "XMP pdfaid identification must specify part={expected_part}, conformance={expected_conf} (found part={:?}, conformance={:?})",
                    packet.pdfa_part, packet.pdfa_conformance
                ),
                None,
            );
        }
    }

    if require_unicode && !base_level.requires_unicode() {
        check_unicode_mappings(
            file,
            std_name,
            match expected_part {
                1 => "ISO 19005-1, 6.3.8",
                2 => "ISO 19005-2, 6.2.11.7.2",
                _ => "ISO 19005-3, 6.2.11.7.2",
            },
            &mut report,
        );
    }

    if require_tagged {
        let root = file.root();
        let marked = file
            .get(&root, "MarkInfo")
            .as_dict()
            .and_then(|d| file.get(d, "Marked").as_bool())
            == Some(true);
        if !marked {
            push_violation(
                &mut report,
                std_name,
                match expected_part {
                    1 => "ISO 19005-1, 6.8.2",
                    2 => "ISO 19005-2, 6.7.2",
                    _ => "ISO 19005-3, 6.7.2",
                },
                "Level A requires catalog /MarkInfo << /Marked true >>",
                None,
            );
        }

        let has_struct_tree = file
            .get(&root, "StructTreeRoot")
            .as_dict()
            .is_some_and(|sr| sr.contains_key("K"));
        if !has_struct_tree {
            push_violation(
                &mut report,
                std_name,
                match expected_part {
                    1 => "ISO 19005-1, 6.8.3",
                    2 => "ISO 19005-2, 6.7.3",
                    _ => "ISO 19005-3, 6.7.3",
                },
                "Level A requires a non-empty /StructTreeRoot logical structure tree",
                None,
            );
        }

        let has_lang = file
            .get(&root, "Lang")
            .as_string()
            .is_some_and(|s| !s.to_text().trim().is_empty());
        if !has_lang {
            push_violation(
                &mut report,
                std_name,
                match expected_part {
                    1 => "ISO 19005-1, 6.8.5",
                    2 => "ISO 19005-2, 6.7.5",
                    _ => "ISO 19005-3, 6.7.5",
                },
                "Level A requires primary natural language /Lang in the catalog",
                None,
            );
        }
    }

    report
}

fn check_pdfa4e(file: &File) -> ConformanceReport {
    let std_name = ExtendedProfile::PdfA4e.label();
    // Start from PDF/A-4f base because PDF/A-4e permits embedded files via /AF as well as
    // engineering 3D / RichMedia annotations (ISO 19005-4, 6.9).
    let mut report = check_conformance(file, Conformance::pdf_a(PdfALevel::A4f));
    report.violations.retain(|v| {
        !((v.clause == "ISO 19005-1, 6.7.11" || v.clause == "ISO 19005-4, 6.7.3")
            && v.message.contains("XMP pdfaid identification"))
    });
    for v in &mut report.violations {
        v.standard = std_name;
    }

    if let Some(packet) = XmpPacket::from_file(file) {
        let part_ok = packet.pdfa_part == Some(4);
        let conf_ok = packet
            .pdfa_conformance
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case("E"));
        let rev_ok = packet.pdfa_rev.as_deref() == Some("2020");
        if !part_ok || !conf_ok || !rev_ok {
            push_violation(
                &mut report,
                std_name,
                "ISO 19005-4, 6.7.3",
                format!(
                    "XMP pdfaid identification must specify part=4, conformance=E, rev=2020 for PDF/A-4e (found part={:?}, conformance={:?}, rev={:?})",
                    packet.pdfa_part, packet.pdfa_conformance, packet.pdfa_rev
                ),
                None,
            );
        }
    }

    // Validate engineering 3D and RichMedia annotations (ISO 19005-4, 6.9.2).
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        let subtype_obj = file.get(dict, "Subtype");
        let Some(subtype) = subtype_obj.as_name() else {
            continue;
        };
        if *subtype == "3D" {
            let stream_ok = match file.get(dict, "3DD") {
                Object::Stream(stream) => file
                    .get(&stream.dict, "Subtype")
                    .as_name()
                    .is_some_and(|s| matches!(s.as_bytes(), b"U3D" | b"PRC")),
                _ => false,
            };
            if !stream_ok {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 19005-4, 6.9.2",
                    "3D annotation /3DD stream must specify /Subtype /U3D or /PRC in PDF/A-4e",
                    Some(id),
                );
            }
        } else if *subtype == "RichMedia" && !dict.contains_key("RichMediaContent") {
            push_violation(
                &mut report,
                std_name,
                "ISO 19005-4, 6.9.3",
                "RichMedia annotation must contain a /RichMediaContent dictionary in PDF/A-4e",
                Some(id),
            );
        }
    }

    report
}

// =========================================================================
// WTPDF 1.0 validator (E-47)
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WtpdfGoal {
    Accessibility,
    Reuse,
}

fn check_wtpdf(file: &File, profile: ExtendedProfile, goal: WtpdfGoal) -> ConformanceReport {
    let std_name = profile.label();
    let mut report = ConformanceReport::new(Conformance::default());
    let root = file.root();

    // WTPDF 1.0 requires PDF 2.0 (ISO 32000-2).
    if file.version() < PdfVersion::new(2, 0) {
        push_violation(
            &mut report,
            std_name,
            "WTPDF 1.0, 5.1",
            format!(
                "WTPDF 1.0 requires PDF 2.0 (ISO 32000-2), found {}",
                file.version()
            ),
            None,
        );
    }

    // /MarkInfo << /Marked true >>
    let marked = file
        .get(&root, "MarkInfo")
        .as_dict()
        .and_then(|d| file.get(d, "Marked").as_bool())
        == Some(true);
    if !marked {
        push_violation(
            &mut report,
            std_name,
            "WTPDF 1.0, 8.2.1",
            "catalog /MarkInfo must set /Marked true",
            None,
        );
    }

    // /Lang required.
    let has_lang = file
        .get(&root, "Lang")
        .as_string()
        .is_some_and(|s| !s.to_text().trim().is_empty());
    if !has_lang {
        push_violation(
            &mut report,
            std_name,
            "WTPDF 1.0, 8.2.2",
            "catalog must specify a natural language tag (/Lang)",
            None,
        );
    }

    // XMP metadata & dc:title.
    let xmp = XmpPacket::from_file(file);
    match &xmp {
        None => push_violation(
            &mut report,
            std_name,
            "WTPDF 1.0, 8.2.3",
            "catalog must contain a valid XMP /Metadata stream",
            None,
        ),
        Some(packet) => {
            if goal == WtpdfGoal::Accessibility
                && packet.title.as_deref().is_none_or(|t| t.trim().is_empty())
            {
                push_violation(
                    &mut report,
                    std_name,
                    "WTPDF 1.0, 8.2.3",
                    "WTPDF Accessibility requires a non-empty dc:title in XMP metadata",
                    None,
                );
            }
        }
    }

    if goal == WtpdfGoal::Accessibility {
        let display_title = file
            .get(&root, "ViewerPreferences")
            .as_dict()
            .and_then(|d| file.get(d, "DisplayDocTitle").as_bool())
            == Some(true);
        if !display_title {
            push_violation(
                &mut report,
                std_name,
                "WTPDF 1.0, 8.2.4",
                "WTPDF Accessibility requires /ViewerPreferences << /DisplayDocTitle true >>",
                None,
            );
        }
    }

    // /StructTreeRoot checks.
    match file.get(&root, "StructTreeRoot").as_dict() {
        None => push_violation(
            &mut report,
            std_name,
            "WTPDF 1.0, 8.2.5",
            "catalog must contain a /StructTreeRoot structure tree",
            None,
        ),
        Some(sr) => {
            if !sr.contains_key("K") {
                push_violation(
                    &mut report,
                    std_name,
                    "WTPDF 1.0, 8.2.5",
                    "/StructTreeRoot must contain at least one child structure element (/K)",
                    None,
                );
            }
            if !sr.contains_key("ParentTree") {
                push_violation(
                    &mut report,
                    std_name,
                    "WTPDF 1.0, 8.2.5",
                    "/StructTreeRoot must provide a /ParentTree mapping content items to tags",
                    None,
                );
            }
            inspect_wtpdf_structure(file, sr, std_name, goal, &mut report);
        }
    }

    // Embedded fonts and Unicode mappings.
    check_fonts_embedded(file, std_name, "WTPDF 1.0, 8.4.5", &mut report);
    check_unicode_mappings(file, std_name, "WTPDF 1.0, 8.4.5.8", &mut report);

    report
}

fn inspect_wtpdf_structure(
    file: &File,
    struct_root: &Dict,
    std_name: &'static str,
    goal: WtpdfGoal,
    report: &mut ConformanceReport,
) {
    let role_map_obj = file.get(struct_root, "RoleMap");
    let role_map = role_map_obj.as_dict();
    let Some(k) = struct_root.get("K") else {
        return;
    };
    let mut stack = vec![k.clone()];
    let mut visited = HashSet::new();
    let mut last_heading: Option<u8> = None;
    let mut steps = 0usize;

    while let Some(item) = stack.pop() {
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
        match file.resolve(&item) {
            Object::Array(kids) => {
                for kid in kids.iter().rev() {
                    stack.push(kid.clone());
                }
            }
            Object::Dict(dict) => {
                if let Some(s_name) = file.get(&dict, "S").as_name() {
                    let role = resolve_struct_role(file, role_map, s_name.to_text().as_ref());
                    if role.is_none() && !dict.contains_key("NS") {
                        push_violation(
                            report,
                            std_name,
                            "WTPDF 1.0, 8.2.5.7",
                            format!(
                                "custom structure type /{} is neither role-mapped nor assigned a PDF 2.0 /NS namespace",
                                s_name.to_text()
                            ),
                            id,
                        );
                    }
                    if matches!(role, Some(StructureRole::Figure | StructureRole::Formula)) {
                        let has_alt = file
                            .get(&dict, "Alt")
                            .as_string()
                            .is_some_and(|s| !s.to_text().trim().is_empty())
                            || file
                                .get(&dict, "ActualText")
                                .as_string()
                                .is_some_and(|s| !s.to_text().trim().is_empty());
                        if !has_alt {
                            push_violation(
                                report,
                                std_name,
                                "WTPDF 1.0, 8.2.5.28",
                                format!(
                                    "{} structure element must provide /Alt or /ActualText",
                                    s_name.to_text()
                                ),
                                id,
                            );
                        }
                    }
                    if goal == WtpdfGoal::Accessibility
                        && let Some(level) = heading_level_of(role)
                    {
                        if let Some(prev) = last_heading
                            && level > prev + 1
                        {
                            push_violation(
                                report,
                                std_name,
                                "WTPDF 1.0, 8.2.5.12",
                                format!("heading level skipped from H{prev} to H{level}"),
                                id,
                            );
                        }
                        last_heading = Some(level);
                    }
                }
                if let Some(kids) = dict.get("K") {
                    stack.push(kids.clone());
                }
            }
            _ => {}
        }
    }
}

fn resolve_struct_role(file: &File, role_map: Option<&Dict>, name: &str) -> Option<StructureRole> {
    let mut current = name.to_owned();
    for _ in 0..16 {
        if let Some(role) = StructureRole::from_name(&current) {
            return Some(role);
        }
        let next = role_map.and_then(|map| {
            file.get(map, &current)
                .as_name()
                .map(|n| n.to_text().into_owned())
        })?;
        current = next;
    }
    None
}

const fn heading_level_of(role: Option<StructureRole>) -> Option<u8> {
    match role {
        Some(StructureRole::H1) => Some(1),
        Some(StructureRole::H2) => Some(2),
        Some(StructureRole::H3) => Some(3),
        Some(StructureRole::H4) => Some(4),
        Some(StructureRole::H5) => Some(5),
        Some(StructureRole::H6) => Some(6),
        _ => None,
    }
}

// =========================================================================
// PDF/X-1a, PDF/X-3, PDF/X-4 validator (E-47 & E-49)
// =========================================================================

fn check_pdfx_file(file: &File, level: PdfXLevel) -> ConformanceReport {
    let std_name = level.label();
    let mut report = ConformanceReport::new(Conformance::default());
    let root = file.root();
    let version = file.version();

    // 1. Encryption is forbidden in all PDF/X standards.
    if file.is_encrypted() || file.trailer().contains_key("Encrypt") {
        push_violation(
            &mut report,
            std_name,
            "ISO 15930, 6.1",
            "encryption is forbidden in PDF/X files",
            None,
        );
    }

    // 2. Version check.
    match level {
        PdfXLevel::X1a if version > PdfVersion::new(1, 4) => push_violation(
            &mut report,
            std_name,
            "ISO 15930-1, 6.1",
            format!("PDF/X-1a requires PDF 1.3 or 1.4, found {version}"),
            None,
        ),
        PdfXLevel::X3 if version > PdfVersion::new(1, 4) => push_violation(
            &mut report,
            std_name,
            "ISO 15930-6, 6.1",
            format!("PDF/X-3 requires PDF 1.3 or 1.4, found {version}"),
            None,
        ),
        PdfXLevel::X4 if version != PdfVersion::new(1, 6) => push_violation(
            &mut report,
            std_name,
            "ISO 15930-7, 6.1",
            format!("PDF/X-4 requires PDF 1.6, found {version}"),
            None,
        ),
        _ => {}
    }

    // 3. Trailer /ID required.
    let has_id = file
        .get(file.trailer(), "ID")
        .as_array()
        .is_some_and(|arr| arr.len() == 2);
    if !has_id {
        push_violation(
            &mut report,
            std_name,
            "ISO 15930, 6.11",
            "file trailer must contain a two-element /ID array",
            None,
        );
    }

    // 4. /Info and XMP metadata: GTS_PDFXVersion, /Trapped (True/False, consistent), and
    // PDF/X-4 mandatory XMP stream + xmpMM:DocumentID/InstanceID + xmp:CreateDate/ModifyDate.
    let info_obj = file.get(file.trailer(), "Info");
    let info_dict = info_obj.as_dict();
    let xmp_stream = match file.get(&root, "Metadata") {
        Object::Stream(s) => Some(s),
        _ => None,
    };
    let xmp = xmp_stream
        .as_ref()
        .and_then(|s| XmpPacket::parse(&file.stream_bytes(s).data).ok());
    let info_version = info_dict.and_then(|d| {
        file.get(d, "GTS_PDFXVersion")
            .as_string()
            .map(PdfString::to_text)
    });
    let xmp_version = xmp.as_ref().and_then(|p| {
        p.custom
            .get(&(
                NS_PDFX_ID.to_owned(),
                "pdfxid".to_owned(),
                "GTS_PDFXVersion".to_owned(),
            ))
            .cloned()
    });
    let version_matches = |val: &str| match level {
        PdfXLevel::X1a => {
            val == "PDF/X-1a:2003"
                || ((val == "PDF/X-1:2001" || val == "PDF/X-1a:2001")
                    && version <= PdfVersion::new(1, 3))
        }
        PdfXLevel::X3 => val == "PDF/X-3:2002" || val == "PDF/X-3:2003",
        PdfXLevel::X4 => val == "PDF/X-4" || val == "PDF/X-4p",
    };

    if level == PdfXLevel::X4 {
        match &xmp_stream {
            None => push_violation(
                &mut report,
                std_name,
                "ISO 15930-7, 6.7.2",
                "PDF/X-4 requires a catalog /Metadata XMP stream",
                None,
            ),
            Some(stream) => {
                if !file.stream_filters(stream).is_empty() {
                    push_violation(
                        &mut report,
                        std_name,
                        "ISO 15930-7, 6.7.2",
                        "PDF/X-4 catalog /Metadata XMP stream must be uncompressed",
                        None,
                    );
                }
                match &xmp {
                    None => push_violation(
                        &mut report,
                        std_name,
                        "ISO 15930-7, 6.7.2",
                        "PDF/X-4 catalog /Metadata stream is not a valid XMP packet",
                        None,
                    ),
                    Some(packet) => {
                        if !xmp_version.as_deref().is_some_and(version_matches) {
                            push_violation(
                                &mut report,
                                std_name,
                                "ISO 15930-7, 6.7.2",
                                "PDF/X-4 requires XMP pdfxid:GTS_PDFXVersion = \"PDF/X-4\"",
                                None,
                            );
                        }
                        if packet
                            .document_id
                            .as_deref()
                            .is_none_or(|s| s.trim().is_empty())
                        {
                            push_violation(
                                &mut report,
                                std_name,
                                "ISO 15930-7, 6.7.2",
                                "PDF/X-4 requires XMP xmpMM:DocumentID",
                                None,
                            );
                        }
                        if packet
                            .instance_id
                            .as_deref()
                            .is_none_or(|s| s.trim().is_empty())
                        {
                            push_violation(
                                &mut report,
                                std_name,
                                "ISO 15930-7, 6.7.2",
                                "PDF/X-4 requires XMP xmpMM:InstanceID",
                                None,
                            );
                        }
                        if packet
                            .create_date
                            .as_deref()
                            .is_none_or(|s| s.trim().is_empty())
                        {
                            push_violation(
                                &mut report,
                                std_name,
                                "ISO 15930-7, 6.7.2",
                                "PDF/X-4 requires XMP xmp:CreateDate",
                                None,
                            );
                        }
                        if packet
                            .modify_date
                            .as_deref()
                            .is_none_or(|s| s.trim().is_empty())
                        {
                            push_violation(
                                &mut report,
                                std_name,
                                "ISO 15930-7, 6.7.2",
                                "PDF/X-4 requires XMP xmp:ModifyDate",
                                None,
                            );
                        }
                    }
                }
            }
        }
        if let Some(iv) = info_version.as_deref()
            && !version_matches(iv)
        {
            push_violation(
                &mut report,
                std_name,
                "ISO 15930-7, 6.7.2",
                format!("/Info /GTS_PDFXVersion ({iv}) disagrees with PDF/X-4"),
                None,
            );
        }
    } else {
        let info_ok = info_version.as_deref().is_some_and(version_matches);
        let xmp_ok = xmp_version.as_deref().is_some_and(version_matches);
        if !info_ok {
            push_violation(
                &mut report,
                std_name,
                "ISO 15930, 6.7",
                format!(
                    "missing or mismatched /Info /GTS_PDFXVersion for {std_name} (expected {}, found {:?})",
                    level.pdfx_version_string(),
                    info_version
                ),
                None,
            );
        }
        if xmp_version.is_some() && !xmp_ok {
            push_violation(
                &mut report,
                std_name,
                "ISO 15930, 6.7",
                format!(
                    "XMP pdfxid:GTS_PDFXVersion ({:?}) disagrees with {std_name}",
                    xmp_version
                ),
                None,
            );
        }
    }

    let info_trapped_name = info_dict.and_then(|d| file.get(d, "Trapped").as_name().cloned());
    let info_trapped = info_trapped_name.as_ref().map(|n| match n.as_bytes() {
        b"True" => Trapped::True,
        b"False" => Trapped::False,
        _ => Trapped::Unknown,
    });
    let xmp_trapped = xmp.as_ref().and_then(|p| p.trapped);
    let trapped_valid = match (info_trapped, xmp_trapped) {
        (Some(Trapped::Unknown), _) | (_, Some(Trapped::Unknown)) => false,
        (Some(a), Some(b)) => a == b,
        (Some(_), None) => level != PdfXLevel::X4,
        (None, Some(_)) => true,
        (None, None) => false,
    };
    if !trapped_valid {
        push_violation(
            &mut report,
            std_name,
            "ISO 15930, 6.7.2",
            "PDF/X requires consistent /Trapped (True or False, never Unknown or conflicting between /Info and XMP)",
            None,
        );
    }

    // 5. GTS_PDFX OutputIntent with valid /DestOutputProfile required.
    let mut oi_space: Option<IccSpace> = None;
    let mut found_pdfx_oi = false;
    if let Object::Array(intents) = file.get(&root, "OutputIntents") {
        for item in intents.iter() {
            let resolved = file.resolve(item);
            let Some(dict) = resolved.as_dict() else {
                continue;
            };
            if file
                .get(dict, "S")
                .as_name()
                .is_none_or(|s| *s != "GTS_PDFX")
            {
                continue;
            }
            found_pdfx_oi = true;
            let has_cond_id = file
                .get(dict, "OutputConditionIdentifier")
                .as_string()
                .is_some_and(|s| !s.to_text().trim().is_empty());
            if !has_cond_id {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 15930, 6.2.2",
                    "GTS_PDFX OutputIntent must specify /OutputConditionIdentifier",
                    item.as_reference(),
                );
            }
            match file.get(dict, "DestOutputProfile") {
                Object::Stream(profile_stream) => {
                    let bytes = file.stream_bytes(&profile_stream).data;
                    match IccProfile::parse(&bytes) {
                        Ok(profile) => {
                            oi_space = Some(profile.space());
                            if level == PdfXLevel::X1a && profile.space() != IccSpace::Cmyk {
                                push_violation(
                                    &mut report,
                                    std_name,
                                    "ISO 15930-1, 6.2.2",
                                    "PDF/X-1a GTS_PDFX OutputIntent must use a CMYK ICC profile",
                                    item.as_reference(),
                                );
                            }
                            if matches!(level, PdfXLevel::X1a | PdfXLevel::X3)
                                && profile.version().0 >= 4
                            {
                                push_violation(
                                    &mut report,
                                    std_name,
                                    "ISO 15930, 6.2.2",
                                    "PDF/X-1a and PDF/X-3 require an ICC v2 DestOutputProfile",
                                    item.as_reference(),
                                );
                            }
                        }
                        Err(_) => {
                            push_violation(
                                &mut report,
                                std_name,
                                "ISO 15930, 6.2.2",
                                "GTS_PDFX OutputIntent /DestOutputProfile is not a valid ICC profile",
                                item.as_reference(),
                            );
                        }
                    }
                }
                _ => {
                    push_violation(
                        &mut report,
                        std_name,
                        "ISO 15930, 6.2.2",
                        "GTS_PDFX OutputIntent must contain a /DestOutputProfile ICC profile stream",
                        item.as_reference(),
                    );
                }
            }
        }
    }
    if !found_pdfx_oi {
        push_violation(
            &mut report,
            std_name,
            "ISO 15930, 6.2.2",
            "catalog /OutputIntents must contain a /S /GTS_PDFX output intent",
            None,
        );
    }

    // 6. Every page must define /TrimBox or /ArtBox (and not both).
    // 7. Recursively scan pages (including inherited /Resources, Form XObjects, annotation /AP,
    //    tiling/shading /Pattern, /Shading, and inline images) for color spaces and transparency.
    let mut color_usage = PdfXColorUsage::default();
    let mut found_transparency = false;
    let mut visited_substreams: HashSet<ObjRef> = HashSet::new();
    let mut visited_pages: HashSet<ObjRef> = HashSet::new();

    for page_idx in 0..file.page_count() {
        if let Ok(page) = file.page(page_idx) {
            if let Some(pid) = page.id() {
                visited_pages.insert(pid);
            }
            let has_trim = page.dict().contains_key("TrimBox");
            let has_art = page.dict().contains_key("ArtBox");
            if !has_trim && !has_art {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 15930, 6.3",
                    format!(
                        "page {} must define either /TrimBox or /ArtBox",
                        page_idx + 1
                    ),
                    page.id(),
                );
            } else if has_trim && has_art {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 15930, 6.3",
                    format!(
                        "page {} must not define both /TrimBox and /ArtBox simultaneously",
                        page_idx + 1
                    ),
                    page.id(),
                );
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
            walk_page_pdfx(
                file,
                page.dict(),
                inherited_res.as_ref(),
                &mut visited_substreams,
                &mut color_usage,
                &mut found_transparency,
            );
        }
    }

    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        if let Object::Stream(stream) = &obj {
            let dict = &stream.dict;
            if matches!(level, PdfXLevel::X1a | PdfXLevel::X3)
                && (dict.is_type("ObjStm") || dict.is_type("XRef"))
            {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 15930, 6.1",
                    "object streams and cross-reference streams are forbidden in PDF/X-1a and PDF/X-3",
                    Some(id),
                );
            }
            if dict.contains_key("F") || dict.contains_key("FFilter") {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 15930, 6.1",
                    "external stream files (/F) are forbidden in PDF/X",
                    Some(id),
                );
            }
            for filter in file.stream_filters(stream) {
                if filter.name == "LZWDecode" {
                    push_violation(
                        &mut report,
                        std_name,
                        "ISO 15930, 6.1",
                        "LZWDecode filter is forbidden in PDF/X",
                        Some(id),
                    );
                }
            }
            if file
                .get(dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Image")
            {
                if dict.contains_key("SMask") {
                    found_transparency = true;
                }
                if !visited_substreams.contains(&id) {
                    record_pdfx_colorspace(
                        file,
                        &file.get(dict, "ColorSpace"),
                        false,
                        false,
                        &mut color_usage,
                    );
                }
            }
            if file
                .get(dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Form")
                && let Some(group) = file.get(dict, "Group").as_dict()
                && file
                    .get(group, "S")
                    .as_name()
                    .is_some_and(|n| *n == "Transparency")
            {
                found_transparency = true;
            }
        }

        let Some(dict) = obj.as_dict() else {
            continue;
        };

        if dict.is_type("ExtGState")
            || dict.contains_key("ca")
            || dict.contains_key("CA")
            || dict.contains_key("BM")
        {
            if file
                .get(dict, "ca")
                .as_f64()
                .is_some_and(|v| v < 1.0 - 1e-6)
                || file
                    .get(dict, "CA")
                    .as_f64()
                    .is_some_and(|v| v < 1.0 - 1e-6)
            {
                found_transparency = true;
            }
            if let Some(bm) = file.get(dict, "BM").as_name()
                && *bm != "Normal"
                && *bm != "Compatible"
            {
                found_transparency = true;
            }
            if let Some(smask) = dict.get("SMask") {
                let resolved = file.resolve(smask);
                if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "None") {
                    found_transparency = true;
                }
            }
        }

        if dict.is_type("Page") && !visited_pages.contains(&id) {
            if let Some(group) = file.get(dict, "Group").as_dict()
                && file
                    .get(group, "S")
                    .as_name()
                    .is_some_and(|n| *n == "Transparency")
            {
                found_transparency = true;
            }
            let own_res = file.get(dict, "Resources").as_dict().cloned();
            walk_page_pdfx(
                file,
                dict,
                own_res.as_ref(),
                &mut visited_substreams,
                &mut color_usage,
                &mut found_transparency,
            );
        }

        if let Some(action_type) = file.get(dict, "S").as_name()
            && matches!(
                action_type.as_bytes(),
                b"JavaScript" | b"Launch" | b"Sound" | b"Movie"
            )
        {
            push_violation(
                &mut report,
                std_name,
                "ISO 15930, 6.8",
                format!("action /{} is forbidden in PDF/X", action_type.to_text()),
                Some(id),
            );
        }
    }

    // Color space enforcement per PDF/X level.
    match level {
        PdfXLevel::X1a => {
            if color_usage.uncalibrated_rgb
                || color_usage.calibrated_non_cmyk
                || color_usage.icc_based
            {
                push_violation(
                    &mut report,
                    std_name,
                    "ISO 15930-4, 6.2.3",
                    "PDF/X-1a allows only CMYK, DeviceGray, and Spot/Separation color spaces; RGB, Lab, CalGray/CalRGB, and all ICCBased color spaces are forbidden",
                    None,
                );
            }
        }
        PdfXLevel::X3 | PdfXLevel::X4 => {
            let clause = if level == PdfXLevel::X3 {
                "ISO 15930-6, 6.2.3"
            } else {
                "ISO 15930-7, 6.2.4"
            };
            if color_usage.uncalibrated_rgb && oi_space != Some(IccSpace::Rgb) {
                push_violation(
                    &mut report,
                    std_name,
                    clause,
                    "uncalibrated DeviceRGB is forbidden in PDF/X-3 and PDF/X-4 without a DefaultRGB calibrated space or RGB OutputIntent",
                    None,
                );
            }
            if color_usage.uncalibrated_cmyk && oi_space != Some(IccSpace::Cmyk) {
                push_violation(
                    &mut report,
                    std_name,
                    clause,
                    "uncalibrated DeviceCMYK is forbidden in PDF/X-3 and PDF/X-4 without a DefaultCMYK calibrated space or CMYK OutputIntent",
                    None,
                );
            }
        }
    }

    // Transparency enforcement: forbidden in X-1a and X-3, allowed in X-4.
    if matches!(level, PdfXLevel::X1a | PdfXLevel::X3) && found_transparency {
        push_violation(
            &mut report,
            std_name,
            if level == PdfXLevel::X1a {
                "ISO 15930-1, 6.4"
            } else {
                "ISO 15930-6, 6.4"
            },
            "transparency (alpha < 1, blend modes, soft masks, or transparency groups) is forbidden in PDF/X-1a and PDF/X-3",
            None,
        );
    }

    // All fonts must be embedded in PDF/X.
    check_fonts_embedded(file, std_name, "ISO 15930, 6.3.5", &mut report);

    // Embedded files are forbidden in PDF/X-1a and X-3.
    if matches!(level, PdfXLevel::X1a | PdfXLevel::X3) {
        let attachments = file
            .get(&root, "Names")
            .as_dict()
            .map(|names| read_name_tree(file, &file.get(names, "EmbeddedFiles")))
            .unwrap_or_default();
        if !attachments.is_empty() {
            push_violation(
                &mut report,
                std_name,
                "ISO 15930, 6.9",
                "embedded file attachments are forbidden in PDF/X-1a and PDF/X-3",
                None,
            );
        }
    }

    report
}

#[derive(Debug, Default)]
struct PdfXColorUsage {
    uncalibrated_rgb: bool,
    uncalibrated_cmyk: bool,
    calibrated_non_cmyk: bool,
    icc_based: bool,
}

fn format_uuid_urn(bytes: &[u8]) -> String {
    let mut b = [0_u8; 16];
    let n = bytes.len().min(16);
    b[..n].copy_from_slice(&bytes[..n]);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "urn:uuid:{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

fn format_xmp_iso8601(date: crate::syntax::PdfDate) -> String {
    let zone = match date.utc_offset {
        None | Some(0) => "Z".to_owned(),
        Some(minutes) => {
            let sign = if minutes < 0 { '-' } else { '+' };
            let abs = minutes.unsigned_abs();
            format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
        }
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
        date.year, date.month, date.day, date.hour, date.minute, date.second
    )
}

fn record_pdfx_colorspace(
    file: &File,
    obj: &Object,
    has_def_rgb: bool,
    has_def_cmyk: bool,
    usage: &mut PdfXColorUsage,
) {
    let resolved = file.resolve(obj);
    match resolved {
        Object::Name(name) => match name.as_bytes() {
            b"DeviceRGB" | b"RGB" => {
                if has_def_rgb {
                    usage.calibrated_non_cmyk = true;
                } else {
                    usage.uncalibrated_rgb = true;
                }
            }
            b"DeviceCMYK" | b"CMYK" if !has_def_cmyk => {
                usage.uncalibrated_cmyk = true;
            }
            _ => {}
        },
        Object::Array(arr) => {
            let Some(first) = arr.first().and_then(|o| file.resolve(o).as_name().cloned()) else {
                return;
            };
            match first.as_bytes() {
                b"DeviceRGB" | b"RGB" => {
                    if has_def_rgb {
                        usage.calibrated_non_cmyk = true;
                    } else {
                        usage.uncalibrated_rgb = true;
                    }
                }
                b"DeviceCMYK" | b"CMYK" if !has_def_cmyk => {
                    usage.uncalibrated_cmyk = true;
                }
                b"CalRGB" | b"CalGray" | b"Lab" => usage.calibrated_non_cmyk = true,
                b"ICCBased" => {
                    usage.icc_based = true;
                    if let Some(stream_obj) = arr.get(1)
                        && let Object::Stream(stream) = file.resolve(stream_obj)
                    {
                        let n = file.get(&stream.dict, "N").as_int().unwrap_or(0);
                        if n != 4 {
                            usage.calibrated_non_cmyk = true;
                        }
                    }
                }
                b"Indexed" | b"I" => {
                    if let Some(base) = arr.get(1) {
                        record_pdfx_colorspace(file, base, has_def_rgb, has_def_cmyk, usage);
                    }
                }
                b"Separation" | b"DeviceN" | b"NChannel" => {
                    if let Some(alt) = arr.get(2) {
                        record_pdfx_colorspace(file, alt, has_def_rgb, has_def_cmyk, usage);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn walk_page_pdfx(
    file: &File,
    page: &Dict,
    page_res: Option<&Dict>,
    visited: &mut HashSet<ObjRef>,
    usage: &mut PdfXColorUsage,
    transparency: &mut bool,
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
        scan_pdfx_content_bytes(file, &bytes, page_res, usage);
    }
    if let Some(res) = page_res {
        walk_pdfx_resources(file, res, visited, usage, transparency, 0);
    }

    if let Object::Array(annots) = file.get(page, "Annots") {
        for annot_item in annots.iter() {
            let resolved = file.resolve(annot_item);
            let Some(adict) = resolved.as_dict() else {
                continue;
            };
            if file
                .get(adict, "CA")
                .as_f64()
                .is_some_and(|v| v < 1.0 - 1e-6)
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
                walk_pdfx_appearance(file, entry, page_res, visited, usage, transparency);
            }
        }
    }
}

fn walk_pdfx_appearance(
    file: &File,
    entry: &Object,
    fallback_res: Option<&Dict>,
    visited: &mut HashSet<ObjRef>,
    usage: &mut PdfXColorUsage,
    transparency: &mut bool,
) {
    if let Some(id) = entry.as_reference()
        && !visited.insert(id)
    {
        return;
    }
    match file.resolve(entry) {
        Object::Stream(stream) => {
            walk_pdfx_form_or_pattern(file, &stream, fallback_res, visited, usage, transparency, 0);
        }
        Object::Dict(states) => {
            for (_, val) in states.iter() {
                if let Some(sid) = val.as_reference()
                    && !visited.insert(sid)
                {
                    continue;
                }
                if let Object::Stream(stream) = file.resolve(val) {
                    walk_pdfx_form_or_pattern(
                        file,
                        &stream,
                        fallback_res,
                        visited,
                        usage,
                        transparency,
                        0,
                    );
                }
            }
        }
        _ => {}
    }
}

fn walk_pdfx_form_or_pattern(
    file: &File,
    stream: &Stream,
    fallback_res: Option<&Dict>,
    visited: &mut HashSet<ObjRef>,
    usage: &mut PdfXColorUsage,
    transparency: &mut bool,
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
            record_pdfx_colorspace(file, cs, false, false, usage);
        }
    }
    let own_res = file.get(&stream.dict, "Resources").as_dict().cloned();
    let active_res = own_res.as_ref().or(fallback_res);
    let bytes = file.stream_bytes(stream).data;
    scan_pdfx_content_bytes(file, &bytes, active_res, usage);
    if let Some(res) = own_res.as_ref() {
        walk_pdfx_resources(file, res, visited, usage, transparency, depth + 1);
    }
}

fn walk_pdfx_resources(
    file: &File,
    res: &Dict,
    visited: &mut HashSet<ObjRef>,
    usage: &mut PdfXColorUsage,
    transparency: &mut bool,
    depth: usize,
) {
    if depth > 64 || visited.len() > MAX_WALK {
        return;
    }
    let cs_obj = file.get(res, "ColorSpace");
    let cs_dict = cs_obj.as_dict();
    let has_def_rgb = cs_dict.is_some_and(|d| d.contains_key("DefaultRGB"));
    let has_def_cmyk = cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK"));
    if let Some(cs_map) = cs_dict {
        for (_, val) in cs_map.iter() {
            record_pdfx_colorspace(file, val, false, false, usage);
        }
    }
    if let Some(gs_dict) = file.get(res, "ExtGState").as_dict() {
        for (_, gs_val) in gs_dict.iter() {
            if let Some(gs) = file.resolve(gs_val).as_dict() {
                if file.get(gs, "ca").as_f64().is_some_and(|v| v < 1.0 - 1e-6)
                    || file.get(gs, "CA").as_f64().is_some_and(|v| v < 1.0 - 1e-6)
                {
                    *transparency = true;
                }
                if let Some(bm) = file.get(gs, "BM").as_name()
                    && *bm != "Normal"
                    && *bm != "Compatible"
                {
                    *transparency = true;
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
                                walk_pdfx_form_or_pattern(
                                    file,
                                    &g_stream,
                                    Some(res),
                                    visited,
                                    usage,
                                    transparency,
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
                record_pdfx_colorspace(file, cs, has_def_rgb, has_def_cmyk, usage);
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
                    walk_pdfx_form_or_pattern(
                        file,
                        &pat_stream,
                        Some(res),
                        visited,
                        usage,
                        transparency,
                        depth + 1,
                    );
                }
                Object::Dict(pat_d) => {
                    if let Some(sh) = pat_d.get("Shading")
                        && let Some(sd) = file.resolve(sh).as_dict()
                        && let Some(cs) = sd.get("ColorSpace")
                    {
                        record_pdfx_colorspace(file, cs, has_def_rgb, has_def_cmyk, usage);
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
                        walk_pdfx_form_or_pattern(
                            file,
                            &xstream,
                            Some(res),
                            visited,
                            usage,
                            transparency,
                            depth + 1,
                        );
                    }
                    Some(n) if *n == "Image" => {
                        if xstream.dict.contains_key("SMask") {
                            *transparency = true;
                        }
                        if let Some(cs) = xstream.dict.get("ColorSpace") {
                            record_pdfx_colorspace(file, cs, has_def_rgb, has_def_cmyk, usage);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn scan_pdfx_content_bytes(
    file: &File,
    bytes: &[u8],
    res: Option<&Dict>,
    usage: &mut PdfXColorUsage,
) {
    let cs = res.map(|d| file.get(d, "ColorSpace"));
    let cs_dict = cs.as_ref().and_then(Object::as_dict);
    let has_def_rgb = cs_dict.is_some_and(|d| d.contains_key("DefaultRGB"));
    let has_def_cmyk = cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK"));

    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::Rgb(_, _) => {
                if has_def_rgb {
                    usage.calibrated_non_cmyk = true;
                } else {
                    usage.uncalibrated_rgb = true;
                }
            }
            Operation::Cmyk(_, _) if !has_def_cmyk => {
                usage.uncalibrated_cmyk = true;
            }
            Operation::ColorSpace(_, name) => match name.as_bytes() {
                b"DeviceRGB" => {
                    if has_def_rgb {
                        usage.calibrated_non_cmyk = true;
                    } else {
                        usage.uncalibrated_rgb = true;
                    }
                }
                b"DeviceCMYK" if !has_def_cmyk => {
                    usage.uncalibrated_cmyk = true;
                }
                _ => {}
            },
            Operation::InlineImage(stream) => {
                if let Some(img_cs) = stream.dict.get("ColorSpace") {
                    let resolved_cs = match img_cs.as_name() {
                        Some(name) => cs_dict
                            .and_then(|d| d.get_bytes(name.as_bytes()))
                            .unwrap_or(img_cs),
                        None => img_cs,
                    };
                    record_pdfx_colorspace(file, resolved_cs, has_def_rgb, has_def_cmyk, usage);
                }
            }
            _ => {}
        }
    }
}

fn check_fonts_embedded(
    file: &File,
    std_name: &'static str,
    clause: &'static str,
    report: &mut ConformanceReport,
) {
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if !dict.is_type("Font") {
            continue;
        }
        let subtype_obj = file.get(dict, "Subtype");
        let Some(subtype) = subtype_obj.as_name() else {
            continue;
        };
        if matches!(subtype.as_bytes(), b"Type0" | b"Type3") {
            continue;
        }
        let embedded = file
            .get(dict, "FontDescriptor")
            .as_dict()
            .is_some_and(|fd| {
                fd.contains_key("FontFile")
                    || fd.contains_key("FontFile2")
                    || fd.contains_key("FontFile3")
            });
        if !embedded {
            let name = file
                .get(dict, "BaseFont")
                .as_name()
                .map_or_else(|| "unnamed".to_owned(), |n| n.to_text().into_owned());
            push_violation(
                report,
                std_name,
                clause,
                format!("font '{name}' is not embedded"),
                Some(id),
            );
        }
    }
}

fn check_unicode_mappings(
    file: &File,
    std_name: &'static str,
    clause: &'static str,
    report: &mut ConformanceReport,
) {
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if !dict.is_type("Font") {
            continue;
        }
        let subtype_obj = file.get(dict, "Subtype");
        let Some(subtype) = subtype_obj.as_name() else {
            continue;
        };
        if matches!(subtype.as_bytes(), b"Type0" | b"Type3") && !dict.contains_key("ToUnicode") {
            push_violation(
                report,
                std_name,
                clause,
                format!("{} font must include a /ToUnicode CMap", subtype.to_text()),
                Some(id),
            );
        } else if matches!(subtype.as_bytes(), b"Type1" | b"TrueType" | b"MMType1")
            && !dict.contains_key("ToUnicode")
        {
            let has_std_enc = file
                .get(dict, "Encoding")
                .as_name()
                .is_some_and(|n| matches!(n.as_bytes(), b"WinAnsiEncoding" | b"MacRomanEncoding"));
            if !has_std_enc {
                push_violation(
                    report,
                    std_name,
                    clause,
                    "simple font without WinAnsiEncoding/MacRomanEncoding must include /ToUnicode",
                    Some(id),
                );
            }
        }
    }
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<ExtendedProfile>();
    assert_shared::<PdfXLevel>();
    assert_shared::<PdfXOptions>();
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::syntax::OpenOptions;

    fn make_cmyk_page(version: &str, content: &str, extra_page: &str) -> File {
        let raw = format!(
            "%PDF-{version}\n\
             1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 200] >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R {extra_page} >> endobj\n\
             4 0 obj << /Length {} >>\nstream\n{content}\nendstream\nendobj\n\
             trailer << /Root 1 0 R >>\nstartxref\n0\n%%EOF\n",
            content.len()
        );
        File::open(Arc::from(raw.into_bytes()), &OpenOptions::default()).expect("opens")
    }

    #[test]
    fn prepare_pdfx_x1a_and_x4_round_trip_and_validate() {
        let cmyk_file = make_cmyk_page("1.4", "0 1 1 0 k 10 10 50 50 re f", "");
        let x1a = prepare_pdfx(&cmyk_file, &PdfXOptions::new(PdfXLevel::X1a))
            .expect("CMYK file prepares cleanly for PDF/X-1a");
        let report = check_extended_conformance(&x1a, ExtendedProfile::PdfX1a);
        assert!(report.is_conformant(), "violations: {report}");

        let xmp = XmpPacket::from_file(&x1a).expect("XMP written");
        assert_eq!(
            xmp.custom
                .get(&(
                    NS_PDFX_ID.to_owned(),
                    "pdfxid".to_owned(),
                    "GTS_PDFXVersion".to_owned()
                ))
                .map(String::as_str),
            Some("PDF/X-1a:2003")
        );

        // PDF 1.7 input must be downgraded to PDF 1.6 for PDF/X-4 with DocumentID/InstanceID/dates.
        let x4_base = make_cmyk_page("1.7", "0.2 0.3 0.4 0.1 k 0 0 100 100 re f", "");
        let x4 = prepare_pdfx(&x4_base, &PdfXOptions::new(PdfXLevel::X4))
            .expect("CMYK file prepares cleanly for PDF/X-4");
        assert_eq!(x4.version(), PdfVersion::new(1, 6));
        assert!(check_extended_conformance(&x4, ExtendedProfile::PdfX4).is_conformant());
        let x4_xmp = XmpPacket::from_file(&x4).expect("X-4 XMP");
        assert!(x4_xmp.document_id.is_some());
        assert!(x4_xmp.instance_id.is_some());
        assert!(x4_xmp.create_date.is_some());
        assert!(x4_xmp.modify_date.is_some());
    }

    #[test]
    fn pdfx_forbids_cmyk_iccbased_in_x1a_and_device_cmyk_with_rgb_oi_in_x4_and_scans_nested_forms()
    {
        // 1. 4-component ICCBased CMYK must be rejected in PDF/X-1a.
        let base = make_cmyk_page("1.4", "/CS1 cs 0 1 0 0 scn 0 0 10 10 re f", "");
        let mut edit = Edit::new(&base);
        let cmyk_icc = write_profile(&ProfileSpec {
            version: IccVersion::V2,
            description: "CMYK",
            model: ProfileModel::Cmyk,
        });
        let mut icc_d = Dict::new();
        icc_d.set("N", 4);
        let icc_ref = edit.add(Stream::new(icc_d, cmyk_icc));
        let page_id = base.page(0).expect("p0").id().expect("pid");
        edit.update_dict(page_id, |d| {
            let mut cs = Dict::new();
            cs.set(
                "CS1",
                vec![Object::name("ICCBased"), Object::Reference(icc_ref)],
            );
            let mut res = Dict::new();
            res.set("ColorSpace", cs);
            d.set("Resources", res);
        })
        .expect("sets ICCBased");
        let with_icc = edit.commit();
        assert!(prepare_pdfx(&with_icc, &PdfXOptions::new(PdfXLevel::X1a)).is_err());

        // 2. DeviceCMYK against an RGB OutputIntent must fail PDF/X-4.
        let rgb_icc = write_profile(&ProfileSpec {
            version: IccVersion::V4,
            description: "sRGB",
            model: ProfileModel::srgb(),
        });
        let mut opts = PdfXOptions::new(PdfXLevel::X4);
        opts.icc_profile = Some(rgb_icc);
        let cmyk_doc = make_cmyk_page("1.6", "0 1 1 0 k 0 0 10 10 re f", "");
        assert!(prepare_pdfx(&cmyk_doc, &opts).is_err());

        // 3. DeviceRGB hidden inside a Form XObject must be caught in PDF/X-1a.
        let form_base = make_cmyk_page("1.4", "/Fm1 Do", "");
        let mut edit = Edit::new(&form_base);
        let mut fm_dict = Dict::new();
        fm_dict.set("Type", Object::name("XObject"));
        fm_dict.set("Subtype", Object::name("Form"));
        fm_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(50),
                Object::Int(50),
            ],
        );
        let fm_ref = edit.add(Stream::new(fm_dict, b"1 0 0 rg 0 0 10 10 re f".to_vec()));
        let pid = form_base.page(0).expect("p0").id().expect("pid");
        edit.update_dict(pid, |d| {
            let mut xo = Dict::new();
            xo.set("Fm1", fm_ref);
            let mut res = Dict::new();
            res.set("XObject", xo);
            d.set("Resources", res);
        })
        .expect("sets form");
        let with_rgb_form = edit.commit();
        assert!(prepare_pdfx(&with_rgb_form, &PdfXOptions::new(PdfXLevel::X1a)).is_err());
    }

    #[test]
    fn pdfx_rejects_rgb_in_x1a_and_transparency_in_x3_but_allows_transparency_in_x4() {
        let rgb_file = make_cmyk_page("1.4", "1 0 0 rg 10 10 20 20 re f", "");
        let err = prepare_pdfx(&rgb_file, &PdfXOptions::new(PdfXLevel::X1a))
            .expect_err("DeviceRGB must fail PDF/X-1a");
        assert!(matches!(err, WritePdfError::Conformance(_)));

        let trans_file = make_cmyk_page(
            "1.4",
            "0 0 0 1 k 10 10 20 20 re f",
            "/Group << /Type /Group /S /Transparency /CS /DeviceCMYK >>",
        );
        assert!(prepare_pdfx(&trans_file, &PdfXOptions::new(PdfXLevel::X3)).is_err());

        let trans_x4 = make_cmyk_page(
            "1.6",
            "0 0 0 1 k 10 10 20 20 re f",
            "/Group << /Type /Group /S /Transparency /CS /DeviceCMYK >>",
        );
        assert!(prepare_pdfx(&trans_x4, &PdfXOptions::new(PdfXLevel::X4)).is_ok());
    }

    #[test]
    fn extended_wtpdf_and_level_a_validators_detect_missing_structure() {
        let untagged = make_cmyk_page("2.0", "0 0 0 1 k 10 10 20 20 re f", "");
        let wtpdf = check_extended_conformance(&untagged, ExtendedProfile::WtpdfAccessibility);
        assert!(!wtpdf.is_conformant());
        assert!(
            wtpdf
                .violations
                .iter()
                .any(|v| v.message.contains("StructTreeRoot"))
        );

        let a2a = check_extended_conformance(&untagged, ExtendedProfile::PdfA2a);
        assert!(!a2a.is_conformant());
        assert!(
            a2a.violations
                .iter()
                .any(|v| v.message.contains("MarkInfo"))
        );
    }
}
