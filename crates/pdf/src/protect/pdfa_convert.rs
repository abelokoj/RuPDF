//! Archival `PDF/A` conversion, declarative compliance policy checking, and `/Info` to `XMP`
//! metadata synchronization repair (ISO 19005-1..4; ISO 16684-1).
//!
//! - [`convert_to_pdfa`] transforms an existing [`File`] toward a target [`ExtendedPdfAProfile`]
//!   (`1b`, `1a`, `2b`, `2u`, `2a`, `3b`, `3u`, `3a`, `4`, `4e`, `4f`), recording every
//!   [`ConversionAction`] taken and any remaining [`ConformanceViolation`] or [`ConversionBlocker`].
//! - [`check_policy`] evaluates declarative [`PolicyRule`] constraints and returns a [`PolicyReport`].
//! - [`fix_metadata_sync`] repairs `/Info` to `XMP` discrepancies and normalizes malformed `XMP` dates.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Write as _};
use std::sync::Arc;

use rupdf_codec::crypto::sha256;
use rupdf_codec::encode_flate;
use rupdf_color::{IccProfile, IccSpace, IccVersion, ProfileModel, ProfileSpec, write_profile};
use rupdf_core::Rect;
use rupdf_font::cmap::{BundledCMaps, CMap};
use rupdf_font::encoding::{
    BaseEncoding, Encoding, glyph_name_to_unicode, glyph_name_to_unicode_lenient,
};
use rupdf_font::subset::{CffContainer, CffKeying, CmapPolicy, EmbedOptions, font_file};
use rupdf_font::type1::Type1Font;
use rupdf_font::{
    CmapTable, FallbackQuery, Font, FontFormat, FontLibrary, GlyphId, WritingMode,
    standard_font_name,
};

use super::ProtectError;
use super::metadata::read_metadata;
use super::read;
use crate::content::{Operation, OperationParser, TextItem, write_operations};
use crate::syntax::write::{
    EncryptionChange, Garbage, WriteMode, WriteOptions, write as write_pdf_bytes,
};
use crate::syntax::{
    Dict, Edit, File, Name, ObjRef, Object, OpenOptions, PdfDate, PdfString, PdfVersion, Stream,
    read_name_tree,
};
use crate::writer::{
    Conformance, ConformanceViolation, ExtendedProfile, PdfALevel, XmpPacket, check_conformance,
    check_extended_conformance, validate_xmp_for_pdfa,
};

/// Maximum indirect objects walked while scanning or converting a document.
const MAX_WALK: usize = 100_000;

/// Compression level for newly embedded `ICC` and font streams.
const FLATE_LEVEL: u8 = 6;

/// Target `PDF/A` conformance level for [`convert_to_pdfa`] and [`PolicyRule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ExtendedPdfAProfile {
    /// `PDF/A-1b` (ISO 19005-1 level B, PDF 1.4).
    A1b,
    /// `PDF/A-1a` (ISO 19005-1 level A, PDF 1.4, tagged + Unicode).
    A1a,
    /// `PDF/A-2b` (ISO 19005-2 level B, PDF 1.7).
    #[default]
    A2b,
    /// `PDF/A-2u` (ISO 19005-2 level U, PDF 1.7, Unicode).
    A2u,
    /// `PDF/A-2a` (ISO 19005-2 level A, PDF 1.7, tagged + Unicode).
    A2a,
    /// `PDF/A-3b` (ISO 19005-3 level B, PDF 1.7, associated files).
    A3b,
    /// `PDF/A-3u` (ISO 19005-3 level U, PDF 1.7, associated files + Unicode).
    A3u,
    /// `PDF/A-3a` (ISO 19005-3 level A, PDF 1.7, associated files + tagged + Unicode).
    A3a,
    /// `PDF/A-4` (ISO 19005-4, PDF 2.0).
    A4,
    /// `PDF/A-4e` (ISO 19005-4 engineering profile, PDF 2.0).
    A4e,
    /// `PDF/A-4f` (ISO 19005-4 embedded files profile, PDF 2.0).
    A4f,
}

impl ExtendedPdfAProfile {
    /// Returns the canonical profile label such as `"PDF/A-2u"`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::A1b => "PDF/A-1b",
            Self::A1a => "PDF/A-1a",
            Self::A2b => "PDF/A-2b",
            Self::A2u => "PDF/A-2u",
            Self::A2a => "PDF/A-2a",
            Self::A3b => "PDF/A-3b",
            Self::A3u => "PDF/A-3u",
            Self::A3a => "PDF/A-3a",
            Self::A4 => "PDF/A-4",
            Self::A4e => "PDF/A-4e",
            Self::A4f => "PDF/A-4f",
        }
    }

    /// Returns the ISO 19005 part number (`1`, `2`, `3`, or `4`).
    #[must_use]
    pub const fn part(self) -> u8 {
        match self {
            Self::A1b | Self::A1a => 1,
            Self::A2b | Self::A2u | Self::A2a => 2,
            Self::A3b | Self::A3u | Self::A3a => 3,
            Self::A4 | Self::A4e | Self::A4f => 4,
        }
    }

    /// Returns the `pdfaid:conformance` letter, or `None` for plain `PDF/A-4`.
    #[must_use]
    pub const fn conformance_letter(self) -> Option<&'static str> {
        match self {
            Self::A1b | Self::A2b | Self::A3b => Some("B"),
            Self::A2u | Self::A3u => Some("U"),
            Self::A1a | Self::A2a | Self::A3a => Some("A"),
            Self::A4 => None,
            Self::A4e => Some("E"),
            Self::A4f => Some("F"),
        }
    }

    /// Returns the `pdfaid:rev` year string for `PDF/A-4` variants.
    #[must_use]
    pub const fn revision(self) -> Option<&'static str> {
        match self {
            Self::A4 | Self::A4e | Self::A4f => Some("2020"),
            _ => None,
        }
    }

    /// Returns the required PDF version for this profile.
    #[must_use]
    pub const fn pdf_version(self) -> PdfVersion {
        match self {
            Self::A1b | Self::A1a => PdfVersion::new(1, 4),
            Self::A2b | Self::A2u | Self::A2a | Self::A3b | Self::A3u | Self::A3a => {
                PdfVersion::new(1, 7)
            }
            Self::A4 | Self::A4e | Self::A4f => PdfVersion::new(2, 0),
        }
    }

    /// Returns the preferred `ICC` profile version for output intents.
    ///
    /// ISO 19005-1 forbids ICC v4 and ISO 19005-2/3 cap ICC at v4.2.0, while synthesized
    /// `IccVersion::V4` profiles carry version 4.4.0; parts 1 through 3 therefore emit ICC v2.4.
    #[must_use]
    pub const fn icc_version(self) -> IccVersion {
        match self {
            Self::A4 | Self::A4e | Self::A4f => IccVersion::V4,
            _ => IccVersion::V2,
        }
    }

    /// Returns whether this profile permits arbitrary associated embedded files (`/AF`).
    #[must_use]
    pub const fn allows_arbitrary_attachments(self) -> bool {
        matches!(
            self,
            Self::A3b | Self::A3u | Self::A3a | Self::A4e | Self::A4f
        )
    }

    /// Parses a short profile string (`"1b"`, `"2b"`, `"2u"`, `"2a"`, `"3b"`, `"3u"`, `"3a"`,
    /// `"4"`, `"4e"`, `"4f"`, or full `"PDF/A-..."`).
    #[must_use]
    pub fn parse_label(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "1b" | "a1b" | "a-1b" | "pdf/a-1b" | "pdfa-1b" => Some(Self::A1b),
            "1a" | "a1a" | "a-1a" | "pdf/a-1a" | "pdfa-1a" => Some(Self::A1a),
            "2b" | "a2b" | "a-2b" | "pdf/a-2b" | "pdfa-2b" => Some(Self::A2b),
            "2u" | "a2u" | "a-2u" | "pdf/a-2u" | "pdfa-2u" => Some(Self::A2u),
            "2a" | "a2a" | "a-2a" | "pdf/a-2a" | "pdfa-2a" => Some(Self::A2a),
            "3b" | "a3b" | "a-3b" | "pdf/a-3b" | "pdfa-3b" => Some(Self::A3b),
            "3u" | "a3u" | "a-3u" | "pdf/a-3u" | "pdfa-3u" => Some(Self::A3u),
            "3a" | "a3a" | "a-3a" | "pdf/a-3a" | "pdfa-3a" => Some(Self::A3a),
            "4" | "a4" | "a-4" | "pdf/a-4" | "pdfa-4" => Some(Self::A4),
            "4e" | "a4e" | "a-4e" | "pdf/a-4e" | "pdfa-4e" => Some(Self::A4e),
            "4f" | "a4f" | "a-4f" | "pdf/a-4f" | "pdfa-4f" => Some(Self::A4f),
            _ => None,
        }
    }

    const fn xmp_validation_level(self) -> PdfALevel {
        match self {
            Self::A1a => PdfALevel::A1a,
            Self::A1b => PdfALevel::A1b,
            Self::A2a => PdfALevel::A2a,
            Self::A2b => PdfALevel::A2b,
            Self::A2u => PdfALevel::A2u,
            Self::A3b | Self::A3u | Self::A3a => PdfALevel::A3b,
            Self::A4 => PdfALevel::A4,
            Self::A4e => PdfALevel::A4e,
            Self::A4f => PdfALevel::A4f,
        }
    }

    fn validate(self, file: &File) -> Vec<ConformanceViolation> {
        match self {
            Self::A1a => check_conformance(file, Conformance::pdf_a(PdfALevel::A1a)).violations,
            Self::A1b => check_conformance(file, Conformance::pdf_a(PdfALevel::A1b)).violations,
            Self::A2a => check_conformance(file, Conformance::pdf_a(PdfALevel::A2a)).violations,
            Self::A2b => check_conformance(file, Conformance::pdf_a(PdfALevel::A2b)).violations,
            Self::A2u => check_conformance(file, Conformance::pdf_a(PdfALevel::A2u)).violations,
            Self::A3b => check_conformance(file, Conformance::pdf_a(PdfALevel::A3b)).violations,
            Self::A4 => check_conformance(file, Conformance::pdf_a(PdfALevel::A4)).violations,
            Self::A4e => check_conformance(file, Conformance::pdf_a(PdfALevel::A4e)).violations,
            Self::A4f => check_conformance(file, Conformance::pdf_a(PdfALevel::A4f)).violations,
            Self::A3a => check_extended_conformance(file, ExtendedProfile::PdfA3a).violations,
            Self::A3u => check_extended_conformance(file, ExtendedProfile::PdfA3u).violations,
        }
    }
}

impl fmt::Display for ExtendedPdfAProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Policy for non-archival PDF actions (`/JavaScript`, `/Launch`, `/Sound`, `/Movie`, etc.)
/// during [`convert_to_pdfa`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ActionPolicy {
    /// Remove forbidden actions from catalog, pages, annotations, and indirect objects.
    #[default]
    StripForbidden,
    /// Keep actions untouched and report any forbidden action as a conversion blocker.
    KeepForbidden,
}

/// Configuration for [`convert_to_pdfa`].
#[derive(Clone)]
#[non_exhaustive]
pub struct PdfAConvertOptions {
    /// Target `PDF/A` conformance level.
    pub target: ExtendedPdfAProfile,
    /// Optional raw `ICC` profile bytes for the `GTS_PDFA1` `/OutputIntents` stream.
    /// When `None`, an `sRGB` or `CMYK` profile matching the document's device color usage is
    /// generated automatically.
    pub output_intent_icc: Option<Vec<u8>>,
    /// Optional document title written to `/Info /Title` (when allowed) and `XMP` `dc:title`.
    pub title: Option<String>,
    /// Optional `BCP 47` language tag written to `/Catalog /Lang` and `XMP` `dc:language`.
    pub language: Option<String>,
    /// Whether to strip forbidden interactive/multimedia actions during conversion.
    pub strip_forbidden_actions: ActionPolicy,
    /// Optional [`FontLibrary`] used to locate and embed missing font programs when available.
    pub font_library: Option<Arc<FontLibrary>>,
}

impl PdfAConvertOptions {
    /// Creates default conversion options for `target`.
    #[must_use]
    pub const fn new(target: ExtendedPdfAProfile) -> Self {
        Self {
            target,
            output_intent_icc: None,
            title: None,
            language: None,
            strip_forbidden_actions: ActionPolicy::StripForbidden,
            font_library: None,
        }
    }
}

impl Default for PdfAConvertOptions {
    fn default() -> Self {
        Self::new(ExtendedPdfAProfile::A2b)
    }
}

impl fmt::Debug for PdfAConvertOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfAConvertOptions")
            .field("target", &self.target)
            .field("has_output_intent_icc", &self.output_intent_icc.is_some())
            .field("title", &self.title)
            .field("language", &self.language)
            .field("strip_forbidden_actions", &self.strip_forbidden_actions)
            .field("has_font_library", &self.font_library.is_some())
            .finish()
    }
}

/// One modification performed by [`convert_to_pdfa`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConversionAction {
    /// Adjusted the PDF version to match the target profile.
    UpdatedPdfVersion {
        /// Version before conversion.
        from: PdfVersion,
        /// Version after conversion.
        to: PdfVersion,
    },
    /// Embedded or replaced a `GTS_PDFA1` `/OutputIntents` entry.
    AddedOutputIntent {
        /// Color space of the embedded `ICC` profile.
        space: String,
        /// Output condition identifier written into `/OutputConditionIdentifier`.
        identifier: String,
    },
    /// Stripped a forbidden PDF action dictionary or trigger entry.
    StrippedForbiddenAction {
        /// Action subtype or trigger key removed.
        action_type: String,
        /// Indirect object affected, if applicable.
        object: Option<ObjRef>,
    },
    /// Added a two-element `/ID` array to the file trailer.
    AddedFileId,
    /// Synchronized `/Info` and catalog `/Metadata` `XMP` packet with `pdfaid` identification.
    SynchronizedXmpAndInfo,
    /// Added missing `/AFRelationship` (and default MIME `/Subtype` if needed) to an embedded file.
    AddedAfRelationship {
        /// Embedded file name.
        filename: String,
        /// Relationship name assigned.
        relationship: String,
    },
    /// Associated embedded files in the catalog `/AF` array.
    AssociatedEmbeddedFiles {
        /// Number of file specifications added to `/AF`.
        count: usize,
    },
    /// Removed `/Info` entries forbidden by `PDF/A-4` (retaining only `/ModDate` when `/Catalog`
    /// `/PieceInfo` is present).
    CleanedInfoForPdfA4 {
        /// Keys removed from `/Info`.
        removed_keys: Vec<String>,
    },
    /// Embedded a missing font program from the supplied [`FontLibrary`].
    EmbeddedFontFromLibrary {
        /// `PostScript` / base font name.
        font_name: String,
        /// Indirect font dictionary object.
        object: ObjRef,
    },
    /// Set `/Catalog /Lang`.
    SetCatalogLanguage {
        /// `BCP 47` language tag written.
        language: String,
    },
    /// Removed encryption so the archival output is unencrypted.
    RemovedEncryption,
    /// Re-encoded a forbidden `/LZWDecode` stream as `/FlateDecode`.
    ReencodedLzwStream {
        /// Indirect stream object re-encoded.
        object: ObjRef,
    },
    /// Disabled `/Interpolate true` on Image `XObject`s.
    DisabledImageInterpolation {
        /// Number of image streams updated to `/Interpolate false`.
        count: usize,
    },
    /// Stripped forbidden `/TR`, non-Default `/TR2`, or halftone `/TransferFunction` entries.
    StrippedTransferFunctions {
        /// Number of transfer function entries removed.
        count: usize,
    },
    /// Repaired annotation `/F` flags and/or synthesized missing `/AP` normal appearance streams.
    RepairedAnnotations {
        /// Number of annotations whose `/F` flags were added or repaired.
        flags_fixed: usize,
        /// Number of annotations given a synthesized `/AP` appearance stream or `/AS` state.
        appearances_added: usize,
    },
    /// Removed (PDF/A-2/3/4) or rebuilt (PDF/A-1) `/CIDSet` streams on `CIDFont` descriptors.
    RepairedCidSet {
        /// Number of `CIDFont` descriptors repaired.
        count: usize,
    },
    /// Stripped undeclared custom `XMP` properties outside predefined `PDF/A` schemas.
    StrippedUndeclaredXmpProperties {
        /// Number of undeclared `XMP` properties removed.
        count: usize,
    },
    /// Recomputed mismatched font `/Widths` or `/W` glyph widths from embedded font programs.
    RepairedFontWidths {
        /// Number of font dictionaries whose glyph widths were repaired.
        count: usize,
    },
    /// Reset `ExtGState` overprint mode (`/OPM`) from `1` to `0` for `ICCBased` `CMYK` compatibility.
    SanitizedOverprintMode {
        /// Number of `ExtGState` dictionaries whose `/OPM` was reset to `0`.
        count: usize,
    },
    /// Removed (`PDF/A-2/3/4`) or rebuilt (`PDF/A-1`) `/CharSet` strings on `Type1`/`CFF` font descriptors.
    RepairedCharSet {
        /// Number of font descriptors whose `/CharSet` was rebuilt or removed.
        count: usize,
    },
    /// Replaced forbidden Unicode scalar values (`U+0000`, `U+FEFF`, `U+FFFE`) in `/ToUnicode` `CMap`s.
    SanitizedToUnicodeCmaps {
        /// Number of `/ToUnicode` `CMap` streams sanitized.
        count: usize,
    },
}

/// One unresolved issue that prevented full `PDF/A` conformance.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConversionBlocker {
    /// Standard clause reference.
    pub clause: &'static str,
    /// Plain-language explanation of the blocker.
    pub reason: String,
    /// Indirect object associated with the blocker, if any.
    pub object: Option<ObjRef>,
}

/// Detailed report returned by [`convert_to_pdfa`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConversionReport {
    /// Target `PDF/A` profile requested.
    pub target: ExtendedPdfAProfile,
    /// `true` when post-conversion built-in checks detected no remaining violations or blockers.
    ///
    /// Passing `RuPDF`'s built-in checks does not replace full external verification (such as
    /// `veraPDF`).
    pub converted: bool,
    /// All automated remediation actions performed during conversion.
    pub actions_taken: Vec<ConversionAction>,
    /// Any remaining conformance violations reported after conversion.
    pub remaining_violations: Vec<ConformanceViolation>,
    /// Unresolvable blockers extracted from `remaining_violations`.
    pub blockers: Vec<ConversionBlocker>,
}

/// Converts an existing [`File`] toward `options.target` (`PDF/A`), validates the result, and
/// returns the updated [`File`] together with a complete [`ConversionReport`].
///
/// # Errors
///
/// Returns [`ProtectError::InvalidInput`] if caller-supplied `ICC` bytes are invalid, or
/// [`ProtectError::Syntax`] if rewriting the file fails.
pub fn convert_to_pdfa(
    file: &File,
    options: &PdfAConvertOptions,
) -> Result<(File, ConversionReport), ProtectError> {
    let target = options.target;
    let target_ver = target.pdf_version();
    let mut actions_taken: Vec<ConversionAction> = Vec::new();
    let orig_ver = file.version();

    let mut edit = Edit::new(file);

    // 1. Track encryption removal (handled during clean rewrite).
    let was_encrypted = file.is_encrypted() || file.trailer().contains_key("Encrypt");
    if was_encrypted {
        edit.set_trailer_entry("Encrypt", None);
        actions_taken.push(ConversionAction::RemovedEncryption);
    }

    // 2. Version compatibility (clean rewrite in step 10 sets the exact `%PDF-X.Y` header).
    if orig_ver != target_ver {
        if target_ver > orig_ver {
            edit.update_root(|root| {
                root.set("Version", Object::name(target_ver.to_string()));
            });
        } else {
            edit.update_root(|root| {
                root.remove("Version");
            });
        }
        actions_taken.push(ConversionAction::UpdatedPdfVersion {
            from: orig_ver,
            to: target_ver,
        });
    }

    // 3. Add or validate GTS_PDFA1 /OutputIntents without wiping existing non-PDF/A intents
    // (such as GTS_PDFX), sharing the same `/DestOutputProfile` indirect stream when a compatible
    // non-PDF/A OutputIntent already exists (ISO 19005-2/4, 6.2.2), and inject /DefaultCMYK or
    // /DefaultRGB on mixed RGB+CMYK pages.
    let device_usage = detect_device_colors(edit.file());
    let shared_existing = if options.output_intent_icc.is_none() {
        find_compatible_non_pdfa_output_intent(edit.file(), target)
    } else {
        None
    };
    let (icc_bytes, icc_space, icc_id, reused_icc_ref) = match shared_existing {
        Some((icc_ref, bytes, space, id)) => (bytes, space, id, Some(icc_ref)),
        None => {
            let (bytes, space, id) =
                choose_output_intent(options.output_intent_icc.as_deref(), target, &device_usage)?;
            (bytes, space, id, None)
        }
    };
    if !has_compatible_pdfa_output_intent(edit.file(), target, icc_space) {
        let icc_ref = match reused_icc_ref {
            Some(existing_ref) => existing_ref,
            None => {
                let mut icc_dict = Dict::new();
                icc_dict.set("N", icc_space.components() as i64);
                icc_dict.set("Filter", Object::name("FlateDecode"));
                edit.add(Stream::new(icc_dict, encode_flate(&icc_bytes, FLATE_LEVEL)))
            }
        };

        let mut oi = Dict::new();
        oi.set("Type", Object::name("OutputIntent"));
        oi.set("S", Object::name("GTS_PDFA1"));
        oi.set("OutputConditionIdentifier", PdfString::from_text(&icc_id));
        oi.set("Info", PdfString::from_text(&icc_id));
        oi.set("RegistryName", PdfString::from_text("http://www.color.org"));
        oi.set("DestOutputProfile", icc_ref);
        let oi_ref = edit.add(oi);
        let snap = edit.file().clone();
        let mut intents: Vec<Object> = match snap.get(&snap.root(), "OutputIntents") {
            Object::Array(existing) => existing
                .iter()
                .filter(|item| {
                    snap.resolve(item)
                        .as_dict()
                        .and_then(|d| snap.get(d, "S").as_name().cloned())
                        .is_none_or(|s| s != "GTS_PDFA1")
                })
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        intents.push(Object::Reference(oi_ref));
        edit.update_root(|root| {
            root.set("OutputIntents", intents);
        });
        actions_taken.push(ConversionAction::AddedOutputIntent {
            space: format!("{icc_space:?}"),
            identifier: icc_id,
        });
    }

    // Inject /DefaultCMYK or /DefaultRGB ICCBased color spaces when a document mixes device color
    // spaces that do not match the chosen GTS_PDFA1 OutputIntent.
    if device_usage.cmyk && icc_space != IccSpace::Cmyk {
        inject_default_device_colorspace(
            &mut edit,
            "DefaultCMYK",
            IccSpace::Cmyk,
            target.icc_version(),
        );
    }
    if device_usage.rgb && icc_space != IccSpace::Rgb {
        inject_default_device_colorspace(
            &mut edit,
            "DefaultRGB",
            IccSpace::Rgb,
            target.icc_version(),
        );
    }

    // 4. Strip forbidden actions when ActionPolicy::StripForbidden is active.
    if options.strip_forbidden_actions == ActionPolicy::StripForbidden {
        strip_forbidden_actions(&mut edit, target, &mut actions_taken);
    }

    // 4b. Re-encode forbidden /LZWDecode streams as /FlateDecode.
    reencode_lzw_streams(&mut edit, &mut actions_taken);

    // 4c. Disable /Interpolate true on Image XObjects.
    disable_image_interpolation(&mut edit, &mut actions_taken);

    // 4d. Strip forbidden /TR, non-Default /TR2, halftone transfer functions, and repair invalid
    // ExtGState /BM, /RI, /SMask /TR, /HT, image /Intent, and content-stream `ri` intents.
    strip_transfer_functions(&mut edit, target, &mut actions_taken);
    sanitize_content_rendering_intents(&mut edit);

    // 4e. Repair annotation /F flags and missing /AP appearance streams.
    repair_annotations_for_pdfa(&mut edit, target, &mut actions_taken);

    // 4f. Remove forbidden `/AcroForm /NeedAppearances` and strip/repair `/OCProperties`.
    repair_acroform_and_ocproperties(&mut edit, target);

    // 5. Try to embed unembedded fonts when a FontLibrary is provided.
    let mut extra_blockers: Vec<ConversionBlocker> = Vec::new();
    if let Some(lib) = &options.font_library {
        embed_missing_fonts(
            &mut edit,
            lib,
            target,
            &mut actions_taken,
            &mut extra_blockers,
        );
    }

    // 5b. Recompute mismatched font /Widths and CIDFont /W entries from embedded font programs
    // (ISO 19005-1 6.3.6, ISO 19005-2/3 6.2.11.5, ISO 19005-4 6.2.10.5).
    repair_font_widths_for_pdfa(&mut edit, &mut actions_taken);

    // 5c. Remove (PDF/A-2/3/4) or rebuild (PDF/A-1) /CIDSet and /CharSet entries (6.3.5 / 6.2.11.4.2).
    repair_cid_sets(&mut edit, target, &mut actions_taken);
    repair_char_sets(&mut edit, target, &mut actions_taken);

    // 5d. Replace forbidden U+0000, U+FEFF, and U+FFFE mappings in /ToUnicode CMaps (6.2.11.6).
    repair_tounicode_cmaps(&mut edit, &mut actions_taken);

    // 6. Ensure /AFRelationship, MIME /Subtype, and catalog /AF for PDF/A-3 / PDF/A-4e / PDF/A-4f.
    if target.allows_arbitrary_attachments() {
        fix_associated_files(&mut edit, &mut actions_taken);
    }

    // 6b. Remove what no PDF/A level allows in a form, and complete every file specification.
    repair_forms_and_file_specs(&mut edit, target);

    // 7. Ensure two-element trailer /ID.
    let has_id = edit
        .file()
        .get(edit.file().trailer(), "ID")
        .as_array()
        .is_some_and(|arr| arr.len() == 2);
    if !has_id {
        let digest = sha256(&icc_bytes);
        let id_str = PdfString::new_hex(&digest[..16]);
        edit.set_trailer_entry(
            "ID",
            Some(vec![Object::from(id_str.clone()), Object::from(id_str)].into()),
        );
        actions_taken.push(ConversionAction::AddedFileId);
    }

    // 8. Language tag if requested (normalized to valid BCP 47 when possible).
    if let Some(lang) = options.language.as_deref().and_then(normalize_bcp47_lang) {
        edit.update_root(|root| {
            root.set("Lang", PdfString::from_text(&lang));
        });
        actions_taken.push(ConversionAction::SetCatalogLanguage { language: lang });
    }

    // 9. Synchronize /Info and XMP /Metadata with pdfaid:part / conformance / rev.
    sync_info_and_xmp_for_pdfa(&mut edit, target, options, &mut actions_taken);

    // 9b. Strip non-conforming optional sub-object `/Metadata` streams (on images, forms, pages)
    // so broken third-party XMP packets embedded inside assets cannot break PDF/A compliance.
    strip_invalid_subobject_metadata(&mut edit, target);

    let committed = edit.commit();

    // 10. Always perform a clean rewrite with garbage collection, exact target `%PDF-X.Y` header,
    // binary comment, and no object streams BEFORE running the final conformance self-check so
    // the validated `File` matches on-disk bytes identically.
    let mut raw = write_pdf_bytes(
        &committed,
        &WriteOptions {
            mode: WriteMode::Rewrite,
            encryption: EncryptionChange::Remove,
            object_streams: false,
            garbage: Garbage::Unused,
            ..WriteOptions::default()
        },
    )?;
    if raw.starts_with(b"%PDF-") && raw.len() >= 8 {
        let ver_bytes = format!("{}.{}", target_ver.major, target_ver.minor);
        raw[5..8].copy_from_slice(&ver_bytes.as_bytes()[..3]);
    }
    let converted_file = File::open(Arc::from(raw), &OpenOptions::default())?;
    extra_blockers.extend(find_truetype_encoding_faults(&converted_file, target));
    extra_blockers.extend(find_separation_conflicts(&converted_file, target));

    let remaining_violations = target.validate(&converted_file);
    let mut blockers: Vec<ConversionBlocker> = remaining_violations
        .iter()
        .map(|v| ConversionBlocker {
            clause: v.clause,
            reason: v.message.clone(),
            object: v.object,
        })
        .collect();
    for extra in extra_blockers {
        let already_reported = extra.object.is_some()
            && blockers
                .iter()
                .any(|b| b.object == extra.object && b.clause == extra.clause);
        if !already_reported {
            blockers.push(extra);
        }
    }
    let converted = remaining_violations.is_empty() && blockers.is_empty();

    Ok((
        converted_file,
        ConversionReport {
            target,
            converted,
            actions_taken,
            remaining_violations,
            blockers,
        },
    ))
}

// =========================================================================
// Declarative Compliance Policy Checker & Metadata Fixer (E-48)
// =========================================================================

/// A single declarative compliance rule evaluated by [`check_policy`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PolicyRule {
    /// Require the document to declare a valid `PDF/A` level in `XMP` and satisfy its checks.
    RequirePdfA,
    /// Require the document to pass a specific [`ExtendedPdfAProfile`].
    RequirePdfAProfile(ExtendedPdfAProfile),
    /// Forbid document encryption.
    ForbidEncryption,
    /// Forbid `JavaScript` actions and `/Names /JavaScript` entries.
    ForbidJavaScript,
    /// Require the document to have at most the specified number of pages.
    MaxPageCount(usize),
    /// Require a non-empty metadata field (`"title"`, `"author"`, `"subject"`, `"keywords"`,
    /// `"creator"`, `"producer"`, `"language"`, or a custom `/Info` key name).
    RequireMetadataField(String),
    /// Require a tagged PDF (`/MarkInfo << /Marked true >>` and `/StructTreeRoot`).
    RequireTagged,
    /// Forbid unembedded fonts.
    ForbidUnembeddedFonts,
    /// Require `/Info /<key>` (or matching `XMP` field) to contain `expected_substring`.
    CustomInfoMatch {
        /// `/Info` dictionary key name.
        key: String,
        /// Required substring.
        expected_substring: String,
    },
}

/// Evaluation result for a single [`PolicyRule`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PolicyFinding {
    /// The rule that was evaluated.
    pub rule: PolicyRule,
    /// `true` if the document satisfied the rule.
    pub passed: bool,
    /// Plain-language outcome summary.
    pub message: String,
}

/// Complete report produced by [`check_policy`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PolicyReport {
    /// `true` when every evaluated rule passed.
    pub passed: bool,
    /// Individual results in rule order.
    pub findings: Vec<PolicyFinding>,
}

/// Evaluates `file` against a slice of declarative [`PolicyRule`] constraints.
#[must_use]
pub fn check_policy(file: &File, rules: &[PolicyRule]) -> PolicyReport {
    let mut findings = Vec::with_capacity(rules.len());
    for rule in rules {
        findings.push(evaluate_policy_rule(file, rule));
    }
    let passed = findings.iter().all(|f| f.passed);
    PolicyReport { passed, findings }
}

fn evaluate_policy_rule(file: &File, rule: &PolicyRule) -> PolicyFinding {
    match rule {
        PolicyRule::RequirePdfA => {
            let Some(packet) = XmpPacket::from_file(file) else {
                return PolicyFinding {
                    rule: rule.clone(),
                    passed: false,
                    message: "no valid XMP /Metadata packet with PDF/A identification found".into(),
                };
            };
            let claimed = match (
                packet.pdfa_part,
                packet
                    .pdfa_conformance
                    .as_deref()
                    .map(str::to_ascii_uppercase)
                    .as_deref(),
            ) {
                (Some(1), Some("A")) => Some(ExtendedPdfAProfile::A1a),
                (Some(1), Some("B")) => Some(ExtendedPdfAProfile::A1b),
                (Some(2), Some("A")) => Some(ExtendedPdfAProfile::A2a),
                (Some(2), Some("U")) => Some(ExtendedPdfAProfile::A2u),
                (Some(2), Some("B")) => Some(ExtendedPdfAProfile::A2b),
                (Some(3), Some("A")) => Some(ExtendedPdfAProfile::A3a),
                (Some(3), Some("U")) => Some(ExtendedPdfAProfile::A3u),
                (Some(3), Some("B")) => Some(ExtendedPdfAProfile::A3b),
                (Some(4), Some("E")) => Some(ExtendedPdfAProfile::A4e),
                (Some(4), Some("F")) => Some(ExtendedPdfAProfile::A4f),
                (Some(4), None) => Some(ExtendedPdfAProfile::A4),
                _ => None,
            };
            match claimed {
                None => PolicyFinding {
                    rule: rule.clone(),
                    passed: false,
                    message: "XMP packet does not declare a recognized PDF/A profile".into(),
                },
                Some(profile) => {
                    let violations = profile.validate(file);
                    if violations.is_empty() {
                        PolicyFinding {
                            rule: rule.clone(),
                            passed: true,
                            message: format!(
                                "no issues detected by RuPDF's built-in checks for claimed {profile}"
                            ),
                        }
                    } else {
                        PolicyFinding {
                            rule: rule.clone(),
                            passed: false,
                            message: format!(
                                "claimed {profile} failed with {} violation(s): {}",
                                violations.len(),
                                violations[0].message
                            ),
                        }
                    }
                }
            }
        }
        PolicyRule::RequirePdfAProfile(profile) => {
            let violations = profile.validate(file);
            if violations.is_empty() {
                PolicyFinding {
                    rule: rule.clone(),
                    passed: true,
                    message: format!("no issues detected by RuPDF's built-in checks for {profile}"),
                }
            } else {
                PolicyFinding {
                    rule: rule.clone(),
                    passed: false,
                    message: format!(
                        "{profile} check failed with {} violation(s): {}",
                        violations.len(),
                        violations[0].message
                    ),
                }
            }
        }
        PolicyRule::ForbidEncryption => {
            let encrypted = file.is_encrypted() || file.trailer().contains_key("Encrypt");
            PolicyFinding {
                rule: rule.clone(),
                passed: !encrypted,
                message: if encrypted {
                    "document is encrypted".into()
                } else {
                    "document is not encrypted".into()
                },
            }
        }
        PolicyRule::ForbidJavaScript => {
            let has_js = document_has_javascript(file);
            PolicyFinding {
                rule: rule.clone(),
                passed: !has_js,
                message: if has_js {
                    "document contains JavaScript actions or scripts".into()
                } else {
                    "no JavaScript found".into()
                },
            }
        }
        PolicyRule::MaxPageCount(limit) => {
            let count = file.page_count();
            PolicyFinding {
                rule: rule.clone(),
                passed: count <= *limit,
                message: format!("page count {count} (limit {limit})"),
            }
        }
        PolicyRule::RequireMetadataField(field) => {
            let meta = read_metadata(file);
            let value = match field.trim().to_ascii_lowercase().as_str() {
                "title" => meta.title,
                "author" => meta.author,
                "subject" => meta.subject,
                "keywords" => meta.keywords,
                "creator" => meta.creator,
                "producer" => meta.producer,
                "language" | "lang" => meta.language,
                _ => meta.custom.get(field).cloned().or_else(|| {
                    file.get(file.trailer(), "Info")
                        .as_dict()
                        .and_then(|info| read::text(file, info, field))
                }),
            };
            let ok = value.as_deref().is_some_and(|v| !v.trim().is_empty());
            PolicyFinding {
                rule: rule.clone(),
                passed: ok,
                message: if ok {
                    format!("metadata field '{field}' is present")
                } else {
                    format!("required metadata field '{field}' is missing or empty")
                },
            }
        }
        PolicyRule::RequireTagged => {
            let root = file.root();
            let marked = file
                .get(&root, "MarkInfo")
                .as_dict()
                .and_then(|d| file.get(d, "Marked").as_bool())
                == Some(true);
            let has_tree = file
                .get(&root, "StructTreeRoot")
                .as_dict()
                .is_some_and(|d| d.contains_key("K"));
            let ok = marked && has_tree;
            PolicyFinding {
                rule: rule.clone(),
                passed: ok,
                message: if ok {
                    "document is a tagged PDF".into()
                } else {
                    "document lacks /MarkInfo /Marked true or /StructTreeRoot".into()
                },
            }
        }
        PolicyRule::ForbidUnembeddedFonts => {
            let unembedded = find_unembedded_fonts(file);
            PolicyFinding {
                rule: rule.clone(),
                passed: unembedded.is_empty(),
                message: if unembedded.is_empty() {
                    "all fonts are embedded".into()
                } else {
                    let names: Vec<&str> =
                        unembedded.iter().map(|(_, n)| n.as_str()).take(5).collect();
                    format!(
                        "{} unembedded font(s): {}",
                        unembedded.len(),
                        names.join(", ")
                    )
                },
            }
        }
        PolicyRule::CustomInfoMatch {
            key,
            expected_substring,
        } => {
            let found = file
                .get(file.trailer(), "Info")
                .as_dict()
                .and_then(|info| read::text(file, info, key));
            let ok = found
                .as_deref()
                .is_some_and(|v| v.contains(expected_substring.as_str()));
            PolicyFinding {
                rule: rule.clone(),
                passed: ok,
                message: match found {
                    Some(_) if ok => format!("/Info /{key} matches expected substring"),
                    Some(v) => {
                        format!("/Info /{key} value {v:?} does not contain {expected_substring:?}")
                    }
                    None => format!("/Info /{key} is not present"),
                },
            }
        }
    }
}

/// Repairs `/Info` to `XMP` metadata mismatches and normalizes malformed `XMP` dates.
///
/// Returns the updated [`File`] along with a list of human-readable descriptions of every repair
/// performed. Extension schemas (such as `pdfaid`, `pdfuaid`, and `pdfxid`) already present in
/// the `XMP` packet are preserved.
#[must_use]
pub fn fix_metadata_sync(file: &File) -> (File, Vec<String>) {
    let mut fixes = Vec::new();
    let info_dict = file
        .get(file.trailer(), "Info")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    let info_text = |key: &str| {
        read::text(file, &info_dict, key)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    };

    let existing_xmp = XmpPacket::from_file(file);
    let mut xmp = match existing_xmp {
        Some(packet) => packet,
        None => {
            if !file.get(&file.root(), "Metadata").is_null() {
                fixes.push("replaced malformed catalog /Metadata XMP stream".to_owned());
            } else {
                fixes.push("created missing catalog /Metadata XMP stream".to_owned());
            }
            XmpPacket::new()
        }
    };

    let mut new_info = info_dict.clone();

    // Sync scalar text fields between /Info and XMP.
    sync_text_field(
        "Title",
        "dc:title",
        info_text("Title"),
        &mut xmp.title,
        &mut new_info,
        &mut fixes,
    );
    sync_text_field(
        "Subject",
        "dc:description",
        info_text("Subject"),
        &mut xmp.description,
        &mut new_info,
        &mut fixes,
    );
    sync_text_field(
        "Keywords",
        "pdf:Keywords",
        info_text("Keywords"),
        &mut xmp.keywords,
        &mut new_info,
        &mut fixes,
    );
    sync_text_field(
        "Creator",
        "xmp:CreatorTool",
        info_text("Creator"),
        &mut xmp.creator_tool,
        &mut new_info,
        &mut fixes,
    );
    sync_text_field(
        "Producer",
        "pdf:Producer",
        info_text("Producer"),
        &mut xmp.producer,
        &mut new_info,
        &mut fixes,
    );

    // Sync Author <-> dc:creator (only split on ';' so "Doe, John" stays intact).
    let info_author = info_text("Author");
    let xmp_author = if xmp.creators.is_empty() {
        None
    } else {
        Some(xmp.creators.join("; "))
    };
    match (info_author, xmp_author) {
        (Some(ia), Some(xa)) if ia != xa => {
            xmp.creators = split_authors(&ia);
            fixes.push("synchronized XMP dc:creator from /Info /Author".to_owned());
        }
        (Some(ia), None) => {
            xmp.creators = split_authors(&ia);
            fixes.push("populated XMP dc:creator from /Info /Author".to_owned());
        }
        (None, Some(xa)) => {
            new_info.set("Author", PdfString::from_text(&xa));
            fixes.push("populated /Info /Author from XMP dc:creator".to_owned());
        }
        _ => {}
    }

    // Sync and normalize CreationDate / xmp:CreateDate and ModDate / xmp:ModifyDate.
    sync_date_field(
        "CreationDate",
        "xmp:CreateDate",
        info_text("CreationDate"),
        &mut xmp.create_date,
        &mut new_info,
        &mut fixes,
    );
    sync_date_field(
        "ModDate",
        "xmp:ModifyDate",
        info_text("ModDate"),
        &mut xmp.modify_date,
        &mut new_info,
        &mut fixes,
    );

    // Normalize xmp:MetadataDate if malformed.
    if let Some(raw_md) = xmp.metadata_date.clone()
        && let Some(parsed) = parse_lenient_date(&raw_md)
    {
        let canonical = format_iso8601(parsed);
        if canonical != raw_md {
            xmp.metadata_date = Some(canonical);
            fixes.push("normalized malformed xmp:MetadataDate to ISO 8601".to_owned());
        }
    }

    // Ensure uncompressed XMP stream if currently filtered.
    if let Object::Stream(stream) = file.get(&file.root(), "Metadata")
        && !file.stream_filters(&stream).is_empty()
    {
        fixes.push("removed compression filter from catalog /Metadata XMP stream".to_owned());
    }

    if fixes.is_empty() {
        return (file.clone(), fixes);
    }

    xmp.format = Some("application/pdf".to_owned());
    let mut edit = Edit::new(file);
    if !new_info.is_empty() {
        let info_ref = edit.add(new_info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));
    }
    xmp.write_to_edit(&mut edit);
    (edit.commit(), fixes)
}

// =========================================================================
// Internal helpers
// =========================================================================

#[derive(Debug, Default)]
struct DeviceColorUsage {
    gray: bool,
    rgb: bool,
    cmyk: bool,
}

fn split_authors(raw: &str) -> Vec<String> {
    let parts: Vec<String> = raw
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if parts.is_empty() && !raw.trim().is_empty() {
        vec![raw.trim().to_owned()]
    } else {
        parts
    }
}

fn detect_device_colors(file: &File) -> DeviceColorUsage {
    let mut usage = DeviceColorUsage::default();
    let mut visited: HashSet<ObjRef> = HashSet::new();

    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let page_res = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned());
        scan_page_device_colors(
            file,
            page.dict(),
            page_res.as_ref(),
            &mut visited,
            &mut usage,
        );
    }

    // Also inspect any unreferenced Image XObjects in case they are added later or orphan.
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        if visited.contains(&id) {
            continue;
        }
        if let Object::Stream(stream) = file.object(id)
            && file
                .get(&stream.dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Image")
            && let Some(cs) = stream.dict.get("ColorSpace")
        {
            note_device_colorspace(file, cs, false, false, false, &mut usage);
        }
    }
    usage
}

fn note_device_colorspace(
    file: &File,
    obj: &Object,
    has_def_gray: bool,
    has_def_rgb: bool,
    has_def_cmyk: bool,
    usage: &mut DeviceColorUsage,
) {
    match file.resolve(obj) {
        Object::Name(name) => match name.as_bytes() {
            b"DeviceGray" | b"G" if !has_def_gray => usage.gray = true,
            b"DeviceRGB" | b"RGB" if !has_def_rgb => usage.rgb = true,
            b"DeviceCMYK" | b"CMYK" if !has_def_cmyk => usage.cmyk = true,
            _ => {}
        },
        Object::Array(arr) => {
            let Some(first) = arr.first().and_then(|o| file.resolve(o).as_name().cloned()) else {
                return;
            };
            match first.as_bytes() {
                b"DeviceGray" | b"G" if !has_def_gray => usage.gray = true,
                b"DeviceRGB" | b"RGB" if !has_def_rgb => usage.rgb = true,
                b"DeviceCMYK" | b"CMYK" if !has_def_cmyk => usage.cmyk = true,
                b"Indexed" | b"I" => {
                    if let Some(base) = arr.get(1) {
                        note_device_colorspace(
                            file,
                            base,
                            has_def_gray,
                            has_def_rgb,
                            has_def_cmyk,
                            usage,
                        );
                    }
                }
                b"Separation" | b"DeviceN" | b"NChannel" => {
                    if let Some(alt) = arr.get(2) {
                        note_device_colorspace(
                            file,
                            alt,
                            has_def_gray,
                            has_def_rgb,
                            has_def_cmyk,
                            usage,
                        );
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn scan_page_device_colors(
    file: &File,
    page: &Dict,
    page_res: Option<&Dict>,
    visited: &mut HashSet<ObjRef>,
    usage: &mut DeviceColorUsage,
) {
    if let Some(group) = file.get(page, "Group").as_dict()
        && let Some(cs) = group.get("CS")
    {
        note_device_colorspace(file, cs, false, false, false, usage);
    }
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
        scan_content_device_colors(file, &bytes, page_res, usage);
    }
    if let Some(res) = page_res {
        walk_resources_device_colors(file, res, visited, usage, 0);
    }

    if let Object::Array(annots) = file.get(page, "Annots") {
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
                walk_ap_device_colors(file, entry, page_res, visited, usage);
            }
        }
    }
}

fn walk_ap_device_colors(
    file: &File,
    entry: &Object,
    fallback_res: Option<&Dict>,
    visited: &mut HashSet<ObjRef>,
    usage: &mut DeviceColorUsage,
) {
    if let Some(id) = entry.as_reference()
        && !visited.insert(id)
    {
        return;
    }
    match file.resolve(entry) {
        Object::Stream(stream) => {
            walk_form_or_pattern_device_colors(file, &stream, fallback_res, visited, usage, 0);
        }
        Object::Dict(states) => {
            for (_, val) in states.iter() {
                if let Some(sid) = val.as_reference()
                    && !visited.insert(sid)
                {
                    continue;
                }
                if let Object::Stream(stream) = file.resolve(val) {
                    walk_form_or_pattern_device_colors(
                        file,
                        &stream,
                        fallback_res,
                        visited,
                        usage,
                        0,
                    );
                }
            }
        }
        _ => {}
    }
}

fn walk_form_or_pattern_device_colors(
    file: &File,
    stream: &Stream,
    fallback_res: Option<&Dict>,
    visited: &mut HashSet<ObjRef>,
    usage: &mut DeviceColorUsage,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    if let Some(group) = file.get(&stream.dict, "Group").as_dict()
        && let Some(cs) = group.get("CS")
    {
        note_device_colorspace(file, cs, false, false, false, usage);
    }
    let own_res = file.get(&stream.dict, "Resources").as_dict().cloned();
    let active_res = own_res.as_ref().or(fallback_res);
    let bytes = file.stream_bytes(stream).data;
    scan_content_device_colors(file, &bytes, active_res, usage);
    if let Some(res) = own_res.as_ref() {
        walk_resources_device_colors(file, res, visited, usage, depth + 1);
    }
}

fn walk_resources_device_colors(
    file: &File,
    res: &Dict,
    visited: &mut HashSet<ObjRef>,
    usage: &mut DeviceColorUsage,
    depth: usize,
) {
    if depth > 64 || visited.len() > MAX_WALK {
        return;
    }
    let cs_obj = file.get(res, "ColorSpace");
    let cs_dict = cs_obj.as_dict();
    let has_def_gray = cs_dict.is_some_and(|d| d.contains_key("DefaultGray"));
    let has_def_rgb = cs_dict.is_some_and(|d| d.contains_key("DefaultRGB"));
    let has_def_cmyk = cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK"));
    if let Some(cs_map) = cs_dict {
        for (_, cs) in cs_map.iter() {
            note_device_colorspace(file, cs, false, false, false, usage);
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
                    && !visited.insert(gid)
                {
                    continue;
                }
                if let Object::Stream(g_stream) = file.resolve(g) {
                    walk_form_or_pattern_device_colors(
                        file,
                        &g_stream,
                        Some(res),
                        visited,
                        usage,
                        depth + 1,
                    );
                }
            }
        }
    }
    if let Some(sh_dict) = file.get(res, "Shading").as_dict() {
        for (_, sh_val) in sh_dict.iter() {
            if let Some(sd) = file.resolve(sh_val).as_dict()
                && let Some(cs) = sd.get("ColorSpace")
            {
                note_device_colorspace(file, cs, has_def_gray, has_def_rgb, has_def_cmyk, usage);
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
                    walk_form_or_pattern_device_colors(
                        file,
                        &pat_stream,
                        Some(res),
                        visited,
                        usage,
                        depth + 1,
                    );
                }
                Object::Dict(pat_d) => {
                    if let Some(sh) = pat_d.get("Shading")
                        && let Some(sd) = file.resolve(sh).as_dict()
                        && let Some(cs) = sd.get("ColorSpace")
                    {
                        note_device_colorspace(
                            file,
                            cs,
                            has_def_gray,
                            has_def_rgb,
                            has_def_cmyk,
                            usage,
                        );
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
                        walk_form_or_pattern_device_colors(
                            file,
                            &xstream,
                            Some(res),
                            visited,
                            usage,
                            depth + 1,
                        );
                    }
                    Some(n) if *n == "Image" => {
                        if let Some(cs) = xstream.dict.get("ColorSpace") {
                            note_device_colorspace(
                                file,
                                cs,
                                has_def_gray,
                                has_def_rgb,
                                has_def_cmyk,
                                usage,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn scan_content_device_colors(
    file: &File,
    bytes: &[u8],
    res: Option<&Dict>,
    usage: &mut DeviceColorUsage,
) {
    let cs = res.map(|d| file.get(d, "ColorSpace"));
    let cs_dict = cs.as_ref().and_then(Object::as_dict);
    let has_def_gray = cs_dict.is_some_and(|d| d.contains_key("DefaultGray"));
    let has_def_rgb = cs_dict.is_some_and(|d| d.contains_key("DefaultRGB"));
    let has_def_cmyk = cs_dict.is_some_and(|d| d.contains_key("DefaultCMYK"));

    for op in OperationParser::new(bytes, 64) {
        match op {
            Operation::Gray(_, _) if !has_def_gray => usage.gray = true,
            Operation::Rgb(_, _) if !has_def_rgb => usage.rgb = true,
            Operation::Cmyk(_, _) if !has_def_cmyk => usage.cmyk = true,
            Operation::ColorSpace(_, name) => match name.as_bytes() {
                b"DeviceGray" if !has_def_gray => usage.gray = true,
                b"DeviceRGB" if !has_def_rgb => usage.rgb = true,
                b"DeviceCMYK" if !has_def_cmyk => usage.cmyk = true,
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
                    note_device_colorspace(
                        file,
                        resolved_cs,
                        has_def_gray,
                        has_def_rgb,
                        has_def_cmyk,
                        usage,
                    );
                }
            }
            _ => {}
        }
    }
}

fn inject_default_device_colorspace(
    edit: &mut Edit,
    default_key: &str,
    space: IccSpace,
    icc_version: IccVersion,
) {
    let (description, model) = match space {
        IccSpace::Cmyk => ("FOGRA39 CMYK", ProfileModel::Cmyk),
        _ => ("sRGB IEC61966-2.1", ProfileModel::srgb()),
    };
    let icc_bytes = write_profile(&ProfileSpec {
        version: icc_version,
        description,
        model,
    });
    let mut icc_dict = Dict::new();
    icc_dict.set("N", space.components() as i64);
    icc_dict.set("Filter", Object::name("FlateDecode"));
    let icc_ref = edit.add(Stream::new(icc_dict, encode_flate(&icc_bytes, FLATE_LEVEL)));
    let cs_array: Object = vec![Object::name("ICCBased"), Object::Reference(icc_ref)].into();

    let snap = edit.file().clone();
    let target_device_name = match space {
        IccSpace::Cmyk => b"DeviceCMYK".as_slice(),
        IccSpace::Gray => b"DeviceGray".as_slice(),
        _ => b"DeviceRGB".as_slice(),
    };
    let mut ap_stream_ids: HashSet<u32> = HashSet::new();

    for page_idx in 0..snap.page_count() {
        let Ok(page) = snap.page(page_idx) else {
            continue;
        };
        let Some(page_id) = page.id() else {
            continue;
        };
        if let Object::Array(annots) = snap.get(page.dict(), "Annots") {
            for annot_item in annots.iter() {
                let resolved = snap.resolve(annot_item);
                let Some(adict) = resolved.as_dict() else {
                    continue;
                };
                if let Some(ap) = snap.get(adict, "AP").as_dict() {
                    for key in ["N", "R", "D"] {
                        let Some(entry) = ap.get(key) else {
                            continue;
                        };
                        if let Some(r) = entry.as_reference()
                            && matches!(snap.object(r), Object::Stream(_))
                        {
                            ap_stream_ids.insert(r.number);
                        } else if let Some(states) = snap.resolve(entry).as_dict() {
                            for (_, sv) in states.iter() {
                                if let Some(r) = sv.as_reference()
                                    && matches!(snap.object(r), Object::Stream(_))
                                {
                                    ap_stream_ids.insert(r.number);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut res = page
            .attribute("Resources")
            .and_then(|o| snap.resolve(o).as_dict().cloned())
            .unwrap_or_default();
        let mut cs_dict = snap
            .get(&res, "ColorSpace")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        let mut page_needs_res = false;
        if !cs_dict.contains_key(default_key) {
            cs_dict.set(default_key, cs_array.clone());
            res.set("ColorSpace", cs_dict);
            page_needs_res = true;
        }
        let mut updated_group: Option<Dict> = None;
        if let Some(group_dict) = snap.get(page.dict(), "Group").as_dict()
            && snap
                .get(group_dict, "CS")
                .as_name()
                .is_some_and(|n| n.as_bytes() == target_device_name)
        {
            let mut new_group = group_dict.clone();
            new_group.set("CS", cs_array.clone());
            updated_group = Some(new_group);
        }
        if page_needs_res || updated_group.is_some() {
            let _ = edit.update_dict(page_id, |dict| {
                if page_needs_res {
                    dict.set("Resources", res);
                }
                if let Some(g) = updated_group {
                    dict.set("Group", g);
                }
            });
        }
    }

    // Also update Form XObjects, Tiling Patterns, and annotation /AP streams (including those
    // missing /Resources that directly paint in this device color space) plus mismatched /Group /CS.
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        let is_form_pattern_or_ap = snap
            .get(&stream.dict, "Subtype")
            .as_name()
            .is_some_and(|n| *n == "Form")
            || snap.get(&stream.dict, "PatternType").as_int() == Some(1)
            || ap_stream_ids.contains(&id.number);
        if !is_form_pattern_or_ap {
            continue;
        }
        let mut updated = Stream::clone(&stream);
        let mut changed = false;

        if let Some(group_dict) = snap.get(&stream.dict, "Group").as_dict()
            && snap
                .get(group_dict, "CS")
                .as_name()
                .is_some_and(|n| n.as_bytes() == target_device_name)
        {
            let mut new_group = group_dict.clone();
            new_group.set("CS", cs_array.clone());
            updated.dict.set("Group", new_group);
            changed = true;
        }

        let has_res = stream.dict.contains_key("Resources");
        let stream_uses_space = if has_res {
            true
        } else {
            let mut usage = DeviceColorUsage::default();
            let data = snap.stream_bytes(&stream).data;
            scan_content_device_colors(&snap, &data, None, &mut usage);
            match space {
                IccSpace::Cmyk => usage.cmyk,
                IccSpace::Gray => usage.gray,
                _ => usage.rgb,
            }
        };
        if stream_uses_space {
            let mut res = snap
                .get(&stream.dict, "Resources")
                .as_dict()
                .cloned()
                .unwrap_or_default();
            let mut cs_dict = snap
                .get(&res, "ColorSpace")
                .as_dict()
                .cloned()
                .unwrap_or_default();
            if !cs_dict.contains_key(default_key) {
                cs_dict.set(default_key, cs_array.clone());
                res.set("ColorSpace", cs_dict);
                updated.dict.set("Resources", res);
                changed = true;
            }
        }
        if changed {
            edit.set(id, updated);
        }
    }
}

fn is_icc_version_allowed_for_pdfa(bytes: &[u8], part: u8) -> bool {
    if bytes.len() < 10 {
        return false;
    }
    let major = bytes[8];
    let minor_bcd = bytes[9];
    match part {
        1 => major < 4,
        2 | 3 => major < 4 || (major == 4 && minor_bcd <= 0x20),
        _ => major < 4 || (major == 4 && minor_bcd <= 0x40),
    }
}

fn choose_output_intent(
    custom_icc: Option<&[u8]>,
    target: ExtendedPdfAProfile,
    usage: &DeviceColorUsage,
) -> Result<(Vec<u8>, IccSpace, String), ProtectError> {
    if let Some(bytes) = custom_icc {
        let profile = IccProfile::parse(bytes).map_err(|_| {
            ProtectError::InvalidInput("output_intent_icc is not a valid ICC profile")
        })?;
        if !is_icc_version_allowed_for_pdfa(bytes, target.part()) {
            return Err(ProtectError::InvalidInput(if target.part() == 1 {
                "PDF/A-1 requires an ICC v2 output intent profile"
            } else {
                "output_intent_icc version exceeds the ICC limit permitted by the target PDF/A part"
            }));
        }
        let id = match profile.space() {
            IccSpace::Cmyk => "Custom CMYK".to_owned(),
            IccSpace::Gray => "Custom Gray".to_owned(),
            _ => "Custom RGB".to_owned(),
        };
        return Ok((bytes.to_vec(), profile.space(), id));
    }

    let icc_version = target.icc_version();
    if usage.cmyk && !usage.rgb {
        let bytes = write_profile(&ProfileSpec {
            version: icc_version,
            description: "FOGRA39 CMYK",
            model: ProfileModel::Cmyk,
        });
        Ok((bytes, IccSpace::Cmyk, "FOGRA39".to_owned()))
    } else {
        let bytes = write_profile(&ProfileSpec {
            version: icc_version,
            description: "sRGB IEC61966-2.1",
            model: ProfileModel::srgb(),
        });
        Ok((bytes, IccSpace::Rgb, "sRGB IEC61966-2.1".to_owned()))
    }
}

/// Finds an existing non-`GTS_PDFA1` `/OutputIntents` entry (such as `GTS_PDFX`) whose
/// indirect `/DestOutputProfile` ICC profile is valid for `target` so the new `GTS_PDFA1` intent
/// can share the exact same `/DestOutputProfile` stream per ISO 19005-2/4, 6.2.2.
fn find_compatible_non_pdfa_output_intent(
    file: &File,
    target: ExtendedPdfAProfile,
) -> Option<(ObjRef, Vec<u8>, IccSpace, String)> {
    let Object::Array(intents) = file.get(&file.root(), "OutputIntents") else {
        return None;
    };
    for item in intents.iter() {
        let resolved = file.resolve(item);
        let Some(dict) = resolved.as_dict() else {
            continue;
        };
        if file
            .get(dict, "S")
            .as_name()
            .is_some_and(|n| *n == "GTS_PDFA1")
        {
            continue;
        }
        let Some(dest_ref) = dict.get("DestOutputProfile").and_then(Object::as_reference) else {
            continue;
        };
        let Object::Stream(stream) = file.object(dest_ref) else {
            continue;
        };
        let bytes = file.stream_bytes(&stream).data;
        let Ok(profile) = IccProfile::parse(&bytes) else {
            continue;
        };
        if !is_icc_version_allowed_for_pdfa(&bytes, target.part()) {
            continue;
        }
        let id = read::text(file, dict, "OutputConditionIdentifier")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| match profile.space() {
                IccSpace::Cmyk => "FOGRA39".to_owned(),
                IccSpace::Gray => "Gray".to_owned(),
                _ => "sRGB IEC61966-2.1".to_owned(),
            });
        return Some((dest_ref, bytes, profile.space(), id));
    }
    None
}

fn has_compatible_pdfa_output_intent(
    file: &File,
    target: ExtendedPdfAProfile,
    wanted_space: IccSpace,
) -> bool {
    let Object::Array(intents) = file.get(&file.root(), "OutputIntents") else {
        return false;
    };
    let part = target.part();
    let mut pdfa_count = 0usize;
    let mut compatible = false;
    let mut shared_profile: Option<ObjRef> = None;
    for item in intents.iter() {
        let resolved = file.resolve(item);
        let Some(dict) = resolved.as_dict() else {
            continue;
        };
        if let Some(dest_ref) = dict.get("DestOutputProfile").and_then(Object::as_reference) {
            if let Some(prev) = shared_profile {
                if prev != dest_ref && part >= 2 {
                    return false;
                }
            } else {
                shared_profile = Some(dest_ref);
            }
        }
        if file
            .get(dict, "S")
            .as_name()
            .is_none_or(|n| *n != "GTS_PDFA1")
        {
            continue;
        }
        pdfa_count += 1;
        if let Object::Stream(stream) = file.get(dict, "DestOutputProfile") {
            let bytes = file.stream_bytes(&stream).data;
            if is_icc_version_allowed_for_pdfa(&bytes, part)
                && let Ok(profile) = IccProfile::parse(&bytes)
                && profile.space() == wanted_space
            {
                compatible = true;
            }
        }
    }
    pdfa_count == 1 && compatible
}

fn forbidden_action_name_in_dict(
    snap: &File,
    dict: &Dict,
    target: ExtendedPdfAProfile,
) -> Option<String> {
    if dict.is_type("StructElem")
        || dict.is_type("OutputIntent")
        || dict.is_type("Group")
        || dict.is_type("Mask")
    {
        return None;
    }
    let s_obj = snap.get(dict, "S");
    let s = s_obj.as_name()?;
    let forbidden = match s.as_bytes() {
        b"Launch" | b"Sound" | b"Movie" | b"ResetForm" | b"ImportData" | b"JavaScript"
        | b"SetState" | b"set-state" | b"NOP" | b"no-op" => true,
        b"Hide" | b"SetOCGState" | b"Rendition" | b"Trans" if target.part() >= 2 => true,
        b"GoTo3DView" | b"RichMediaExecute" if target != ExtendedPdfAProfile::A4e => true,
        _ => false,
    };
    if forbidden {
        return Some(s.to_text().into_owned());
    }
    if *s == "Named" {
        let named_ok = snap.get(dict, "N").as_name().is_some_and(|n| {
            matches!(
                n.as_bytes(),
                b"NextPage" | b"PrevPage" | b"FirstPage" | b"LastPage"
            )
        });
        if !named_ok {
            let bad = snap
                .get(dict, "N")
                .as_name()
                .map_or_else(|| "Named".to_owned(), |n| format!("Named/{}", n.to_text()));
            return Some(bad);
        }
    }
    None
}

fn forbidden_action_type_name(
    snap: &File,
    obj: &Object,
    target: ExtendedPdfAProfile,
) -> Option<String> {
    let resolved = snap.resolve(obj);
    let dict = resolved.as_dict()?;
    forbidden_action_name_in_dict(snap, dict, target)
}

fn clean_next_field(
    snap: &File,
    next_obj: &Object,
    target: ExtendedPdfAProfile,
    forbidden_ids: &HashSet<u32>,
    actions_taken: &mut Vec<ConversionAction>,
    context_id: Option<ObjRef>,
    depth: usize,
) -> (Option<Object>, bool) {
    if depth >= 64 {
        return (Some(next_obj.clone()), false);
    }
    match next_obj {
        Object::Reference(r) if forbidden_ids.contains(&r.number) => {
            if let Some(name) = forbidden_action_type_name(snap, next_obj, target) {
                actions_taken.push(ConversionAction::StrippedForbiddenAction {
                    action_type: name,
                    object: Some(*r),
                });
            }
            // Splice any non-forbidden successor from the stripped action's own /Next chain.
            if let Some(next_of_stripped) = snap
                .object(*r)
                .as_dict()
                .and_then(|d| d.get("Next"))
                .cloned()
            {
                let (spliced, _) = clean_next_field(
                    snap,
                    &next_of_stripped,
                    target,
                    forbidden_ids,
                    actions_taken,
                    context_id,
                    depth + 1,
                );
                (spliced, true)
            } else {
                (None, true)
            }
        }
        Object::Dict(dict) => {
            if let Some(action_name) = forbidden_action_name_in_dict(snap, dict, target) {
                actions_taken.push(ConversionAction::StrippedForbiddenAction {
                    action_type: action_name,
                    object: context_id,
                });
                if let Some(next_of_stripped) = dict.get("Next") {
                    let (spliced, _) = clean_next_field(
                        snap,
                        next_of_stripped,
                        target,
                        forbidden_ids,
                        actions_taken,
                        context_id,
                        depth + 1,
                    );
                    return (spliced, true);
                }
                return (None, true);
            }
            let (cleaned, changed) = strip_forbidden_in_dict(
                snap,
                dict,
                target,
                forbidden_ids,
                actions_taken,
                context_id,
                depth + 1,
            );
            (Some(Object::Dict(Arc::new(cleaned))), changed)
        }
        Object::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            let mut changed = false;
            for item in arr.iter() {
                let (cleaned_item, item_changed) = clean_next_field(
                    snap,
                    item,
                    target,
                    forbidden_ids,
                    actions_taken,
                    context_id,
                    depth + 1,
                );
                changed |= item_changed;
                match cleaned_item {
                    Some(Object::Array(sub)) => out.extend(sub.iter().cloned()),
                    Some(single) => out.push(single),
                    None => {}
                }
            }
            if !changed {
                (Some(next_obj.clone()), false)
            } else if out.is_empty() {
                (None, true)
            } else if out.len() == 1 {
                (Some(out.remove(0)), true)
            } else {
                (Some(Object::from(out)), true)
            }
        }
        _ => (Some(next_obj.clone()), false),
    }
}

fn strip_forbidden_in_dict(
    snap: &File,
    dict: &Dict,
    target: ExtendedPdfAProfile,
    forbidden_ids: &HashSet<u32>,
    actions_taken: &mut Vec<ConversionAction>,
    context_id: Option<ObjRef>,
    depth: usize,
) -> (Dict, bool) {
    if depth >= 64 {
        return (dict.clone(), false);
    }
    let mut updated = dict.clone();
    let mut modified = false;

    if updated.remove("AA").is_some() {
        modified = true;
        actions_taken.push(ConversionAction::StrippedForbiddenAction {
            action_type: "AA".to_owned(),
            object: context_id,
        });
    }

    if let Some(oa) = updated.get("OpenAction").cloned()
        && let Some(action_type) = forbidden_action_type_name(snap, &oa, target)
    {
        updated.remove("OpenAction");
        modified = true;
        actions_taken.push(ConversionAction::StrippedForbiddenAction {
            action_type,
            object: oa.as_reference().or(context_id),
        });
    }

    // ISO 19005-2/3/4, 6.4.1: Widget annotations and Form fields must not include /A actions.
    // Never touch `/A` on a `StructElem` dictionary (where `/A` holds accessibility attributes
    // such as `/Scope`, `/RowSpan`, `/ColSpan`, or `/ListNumbering`).
    let is_struct_elem = updated.is_type("StructElem");
    let is_widget_or_field = !is_struct_elem
        && (updated.contains_key("FT")
            || snap
                .get(&updated, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Widget"));
    if target.part() >= 2 && is_widget_or_field && updated.remove("A").is_some() {
        modified = true;
        actions_taken.push(ConversionAction::StrippedForbiddenAction {
            action_type: "Widget/A".to_owned(),
            object: context_id,
        });
    } else if !is_struct_elem
        && let Some(a_obj) = updated.get("A").cloned()
        && let Some(action_type) = forbidden_action_type_name(snap, &a_obj, target)
    {
        updated.remove("A");
        modified = true;
        actions_taken.push(ConversionAction::StrippedForbiddenAction {
            action_type,
            object: a_obj.as_reference().or(context_id),
        });
    }

    if let Some(next_obj) = updated.get("Next").cloned() {
        let (cleaned_next, next_changed) = clean_next_field(
            snap,
            &next_obj,
            target,
            forbidden_ids,
            actions_taken,
            context_id,
            depth + 1,
        );
        if next_changed {
            modified = true;
            match cleaned_next {
                Some(v) => updated.set("Next", v),
                None => {
                    updated.remove("Next");
                }
            }
        }
    }

    let keys: Vec<Name> = updated.iter().map(|(k, _)| k.clone()).collect();
    for key in keys {
        if key == "Next" {
            continue;
        }
        let Some(val) = updated.get_bytes(key.as_bytes()).cloned() else {
            continue;
        };
        let (cleaned_val, val_changed) = strip_forbidden_in_object(
            snap,
            &val,
            target,
            forbidden_ids,
            actions_taken,
            context_id,
            depth + 1,
        );
        if val_changed {
            modified = true;
            updated.insert(key, cleaned_val);
        }
    }

    (updated, modified)
}

fn strip_forbidden_in_object(
    snap: &File,
    obj: &Object,
    target: ExtendedPdfAProfile,
    forbidden_ids: &HashSet<u32>,
    actions_taken: &mut Vec<ConversionAction>,
    context_id: Option<ObjRef>,
    depth: usize,
) -> (Object, bool) {
    if depth >= 64 {
        return (obj.clone(), false);
    }
    match obj {
        Object::Dict(dict) => {
            let (cleaned, changed) = strip_forbidden_in_dict(
                snap,
                dict,
                target,
                forbidden_ids,
                actions_taken,
                context_id,
                depth,
            );
            if changed {
                (Object::Dict(Arc::new(cleaned)), true)
            } else {
                (obj.clone(), false)
            }
        }
        Object::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            let mut changed = false;
            for item in arr.iter() {
                let (cleaned_item, item_changed) = strip_forbidden_in_object(
                    snap,
                    item,
                    target,
                    forbidden_ids,
                    actions_taken,
                    context_id,
                    depth + 1,
                );
                changed |= item_changed;
                out.push(cleaned_item);
            }
            if changed {
                (Object::from(out), true)
            } else {
                (obj.clone(), false)
            }
        }
        _ => (obj.clone(), false),
    }
}

fn strip_forbidden_actions(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let root = snap.root();

    // Strip /Names /JavaScript name tree.
    if let Some(names_obj) = root.get("Names") {
        let names_ref = names_obj.as_reference();
        if let Some(mut names_dict) = snap.resolve(names_obj).as_dict().cloned()
            && names_dict.remove("JavaScript").is_some()
        {
            match names_ref {
                Some(id) => edit.set(id, names_dict),
                None => edit.update_root(|r| r.set("Names", names_dict)),
            }
            actions_taken.push(ConversionAction::StrippedForbiddenAction {
                action_type: "Names/JavaScript".to_owned(),
                object: names_ref,
            });
        }
    }

    let snap = edit.file().clone();
    let ids = snap.object_ids();

    // Pass 1: identify standalone indirect forbidden action objects.
    let mut forbidden_ids: HashSet<u32> = HashSet::new();
    let mut forbidden_entries: Vec<(ObjRef, String)> = Vec::new();
    for &id in ids.iter().take(MAX_WALK) {
        let obj = snap.object(id);
        if let Some(dict) = obj.as_dict()
            && let Some(action_name) = forbidden_action_name_in_dict(&snap, dict, target)
        {
            forbidden_ids.insert(id.number);
            forbidden_entries.push((id, action_name));
        }
    }

    // Pass 2: recursively scrub /AA, /OpenAction, /A, and /Next across all remaining indirect
    // objects and any nested inline dictionaries/arrays (leaving no dangling /Next refs).
    for &id in ids.iter().take(MAX_WALK) {
        if forbidden_ids.contains(&id.number) {
            continue;
        }
        let obj = snap.object(id);
        match &obj {
            Object::Dict(dict) => {
                let (updated, modified) = strip_forbidden_in_dict(
                    &snap,
                    dict,
                    target,
                    &forbidden_ids,
                    actions_taken,
                    Some(id),
                    0,
                );
                if modified {
                    edit.set(id, updated);
                }
            }
            Object::Stream(stream) => {
                let (updated, modified) = strip_forbidden_in_dict(
                    &snap,
                    &stream.dict,
                    target,
                    &forbidden_ids,
                    actions_taken,
                    Some(id),
                    0,
                );
                if modified {
                    let mut new_stream = Stream::clone(stream);
                    new_stream.dict = updated;
                    edit.set(id, new_stream);
                }
            }
            Object::Array(_) => {
                let (updated, modified) = strip_forbidden_in_object(
                    &snap,
                    &obj,
                    target,
                    &forbidden_ids,
                    actions_taken,
                    Some(id),
                    0,
                );
                if modified {
                    edit.set(id, updated);
                }
            }
            _ => {}
        }
    }

    // Pass 3: delete standalone forbidden action objects.
    for (id, action_type) in forbidden_entries {
        edit.delete(id);
        actions_taken.push(ConversionAction::StrippedForbiddenAction {
            action_type,
            object: Some(id),
        });
    }
}

fn normalize_font_key(name: &str) -> String {
    let stripped = match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => name,
    };
    stripped
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn font_matches_requested(base_name: &str, found: &Font) -> bool {
    if standard_font_name(base_name).is_some() {
        return true;
    }
    let stripped = match base_name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => base_name,
    };
    let req_full = normalize_font_key(stripped);
    let req_family = normalize_font_key(stripped.split([',', '-']).next().unwrap_or(stripped));
    let found_full = normalize_font_key(found.name());
    let found_family = normalize_font_key(found.family());
    !req_family.is_empty()
        && (found_full == req_full
            || found_family == req_family
            || found_full.starts_with(&req_family)
            || req_full.starts_with(&found_family))
}

fn build_standard_to_winansi_encoding_dict() -> Dict {
    let mut diffs: Vec<Object> = Vec::new();
    let mut in_run = false;
    for code in 0..=u8::MAX {
        let std_name = BaseEncoding::Standard.name(code);
        let win_name = BaseEncoding::WinAnsi.name(code);
        if std_name != win_name {
            if let Some(gname) = std_name {
                if !in_run {
                    diffs.push(Object::Int(i64::from(code)));
                    in_run = true;
                }
                diffs.push(Object::name(gname));
            } else {
                in_run = false;
            }
        } else {
            in_run = false;
        }
    }
    let mut enc = Dict::new();
    enc.set("Type", Object::name("Encoding"));
    enc.set("BaseEncoding", Object::name("WinAnsiEncoding"));
    if !diffs.is_empty() {
        enc.set("Differences", diffs);
    }
    enc
}

fn read_pdfa_simple_encoding(file: &File, font_dict: &Dict, base_font: &str) -> (Encoding, bool) {
    let std_name = standard_font_name(base_font);
    let is_truetype = file
        .get(font_dict, "Subtype")
        .as_name()
        .is_some_and(|n| *n == "TrueType");
    let default_base = match std_name {
        Some("Symbol") => BaseEncoding::Symbol,
        Some("ZapfDingbats") => BaseEncoding::ZapfDingbats,
        _ if is_truetype => BaseEncoding::WinAnsi,
        _ => BaseEncoding::Standard,
    };
    match file.get(font_dict, "Encoding") {
        Object::Name(name) => {
            let base = BaseEncoding::from_pdf_name(&name.to_text()).unwrap_or(default_base);
            (Encoding::new(Some(base)), true)
        }
        Object::Dict(dict) => {
            let base = read::name(file, &dict, "BaseEncoding")
                .and_then(|n| BaseEncoding::from_pdf_name(&n))
                .or(Some(default_base));
            let mut enc = Encoding::new(base);
            let mut code = 0_u16;
            for item in read::array(file, &dict, "Differences") {
                match file.resolve(&item) {
                    Object::Int(n) if (0..=255).contains(&n) => code = n as u16,
                    Object::Name(gname) => {
                        if let Ok(byte) = u8::try_from(code) {
                            enc.set_difference(byte, &gname.to_text());
                        }
                        code = code.saturating_add(1);
                    }
                    _ => {}
                }
            }
            (enc, true)
        }
        _ => (Encoding::new(Some(default_base)), false),
    }
}

fn embed_missing_fonts(
    edit: &mut Edit,
    font_library: &FontLibrary,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
    blockers: &mut Vec<ConversionBlocker>,
) {
    let unembedded = find_unembedded_fonts(edit.file());
    let font_clause = match target.part() {
        1 => "ISO 19005-1, 6.3.5",
        4 => "ISO 19005-4, 6.2.10.4",
        _ => "ISO 19005-2, 6.2.11.4",
    };
    let mut stream_cache: HashMap<(u64, &'static str), ObjRef> = HashMap::new();

    for (font_id, base_name) in unembedded {
        let snap = edit.file().clone();
        let Some(mut font_dict) = snap.object(font_id).as_dict().cloned() else {
            continue;
        };
        let orig_subtype = snap
            .get(&font_dict, "Subtype")
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();
        let is_cid = matches!(orig_subtype.as_str(), "CIDFontType0" | "CIDFontType2");

        let found = font_library.find(&base_name, &FallbackQuery::default());
        let Some(found) = found else {
            blockers.push(ConversionBlocker {
                clause: font_clause,
                reason: format!("font '{base_name}' could not be located in font library"),
                object: Some(font_id),
            });
            continue;
        };
        if !font_matches_requested(&base_name, &found) {
            blockers.push(ConversionBlocker {
                clause: font_clause,
                reason: format!(
                    "font '{base_name}' has no exact/compatible match in font library (refusing unrelated fallback '{}')",
                    found.name()
                ),
                object: Some(font_id),
            });
            continue;
        }
        let Some(font_bytes) = found.to_bytes() else {
            blockers.push(ConversionBlocker {
                clause: font_clause,
                reason: format!("font '{base_name}' does not expose raw embeddable bytes"),
                object: Some(font_id),
            });
            continue;
        };

        // Convert OpenType/CFF fonts (such as bundled URW Standard 14 fonts) into bare CFF
        // (`Type1C` / `CIDFontType0C`) so they embed cleanly in every PDF/A part including 1b.
        let mut embed_bytes = font_bytes;
        let (stream_key, stream_subtype, new_font_subtype): (&str, Option<&str>, &str) = match found
            .format()
        {
            FontFormat::TrueType => (
                "FontFile2",
                None,
                if is_cid { "CIDFontType2" } else { "TrueType" },
            ),
            FontFormat::Cff => (
                "FontFile3",
                Some(if is_cid { "CIDFontType0C" } else { "Type1C" }),
                if is_cid { "CIDFontType0" } else { "Type1" },
            ),
            FontFormat::OpenTypeCff => {
                let all_glyphs: BTreeSet<u32> = (0..found.glyph_count()).collect();
                let opts = EmbedOptions {
                    cmap: CmapPolicy::Drop,
                    keying: if is_cid {
                        CffKeying::Identity
                    } else {
                        CffKeying::Preserve
                    },
                    container: CffContainer::Bare,
                };
                if let Ok(built) = font_file(&embed_bytes, 0, &all_glyphs, &opts) {
                    embed_bytes = built.data;
                    (
                        "FontFile3",
                        Some(if is_cid { "CIDFontType0C" } else { "Type1C" }),
                        if is_cid { "CIDFontType0" } else { "Type1" },
                    )
                } else if target.part() == 1 {
                    blockers.push(ConversionBlocker {
                            clause: "ISO 19005-1, 6.3.4",
                            reason: format!(
                                "font '{base_name}' is OpenType/CFF and could not be converted to bare CFF for PDF/A-1"
                            ),
                            object: Some(font_id),
                        });
                    continue;
                } else {
                    (
                        "FontFile3",
                        Some("OpenType"),
                        if is_cid { "CIDFontType0" } else { "Type1" },
                    )
                }
            }
            _ => {
                blockers.push(ConversionBlocker {
                    clause: font_clause,
                    reason: format!("font '{base_name}' uses an unsupported embeddable format"),
                    object: Some(font_id),
                });
                continue;
            }
        };

        let cache_tag = stream_subtype.unwrap_or("TT");
        let fstream_ref = if let Some(&cached) = stream_cache.get(&(found.id(), cache_tag)) {
            cached
        } else {
            let mut fstream_dict = Dict::new();
            // Only /FontFile2 carries /Length1; /FontFile3 must omit /Length1.
            if stream_key == "FontFile2" {
                fstream_dict.set("Length1", read::count(embed_bytes.len()));
            }
            if let Some(st) = stream_subtype {
                fstream_dict.set("Subtype", Object::name(st));
            }
            fstream_dict.set("Filter", Object::name("FlateDecode"));
            let sref = edit.add(Stream::new(
                fstream_dict,
                encode_flate(&embed_bytes, FLATE_LEVEL),
            ));
            stream_cache.insert((found.id(), cache_tag), sref);
            sref
        };

        let metrics = found.metrics();
        let bbox = found.bbox();
        let notdef_w = found.advance(GlyphId::NOTDEF, WritingMode::Horizontal) * 1000.0;
        let missing_width = if notdef_w > 0.0 && notdef_w.is_finite() {
            notdef_w
        } else {
            500.0
        };
        let (encoding, has_encoding) = read_pdfa_simple_encoding(&snap, &font_dict, &base_name);
        let is_symbolic = matches!(
            encoding.base(),
            Some(BaseEncoding::Symbol | BaseEncoding::ZapfDingbats)
        );
        let mut flags: i64 = if is_symbolic { 4 } else { 32 };
        if found.is_monospace() {
            flags |= 1;
        }
        if found.is_serif() {
            flags |= 2;
        }
        if found.is_italic() {
            flags |= 64;
        }
        let stem_v = if found.is_bold() { 120 } else { 80 };
        let cap_height = metrics.cap_height.unwrap_or(metrics.ascent * 0.72) * 1000.0;

        let existing_fd_ref = font_dict
            .get("FontDescriptor")
            .and_then(Object::as_reference);
        let mut fd = snap
            .get(&font_dict, "FontDescriptor")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        fd.set("Type", Object::name("FontDescriptor"));
        fd.set("FontName", Object::name(&base_name));
        fd.set("Flags", flags);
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
        fd.set("StemV", stem_v);
        fd.set("MissingWidth", read::number(missing_width.round()));
        fd.remove("FontFile");
        fd.remove("FontFile2");
        fd.remove("FontFile3");
        fd.set(stream_key, fstream_ref);

        let fd_ref = match existing_fd_ref {
            Some(fd_id) => {
                edit.set(fd_id, fd);
                fd_id
            }
            None => edit.add(fd),
        };

        font_dict.set("Subtype", Object::name(new_font_subtype));
        font_dict.set("FontDescriptor", fd_ref);

        if is_cid {
            if new_font_subtype == "CIDFontType2" && !font_dict.contains_key("CIDToGIDMap") {
                font_dict.set("CIDToGIDMap", Object::name("Identity"));
            }
        } else {
            let mut widths: Vec<Object> = Vec::with_capacity(256);
            for code in 0..=u8::MAX {
                let glyph = encoding
                    .name(code)
                    .and_then(|gname| found.glyph_for_name(gname))
                    .or_else(|| {
                        encoding
                            .unicode(code)
                            .and_then(|s| s.chars().next())
                            .and_then(|ch| found.glyph_for_char(ch))
                    })
                    .or_else(|| {
                        (0x20..=0x7E)
                            .contains(&code)
                            .then(|| found.glyph_for_char(char::from(code)))
                            .flatten()
                    });
                let w = glyph
                    .map(|gid| found.advance(gid, WritingMode::Horizontal) * 1000.0)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(missing_width);
                widths.push(read::number(w.round()));
            }
            font_dict.set("FirstChar", 0);
            font_dict.set("LastChar", 255);
            font_dict.set("Widths", widths);
            if !has_encoding && !is_symbolic {
                if new_font_subtype == "TrueType" && encoding.base() == Some(BaseEncoding::Standard)
                {
                    font_dict.set("Encoding", build_standard_to_winansi_encoding_dict());
                } else {
                    font_dict.set("Encoding", Object::name("WinAnsiEncoding"));
                }
            }
        }

        edit.set(font_id, font_dict);
        actions_taken.push(ConversionAction::EmbeddedFontFromLibrary {
            font_name: base_name,
            object: font_id,
        });
    }
}

fn find_unembedded_fonts(file: &File) -> Vec<(ObjRef, String)> {
    let mut out = Vec::new();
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
            out.push((id, name));
        }
    }
    out
}

struct RepairFontProgram {
    font: Font,
    type1: Option<Type1Font>,
}

fn load_repair_font_program(file: &File, fd: &Dict) -> Option<RepairFontProgram> {
    for key in ["FontFile", "FontFile2", "FontFile3"] {
        let Object::Stream(stream) = file.get(fd, key) else {
            continue;
        };
        let bytes = file.stream_bytes(&stream).data;
        if let Ok(font) = Font::from_bytes(Arc::from(bytes.as_slice()), 0) {
            let type1 = (font.format() == FontFormat::Type1)
                .then(|| Type1Font::parse(&bytes).ok())
                .flatten();
            return Some(RepairFontProgram { font, type1 });
        }
    }
    None
}

fn repair_glyph_width_1000(prog: &RepairFontProgram, gid: GlyphId) -> Option<f64> {
    if gid.0 >= prog.font.glyph_count() {
        return None;
    }
    let adv = prog.font.advance(gid, WritingMode::Horizontal);
    if !adv.is_finite() || adv < 0.0 {
        return None;
    }
    if prog.font.format() == FontFormat::Type1 && adv == 0.0 && prog.font.outline(gid).is_none() {
        return None;
    }
    Some(f64::from(adv) * 1000.0)
}

fn format_pdf_width(w: f64) -> Object {
    let rounded = w.round();
    if (w - rounded).abs() <= 0.4 {
        Object::Int(rounded as i64)
    } else {
        read::number(((w * 10.0).round() / 10.0) as f32)
    }
}

fn parse_simple_encoding_for_repair(file: &File, dict: &Dict) -> (Encoding, bool) {
    match file.get(dict, "Encoding") {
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
                        Object::Int(n) if (0..=255).contains(&n) => code = n as u32,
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

fn built_in_glyphs_for_repair(prog: &RepairFontProgram) -> Vec<Option<GlyphId>> {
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

fn single_char_str(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

fn resolve_simple_glyph_for_repair(
    prog: &RepairFontProgram,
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
                    return None;
                }
                if let Some(g) = prog.font.glyph_for_name(name) {
                    return (g != GlyphId::NOTDEF).then_some(g);
                }
                if prog.font.format() == FontFormat::OpenTypeCff
                    && let Some(ch) =
                        glyph_name_to_unicode_lenient(name).and_then(|s| single_char_str(&s))
                    && let Some(g) = prog.font.glyph_for_char(ch)
                {
                    return (g != GlyphId::NOTDEF).then_some(g);
                }
                return None;
            }
            built_in
                .get(usize::from(code))
                .copied()
                .flatten()
                .filter(|&g| g != GlyphId::NOTDEF)
        }
        FontFormat::TrueType => {
            const UNICODE: [CmapTable; 3] = [
                CmapTable::WindowsUnicodeFull,
                CmapTable::WindowsUnicode,
                CmapTable::Unicode,
            ];
            let non_notdef = |g: Option<GlyphId>| g.filter(|&gid| gid != GlyphId::NOTDEF);
            let in_unicode = |ch: char| {
                let cp = u32::from(ch);
                UNICODE
                    .into_iter()
                    .find_map(|t| non_notdef(prog.font.cmap_glyph(t, cp)))
            };
            let raw = u32::from(code);
            if is_symbolic {
                return non_notdef(prog.font.cmap_glyph(CmapTable::WindowsSymbol, raw))
                    .or_else(|| non_notdef(prog.font.cmap_glyph(CmapTable::MacRoman, raw)))
                    .or_else(|| {
                        UNICODE
                            .into_iter()
                            .find_map(|t| non_notdef(prog.font.cmap_glyph(t, raw)))
                    });
            }
            let eff_name = enc_name.or_else(|| {
                (!has_encoding)
                    .then(|| BaseEncoding::Standard.name(code))
                    .flatten()
            });
            if let Some(name) = eff_name {
                if name == ".notdef" {
                    return None;
                }
                let by_name = glyph_name_to_unicode_lenient(name)
                    .and_then(|s| single_char_str(&s))
                    .and_then(in_unicode)
                    .or_else(|| {
                        let mac = BaseEncoding::MacOsRoman.code_for_name(name)?;
                        non_notdef(prog.font.cmap_glyph(CmapTable::MacRoman, u32::from(mac)))
                    })
                    .or_else(|| non_notdef(prog.font.glyph_for_name(name)));
                if by_name.is_some() {
                    return by_name;
                }
            }
            if !has_encoding {
                return non_notdef(prog.font.cmap_glyph(CmapTable::MacRoman, raw)).or_else(|| {
                    UNICODE
                        .into_iter()
                        .find_map(|t| non_notdef(prog.font.cmap_glyph(t, raw)))
                });
            }
            None
        }
        _ => None,
    }
}

fn load_type0_cmap_for_repair(file: &File, dict: &Dict) -> Option<CMap> {
    match file.get(dict, "Encoding") {
        Object::Name(name) => match name.to_text().as_ref() {
            "Identity-H" => Some(CMap::identity(WritingMode::Horizontal)),
            "Identity-V" => Some(CMap::identity(WritingMode::Vertical)),
            other => CMap::predefined(other, &BundledCMaps).ok(),
        },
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

fn parse_cid_widths_for_repair(file: &File, cid_dict: &Dict) -> BTreeMap<u32, f64> {
    let mut map = BTreeMap::new();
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
            _ => i += 1,
        }
    }
    map
}

fn build_compact_cid_w_array(w_map: &BTreeMap<u32, f64>, dw: f64) -> Vec<Object> {
    let entries: Vec<(u32, f64)> = w_map
        .iter()
        .filter(|(_, w)| (*w - dw).abs() > 0.1)
        .map(|(&cid, &w)| (cid, w))
        .collect();
    let mut out: Vec<Object> = Vec::new();
    let mut idx = 0usize;
    while idx < entries.len() {
        let start_cid = entries[idx].0;
        let mut run: Vec<Object> = vec![format_pdf_width(entries[idx].1)];
        let mut prev_cid = start_cid;
        idx += 1;
        while idx < entries.len() && entries[idx].0 == prev_cid + 1 && run.len() < 256 {
            run.push(format_pdf_width(entries[idx].1));
            prev_cid = entries[idx].0;
            idx += 1;
        }
        out.push(Object::Int(i64::from(start_cid)));
        out.push(Object::from(run));
    }
    out
}

fn record_font_text_for_repair(
    used_text: &mut HashMap<u32, Vec<Vec<u8>>>,
    budgets: &mut HashMap<u32, usize>,
    font_num: u32,
    bytes: &[u8],
) {
    if bytes.is_empty() {
        return;
    }
    let used_bytes = budgets.entry(font_num).or_insert(0);
    if *used_bytes >= 65_536 {
        return;
    }
    let take_len = bytes.len().min(65_536 - *used_bytes);
    if take_len == 0 {
        return;
    }
    let chunk = &bytes[..take_len];
    let list = used_text.entry(font_num).or_default();
    if list.len() < 1_024 && !list.iter().any(|existing| existing.as_slice() == chunk) {
        *used_bytes += take_len;
        list.push(chunk.to_vec());
    }
}

fn scan_stream_font_text_for_repair(
    bytes: &[u8],
    font_map: &HashMap<Name, u32>,
    used_text: &mut HashMap<u32, Vec<Vec<u8>>>,
    budgets: &mut HashMap<u32, usize>,
) {
    if font_map.is_empty() || bytes.is_empty() {
        return;
    }
    let mut stack: Vec<Option<u32>> = Vec::new();
    let mut active: Option<u32> = None;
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
                if let Some(fnum) = active {
                    record_font_text_for_repair(used_text, budgets, fnum, s.as_bytes());
                }
            }
            Operation::ShowAdjusted(items) => {
                if let Some(fnum) = active {
                    for item in items.iter() {
                        if let TextItem::Text(s) = item {
                            record_font_text_for_repair(used_text, budgets, fnum, s.as_bytes());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_used_font_text_in_resources(
    file: &File,
    res: &Dict,
    used_text: &mut HashMap<u32, Vec<Vec<u8>>>,
    budgets: &mut HashMap<u32, usize>,
    visited_streams: &mut HashSet<u32>,
    depth: usize,
) -> HashMap<Name, u32> {
    let mut local_map = HashMap::new();
    if depth > 64 || visited_streams.len() > MAX_WALK {
        return local_map;
    }
    if let Some(font_dict) = file.get(res, "Font").as_dict() {
        for (fname, fval) in font_dict.iter() {
            if let Some(fid) = fval.as_reference() {
                local_map.insert(fname.clone(), fid.number);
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
                        collect_used_font_text_in_resources(
                            file,
                            &xres,
                            used_text,
                            budgets,
                            visited_streams,
                            depth + 1,
                        )
                    });
                let active_map = own_map.as_ref().unwrap_or(&local_map);
                let bytes = file.stream_bytes(&xstream).data;
                scan_stream_font_text_for_repair(&bytes, active_map, used_text, budgets);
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
                        collect_used_font_text_in_resources(
                            file,
                            &pres,
                            used_text,
                            budgets,
                            visited_streams,
                            depth + 1,
                        )
                    });
                let active_map = own_map.as_ref().unwrap_or(&local_map);
                let bytes = file.stream_bytes(&pstream).data;
                scan_stream_font_text_for_repair(&bytes, active_map, used_text, budgets);
            }
        }
    }
    local_map
}

fn collect_used_font_text_in_ap(
    file: &File,
    entry: &Object,
    parent_map: &HashMap<Name, u32>,
    used_text: &mut HashMap<u32, Vec<Vec<u8>>>,
    budgets: &mut HashMap<u32, usize>,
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
            let own_map = file
                .get(&stream.dict, "Resources")
                .as_dict()
                .cloned()
                .map(|res| {
                    collect_used_font_text_in_resources(
                        file,
                        &res,
                        used_text,
                        budgets,
                        visited_streams,
                        depth + 1,
                    )
                });
            let active_map = own_map.as_ref().unwrap_or(parent_map);
            let bytes = file.stream_bytes(&stream).data;
            scan_stream_font_text_for_repair(&bytes, active_map, used_text, budgets);
        }
        Object::Dict(states) => {
            for (_, val) in states.iter() {
                collect_used_font_text_in_ap(
                    file,
                    val,
                    parent_map,
                    used_text,
                    budgets,
                    visited_streams,
                    depth + 1,
                );
            }
        }
        _ => {}
    }
}

fn collect_used_font_text(file: &File) -> HashMap<u32, Vec<Vec<u8>>> {
    let mut used_text: HashMap<u32, Vec<Vec<u8>>> = HashMap::new();
    let mut budgets: HashMap<u32, usize> = HashMap::new();
    let mut visited_streams: HashSet<u32> = HashSet::new();

    for page_idx in 0..file.page_count() {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let page_map = page
            .attribute("Resources")
            .and_then(|o| file.resolve(o).as_dict().cloned())
            .map(|res| {
                collect_used_font_text_in_resources(
                    file,
                    &res,
                    &mut used_text,
                    &mut budgets,
                    &mut visited_streams,
                    0,
                )
            })
            .unwrap_or_default();
        if !page_map.is_empty() {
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
                scan_stream_font_text_for_repair(
                    &combined,
                    &page_map,
                    &mut used_text,
                    &mut budgets,
                );
            }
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
                    if let Some(entry) = ap.get(key) {
                        collect_used_font_text_in_ap(
                            file,
                            entry,
                            &page_map,
                            &mut used_text,
                            &mut budgets,
                            &mut visited_streams,
                            0,
                        );
                    }
                }
            }
        }
    }
    used_text
}

/// Recomputes mismatched `/Widths` (simple fonts) and `/W` (composite `CIDFont`s) entries from
/// embedded font program metrics so converted files satisfy ISO 19005 glyph width consistency
/// (`6.3.6` / `6.2.11.5` / `6.2.10.5`).
fn repair_font_widths_for_pdfa(edit: &mut Edit, actions_taken: &mut Vec<ConversionAction>) {
    let snap = edit.file().clone();
    let used_text = collect_used_font_text(&snap);
    let mut repaired_count = 0usize;
    let mut repaired_cid_ids: HashSet<u32> = HashSet::new();

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Dict(font_dict) = snap.object(id) else {
            continue;
        };
        if !font_dict.is_type("Font") && !font_dict.contains_key("Subtype") {
            continue;
        }
        let Some(subtype) = snap.get(&font_dict, "Subtype").as_name().cloned() else {
            continue;
        };

        // 1. Simple embedded fonts (`Type1`, `MMType1`, `TrueType`).
        if matches!(subtype.as_bytes(), b"Type1" | b"MMType1" | b"TrueType") {
            let fd_obj = snap.get(&font_dict, "FontDescriptor");
            let Some(fd) = fd_obj.as_dict() else {
                continue;
            };
            let Some(prog) = load_repair_font_program(&snap, fd) else {
                continue;
            };
            let (encoding, has_encoding) = parse_simple_encoding_for_repair(&snap, &font_dict);
            let flags = snap.get(fd, "Flags").as_int().unwrap_or(0);
            let is_symbolic = (flags & 4 != 0) && (flags & 32 == 0);
            let built_in = built_in_glyphs_for_repair(&prog);
            let missing_width = snap.get(fd, "MissingWidth").as_f64().unwrap_or(0.0);

            let orig_first = snap
                .get(&font_dict, "FirstChar")
                .as_int()
                .and_then(|v| u8::try_from(v).ok());
            let orig_widths: Option<Vec<Object>> = match snap.get(&font_dict, "Widths") {
                Object::Array(arr) => Some(Vec::clone(&arr)),
                _ => None,
            };

            let mut used_codes = [false; 256];
            if let Some(texts) = used_text.get(&id.number) {
                for bytes in texts {
                    for &c in bytes {
                        used_codes[usize::from(c)] = true;
                    }
                }
            }

            let mut new_first: Option<u8> = orig_first;
            let mut new_last: Option<u8> = orig_first.and_then(|fc| {
                let len = orig_widths.as_ref()?.len();
                if len == 0 {
                    return None;
                }
                Some(fc.saturating_add((len - 1).min(255) as u8))
            });
            for (c_idx, &used) in used_codes.iter().enumerate() {
                if !used {
                    continue;
                }
                let code = c_idx as u8;
                if let Some(gid) = resolve_simple_glyph_for_repair(
                    &prog,
                    code,
                    &encoding,
                    has_encoding,
                    is_symbolic,
                    &built_in,
                ) && let Some(font_w) = repair_glyph_width_1000(&prog, gid)
                {
                    let in_existing = orig_first.is_some_and(|fc| {
                        code >= fc
                            && orig_widths
                                .as_ref()
                                .is_some_and(|w| usize::from(code - fc) < w.len())
                    });
                    if !in_existing && (missing_width - font_w).abs() > 0.5 {
                        new_first = Some(new_first.map_or(code, |f| f.min(code)));
                        new_last = Some(new_last.map_or(code, |l| l.max(code)));
                    }
                }
            }

            let (Some(fc), Some(lc)) = (new_first, new_last) else {
                continue;
            };
            if fc > lc {
                continue;
            }
            let mut widths_out: Vec<Object> = Vec::with_capacity(usize::from(lc - fc) + 1);
            let mut changed = orig_first != Some(fc)
                || orig_widths
                    .as_ref()
                    .is_none_or(|w| w.len() != usize::from(lc - fc) + 1);
            for code in fc..=lc {
                let existing_obj = orig_first.and_then(|ofc| {
                    let rel = code.checked_sub(ofc)?;
                    orig_widths.as_ref()?.get(usize::from(rel)).cloned()
                });
                let cur_w = existing_obj
                    .as_ref()
                    .and_then(|o| snap.resolve(o).as_f64())
                    .unwrap_or(missing_width);
                if let Some(gid) = resolve_simple_glyph_for_repair(
                    &prog,
                    code,
                    &encoding,
                    has_encoding,
                    is_symbolic,
                    &built_in,
                ) && let Some(font_w) = repair_glyph_width_1000(&prog, gid)
                    && (cur_w - font_w).abs() > 0.5
                {
                    widths_out.push(format_pdf_width(font_w));
                    changed = true;
                    continue;
                }
                widths_out.push(existing_obj.unwrap_or_else(|| format_pdf_width(missing_width)));
            }
            if changed {
                let mut updated = Dict::clone(&font_dict);
                updated.set("FirstChar", i64::from(fc));
                updated.set("LastChar", i64::from(lc));
                updated.set("Widths", widths_out);
                edit.set(id, updated);
                repaired_count += 1;
            }
            continue;
        }

        // 2. Composite `Type0` fonts -> descendant `CIDFontType0` / `CIDFontType2`.
        if subtype == "Type0" {
            let Some(cmap) = load_type0_cmap_for_repair(&snap, &font_dict) else {
                continue;
            };
            if cmap.writing_mode() != WritingMode::Horizontal {
                continue;
            }
            let Object::Array(descendants) = snap.get(&font_dict, "DescendantFonts") else {
                continue;
            };
            let Some(desc_ref) = descendants.first().and_then(Object::as_reference) else {
                continue;
            };
            if !repaired_cid_ids.insert(desc_ref.number) {
                continue;
            }
            let Some(cid_orig) = snap.object(desc_ref).as_dict().cloned() else {
                continue;
            };
            let Some(cid_subtype) = snap.get(&cid_orig, "Subtype").as_name().cloned() else {
                continue;
            };
            let is_cid_type2 = cid_subtype == "CIDFontType2";
            if !is_cid_type2 && cid_subtype != "CIDFontType0" {
                continue;
            }
            let fd_obj = snap.get(&cid_orig, "FontDescriptor");
            let Some(fd) = fd_obj.as_dict() else {
                continue;
            };
            let Some(prog) = load_repair_font_program(&snap, fd) else {
                continue;
            };

            let cid_to_gid_bytes: Option<Vec<u8>> = match snap.get(&cid_orig, "CIDToGIDMap") {
                Object::Stream(s) => Some(snap.stream_bytes(&s).data),
                _ => None,
            };
            let has_identity_map = snap
                .get(&cid_orig, "CIDToGIDMap")
                .as_name()
                .is_some_and(|n| *n == "Identity");
            let mut cid_dict = cid_orig;
            let mut changed = false;
            if is_cid_type2 && cid_to_gid_bytes.is_none() && !has_identity_map {
                cid_dict.set("CIDToGIDMap", Object::name("Identity"));
                changed = true;
            }

            let dw = snap.get(&cid_dict, "DW").as_f64().unwrap_or(1000.0);
            let mut w_map = parse_cid_widths_for_repair(&snap, &cid_dict);
            let mut cids_to_check: BTreeSet<u32> = w_map.keys().copied().collect();
            if let Some(texts) = used_text.get(&id.number) {
                for raw in texts {
                    let mut slice = raw.as_slice();
                    while !slice.is_empty() {
                        let (code, len) = cmap.next_code(slice);
                        if len == 0 {
                            break;
                        }
                        let cid = cmap.cid_with_len(code, len).unwrap_or(0);
                        cids_to_check.insert(cid);
                        slice = slice.get(len..).unwrap_or_default();
                    }
                }
            }

            let glyph_count = prog.font.glyph_count();
            for cid in cids_to_check {
                let gid_opt = if is_cid_type2 {
                    if let Some(map_bytes) = &cid_to_gid_bytes {
                        let off = (cid as usize).saturating_mul(2);
                        map_bytes
                            .get(off..off + 2)
                            .map(|pair| GlyphId(u32::from(u16::from_be_bytes([pair[0], pair[1]]))))
                    } else {
                        (cid < glyph_count).then_some(GlyphId(cid))
                    }
                } else {
                    u16::try_from(cid)
                        .ok()
                        .and_then(|c| prog.font.glyph_for_cid(c))
                };
                let Some(gid) = gid_opt.filter(|&g| g != GlyphId::NOTDEF && g.0 < glyph_count)
                else {
                    continue;
                };
                let Some(font_w) = repair_glyph_width_1000(&prog, gid) else {
                    continue;
                };
                let cur_w = w_map.get(&cid).copied().unwrap_or(dw);
                if (cur_w - font_w).abs() > 0.5 {
                    w_map.insert(cid, font_w);
                    changed = true;
                }
            }

            if changed {
                let w_arr = build_compact_cid_w_array(&w_map, dw);
                if w_arr.is_empty() {
                    cid_dict.remove("W");
                } else {
                    cid_dict.set("W", w_arr);
                }
                edit.set(desc_ref, cid_dict);
                repaired_count += 1;
            }
        }
    }

    if repaired_count > 0 {
        actions_taken.push(ConversionAction::RepairedFontWidths {
            count: repaired_count,
        });
    }
}

fn normalize_bcp47_lang(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('_', "-");
    if normalized.is_empty() || normalized.len() > 64 {
        return None;
    }
    let mut parts = normalized.split('-');
    let primary = parts.next()?;
    if !(1..=8).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    for sub in parts {
        if !(1..=8).contains(&sub.len()) || !sub.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
    }
    Some(normalized)
}

/// Removes `PostScript` and OPI keys from forms (ISO 19005-1, 6.2.4 and 6.2.5; ISO 19005-2, 6.2.9),
/// and gives every file specification with an embedded file the keys of ISO 19005-3, 6.8.
fn repair_forms_and_file_specs(edit: &mut Edit, target: ExtendedPdfAProfile) {
    let snap = edit.file().clone();
    let mut associated = match snap.get(&snap.root(), "AF") {
        Object::Array(files) => Vec::clone(&files),
        _ => Vec::new(),
    };
    let known = associated.len();
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        match snap.object(id) {
            Object::Stream(stream)
                if snap
                    .get(&stream.dict, "Subtype")
                    .as_name()
                    .is_some_and(|name| *name == "Form") =>
            {
                let mut updated = Stream::clone(&stream);
                let mut is_changed = false;
                for key in ["OPI", "PS", "Subtype2"] {
                    is_changed |= updated.dict.remove(key).is_some();
                }
                if is_changed {
                    edit.set(id, updated);
                }
            }
            Object::Dict(dict)
                if target.allows_arbitrary_attachments()
                    && snap.get(&dict, "EF").as_dict().is_some() =>
            {
                let mut spec = Dict::clone(&dict);
                let name = ["UF", "F"]
                    .iter()
                    .find_map(|key| snap.get(&dict, key).as_string().map(PdfString::to_text))
                    .unwrap_or_else(|| "attachment".to_owned());
                for key in ["F", "UF"] {
                    if !spec.contains_key(key) {
                        spec.set(key, PdfString::from_text(&name));
                    }
                }
                if !spec.contains_key("AFRelationship") {
                    spec.set("AFRelationship", Object::name("Unspecified"));
                }
                // The edit already holds the changes of `fix_associated_files` in `snap`.
                edit.set(id, spec);
                if !associated
                    .iter()
                    .any(|file| file.as_reference().is_some_and(|r| r.number == id.number))
                {
                    associated.push(Object::Reference(id));
                }
            }
            _ => {}
        }
    }
    if associated.len() > known {
        edit.update_root(|root| {
            root.set("AF", associated);
        });
    }
}

/// Finds `TrueType` fonts whose encoding no PDF/A level allows.
///
/// Such a font needs a new encoding for its text, so the converter reports it.
fn find_truetype_encoding_faults(
    file: &File,
    target: ExtendedPdfAProfile,
) -> Vec<ConversionBlocker> {
    const SYMBOLIC: i64 = 4;
    let clause = if target.part() == 1 {
        "6.3.7"
    } else {
        "6.2.11.6"
    };
    let mut found = Vec::new();
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let Object::Dict(font) = file.object(id) else {
            continue;
        };
        let is_truetype = font.is_type("Font")
            && file
                .get(&font, "Subtype")
                .as_name()
                .is_some_and(|name| *name == "TrueType");
        if !is_truetype {
            continue;
        }
        let descriptor = file.get(&font, "FontDescriptor");
        let flags = descriptor
            .as_dict()
            .and_then(|d| file.get(d, "Flags").as_int())
            .unwrap_or(0);
        let encoding = file.get(&font, "Encoding");
        let has_unknown_name = encoding.as_dict().is_some_and(|encoding| {
            file.get(encoding, "Differences")
                .as_array()
                .is_some_and(|items| {
                    items.iter().filter_map(Object::as_name).any(|name| {
                        let name = name.to_string();
                        name != ".notdef" && glyph_name_to_unicode(&name).is_none()
                    })
                })
        });
        let character_maps = descriptor
            .as_dict()
            .and_then(|d| match file.get(d, "FontFile2") {
                Object::Stream(program) => count_character_maps(&file.stream_bytes(&program).data),
                _ => None,
            });
        let is_symbolic = flags & SYMBOLIC != 0;
        let reason = if target.part() == 1 && is_symbolic && character_maps.is_some_and(|n| n != 1)
        {
            "a symbolic TrueType font has more than one character map, or none"
        } else if is_symbolic && font.contains_key("Encoding") {
            "a symbolic TrueType font has an Encoding entry"
        } else if has_unknown_name {
            "the encoding of a TrueType font uses names that are not in the Adobe Glyph List"
        } else {
            continue;
        };
        found.push(ConversionBlocker {
            clause,
            reason: reason.to_owned(),
            object: Some(id),
        });
    }
    found
}

/// Counts the character maps in a `TrueType` font program.
fn count_character_maps(program: &[u8]) -> Option<u16> {
    let u16_at = |at: usize| {
        Some(u16::from_be_bytes(
            program.get(at..at + 2)?.try_into().ok()?,
        ))
    };
    let u32_at = |at: usize| {
        Some(u32::from_be_bytes(
            program.get(at..at + 4)?.try_into().ok()?,
        ))
    };
    let tables = usize::from(u16_at(4)?);
    let record = (0..tables)
        .map(|table| 12 + table * 16)
        .find(|&at| program.get(at..at + 4) == Some(b"cmap"))?;
    u16_at(usize::try_from(u32_at(record + 8)?).ok()? + 2)
}

/// Finds spot colours that have one name but different definitions (ISO 19005-2, 6.2.4.4).
fn find_separation_conflicts(file: &File, target: ExtendedPdfAProfile) -> Vec<ConversionBlocker> {
    if target.part() == 1 {
        return Vec::new();
    }
    let mut first: HashMap<Name, (Object, Object)> = HashMap::new();
    let mut found = Vec::new();
    let mut check_space = |space: &[Object], obj_id: Option<ObjRef>| {
        let [kind, name, alternate, tint] = space else {
            return;
        };
        if kind.as_name().is_none_or(|kind| *kind != "Separation") {
            return;
        }
        let Some(name) = file.resolve(name).as_name().cloned() else {
            return;
        };
        let definition = (file.resolve(alternate), file.resolve(tint));
        match first.get(&name) {
            Some(known) if *known != definition => found.push(ConversionBlocker {
                clause: "6.2.4.4",
                reason: format!("the spot colour {name} has more than one definition"),
                object: obj_id,
            }),
            Some(_) => {}
            None => {
                first.insert(name, definition);
            }
        }
    };
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        match file.object(id) {
            Object::Array(space) => check_space(space.as_slice(), Some(id)),
            Object::Dict(dict) => {
                if let Some(cs_dict) = file.get(&dict, "ColorSpace").as_dict() {
                    for (_, cs_val) in cs_dict.iter() {
                        if let Object::Array(space) = cs_val {
                            check_space(space.as_slice(), Some(id));
                        }
                    }
                }
            }
            Object::Stream(stream) => {
                if let Some(res) = file.get(&stream.dict, "Resources").as_dict()
                    && let Some(cs_dict) = file.get(res, "ColorSpace").as_dict()
                {
                    for (_, cs_val) in cs_dict.iter() {
                        if let Object::Array(space) = cs_val {
                            check_space(space.as_slice(), Some(id));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    found
}

fn fix_associated_files(edit: &mut Edit, actions_taken: &mut Vec<ConversionAction>) {
    let snap = edit.file().clone();
    let root = snap.root();
    let attachments = snap
        .get(&root, "Names")
        .as_dict()
        .map(|names| read_name_tree(&snap, &snap.get(names, "EmbeddedFiles")))
        .unwrap_or_default();
    if attachments.is_empty() {
        return;
    }

    let mut af_array: Vec<Object> = match snap.get(&root, "AF") {
        Object::Array(arr) => Vec::clone(&arr),
        _ => Vec::new(),
    };
    let mut added_to_af = 0usize;

    for (name_str, val) in attachments {
        let filename = name_str.to_text();
        let Some(fs_id) = val.as_reference() else {
            continue;
        };
        let Some(mut fs_dict) = snap.object(fs_id).as_dict().cloned() else {
            continue;
        };
        let mut fs_changed = false;
        if !fs_dict.contains_key("AFRelationship") {
            fs_dict.set("AFRelationship", Object::name("Unspecified"));
            fs_changed = true;
            actions_taken.push(ConversionAction::AddedAfRelationship {
                filename: filename.clone(),
                relationship: "Unspecified".to_owned(),
            });
        }
        if let Some(ef) = snap.get(&fs_dict, "EF").as_dict()
            && let Some(f_ref) = ef.get("F").and_then(Object::as_reference)
            && let Object::Stream(ef_stream) = snap.object(f_ref)
            && !ef_stream.dict.contains_key("Subtype")
        {
            let mut updated_stream = Stream::clone(&ef_stream);
            updated_stream
                .dict
                .set("Subtype", Object::name("application/octet-stream"));
            edit.set(f_ref, updated_stream);
        }
        if fs_changed {
            edit.set(fs_id, fs_dict);
        }
        let already_in_af = af_array.iter().any(|item| {
            item.as_reference()
                .is_some_and(|r| r.number == fs_id.number)
        });
        if !already_in_af {
            af_array.push(Object::Reference(fs_id));
            added_to_af += 1;
        }
    }

    if added_to_af > 0 {
        edit.update_root(|r| {
            r.set("AF", af_array);
        });
        actions_taken.push(ConversionAction::AssociatedEmbeddedFiles { count: added_to_af });
    }
}

fn sync_info_and_xmp_for_pdfa(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    options: &PdfAConvertOptions,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let meta = read_metadata(&snap);
    let old_xmp = XmpPacket::from_file(&snap);

    // Record undeclared custom XMP properties stripped by rebuilding canonical XMP from scratch.
    if let Some(prev) = &old_xmp
        && !prev.custom.is_empty()
    {
        actions_taken.push(ConversionAction::StrippedUndeclaredXmpProperties {
            count: prev.custom.len(),
        });
    }

    // Regenerate a clean canonical XMP packet from scratch using only predefined core XMP
    // schemas (dc, pdf, xmp, pdfaid) so invalid extension schemas, malformed dates, invalid
    // locales, or undeclared properties (such as `pdf:Trapped` in XMP 2005 / PDF/A-2) never leak
    // into converted files (ISO 19005-1 6.7 / ISO 19005-2 6.6.2.3.1).
    let mut xmp = XmpPacket::new();
    let non_empty = |opt: Option<&str>| {
        opt.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };

    let title = non_empty(options.title.as_deref())
        .or_else(|| non_empty(meta.title.as_deref()))
        .or_else(|| non_empty(old_xmp.as_ref().and_then(|p| p.title.as_deref())));
    xmp.title = title.clone();

    if let Some(author) = non_empty(meta.author.as_deref()) {
        xmp.creators = split_authors(&author);
    } else if let Some(prev) = &old_xmp {
        xmp.creators = prev
            .creators
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
    }
    xmp.description = non_empty(meta.subject.as_deref())
        .or_else(|| non_empty(old_xmp.as_ref().and_then(|p| p.description.as_deref())));
    xmp.keywords = non_empty(meta.keywords.as_deref())
        .or_else(|| non_empty(old_xmp.as_ref().and_then(|p| p.keywords.as_deref())));
    xmp.creator_tool = non_empty(meta.creator.as_deref())
        .or_else(|| non_empty(old_xmp.as_ref().and_then(|p| p.creator_tool.as_deref())));
    xmp.producer = Some(
        non_empty(meta.producer.as_deref())
            .or_else(|| non_empty(old_xmp.as_ref().and_then(|p| p.producer.as_deref())))
            .unwrap_or_else(|| "RuPDF".to_owned()),
    );

    let created_date = meta.creation_date.or_else(|| {
        old_xmp
            .as_ref()
            .and_then(|p| p.create_date.as_deref())
            .and_then(parse_lenient_date)
    });
    xmp.create_date = created_date.map(format_iso8601);

    let modified_date = meta.modification_date.or_else(|| {
        old_xmp
            .as_ref()
            .and_then(|p| p.modify_date.as_deref())
            .and_then(parse_lenient_date)
    });
    xmp.modify_date = modified_date.map(format_iso8601);

    xmp.metadata_date = old_xmp
        .as_ref()
        .and_then(|p| p.metadata_date.as_deref())
        .and_then(parse_lenient_date)
        .map(format_iso8601);

    // Populate only valid BCP 47 language tags in dc:language.
    if let Some(lang) = options
        .language
        .as_deref()
        .and_then(normalize_bcp47_lang)
        .or_else(|| meta.language.as_deref().and_then(normalize_bcp47_lang))
    {
        xmp.languages = vec![lang];
    } else if let Some(prev) = &old_xmp {
        let valid_langs: Vec<String> = prev
            .languages
            .iter()
            .filter_map(|l| normalize_bcp47_lang(l))
            .collect();
        if !valid_langs.is_empty() {
            xmp.languages = valid_langs;
        }
    }

    xmp.format = Some("application/pdf".to_owned());
    xmp.pdf_version = Some(target.pdf_version().to_string());
    xmp.pdfa_part = Some(target.part());
    xmp.pdfa_conformance = target.conformance_letter().map(str::to_owned);
    xmp.pdfa_rev = target.revision().map(str::to_owned);

    // V-11: Preserve compatible PDF/UA identification (plus its pdfaExtension schema emitted by
    // `XmpPacket::to_bytes`) when the input has a non-empty structure tree and compatible PDF version.
    let has_struct_tree = snap
        .get(&snap.root(), "StructTreeRoot")
        .as_dict()
        .is_some_and(|sr| sr.contains_key("K"));
    if has_struct_tree
        && let Some(prev) = &old_xmp
        && let Some(ua_part) = prev.pdfua_part
    {
        let compatible = (ua_part == 1 && matches!(target.part(), 2 | 3))
            || (ua_part == 2 && target.part() == 4);
        if compatible {
            xmp.pdfua_part = Some(ua_part);
            xmp.pdfua_rev = if ua_part == 2 {
                Some(
                    prev.pdfua_rev
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("2024")
                        .to_owned(),
                )
            } else {
                None
            };
        }
    }

    // Update or clean /Info depending on PDF/A part.
    if target.part() == 4 {
        let has_piece_info = has_any_piece_info(&snap);
        let mut clean_info = Dict::new();
        let mut removed_keys = Vec::new();
        if let Object::Dict(existing_info) = snap.get(snap.trailer(), "Info") {
            for (k, v) in existing_info.iter() {
                if has_piece_info && *k == "ModDate" {
                    if let Some(d) = modified_date {
                        clean_info.set("ModDate", d.to_pdf_string());
                    } else {
                        clean_info.insert(k.clone(), v.clone());
                    }
                } else {
                    removed_keys.push(k.to_text().into_owned());
                }
            }
        }
        if has_piece_info
            && !clean_info.contains_key("ModDate")
            && let Some(d) = modified_date
        {
            clean_info.set("ModDate", d.to_pdf_string());
        }
        if !removed_keys.is_empty() {
            actions_taken.push(ConversionAction::CleanedInfoForPdfA4 { removed_keys });
        }
        if clean_info.is_empty() {
            edit.set_trailer_entry("Info", None);
        } else {
            let info_ref = edit.add(clean_info);
            edit.set_trailer_entry("Info", Some(info_ref.into()));
        }
    } else {
        // Rebuild `/Info` strictly from the 8 standard keys (omitting `/Trapped` and custom keys)
        // so `/Info` and canonical XMP stay 1:1 synchronized with zero undeclared properties.
        let mut info = Dict::new();
        if let Some(t) = &title {
            info.set("Title", PdfString::from_text(t));
        }
        if !xmp.creators.is_empty() {
            info.set("Author", PdfString::from_text(&xmp.creators.join("; ")));
        }
        if let Some(s) = &xmp.description {
            info.set("Subject", PdfString::from_text(s));
        }
        if let Some(k) = &xmp.keywords {
            info.set("Keywords", PdfString::from_text(k));
        }
        if let Some(c) = &xmp.creator_tool {
            info.set("Creator", PdfString::from_text(c));
        }
        if let Some(p) = &xmp.producer {
            info.set("Producer", PdfString::from_text(p));
        }
        if let Some(d) = created_date {
            info.set("CreationDate", d.to_pdf_string());
        }
        if let Some(d) = modified_date {
            info.set("ModDate", d.to_pdf_string());
        }
        if info.is_empty() {
            edit.set_trailer_entry("Info", None);
        } else {
            let info_ref = edit.add(info);
            edit.set_trailer_entry("Info", Some(info_ref.into()));
        }
    }

    xmp.write_to_edit(edit);
    actions_taken.push(ConversionAction::SynchronizedXmpAndInfo);
}

fn is_bad_subobject_metadata(
    snap: &File,
    meta_obj: &Object,
    catalog_meta_id: Option<u32>,
    target: ExtendedPdfAProfile,
) -> bool {
    if let Some(r) = meta_obj.as_reference()
        && Some(r.number) == catalog_meta_id
    {
        return false;
    }
    let Object::Stream(stream) = snap.resolve(meta_obj) else {
        return true;
    };
    if !stream.dict.is_type("Metadata")
        || snap
            .get(&stream.dict, "Subtype")
            .as_name()
            .is_none_or(|n| *n != "XML")
    {
        return true;
    }
    if target.part() == 1 && !snap.stream_filters(&stream).is_empty() {
        return true;
    }
    let raw_xmp = snap.stream_bytes(&stream).data;
    // No PDF/A level knows this property, which image editors write into pictures.
    if raw_xmp
        .windows(b"photoshop:History".len())
        .any(|window| window == b"photoshop:History")
    {
        return true;
    }
    !validate_xmp_for_pdfa(&raw_xmp, target.xmp_validation_level()).is_empty()
}

fn strip_bad_metadata_in_dict(
    snap: &File,
    dict: &Dict,
    catalog_meta_id: Option<u32>,
    target: ExtendedPdfAProfile,
    skip_top_metadata: bool,
    depth: usize,
) -> (Dict, bool) {
    if depth > 48 {
        return (dict.clone(), false);
    }
    let mut updated = dict.clone();
    let mut changed = false;
    if !skip_top_metadata
        && let Some(meta_obj) = updated.get("Metadata")
        && is_bad_subobject_metadata(snap, meta_obj, catalog_meta_id, target)
    {
        updated.remove("Metadata");
        changed = true;
    }
    let keys: Vec<Name> = updated.iter().map(|(k, _)| k.clone()).collect();
    for key in keys {
        if key == "Metadata" {
            continue;
        }
        let Some(val) = updated.get_bytes(key.as_bytes()).cloned() else {
            continue;
        };
        let (cleaned, val_changed) =
            strip_bad_metadata_in_object(snap, &val, catalog_meta_id, target, depth + 1);
        if val_changed {
            updated.insert(key, cleaned);
            changed = true;
        }
    }
    (updated, changed)
}

fn strip_bad_metadata_in_object(
    snap: &File,
    obj: &Object,
    catalog_meta_id: Option<u32>,
    target: ExtendedPdfAProfile,
    depth: usize,
) -> (Object, bool) {
    if depth > 48 {
        return (obj.clone(), false);
    }
    match obj {
        Object::Dict(dict) => {
            let (cleaned, changed) =
                strip_bad_metadata_in_dict(snap, dict, catalog_meta_id, target, false, depth);
            if changed {
                (Object::Dict(Arc::new(cleaned)), true)
            } else {
                (obj.clone(), false)
            }
        }
        Object::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            let mut changed = false;
            for item in arr.iter() {
                let (cleaned, item_changed) =
                    strip_bad_metadata_in_object(snap, item, catalog_meta_id, target, depth + 1);
                changed |= item_changed;
                out.push(cleaned);
            }
            if changed {
                (Object::from(out), true)
            } else {
                (obj.clone(), false)
            }
        }
        _ => (obj.clone(), false),
    }
}

/// Removes non-conforming optional `/Metadata` streams attached to non-catalog objects (pages,
/// images, forms, and inline dictionaries) so broken third-party XMP metadata cannot fail PDF/A
/// validation.
fn strip_invalid_subobject_metadata(edit: &mut Edit, target: ExtendedPdfAProfile) {
    let snap = edit.file().clone();
    let catalog_meta_id = snap
        .root()
        .get("Metadata")
        .and_then(Object::as_reference)
        .map(|r| r.number);
    let root_id = snap
        .trailer()
        .get("Root")
        .and_then(Object::as_reference)
        .map(|r| r.number);

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let is_root = Some(id.number) == root_id;
        match snap.object(id) {
            Object::Dict(dict) => {
                let (updated, changed) =
                    strip_bad_metadata_in_dict(&snap, &dict, catalog_meta_id, target, is_root, 0);
                if changed {
                    edit.set(id, updated);
                }
            }
            Object::Stream(stream) => {
                let (updated_dict, changed) = strip_bad_metadata_in_dict(
                    &snap,
                    &stream.dict,
                    catalog_meta_id,
                    target,
                    false,
                    0,
                );
                if changed {
                    let mut updated = Stream::clone(&stream);
                    updated.dict = updated_dict;
                    edit.set(id, updated);
                }
            }
            Object::Array(_) => {
                let obj = snap.object(id);
                let (updated, changed) =
                    strip_bad_metadata_in_object(&snap, &obj, catalog_meta_id, target, 0);
                if changed {
                    edit.set(id, updated);
                }
            }
            _ => {}
        }
    }
}

/// Removes forbidden `/AcroForm /NeedAppearances`, strips forbidden `/OCProperties` in PDF/A-1,
/// and repairs `/OCProperties` (`/D`, `/Configs`, `/BaseState`, `/AS`, `/Name`, `/Order`) in PDF/A-2+.
fn repair_acroform_and_ocproperties(edit: &mut Edit, target: ExtendedPdfAProfile) {
    let snap = edit.file().clone();
    if let Some(af_obj) = snap.root().get("AcroForm").cloned() {
        let af_ref = af_obj.as_reference();
        if let Some(mut af_dict) = snap.resolve(&af_obj).as_dict().cloned()
            && af_dict.remove("NeedAppearances").is_some()
        {
            match af_ref {
                Some(id) => edit.set(id, af_dict),
                None => edit.update_root(|r| r.set("AcroForm", af_dict)),
            }
        }
    }

    if target.part() < 2 {
        // ISO 19005-1, 6.1.11: PDF/A-1 forbids optional content (/OCProperties) in the Catalog.
        if edit.file().root().contains_key("OCProperties") {
            edit.update_root(|r| {
                r.remove("OCProperties");
            });
        }
        return;
    }
    let snap = edit.file().clone();
    let Some(oc_obj) = snap.root().get("OCProperties").cloned() else {
        return;
    };
    let oc_ref = oc_obj.as_reference();
    let Some(mut oc) = snap.resolve(&oc_obj).as_dict().cloned() else {
        return;
    };
    let mut oc_changed = false;

    // Ensure every OCG in /OCGs has a non-empty `/Name`.
    let mut all_ocg_refs: Vec<ObjRef> = Vec::new();
    if let Some(ocgs_entry) = oc.get("OCGs").cloned() {
        let ocgs_ref = ocgs_entry.as_reference();
        if let Object::Array(ocgs) = snap.resolve(&ocgs_entry) {
            let mut updated_ocgs = Vec::clone(&ocgs);
            let mut ocgs_changed = false;
            for (idx, item) in updated_ocgs.iter_mut().enumerate() {
                if let Some(r) = item.as_reference() {
                    all_ocg_refs.push(r);
                    if let Some(ocg_dict) = snap.object(r).as_dict().cloned() {
                        let has_name = read::text(&snap, &ocg_dict, "Name")
                            .is_some_and(|s| !s.trim().is_empty());
                        if !has_name {
                            let mut updated = ocg_dict;
                            updated
                                .set("Name", PdfString::from_text(&format!("Layer {}", idx + 1)));
                            edit.set(r, updated);
                        }
                    }
                } else if let Object::Dict(ocg_dict) = item {
                    let has_name =
                        read::text(&snap, ocg_dict, "Name").is_some_and(|s| !s.trim().is_empty());
                    if !has_name {
                        let mut updated = Dict::clone(ocg_dict);
                        updated.set("Name", PdfString::from_text(&format!("Layer {}", idx + 1)));
                        *item = Object::from(updated);
                        ocgs_changed = true;
                    }
                }
            }
            if ocgs_changed {
                match ocgs_ref {
                    Some(id) => edit.set(id, updated_ocgs),
                    None => {
                        oc.set("OCGs", updated_ocgs);
                        oc_changed = true;
                    }
                }
            }
        }
    }

    let mut seen_names: HashSet<String> = HashSet::new();

    if let Some(d_obj) = oc.get("D").cloned() {
        let d_ref = d_obj.as_reference();
        if let Some(mut d_dict) = snap.resolve(&d_obj).as_dict().cloned() {
            let mut d_changed = false;
            if d_dict.remove("AS").is_some() {
                d_changed = true;
            }
            if snap
                .get(&d_dict, "BaseState")
                .as_name()
                .is_some_and(|n| *n == "Unchanged")
            {
                d_dict.set("BaseState", Object::name("ON"));
                d_changed = true;
            }
            let d_name = read::text(&snap, &d_dict, "Name").filter(|s| !s.trim().is_empty());
            if let Some(name) = d_name {
                seen_names.insert(name);
            } else {
                d_dict.set("Name", PdfString::from_text("Default"));
                seen_names.insert("Default".to_owned());
                d_changed = true;
            }
            if let Object::Array(order) = snap.get(&d_dict, "Order") {
                let mut ordered_nums: HashSet<u32> = HashSet::new();
                collect_oc_order_nums(&snap, &order, &mut ordered_nums, 0);
                let mut updated_order = Vec::clone(&order);
                let mut order_changed = false;
                for ocg_ref in &all_ocg_refs {
                    if !ordered_nums.contains(&ocg_ref.number) {
                        updated_order.push(Object::Reference(*ocg_ref));
                        order_changed = true;
                    }
                }
                if order_changed {
                    d_dict.set("Order", updated_order);
                    d_changed = true;
                }
            }
            if d_changed {
                match d_ref {
                    Some(id) => edit.set(id, d_dict),
                    None => {
                        oc.set("D", d_dict);
                        oc_changed = true;
                    }
                }
            }
        }
    } else {
        let mut d_dict = Dict::new();
        d_dict.set("Name", PdfString::from_text("Default"));
        d_dict.set("BaseState", Object::name("ON"));
        if !all_ocg_refs.is_empty() {
            d_dict.set(
                "Order",
                all_ocg_refs
                    .iter()
                    .copied()
                    .map(Object::Reference)
                    .collect::<Vec<_>>(),
            );
        }
        seen_names.insert("Default".to_owned());
        oc.set("D", d_dict);
        oc_changed = true;
    }

    if let Some(configs_obj) = oc.get("Configs").cloned() {
        let configs_ref = configs_obj.as_reference();
        if let Object::Array(configs) = snap.resolve(&configs_obj) {
            let mut updated_configs = Vec::clone(&configs);
            let mut configs_changed = false;
            for (idx, cfg_item) in updated_configs.iter_mut().enumerate() {
                let cfg_ref = cfg_item.as_reference();
                let Some(mut cfg_dict) = snap.resolve(cfg_item).as_dict().cloned() else {
                    continue;
                };
                let mut changed = cfg_dict.remove("AS").is_some();
                if snap
                    .get(&cfg_dict, "BaseState")
                    .as_name()
                    .is_some_and(|n| *n == "Unchanged")
                {
                    cfg_dict.set("BaseState", Object::name("ON"));
                    changed = true;
                }
                if let Object::Array(cfg_order) = snap.get(&cfg_dict, "Order") {
                    let mut ordered_nums: HashSet<u32> = HashSet::new();
                    collect_oc_order_nums(&snap, &cfg_order, &mut ordered_nums, 0);
                    let mut updated_order = Vec::clone(&cfg_order);
                    let mut order_changed = false;
                    for ocg_ref in &all_ocg_refs {
                        if !ordered_nums.contains(&ocg_ref.number) {
                            updated_order.push(Object::Reference(*ocg_ref));
                            order_changed = true;
                        }
                    }
                    if order_changed {
                        cfg_dict.set("Order", updated_order);
                        changed = true;
                    }
                }
                let cur_name =
                    read::text(&snap, &cfg_dict, "Name").filter(|s| !s.trim().is_empty());
                match cur_name {
                    Some(n) if !seen_names.contains(&n) => {
                        seen_names.insert(n);
                    }
                    _ => {
                        let mut n = format!("Configuration {}", idx + 1);
                        let mut suffix = 2usize;
                        while !seen_names.insert(n.clone()) {
                            n = format!("Configuration {}-{suffix}", idx + 1);
                            suffix += 1;
                        }
                        cfg_dict.set("Name", PdfString::from_text(&n));
                        changed = true;
                    }
                }
                if changed {
                    match cfg_ref {
                        Some(id) => edit.set(id, cfg_dict),
                        None => {
                            *cfg_item = Object::from(cfg_dict);
                            configs_changed = true;
                        }
                    }
                }
            }
            if configs_changed {
                match configs_ref {
                    Some(id) => edit.set(id, updated_configs),
                    None => {
                        oc.set("Configs", updated_configs);
                        oc_changed = true;
                    }
                }
            }
        }
    }

    if oc_changed {
        match oc_ref {
            Some(id) => edit.set(id, oc),
            None => edit.update_root(|r| r.set("OCProperties", oc)),
        }
    }
}

fn collect_oc_order_nums(file: &File, items: &[Object], out: &mut HashSet<u32>, depth: usize) {
    if depth > 32 {
        return;
    }
    for item in items {
        if let Some(r) = item.as_reference() {
            out.insert(r.number);
        }
        if let Object::Array(nested) = file.resolve(item) {
            collect_oc_order_nums(file, &nested, out, depth + 1);
        }
    }
}

fn has_any_piece_info(file: &File) -> bool {
    if !file.get(&file.root(), "PieceInfo").is_null() {
        return true;
    }
    for page_idx in 0..file.page_count() {
        if let Ok(page) = file.page(page_idx)
            && !file.get(page.dict(), "PieceInfo").is_null()
        {
            return true;
        }
    }
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        if let Object::Stream(stream) = file.object(id)
            && stream
                .dict
                .get("Subtype")
                .and_then(Object::as_name)
                .is_some_and(|n| *n == "Form")
            && !file.get(&stream.dict, "PieceInfo").is_null()
        {
            return true;
        }
    }
    false
}

/// Re-encodes every `/LZWDecode` stream as `/FlateDecode`, preserving any downstream filters
/// (such as `/DCTDecode`) and stream dictionary metadata.
fn reencode_lzw_streams(edit: &mut Edit, actions_taken: &mut Vec<ConversionAction>) {
    let snap = edit.file().clone();
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        let filters = snap.stream_filters(&stream);
        let Some(lzw_idx) = filters.iter().rposition(|f| f.name == "LZWDecode") else {
            continue;
        };

        // Decode the filter prefix up through the last LZWDecode stage.
        let mut prefix_dict = Dict::new();
        apply_filter_list(&mut prefix_dict, &filters[..=lzw_idx]);
        let mut temp_stream = Stream::clone(&stream);
        temp_stream.dict = prefix_dict;
        let decoded = snap.stream_bytes(&temp_stream);
        if decoded.error.is_some() {
            continue;
        }

        let compressed = encode_flate(&decoded.data, FLATE_LEVEL);
        let mut updated_dict = stream.dict.clone();
        updated_dict.remove("Length");

        let mut replacement_names: Vec<Name> = Vec::with_capacity(1 + filters.len() - lzw_idx - 1);
        let mut replacement_params: Vec<Dict> = Vec::with_capacity(replacement_names.capacity());
        replacement_names.push(Name::new("FlateDecode"));
        replacement_params.push(Dict::new());
        for tail in &filters[lzw_idx + 1..] {
            replacement_names.push(tail.name.clone());
            replacement_params.push(tail.params.clone());
        }
        write_filter_and_parms(&mut updated_dict, &replacement_names, &replacement_params);

        edit.set(id, Stream::new(updated_dict, compressed));
        actions_taken.push(ConversionAction::ReencodedLzwStream { object: id });
    }
}

fn apply_filter_list(dict: &mut Dict, filters: &[crate::syntax::StreamFilter]) {
    let names: Vec<Name> = filters.iter().map(|f| f.name.clone()).collect();
    let params: Vec<Dict> = filters.iter().map(|f| f.params.clone()).collect();
    write_filter_and_parms(dict, &names, &params);
}

fn write_filter_and_parms(dict: &mut Dict, names: &[Name], params: &[Dict]) {
    dict.remove("Filter");
    dict.remove("DecodeParms");
    match names {
        [] => {}
        [only] => {
            dict.set("Filter", Object::Name(only.clone()));
            if let Some(p) = params.first()
                && !p.is_empty()
            {
                dict.set("DecodeParms", p.clone());
            }
        }
        many => {
            let filter_objs: Vec<Object> = many.iter().cloned().map(Object::Name).collect();
            dict.set("Filter", filter_objs);
            if params.iter().any(|p| !p.is_empty()) {
                let objs: Vec<Object> = params
                    .iter()
                    .map(|p| {
                        if p.is_empty() {
                            Object::Null
                        } else {
                            Object::from(p.clone())
                        }
                    })
                    .collect();
                dict.set("DecodeParms", objs);
            }
        }
    }
}

/// Sets `/Interpolate false` on all Image `XObject`s that specify `/Interpolate true`.
fn disable_image_interpolation(edit: &mut Edit, actions_taken: &mut Vec<ConversionAction>) {
    let snap = edit.file().clone();
    let mut count = 0usize;
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        if stream
            .dict
            .get("Subtype")
            .and_then(Object::as_name)
            .is_some_and(|n| *n == "Image")
            && snap.get(&stream.dict, "Interpolate").as_bool() == Some(true)
        {
            let mut updated = Stream::clone(&stream);
            updated.dict.set("Interpolate", false);
            edit.set(id, updated);
            count += 1;
        }
    }
    if count > 0 {
        actions_taken.push(ConversionAction::DisabledImageInterpolation { count });
    }
}

/// Strips forbidden `/TR`, non-Default `/TR2`, non-Default halftone `/TransferFunction` entries,
/// resets `/OPM 1` to `0` for `ICCBased` `CMYK` compatibility (ISO 19005-2/4 6.2.4.2), and
/// repairs invalid `ExtGState` `/BM`, `/RI`, `/SMask /TR`, `/HT`, and Image `/Intent` entries
/// (including inline `ExtGState` dictionaries stored inside indirect `/Resources /ExtGState` maps).
fn strip_transfer_functions(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let mut count = 0usize;
    let mut opm_count = 0usize;

    // Collect indirect `/ExtGState` resource map dictionaries so inline `ExtGState` entries stored
    // inside them (e.g. `42 0 obj << /GS1 << /OPM 1 /BM /Bad /RI /Bad >> >>`) are also scrubbed.
    let mut indirect_extgs_maps: HashSet<u32> = HashSet::new();
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let obj = snap.object(id);
        let dict_ref = match &obj {
            Object::Dict(d) => Some(d.as_ref()),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        };
        if let Some(d) = dict_ref {
            if let Some(ext_ref) = d.get("ExtGState").and_then(Object::as_reference) {
                indirect_extgs_maps.insert(ext_ref.number);
            }
            if let Some(Object::Dict(res)) = d.get("Resources")
                && let Some(ext_ref) = res.get("ExtGState").and_then(Object::as_reference)
            {
                indirect_extgs_maps.insert(ext_ref.number);
            }
        }
    }

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        match snap.object(id) {
            Object::Dict(dict) => {
                let mut updated = Dict::clone(&dict);
                let (mut removed, mut sanitized_opm, mut repaired_gs) =
                    scrub_transfer_in_container(&snap, &mut updated, target);
                if indirect_extgs_maps.contains(&id.number) {
                    let keys: Vec<Name> = updated.iter().map(|(k, _)| k.clone()).collect();
                    for key in keys {
                        if let Some(Object::Dict(inline_gs)) =
                            updated.get_bytes(key.as_bytes()).cloned()
                        {
                            let mut cleaned = Dict::clone(&inline_gs);
                            let (r, o, g) = scrub_transfer_in_gs(&snap, &mut cleaned, target);
                            if r > 0 || o > 0 || g {
                                updated.insert(key, Object::from(cleaned));
                                removed += r;
                                sanitized_opm += o;
                                repaired_gs |= g;
                            }
                        }
                    }
                }
                if removed > 0 || sanitized_opm > 0 || repaired_gs {
                    edit.set(id, updated);
                    count += removed;
                    opm_count += sanitized_opm;
                }
            }
            Object::Stream(stream) => {
                let mut updated_dict = stream.dict.clone();
                let (removed, sanitized_opm, repaired_gs) =
                    scrub_transfer_in_container(&snap, &mut updated_dict, target);
                if removed > 0 || sanitized_opm > 0 || repaired_gs {
                    let mut updated = Stream::clone(&stream);
                    updated.dict = updated_dict;
                    edit.set(id, updated);
                    count += removed;
                    opm_count += sanitized_opm;
                }
            }
            _ => {}
        }
    }

    if count > 0 {
        actions_taken.push(ConversionAction::StrippedTransferFunctions { count });
    }
    if opm_count > 0 {
        actions_taken.push(ConversionAction::SanitizedOverprintMode { count: opm_count });
    }
}

fn is_valid_rendering_intent(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        b"RelativeColorimetric" | b"AbsoluteColorimetric" | b"Perceptual" | b"Saturation"
    )
}

/// Replaces invalid `/<name> ri` rendering intent operators in page, Form `XObject`, Tiling Pattern,
/// and annotation `/AP` content streams with `/RelativeColorimetric ri` (ISO 19005-1 6.2.9 / 2 6.2.4).
fn sanitize_content_rendering_intents(edit: &mut Edit) {
    let snap = edit.file().clone();
    let mut stream_ids: HashSet<ObjRef> = HashSet::new();

    for page_idx in 0..snap.page_count() {
        let Ok(page) = snap.page(page_idx) else {
            continue;
        };
        if let Some(contents) = page.dict().get("Contents") {
            match contents {
                Object::Reference(r) => {
                    stream_ids.insert(*r);
                }
                Object::Array(arr) => {
                    for item in arr.iter() {
                        if let Some(r) = item.as_reference() {
                            stream_ids.insert(r);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Object::Array(annots) = snap.get(page.dict(), "Annots") {
            for annot_item in annots.iter() {
                let resolved = snap.resolve(annot_item);
                let Some(adict) = resolved.as_dict() else {
                    continue;
                };
                if let Some(ap) = snap.get(adict, "AP").as_dict() {
                    for key in ["N", "R", "D"] {
                        let Some(entry) = ap.get(key) else {
                            continue;
                        };
                        if let Some(r) = entry.as_reference()
                            && matches!(snap.object(r), Object::Stream(_))
                        {
                            stream_ids.insert(r);
                        } else if let Some(states) = snap.resolve(entry).as_dict() {
                            for (_, sv) in states.iter() {
                                if let Some(r) = sv.as_reference()
                                    && matches!(snap.object(r), Object::Stream(_))
                                {
                                    stream_ids.insert(r);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        if let Object::Stream(stream) = snap.object(id) {
            let is_form_or_pattern = snap
                .get(&stream.dict, "Subtype")
                .as_name()
                .is_some_and(|n| *n == "Form")
                || snap.get(&stream.dict, "PatternType").as_int() == Some(1);
            if is_form_or_pattern {
                stream_ids.insert(id);
            }
        }
    }

    for id in stream_ids {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        let bytes = snap.stream_bytes(&stream).data;
        if bytes.is_empty() {
            continue;
        }
        let mut ops: Vec<Operation> = OperationParser::new(&bytes, 64).collect();
        let mut changed = false;
        for op in &mut ops {
            if let Operation::RenderingIntent(name) = op
                && !is_valid_rendering_intent(name.as_bytes())
            {
                *name = Name::new("RelativeColorimetric");
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        let rewritten = write_operations(&ops);
        let mut updated_dict = stream.dict.clone();
        updated_dict.remove("DecodeParms");
        updated_dict.remove("Length");
        updated_dict.set("Filter", Object::name("FlateDecode"));
        edit.set(
            id,
            Stream::new(updated_dict, encode_flate(&rewritten, FLATE_LEVEL)),
        );
    }
}

fn scrub_transfer_in_container(
    snap: &File,
    dict: &mut Dict,
    target: ExtendedPdfAProfile,
) -> (usize, usize, bool) {
    let mut removed = 0usize;
    let mut opm_fixed = 0usize;
    let mut repaired = false;
    let is_soft_mask_dict = dict.is_type("Mask")
        || (dict.contains_key("G")
            && snap
                .get(dict, "S")
                .as_name()
                .is_some_and(|n| matches!(n.as_bytes(), b"Alpha" | b"Luminosity")));
    let is_image_dict = snap
        .get(dict, "Subtype")
        .as_name()
        .is_some_and(|n| *n == "Image");
    let is_non_gs_type = is_image_dict
        || dict.is_type("StructElem")
        || dict.is_type("Page")
        || dict.is_type("Pages")
        || dict.is_type("Catalog")
        || dict.is_type("Font");
    if is_image_dict && let Some(intent) = dict.get("Intent") {
        let resolved = snap.resolve(intent);
        let intent_ok = resolved.is_null()
            || resolved
                .as_name()
                .is_some_and(|n| is_valid_rendering_intent(n.as_bytes()));
        if !intent_ok {
            dict.set("Intent", Object::name("RelativeColorimetric"));
            repaired = true;
        }
    }
    if is_soft_mask_dict {
        if let Some(tr) = dict.get("TR") {
            let resolved = snap.resolve(tr);
            if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Identity") {
                dict.set("TR", Object::name("Identity"));
                repaired = true;
            }
        }
    } else if !is_non_gs_type
        && (dict.is_type("ExtGState")
            || dict.contains_key("TR")
            || dict.contains_key("TR2")
            || dict.contains_key("BM")
            || dict.contains_key("RI")
            || dict.contains_key("SMask")
            || dict.contains_key("OPM"))
    {
        let (r, o, g) = scrub_transfer_in_gs(snap, dict, target);
        removed += r;
        opm_fixed += o;
        repaired |= g;
    }
    if dict.is_type("Halftone") {
        if let Some(tf) = dict.get("TransferFunction")
            && snap.resolve(tf).as_name().is_none_or(|n| *n != "Default")
        {
            dict.remove("TransferFunction");
            removed += 1;
        }
        if dict.remove("HalftoneName").is_some() {
            repaired = true;
        }
    }
    // Inline `/ExtGState` subdictionary directly inside a `/Resources` dict.
    if let Some(Object::Dict(ext_gs)) = dict.get("ExtGState").cloned() {
        let mut new_ext_gs = Dict::clone(&ext_gs);
        let mut changed = false;
        let keys: Vec<Name> = new_ext_gs.iter().map(|(k, _)| k.clone()).collect();
        for key in keys {
            if let Some(Object::Dict(inline_gs)) = new_ext_gs.get_bytes(key.as_bytes()).cloned() {
                let mut cleaned = Dict::clone(&inline_gs);
                let (r, o, g) = scrub_transfer_in_gs(snap, &mut cleaned, target);
                if r > 0 || o > 0 || g {
                    new_ext_gs.insert(key, Object::from(cleaned));
                    removed += r;
                    opm_fixed += o;
                    repaired |= g;
                    changed = true;
                }
            }
        }
        if changed {
            dict.set("ExtGState", new_ext_gs);
        }
    }
    // Inline `/Resources` inside a Page, Form XObject, Pattern, or Type 3 font.
    if let Some(Object::Dict(res)) = dict.get("Resources").cloned() {
        let mut new_res = Dict::clone(&res);
        let (r, o, g) = scrub_transfer_in_container(snap, &mut new_res, target);
        if r > 0 || o > 0 || g {
            dict.set("Resources", new_res);
            removed += r;
            opm_fixed += o;
            repaired |= g;
        }
    }
    (removed, opm_fixed, repaired)
}

const VALID_BLEND_MODES: [&[u8]; 17] = [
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

fn scrub_transfer_in_gs(
    snap: &File,
    gs: &mut Dict,
    target: ExtendedPdfAProfile,
) -> (usize, usize, bool) {
    let mut removed = 0usize;
    let mut opm_fixed = 0usize;
    let mut repaired = false;
    if gs.remove("TR").is_some() {
        removed += 1;
    }
    if let Some(tr2) = gs.get("TR2") {
        let resolved = snap.resolve(tr2);
        if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Default") {
            gs.remove("TR2");
            removed += 1;
        }
    }
    if gs
        .get("OPM")
        .is_some_and(|v| snap.resolve(v).as_int() == Some(1))
    {
        gs.set("OPM", 0);
        opm_fixed += 1;
    }
    if let Some(bm_raw) = gs.get("BM") {
        let resolved = snap.resolve(bm_raw);
        let bm_ok = match &resolved {
            Object::Null => true,
            Object::Name(n) => {
                if target.part() == 1 {
                    matches!(n.as_bytes(), b"Normal" | b"Compatible")
                } else {
                    VALID_BLEND_MODES.contains(&n.as_bytes())
                }
            }
            _ => false,
        };
        if !bm_ok {
            // Normalize invalid or array `/BM` values to the first valid blend mode or `/Normal`.
            let fallback = if target.part() == 1 {
                Name::new("Normal")
            } else {
                match &resolved {
                    Object::Array(items) => items
                        .iter()
                        .find_map(|it| {
                            snap.resolve(it)
                                .as_name()
                                .filter(|n| VALID_BLEND_MODES.contains(&n.as_bytes()))
                                .cloned()
                        })
                        .unwrap_or_else(|| Name::new("Normal")),
                    _ => Name::new("Normal"),
                }
            };
            gs.set("BM", Object::Name(fallback));
            repaired = true;
        }
    }
    if let Some(ri) = gs.get("RI") {
        let resolved = snap.resolve(ri);
        let ri_ok = resolved.is_null()
            || resolved
                .as_name()
                .is_some_and(|n| is_valid_rendering_intent(n.as_bytes()));
        if !ri_ok {
            gs.set("RI", Object::name("RelativeColorimetric"));
            repaired = true;
        }
    }
    if let Some(Object::Dict(sm)) = gs.get("SMask").cloned()
        && let Some(tr) = sm.get("TR")
    {
        let resolved = snap.resolve(tr);
        if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Identity") {
            let mut new_sm = Dict::clone(&sm);
            new_sm.set("TR", Object::name("Identity"));
            gs.set("SMask", new_sm);
            repaired = true;
        }
    }
    if let Some(Object::Dict(ht)) = gs.get("HT").cloned() {
        let bad_type = snap
            .get(&ht, "HalftoneType")
            .as_int()
            .is_some_and(|t| !matches!(t, 1 | 5));
        if bad_type {
            gs.remove("HT");
            repaired = true;
        } else {
            let mut new_ht = Dict::clone(&ht);
            let mut ht_changed = false;
            if let Some(tf) = new_ht.get("TransferFunction")
                && snap.resolve(tf).as_name().is_none_or(|n| *n != "Default")
            {
                new_ht.remove("TransferFunction");
                removed += 1;
                ht_changed = true;
            }
            if new_ht.remove("HalftoneName").is_some() {
                repaired = true;
                ht_changed = true;
            }
            if ht_changed {
                gs.set("HT", new_ht);
            }
        }
    }
    (removed, opm_fixed, repaired)
}

fn resolve_field_ft_for_pdfa(file: &File, dict: &Dict) -> Option<String> {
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

/// Repairs annotation `/F` flags and synthesizes missing `/AP` appearance streams for PDF/A.
fn repair_annotations_for_pdfa(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let forbidden_mask: i64 = if target.part() == 1 {
        1 | 2 | 32
    } else {
        1 | 2 | 32 | 256
    };
    let mut flags_fixed = 0usize;
    let mut appearances_added = 0usize;
    let mut seen_annot_ids: HashSet<u32> = HashSet::new();

    for page_idx in 0..snap.page_count() {
        let Ok(page) = snap.page(page_idx) else {
            continue;
        };
        let Some(page_id) = page.id() else {
            continue;
        };
        let Some(annots_entry) = page.dict().get("Annots").cloned() else {
            continue;
        };
        let annots_ref = annots_entry.as_reference();
        let Object::Array(annots) = snap.resolve(&annots_entry) else {
            continue;
        };

        let mut updated_annots = Vec::clone(&annots);
        let mut array_changed = false;

        for item in &mut updated_annots {
            let annot_ref = item.as_reference();
            if let Some(aid) = annot_ref
                && !seen_annot_ids.insert(aid.number)
            {
                continue;
            }
            let resolved = snap.resolve(item);
            let Object::Dict(orig_dict) = resolved else {
                continue;
            };
            let mut adict = Dict::clone(&orig_dict);
            let mut modified = false;

            let subtype = snap
                .get(&adict, "Subtype")
                .as_name()
                .map(|n| n.to_text().into_owned())
                .unwrap_or_default();
            let is_popup = subtype == "Popup";

            // 1. Repair /F flags.
            let old_flags = snap.get(&adict, "F").as_int();
            if is_popup {
                if let Some(f) = old_flags {
                    let cleaned = f & !forbidden_mask;
                    if cleaned != f {
                        adict.set("F", cleaned);
                        modified = true;
                        flags_fixed += 1;
                    }
                } else if target.part() == 1 {
                    adict.set("F", 0);
                    modified = true;
                    flags_fixed += 1;
                }
            } else {
                let desired = (old_flags.unwrap_or(0) & !forbidden_mask) | 4;
                if old_flags != Some(desired) {
                    adict.set("F", desired);
                    modified = true;
                    flags_fixed += 1;
                }
            }

            // 2. Repair /AP appearance dictionary.
            let (rect_w, rect_h) = annot_rect_size(&snap, &adict);
            let zero_area = rect_w <= 1e-6 || rect_h <= 1e-6;
            let ap_entry = adict.get("AP").cloned();
            let ap_ref = ap_entry.as_ref().and_then(Object::as_reference);
            let mut ap_dict = ap_entry.as_ref().and_then(|o| match snap.resolve(o) {
                Object::Dict(d) => Some(Dict::clone(&d)),
                _ => None,
            });
            let mut ap_changed = false;

            // Strip forbidden /R (rollover) and /D (down) appearance states in ALL PDF/A parts
            // (ISO 19005-1 6.5.3, ISO 19005-2/3/4 6.3.3 require /AP to contain only /N).
            if let Some(ap) = ap_dict.as_mut() {
                if ap.remove("R").is_some() {
                    ap_changed = true;
                }
                if ap.remove("D").is_some() {
                    ap_changed = true;
                }
            }

            // ISO 19005-2/3/4, 6.3.3: for non-Btn annotations, /AP /N must be an appearance
            // stream directly rather than a state subdictionary.
            let is_btn_widget = subtype == "Widget"
                && resolve_field_ft_for_pdfa(&snap, &adict).as_deref() == Some("Btn");
            if target.part() >= 2
                && !is_btn_widget
                && !is_popup
                && !zero_area
                && let Some(ap) = ap_dict.as_mut()
                && let Object::Dict(n_subdict) = snap.get(ap, "N")
            {
                let as_key = snap
                    .get(&adict, "AS")
                    .as_name()
                    .map(|n| n.to_text().into_owned());
                let promoted = as_key
                    .as_deref()
                    .and_then(|k| n_subdict.get(k))
                    .filter(|v| matches!(snap.resolve(v), Object::Stream(_)))
                    .cloned()
                    .or_else(|| {
                        n_subdict.iter().find_map(|(_, v)| {
                            matches!(snap.resolve(v), Object::Stream(_)).then(|| v.clone())
                        })
                    });
                match promoted {
                    Some(stream_obj) => {
                        ap.set("N", stream_obj);
                        ap_changed = true;
                        if adict.remove("AS").is_some() {
                            modified = true;
                        }
                        appearances_added += 1;
                    }
                    None => {
                        ap.remove("N");
                        ap_changed = true;
                    }
                }
            }

            let needs_normal = !is_popup && subtype != "Link" && !zero_area;
            let missing_normal = ap_dict.as_ref().is_none_or(|ap| !ap.contains_key("N"));
            if needs_normal && missing_normal {
                let mut form_dict = Dict::new();
                form_dict.set("Type", Object::name("XObject"));
                form_dict.set("Subtype", Object::name("Form"));
                form_dict.set("FormType", 1);
                form_dict.set(
                    "BBox",
                    vec![
                        Object::Int(0),
                        Object::Int(0),
                        read::number(rect_w.max(1.0)),
                        read::number(rect_h.max(1.0)),
                    ],
                );
                form_dict.set("Resources", Dict::new());
                let form_ref = edit.add(Stream::new(form_dict, Vec::new()));
                let ap = ap_dict.get_or_insert_with(Dict::new);
                ap.set("N", form_ref);
                ap_changed = true;
                appearances_added += 1;
            }

            // Ensure /AS matches a key when /AP /N is a state subdictionary.
            if let Some(ap) = ap_dict.as_ref()
                && let Object::Dict(n_subdict) = snap.get(ap, "N")
                && !zero_area
                && !is_popup
            {
                let has_valid_as = snap
                    .get(&adict, "AS")
                    .as_name()
                    .is_some_and(|n| n_subdict.contains_key(&n.to_text()));
                if !has_valid_as {
                    let chosen = if n_subdict.contains_key("Off") {
                        Some(Name::new("Off"))
                    } else {
                        n_subdict.iter().next().map(|(k, _)| k.clone())
                    };
                    if let Some(state_name) = chosen {
                        adict.set("AS", Object::Name(state_name));
                        modified = true;
                        appearances_added += 1;
                    }
                }
            }

            if ap_changed && let Some(ap) = ap_dict {
                match ap_ref {
                    Some(id) => edit.set(id, ap),
                    None => {
                        adict.set("AP", ap);
                        modified = true;
                    }
                }
            }

            if modified {
                match annot_ref {
                    Some(aid) => edit.set(aid, adict),
                    None => {
                        *item = Object::from(adict);
                        array_changed = true;
                    }
                }
            }
        }

        if array_changed {
            match annots_ref {
                Some(aref) => edit.set(aref, updated_annots),
                None => {
                    let _ = edit.update_dict(page_id, |d| {
                        d.set("Annots", updated_annots);
                    });
                }
            }
        }
    }

    if flags_fixed > 0 || appearances_added > 0 {
        actions_taken.push(ConversionAction::RepairedAnnotations {
            flags_fixed,
            appearances_added,
        });
    }
}

fn annot_rect_size(file: &File, annot: &Dict) -> (f32, f32) {
    let Object::Array(rect) = file.get(annot, "Rect") else {
        return (10.0, 10.0);
    };
    let vals: Vec<f32> = rect
        .iter()
        .take(4)
        .filter_map(|v| file.resolve(v).as_f64().map(|n| n as f32))
        .collect();
    if vals.len() < 4 {
        return (10.0, 10.0);
    }
    ((vals[2] - vals[0]).abs(), (vals[3] - vals[1]).abs())
}

fn is_subset_font_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(u8::is_ascii_uppercase)
}

/// Repairs `/CIDSet` streams on `CIDFont` descriptors: removes optional `/CIDSet` for PDF/A-2/3/4
/// (ISO 19005-2 6.2.11.4.2), or builds/rebuilds a complete `/CIDSet` bitset from the embedded font
/// program for PDF/A-1 subsets and descriptors carrying `/CIDSet` (ISO 19005-1 6.3.5).
fn repair_cid_sets(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let mut repaired = 0usize;
    let mut seen_fds: HashSet<u32> = HashSet::new();

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Dict(font_dict) = snap.object(id) else {
            continue;
        };
        if !font_dict.is_type("Font") {
            continue;
        }
        let subtype_obj = snap.get(&font_dict, "Subtype");
        let Some(subtype) = subtype_obj
            .as_name()
            .filter(|n| matches!(n.as_bytes(), b"CIDFontType0" | b"CIDFontType2"))
        else {
            continue;
        };
        let Some(fd_entry) = font_dict.get("FontDescriptor").cloned() else {
            continue;
        };
        let fd_ref = fd_entry.as_reference();
        if let Some(fid) = fd_ref
            && !seen_fds.insert(fid.number)
        {
            continue;
        }
        let Object::Dict(fd_orig) = snap.resolve(&fd_entry) else {
            continue;
        };
        let base_font = snap
            .get(&font_dict, "BaseFont")
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();
        let is_subset = is_subset_font_name(&base_font);
        let has_cidset = fd_orig.contains_key("CIDSet");

        if target.part() >= 2 {
            if !has_cidset {
                continue;
            }
        } else if !has_cidset && !is_subset {
            continue;
        }

        let mut fd = Dict::clone(&fd_orig);
        if target.part() >= 2 {
            fd.remove("CIDSet");
        } else if let Some(cidset_bytes) =
            build_complete_cidset_bytes(&snap, &font_dict, subtype.as_bytes(), &fd)
        {
            let mut cs_dict = Dict::new();
            cs_dict.set("Filter", Object::name("FlateDecode"));
            let cs_ref = edit.add(Stream::new(
                cs_dict,
                encode_flate(&cidset_bytes, FLATE_LEVEL),
            ));
            fd.set("CIDSet", cs_ref);
        } else if has_cidset {
            fd.remove("CIDSet");
        } else {
            continue;
        }

        match fd_ref {
            Some(fid) => edit.set(fid, fd),
            None => {
                let mut updated_font = Dict::clone(&font_dict);
                updated_font.set("FontDescriptor", fd);
                edit.set(id, updated_font);
            }
        }
        repaired += 1;
    }

    if repaired > 0 {
        actions_taken.push(ConversionAction::RepairedCidSet { count: repaired });
    }
}

fn build_complete_cidset_bytes(
    file: &File,
    font_dict: &Dict,
    subtype: &[u8],
    fd: &Dict,
) -> Option<Vec<u8>> {
    let font_stream = match file.get(fd, "FontFile2") {
        Object::Stream(s) => Some(s),
        _ => match file.get(fd, "FontFile3") {
            Object::Stream(s) => Some(s),
            _ => None,
        },
    }?;
    let font_bytes = file.stream_bytes(&font_stream).data;
    let font = Font::from_bytes(Arc::from(font_bytes), 0).ok()?;
    let glyph_count = font.glyph_count() as usize;
    if glyph_count == 0 {
        return None;
    }

    let mut present_cids: Vec<usize> = vec![0];
    match file.get(font_dict, "CIDToGIDMap") {
        Object::Stream(map_stream) => {
            let map_bytes = file.stream_bytes(&map_stream).data;
            for (cid, &pair) in map_bytes.as_chunks::<2>().0.iter().enumerate() {
                let gid = usize::from(u16::from_be_bytes(pair));
                if gid > 0 && gid < glyph_count {
                    present_cids.push(cid);
                }
            }
        }
        _ if subtype == b"CIDFontType0" => {
            for cid in 1..=u16::MAX {
                if font.glyph_for_cid(cid).is_some() {
                    present_cids.push(usize::from(cid));
                }
            }
        }
        _ => {
            present_cids.extend(1..glyph_count.min(65_536));
        }
    }
    let max_cid = present_cids.iter().copied().max().unwrap_or(0);
    let mut bits = vec![0_u8; (max_cid / 8) + 1];
    for cid in present_cids {
        bits[cid / 8] |= 0x80_u8 >> (cid % 8);
    }
    Some(bits)
}

/// Repairs `/CharSet` entries on `Type1`/`MMType1` font descriptors: removes optional `/CharSet`
/// for PDF/A-2/3/4 (ISO 19005-2 6.2.11.4.2), or builds a complete `/CharSet` listing every glyph
/// in the embedded Type 1 / CFF program for PDF/A-1 subsets (ISO 19005-1 6.3.5).
fn repair_char_sets(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let mut repaired = 0usize;
    let mut seen_fds: HashSet<u32> = HashSet::new();

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Dict(font_dict) = snap.object(id) else {
            continue;
        };
        if !font_dict.is_type("Font") {
            continue;
        }
        let is_t1 = snap
            .get(&font_dict, "Subtype")
            .as_name()
            .is_some_and(|n| matches!(n.as_bytes(), b"Type1" | b"MMType1"));
        if !is_t1 {
            continue;
        }
        let Some(fd_entry) = font_dict.get("FontDescriptor").cloned() else {
            continue;
        };
        let fd_ref = fd_entry.as_reference();
        if let Some(fid) = fd_ref
            && !seen_fds.insert(fid.number)
        {
            continue;
        }
        let Object::Dict(fd_orig) = snap.resolve(&fd_entry) else {
            continue;
        };
        let base_font = snap
            .get(&font_dict, "BaseFont")
            .as_name()
            .map(|n| n.to_text().into_owned())
            .unwrap_or_default();
        let is_subset = is_subset_font_name(&base_font);
        let has_charset = fd_orig.contains_key("CharSet");

        let mut fd = Dict::clone(&fd_orig);
        if target.part() >= 2 {
            if !has_charset {
                continue;
            }
            fd.remove("CharSet");
        } else if is_subset {
            let Some(charset) = build_complete_charset_string(&snap, &fd) else {
                continue;
            };
            fd.set("CharSet", PdfString::new(charset.as_bytes()));
        } else if has_charset {
            fd.remove("CharSet");
        } else {
            continue;
        }

        match fd_ref {
            Some(fid) => edit.set(fid, fd),
            None => {
                let mut updated_font = Dict::clone(&font_dict);
                updated_font.set("FontDescriptor", fd);
                edit.set(id, updated_font);
            }
        }
        repaired += 1;
    }

    if repaired > 0 {
        actions_taken.push(ConversionAction::RepairedCharSet { count: repaired });
    }
}

fn build_complete_charset_string(file: &File, fd: &Dict) -> Option<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    if let Object::Stream(t1_stream) = file.get(fd, "FontFile") {
        let bytes = file.stream_bytes(&t1_stream).data;
        let t1 = Type1Font::parse(&bytes).ok()?;
        for gid in 0..t1.glyph_count().min(8_192) {
            if let Some(name) = t1.glyph_name(gid)
                && name != ".notdef"
            {
                names.insert(name.to_owned());
            }
        }
    } else if let Object::Stream(cff_stream) = file.get(fd, "FontFile3") {
        let bytes = file.stream_bytes(&cff_stream).data;
        let font = Font::from_bytes(Arc::from(bytes), 0).ok()?;
        for gid in 0..font.glyph_count().min(8_192) {
            if let Some(name) = font.glyph_name(GlyphId(gid))
                && name != ".notdef"
            {
                names.insert(name);
            }
        }
    } else {
        return None;
    }
    let mut out = String::new();
    for name in names {
        out.push('/');
        out.push_str(&name);
    }
    Some(out)
}

/// Sanitizes `/ToUnicode` `CMap` streams by replacing forbidden `U+0000`, `U+FEFF`, and `U+FFFE`
/// destinations in `bfchar` and `bfrange` sections with `U+FFFD` (ISO 19005-2, 6.2.11.6 / 6.2.11.7.2).
fn repair_tounicode_cmaps(edit: &mut Edit, actions_taken: &mut Vec<ConversionAction>) {
    let snap = edit.file().clone();
    let mut cmap_ids: HashSet<ObjRef> = HashSet::new();
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let obj = snap.object(id);
        let dict_ref = match &obj {
            Object::Dict(d) => Some(d.as_ref()),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        };
        if let Some(d) = dict_ref
            && let Some(tu_ref) = d.get("ToUnicode").and_then(Object::as_reference)
        {
            cmap_ids.insert(tu_ref);
        }
    }

    let mut sanitized = 0usize;
    for id in cmap_ids {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        let bytes = snap.stream_bytes(&stream).data;
        let Some(rebuilt) = sanitize_tounicode_cmap_bytes(&bytes) else {
            continue;
        };
        let mut updated_dict = stream.dict.clone();
        updated_dict.remove("DecodeParms");
        updated_dict.remove("Length");
        updated_dict.set("Filter", Object::name("FlateDecode"));
        edit.set(
            id,
            Stream::new(updated_dict, encode_flate(&rebuilt, FLATE_LEVEL)),
        );
        sanitized += 1;
    }

    if sanitized > 0 {
        actions_taken.push(ConversionAction::SanitizedToUnicodeCmaps { count: sanitized });
    }
}

#[derive(Debug, Clone)]
enum CmapTok {
    Hex(Vec<u8>),
    LBracket,
    RBracket,
    Word(String),
}

fn tokenize_cmap_with_spans(src: &str) -> Vec<(usize, usize, CmapTok)> {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                i += 1;
            }
            continue;
        }
        if b == b'<' && bytes.get(i + 1) != Some(&b'<') {
            let start = i;
            i += 1;
            let mut hex_digits: Vec<u8> = Vec::new();
            while i < bytes.len() && bytes[i] != b'>' {
                if bytes[i].is_ascii_hexdigit() {
                    hex_digits.push(bytes[i]);
                }
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'>' {
                i += 1;
            }
            if !hex_digits.len().is_multiple_of(2) {
                hex_digits.push(b'0');
            }
            let mut decoded = Vec::with_capacity(hex_digits.len() / 2);
            for &[hi_b, lo_b] in hex_digits.as_chunks::<2>().0 {
                let hi = hex_nibble(hi_b);
                let lo = hex_nibble(lo_b);
                decoded.push((hi << 4) | lo);
            }
            tokens.push((start, i, CmapTok::Hex(decoded)));
            continue;
        }
        if b == b'[' {
            tokens.push((i, i + 1, CmapTok::LBracket));
            i += 1;
            continue;
        }
        if b == b']' {
            tokens.push((i, i + 1, CmapTok::RBracket));
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'<' | b'>' | b'[' | b']' | b'%')
        {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        tokens.push((start, i, CmapTok::Word(src[start..i].to_owned())));
    }
    tokens
}

const fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn format_cmap_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2 + 2);
    s.push('<');
    for &b in bytes {
        let _ = write!(s, "{b:02X}");
    }
    s.push('>');
    s
}

fn code_to_fixed_bytes(code: u32, width: usize) -> Vec<u8> {
    let width = width.clamp(1, 4);
    let be = code.to_be_bytes();
    be[4 - width..].to_vec()
}

fn bytes_to_u32_be(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .take(4)
        .fold(0_u32, |acc, &b| (acc << 8) | u32::from(b))
}

fn is_forbidden_tounicode_unit(u: u16) -> bool {
    matches!(u, 0x0000 | 0xFEFF | 0xFFFE)
}

fn sanitize_utf16_dst_bytes(bytes: &[u8]) -> (Vec<u8>, bool) {
    if bytes.is_empty() {
        return (vec![0xFF, 0xFD], true);
    }
    if bytes.len() == 1 {
        return if bytes[0] == 0x00 {
            (vec![0xFF, 0xFD], true)
        } else {
            (bytes.to_vec(), false)
        };
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut changed = false;
    let (chunks, rem) = bytes.as_chunks::<2>();
    for &[hi, lo] in chunks {
        let unit = u16::from_be_bytes([hi, lo]);
        if is_forbidden_tounicode_unit(unit) {
            out.extend_from_slice(&[0xFF, 0xFD]);
            changed = true;
        } else {
            out.push(hi);
            out.push(lo);
        }
    }
    if !rem.is_empty() {
        out.extend_from_slice(rem);
    }
    (out, changed)
}

fn sanitize_tounicode_cmap_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    let Ok(src) = std::str::from_utf8(bytes) else {
        return None;
    };
    let tokens = tokenize_cmap_with_spans(src);
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();

    let mut idx = 0usize;
    while idx < tokens.len() {
        let CmapTok::Word(word) = &tokens[idx].2 else {
            idx += 1;
            continue;
        };
        if word == "beginbfchar" {
            let block_start = if idx > 0
                && matches!(&tokens[idx - 1].2, CmapTok::Word(w) if w.bytes().all(|b| b.is_ascii_digit()))
            {
                tokens[idx - 1].0
            } else {
                tokens[idx].0
            };
            let mut j = idx + 1;
            let mut entries: Vec<String> = Vec::new();
            let mut block_changed = false;
            let mut block_end = None;
            while j < tokens.len() {
                if matches!(&tokens[j].2, CmapTok::Word(w) if w == "endbfchar") {
                    block_end = Some(tokens[j].1);
                    j += 1;
                    break;
                }
                if j + 1 < tokens.len()
                    && let (CmapTok::Hex(src_b), CmapTok::Hex(dst_b)) =
                        (&tokens[j].2, &tokens[j + 1].2)
                {
                    let (clean_dst, changed) = sanitize_utf16_dst_bytes(dst_b);
                    block_changed |= changed;
                    entries.push(format!(
                        "{} {}",
                        format_cmap_hex(src_b),
                        format_cmap_hex(&clean_dst)
                    ));
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if block_changed && let Some(end_pos) = block_end {
                let mut rebuilt = String::new();
                for chunk in entries.chunks(100) {
                    let _ = writeln!(rebuilt, "{} beginbfchar", chunk.len());
                    for line in chunk {
                        rebuilt.push_str(line);
                        rebuilt.push('\n');
                    }
                    rebuilt.push_str("endbfchar\n");
                }
                replacements.push((block_start, end_pos, rebuilt));
            }
            idx = j;
            continue;
        }
        if word == "beginbfrange" {
            let block_start = if idx > 0
                && matches!(&tokens[idx - 1].2, CmapTok::Word(w) if w.bytes().all(|b| b.is_ascii_digit()))
            {
                tokens[idx - 1].0
            } else {
                tokens[idx].0
            };
            let mut j = idx + 1;
            let mut entries: Vec<String> = Vec::new();
            let mut block_changed = false;
            let mut block_end = None;
            while j < tokens.len() {
                if matches!(&tokens[j].2, CmapTok::Word(w) if w == "endbfrange") {
                    block_end = Some(tokens[j].1);
                    j += 1;
                    break;
                }
                if j + 2 < tokens.len()
                    && let (CmapTok::Hex(s_b), CmapTok::Hex(e_b)) = (&tokens[j].2, &tokens[j + 1].2)
                {
                    match &tokens[j + 2].2 {
                        CmapTok::Hex(dst_b) => {
                            let width = s_b.len().max(1);
                            let s_code = bytes_to_u32_be(s_b);
                            let e_code = bytes_to_u32_be(e_b);
                            if e_code < s_code || dst_b.is_empty() {
                                let (clean_dst, changed) = sanitize_utf16_dst_bytes(dst_b);
                                block_changed |= changed;
                                entries.push(format!(
                                    "{} {} {}",
                                    format_cmap_hex(s_b),
                                    format_cmap_hex(e_b),
                                    format_cmap_hex(&clean_dst)
                                ));
                            } else if dst_b.len() == 1 {
                                let span = e_code - s_code;
                                let base = u32::from(dst_b[0]);
                                if base == 0 {
                                    block_changed = true;
                                    entries.push(format!(
                                        "{} {} <FFFD>",
                                        format_cmap_hex(&code_to_fixed_bytes(s_code, width)),
                                        format_cmap_hex(&code_to_fixed_bytes(s_code, width)),
                                    ));
                                    if span > 0 {
                                        entries.push(format!(
                                            "{} {} <0001>",
                                            format_cmap_hex(&code_to_fixed_bytes(
                                                s_code + 1,
                                                width
                                            )),
                                            format_cmap_hex(e_b),
                                        ));
                                    }
                                } else {
                                    entries.push(format!(
                                        "{} {} {}",
                                        format_cmap_hex(s_b),
                                        format_cmap_hex(e_b),
                                        format_cmap_hex(dst_b)
                                    ));
                                }
                            } else {
                                let span = e_code - s_code;
                                let prefix_len = dst_b.len() - 2;
                                let (clean_prefix, prefix_changed) = if prefix_len > 0 {
                                    sanitize_utf16_dst_bytes(&dst_b[..prefix_len])
                                } else {
                                    (Vec::new(), false)
                                };
                                let last_unit =
                                    u16::from_be_bytes([dst_b[prefix_len], dst_b[prefix_len + 1]]);
                                let base = u32::from(last_unit);
                                let mut bad_offs: Vec<u32> = Vec::new();
                                for forbidden in [0x0000_u32, 0xFEFF_u32, 0xFFFE_u32] {
                                    if forbidden >= base && forbidden - base <= span {
                                        bad_offs.push(forbidden - base);
                                    }
                                }
                                bad_offs.sort_unstable();
                                if !prefix_changed && bad_offs.is_empty() {
                                    entries.push(format!(
                                        "{} {} {}",
                                        format_cmap_hex(s_b),
                                        format_cmap_hex(e_b),
                                        format_cmap_hex(dst_b)
                                    ));
                                } else {
                                    block_changed = true;
                                    let make_dst = |unit: u16| {
                                        let mut buf = clean_prefix.clone();
                                        buf.extend_from_slice(&unit.to_be_bytes());
                                        format_cmap_hex(&buf)
                                    };
                                    let mut cursor = 0_u32;
                                    for bad in bad_offs {
                                        if cursor < bad {
                                            let seg_start = s_code + cursor;
                                            let seg_end = s_code + bad - 1;
                                            let seg_unit = (base + cursor) as u16;
                                            entries.push(format!(
                                                "{} {} {}",
                                                format_cmap_hex(&code_to_fixed_bytes(
                                                    seg_start, width
                                                )),
                                                format_cmap_hex(&code_to_fixed_bytes(
                                                    seg_end, width
                                                )),
                                                make_dst(seg_unit)
                                            ));
                                        }
                                        let bad_code = s_code + bad;
                                        entries.push(format!(
                                            "{} {} {}",
                                            format_cmap_hex(&code_to_fixed_bytes(bad_code, width)),
                                            format_cmap_hex(&code_to_fixed_bytes(bad_code, width)),
                                            make_dst(0xFFFD)
                                        ));
                                        cursor = bad + 1;
                                    }
                                    if cursor <= span {
                                        let seg_start = s_code + cursor;
                                        let seg_end = s_code + span;
                                        let seg_unit = (base + cursor) as u16;
                                        entries.push(format!(
                                            "{} {} {}",
                                            format_cmap_hex(&code_to_fixed_bytes(seg_start, width)),
                                            format_cmap_hex(&code_to_fixed_bytes(seg_end, width)),
                                            make_dst(seg_unit)
                                        ));
                                    }
                                }
                            }
                            j += 3;
                        }
                        CmapTok::LBracket => {
                            let mut k = j + 3;
                            let mut arr_items: Vec<String> = Vec::new();
                            while k < tokens.len() && !matches!(tokens[k].2, CmapTok::RBracket) {
                                if let CmapTok::Hex(dst_b) = &tokens[k].2 {
                                    let (clean_dst, changed) = sanitize_utf16_dst_bytes(dst_b);
                                    block_changed |= changed;
                                    arr_items.push(format_cmap_hex(&clean_dst));
                                }
                                k += 1;
                            }
                            if k < tokens.len() {
                                k += 1;
                            }
                            entries.push(format!(
                                "{} {} [{}]",
                                format_cmap_hex(s_b),
                                format_cmap_hex(e_b),
                                arr_items.join(" ")
                            ));
                            j = k;
                        }
                        _ => {
                            j += 1;
                        }
                    }
                } else {
                    j += 1;
                }
            }
            if block_changed && let Some(end_pos) = block_end {
                let mut rebuilt = String::new();
                for chunk in entries.chunks(100) {
                    let _ = writeln!(rebuilt, "{} beginbfrange", chunk.len());
                    for line in chunk {
                        rebuilt.push_str(line);
                        rebuilt.push('\n');
                    }
                    rebuilt.push_str("endbfrange\n");
                }
                replacements.push((block_start, end_pos, rebuilt));
            }
            idx = j;
            continue;
        }
        idx += 1;
    }

    if replacements.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(src.len() + 64);
    let mut pos = 0usize;
    for (start, end, repl) in replacements {
        if start >= pos && end <= src.len() {
            out.push_str(&src[pos..start]);
            out.push_str(&repl);
            pos = end;
        }
    }
    out.push_str(&src[pos..]);
    Some(out.into_bytes())
}

fn object_has_javascript(file: &File, obj: &Object, depth: usize) -> bool {
    if depth >= 64 {
        return false;
    }
    match obj {
        Object::Dict(dict) => {
            if file
                .get(dict, "S")
                .as_name()
                .is_some_and(|n| *n == "JavaScript")
                || dict.contains_key("JS")
            {
                return true;
            }
            dict.iter()
                .any(|(_, v)| object_has_javascript(file, v, depth + 1))
        }
        Object::Array(arr) => arr
            .iter()
            .any(|item| object_has_javascript(file, item, depth + 1)),
        _ => false,
    }
}

fn document_has_javascript(file: &File) -> bool {
    let root = file.root();
    if let Some(names) = file.get(&root, "Names").as_dict()
        && !read_name_tree(file, &file.get(names, "JavaScript")).is_empty()
    {
        return true;
    }
    for id in file.object_ids().into_iter().take(MAX_WALK) {
        let obj = file.object(id);
        let target = match &obj {
            Object::Stream(s) => Object::Dict(Arc::new(s.dict.clone())),
            other => other.clone(),
        };
        if object_has_javascript(file, &target, 0) {
            return true;
        }
    }
    false
}

fn sync_text_field(
    info_key: &str,
    xmp_label: &str,
    info_val: Option<String>,
    xmp_slot: &mut Option<String>,
    new_info: &mut Dict,
    fixes: &mut Vec<String>,
) {
    let xmp_trimmed = xmp_slot
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    match (info_val, xmp_trimmed) {
        (Some(iv), Some(xv)) if iv != xv => {
            *xmp_slot = Some(iv);
            fixes.push(format!(
                "synchronized XMP {xmp_label} to match /Info /{info_key}"
            ));
        }
        (Some(iv), None) => {
            *xmp_slot = Some(iv);
            fixes.push(format!("populated XMP {xmp_label} from /Info /{info_key}"));
        }
        (None, Some(xv)) => {
            new_info.set(info_key, PdfString::from_text(&xv));
            fixes.push(format!("populated /Info /{info_key} from XMP {xmp_label}"));
        }
        _ => {}
    }
}

fn sync_date_field(
    info_key: &str,
    xmp_label: &str,
    info_raw: Option<String>,
    xmp_slot: &mut Option<String>,
    new_info: &mut Dict,
    fixes: &mut Vec<String>,
) {
    let info_date = info_raw.as_deref().and_then(parse_lenient_date);
    let xmp_raw = xmp_slot.clone();
    let xmp_date = xmp_raw.as_deref().and_then(parse_lenient_date);

    match (info_date, xmp_date) {
        (Some(id), Some(xd)) => {
            let target = format_iso8601(id);
            if id.to_unix() != xd.to_unix() {
                *xmp_slot = Some(target);
                fixes.push(format!(
                    "synchronized XMP {xmp_label} timestamp to match /Info /{info_key}"
                ));
            } else if xmp_raw.as_deref() != Some(target.as_str()) {
                *xmp_slot = Some(target);
                fixes.push(format!(
                    "normalized malformed XMP {xmp_label} date to ISO 8601"
                ));
            }
        }
        (Some(id), None) => {
            *xmp_slot = Some(format_iso8601(id));
            fixes.push(format!("populated XMP {xmp_label} from /Info /{info_key}"));
        }
        (None, Some(xd)) => {
            let target = format_iso8601(xd);
            new_info.set(info_key, xd.to_pdf_string());
            if xmp_raw.as_deref() != Some(target.as_str()) {
                *xmp_slot = Some(target);
                fixes.push(format!(
                    "normalized malformed XMP {xmp_label} date to ISO 8601"
                ));
            }
            fixes.push(format!("populated /Info /{info_key} from XMP {xmp_label}"));
        }
        (None, None) => {
            if xmp_raw.is_some() {
                *xmp_slot = None;
                fixes.push(format!("removed unparseable XMP {xmp_label} date"));
            }
        }
    }
}

fn parse_lenient_date(raw: &str) -> Option<PdfDate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // ISO-8601 / slash dates (`YYYY-MM-DD...` or `YYYY/MM/DD...`) must not hit `PdfDate::parse`
    // directly because `PdfDate::parse` treats the `D:` prefix as optional and stops at `-`/`/`.
    let looks_delimited_date = matches!(trimmed.as_bytes().get(4), Some(b'-' | b'/'));
    if !looks_delimited_date && let Some(d) = PdfDate::parse(trimmed) {
        return Some(d);
    }
    // Accept ISO-like or slash-separated forms: `YYYY-MM-DD[T| ]HH:MM:SS[Z|+HH:MM]`.
    let normalized = trimmed.replace(['/', ' '], "-");
    let (date_part, time_part) = normalized
        .split_once('T')
        .or_else(|| {
            if normalized.len() > 10 && normalized.as_bytes().get(10) == Some(&b'-') {
                Some((&normalized[..10], &normalized[11..]))
            } else {
                None
            }
        })
        .unwrap_or((normalized.as_str(), ""));
    let zone_pos = time_part
        .find(['Z', 'z', '+', '-'])
        .unwrap_or(time_part.len());
    let (time_core, zone) = time_part.split_at(zone_pos);
    let time_core = time_core.split('.').next().unwrap_or("");
    let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
    let zone_clean = zone.replace(':', "'");
    let pdf_date_str = format!("D:{}{}{zone_clean}", digits(date_part), digits(time_core));
    PdfDate::parse(&pdf_date_str)
}

fn format_iso8601(date: PdfDate) -> String {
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

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<ExtendedPdfAProfile>();
    assert_shared::<ActionPolicy>();
    assert_shared::<PdfAConvertOptions>();
    assert_shared::<ConversionAction>();
    assert_shared::<ConversionBlocker>();
    assert_shared::<ConversionReport>();
    assert_shared::<PolicyRule>();
    assert_shared::<PolicyFinding>();
    assert_shared::<PolicyReport>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protect::testing::{page_file, page_file_with};

    #[test]
    fn converts_rgb_pdf_with_javascript_to_valid_pdfa2b() {
        let file = page_file_with(
            "/OpenAction 5 0 R",
            "",
            "0.2 0.4 0.6 rg 10 10 50 50 re f",
            "5 0 obj << /Type /Action /S /JavaScript /JS (app.alert('hi')) >> endobj\n",
        );
        let mut opts = PdfAConvertOptions::new(ExtendedPdfAProfile::A2b);
        opts.title = Some("Archive Report".to_owned());
        opts.language = Some("en-US".to_owned());

        let (converted, report) = convert_to_pdfa(&file, &opts).expect("converts");
        assert!(
            report.converted,
            "expected valid PDF/A-2b, remaining violations: {:?}",
            report.remaining_violations
        );
        assert!(report.blockers.is_empty());
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::AddedOutputIntent { .. }))
        );
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::StrippedForbiddenAction { .. }))
        );

        let policy = check_policy(
            &converted,
            &[
                PolicyRule::RequirePdfA,
                PolicyRule::ForbidEncryption,
                PolicyRule::ForbidJavaScript,
                PolicyRule::MaxPageCount(5),
                PolicyRule::RequireMetadataField("title".into()),
                PolicyRule::CustomInfoMatch {
                    key: "Title".into(),
                    expected_substring: "Archive".into(),
                },
            ],
        );
        assert!(policy.passed, "policy failed: {:?}", policy.findings);
    }

    #[test]
    fn fix_metadata_sync_repairs_mismatches_and_malformed_xmp_dates() {
        let base = page_file("", "0 g 0 0 10 10 re f", "");
        let mut edit = Edit::new(&base);
        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Canonical Title"));
        info.set("CreationDate", PdfString::new(b"D:20260315102030Z"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));

        let mut bad_xmp = XmpPacket::new();
        bad_xmp.title = Some("Stale Title".to_owned());
        bad_xmp.create_date = Some("2026/03/15 10:20:30Z".to_owned());
        bad_xmp.write_to_edit(&mut edit);
        let broken = edit.commit();

        let (fixed, fixes) = fix_metadata_sync(&broken);
        assert!(!fixes.is_empty());
        let xmp = XmpPacket::from_file(&fixed).expect("XMP parsed");
        assert_eq!(xmp.title.as_deref(), Some("Canonical Title"));
        assert_eq!(xmp.create_date.as_deref(), Some("2026-03-15T10:20:30Z"));
    }

    #[test]
    fn mixed_rgb_cmyk_preserves_pdfx_intent_and_strips_inline_next_js_and_keeps_comma_author() {
        let mut base = page_file_with(
            "",
            "/Annots [<< /Type /Annot /Subtype /Link /Rect [0 0 20 20] /A << /Type /Action /S /URI /URI (https://example.com) /Next << /S /JavaScript /JS (alert(1)) >> >> >>]",
            "1 0 0 rg 0 0 20 20 re f 0 1 1 0 k 30 30 20 20 re f",
            "",
        );
        // Add a pre-existing GTS_PDFX OutputIntent and comma-containing Author.
        let mut edit = Edit::new(&base);
        let cmyk_icc = write_profile(&ProfileSpec {
            version: IccVersion::V2,
            description: "FOGRA39",
            model: ProfileModel::Cmyk,
        });
        let mut icc_d = Dict::new();
        icc_d.set("N", 4);
        icc_d.set("Filter", Object::name("FlateDecode"));
        let icc_ref = edit.add(Stream::new(icc_d, encode_flate(&cmyk_icc, 6)));
        let mut pdfx_oi = Dict::new();
        pdfx_oi.set("Type", Object::name("OutputIntent"));
        pdfx_oi.set("S", Object::name("GTS_PDFX"));
        pdfx_oi.set("OutputConditionIdentifier", PdfString::from_text("FOGRA39"));
        pdfx_oi.set("DestOutputProfile", icc_ref);
        let pdfx_oi_ref = edit.add(pdfx_oi);
        edit.update_root(|r| {
            r.set("OutputIntents", vec![Object::Reference(pdfx_oi_ref)]);
        });
        let mut info = Dict::new();
        info.set("Author", PdfString::from_text("Doe, John"));
        info.set("CreationDate", PdfString::new(b"D:20260315102030Z"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));
        base = edit.commit();

        let (converted, report) =
            convert_to_pdfa(&base, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b))
                .expect("converts mixed rgb+cmyk");
        assert!(
            report.converted,
            "mixed RGB+CMYK should pass via DefaultCMYK, violations: {:?}",
            report.remaining_violations
        );
        // Pre-existing GTS_PDFX OutputIntent must survive alongside GTS_PDFA1.
        let intents_obj = converted.get(&converted.root(), "OutputIntents");
        let intents = intents_obj.as_array().expect("OutputIntents");
        assert_eq!(intents.len(), 2);
        // Inline /Next /JavaScript must be gone.
        assert!(!document_has_javascript(&converted));
        // "Doe, John" must NOT be split on comma.
        let xmp = XmpPacket::from_file(&converted).expect("xmp");
        assert_eq!(xmp.creators, vec!["Doe, John".to_owned()]);
        let (_, fixes) = fix_metadata_sync(&converted);
        assert!(fixes.is_empty(), "expected no author mismatch: {fixes:?}");

        // PDF/A-4 conversion must remove /Info when /PieceInfo is absent.
        let (a4, a4_report) =
            convert_to_pdfa(&base, &PdfAConvertOptions::new(ExtendedPdfAProfile::A4))
                .expect("converts to PDF/A-4");
        assert!(
            a4_report.converted,
            "PDF/A-4 violations: {:?}",
            a4_report.remaining_violations
        );
        assert!(a4.get(a4.trailer(), "Info").is_null());
    }

    #[test]
    fn converts_lzw_interpolate_transfer_annot_cidset_and_undeclared_xmp_cleanly() {
        let base = page_file("", "0 g 0 0 10 10 re f", "");
        let mut edit = Edit::new(&base);
        let page_id = base.page(0).expect("page 0").id().expect("page id");

        // 1. LZW-encoded content stream (valid LZW stream for `0 g 0 0 10 10 re f`).
        // Valid 9-bit MSB-first LZW stream: Clear (256), literal `q` (113), ` ` (32), `Q` (81), EOD (257).
        // 256 = 1_0000_0000, 113 = 0_0111_0001, 32 = 0_0010_0000, 81 = 0_0101_0001, 257 = 1_0000_0001
        // Bits: 10000000 00011100 01000100 00000101 00011000 00001000
        let lzw_bytes = vec![0x80, 0x1C, 0x44, 0x05, 0x18, 0x08];
        let mut lzw_dict = Dict::new();
        lzw_dict.set("Filter", Object::name("LZWDecode"));
        let lzw_ref = edit.add(Stream::new(lzw_dict, lzw_bytes));

        // 2. Image with /Interpolate true.
        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 1);
        img_dict.set("Height", 1);
        img_dict.set("ColorSpace", Object::name("DeviceGray"));
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("Interpolate", true);
        let img_ref = edit.add(Stream::new(img_dict, vec![200]));

        // 3. ExtGState with /TR /Identity and /TR2 /Identity.
        let mut gs = Dict::new();
        gs.set("Type", Object::name("ExtGState"));
        gs.set("TR", Object::name("Identity"));
        gs.set("TR2", Object::name("Identity"));
        let gs_ref = edit.add(gs);

        // 4. Text annotation missing /F and /AP.
        let mut annot = Dict::new();
        annot.set("Type", Object::name("Annot"));
        annot.set("Subtype", Object::name("Text"));
        annot.set(
            "Rect",
            vec![
                Object::Int(10),
                Object::Int(10),
                Object::Int(40),
                Object::Int(40),
            ],
        );
        let annot_ref = edit.add(annot);

        // 5. CIDFont with incomplete /CIDSet.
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
            d.set("Contents", lzw_ref);
            d.set("Resources", res);
            d.set("Annots", vec![Object::Reference(annot_ref)]);
        })
        .expect("updates page");

        // 6. Undeclared custom XMP property.
        let mut xmp = XmpPacket::new();
        xmp.custom.insert(
            (
                "http://example.org/acme/".to_owned(),
                "acme".to_owned(),
                "customProp".to_owned(),
            ),
            "secret".to_owned(),
        );
        xmp.write_to_edit(&mut edit);

        let dirty = edit.commit();
        let (converted, report) =
            convert_to_pdfa(&dirty, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b))
                .expect("converts dirty PDF to PDF/A-2b");
        assert!(
            report.converted,
            "expected clean conversion, remaining violations: {:?}",
            report.remaining_violations
        );
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::ReencodedLzwStream { .. }))
        );
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::DisabledImageInterpolation { count: 1 }))
        );
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::StrippedTransferFunctions { count: 2 }))
        );
        assert!(report.actions_taken.iter().any(|a| matches!(
            a,
            ConversionAction::RepairedAnnotations {
                flags_fixed: 1,
                appearances_added: 1
            }
        )));
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::RepairedCidSet { count: 1 }))
        );
        assert!(report.actions_taken.iter().any(|a| matches!(
            a,
            ConversionAction::StrippedUndeclaredXmpProperties { count: 1 }
        )));

        // Verify the re-encoded LZW stream decodes cleanly back to `q Q`.
        let page0 = converted.page(0).expect("page 0");
        let Object::Stream(content_stm) = converted.get(page0.dict(), "Contents") else {
            panic!("expected stream Contents");
        };
        assert_eq!(converted.stream_bytes(&content_stm).data, b"q Q");
    }

    #[test]
    fn convert_to_pdfa_strips_custom_info_bad_subobject_xmp_need_appearances_and_self_checks() {
        let base = page_file("", "", "");
        let mut edit = Edit::new(&base);

        // Custom /Info key (e.g. LaTeX /PTEX.Fullbanner) that breaks veraPDF Info/XMP sync.
        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Clean Title"));
        info.set("PTEX.Fullbanner", PdfString::from_text("pdfTeX 3.14"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));

        // Broken non-catalog XMP /Metadata stream attached to an Image XObject.
        let mut bad_meta_dict = Dict::new();
        bad_meta_dict.set("Type", Object::name("Metadata"));
        bad_meta_dict.set("Subtype", Object::name("XML"));
        let bad_meta_ref = edit.add(Stream::new(bad_meta_dict, b"<not-valid-xmp/>".to_vec()));

        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 1);
        img_dict.set("Height", 1);
        img_dict.set("ColorSpace", Object::name("DeviceGray"));
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("Metadata", bad_meta_ref);
        let img_ref = edit.add(Stream::new(img_dict, vec![128]));

        // ExtGState with array /BM and non-standard /RI.
        let mut gs = Dict::new();
        gs.set("Type", Object::name("ExtGState"));
        gs.set("BM", vec![Object::name("Multiply"), Object::name("Normal")]);
        gs.set("RI", Object::name("BogusIntent"));
        let gs_ref = edit.add(gs);

        // Forbidden /Hide action on catalog OpenAction + /AcroForm /NeedAppearances true.
        let mut hide_act = Dict::new();
        hide_act.set("Type", Object::name("Action"));
        hide_act.set("S", Object::name("Hide"));
        let hide_ref = edit.add(hide_act);

        let mut acro = Dict::new();
        acro.set("NeedAppearances", true);
        acro.set("Fields", Vec::<Object>::new());

        let mut xobjs = Dict::new();
        xobjs.set("Im1", img_ref);
        let mut gstates = Dict::new();
        gstates.set("GS1", gs_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);
        res.set("ExtGState", gstates);
        let page_id = base.page(0).expect("page 0").id().expect("page id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
        })
        .expect("update page");
        edit.update_root(|root| {
            root.set("OpenAction", hide_ref);
            root.set("AcroForm", acro);
        });

        let dirty = edit.commit();
        let (converted, report) =
            convert_to_pdfa(&dirty, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b))
                .expect("convert succeeds");
        assert!(
            report.converted,
            "expected clean PDF/A-2b conversion after all repairs: {:?}",
            report.remaining_violations
        );
        // Verify custom /Info key was removed and rewritten bytes include binary header comment.
        let out_info = converted
            .get(converted.trailer(), "Info")
            .as_dict()
            .cloned()
            .expect("info dict");
        assert!(!out_info.contains_key("PTEX.Fullbanner"));
        assert!(converted.source().starts_with(b"%PDF-1.7"));

        // Verify honest self-check: an unrepairable undefined PDF operator must report converted=false.
        let bad_op_file = page_file("", "BX 1 2 totally_undefined_op EX", "");
        let (_, bad_report) = convert_to_pdfa(
            &bad_op_file,
            &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b),
        )
        .expect("returns report");
        assert!(
            !bad_report.converted,
            "converter must honestly report converted=false when an unrepairable 6.2.2 fault remains"
        );
        assert!(
            bad_report
                .remaining_violations
                .iter()
                .any(|v| v.clause == "ISO 19005-2, 6.2.2"),
            "expected 6.2.2 violation in report: {:?}",
            bad_report.remaining_violations
        );
    }

    #[test]
    fn convert_to_pdfa_repairs_font_widths_opm1_bad_xmp_and_widget_ap_actions() {
        let fonts_lib = FontLibrary::bundled();
        let helv = fonts_lib
            .standard14_without_system("Helvetica")
            .expect("bundled Helvetica");
        let helv_bytes = helv.to_bytes().expect("embeddable font bytes");
        let gid_a = helv.glyph_for_name("A").expect("glyph A");
        let exact_w = (f64::from(helv.advance(gid_a, WritingMode::Horizontal)) * 1000.0).round();

        let base = page_file("", "0 g 0 0 10 10 re f", "");
        let page_id = base.page(0).expect("page 0").id().expect("page id");
        let mut edit = Edit::new(&base);

        // 1. Embedded simple font with intentionally wrong /Widths (6.2.11.5) and composite Type0
        //    font with intentionally wrong /W (6.2.11.5).
        let mut fstream_d = Dict::new();
        fstream_d.set("Subtype", Object::name("OpenType"));
        fstream_d.set("Filter", Object::name("FlateDecode"));
        let fstream_ref = edit.add(Stream::new(fstream_d, encode_flate(&helv_bytes, 6)));

        let mut fd = Dict::new();
        fd.set("Type", Object::name("FontDescriptor"));
        fd.set("FontName", Object::name("TestHelv"));
        fd.set("Flags", 32);
        fd.set("FontFile3", fstream_ref);
        let fd_ref = edit.add(fd);

        let mut simple_font = Dict::new();
        simple_font.set("Type", Object::name("Font"));
        simple_font.set("Subtype", Object::name("Type1"));
        simple_font.set("BaseFont", Object::name("TestHelv"));
        simple_font.set("Encoding", Object::name("WinAnsiEncoding"));
        simple_font.set("FirstChar", 65);
        simple_font.set("LastChar", 65);
        simple_font.set("Widths", vec![Object::Int(exact_w as i64 + 180)]);
        simple_font.set("FontDescriptor", fd_ref);
        let simple_font_ref = edit.add(simple_font);

        let mut cid_font = Dict::new();
        cid_font.set("Type", Object::name("Font"));
        cid_font.set("Subtype", Object::name("CIDFontType0"));
        cid_font.set("BaseFont", Object::name("TestHelvCID"));
        cid_font.set("DW", 1000);
        cid_font.set(
            "W",
            vec![
                Object::Int(i64::from(gid_a.0)),
                Object::from(vec![Object::Int(exact_w as i64 + 220)]),
            ],
        );
        cid_font.set("FontDescriptor", fd_ref);
        let cid_font_ref = edit.add(cid_font);

        let mut type0 = Dict::new();
        type0.set("Type", Object::name("Font"));
        type0.set("Subtype", Object::name("Type0"));
        type0.set("BaseFont", Object::name("TestHelvCID"));
        type0.set("Encoding", Object::name("Identity-H"));
        type0.set("DescendantFonts", vec![Object::Reference(cid_font_ref)]);
        let type0_ref = edit.add(type0);

        // 2. ExtGState with /OP true /op true /OPM 1 on mixed RGB + CMYK page (6.2.4.2).
        let mut gs = Dict::new();
        gs.set("Type", Object::name("ExtGState"));
        gs.set("OP", true);
        gs.set("op", true);
        gs.set("OPM", 1);
        let gs_ref = edit.add(gs);

        // 3. Non-Btn Widget with /AP /R & /D, /AP /N subdict, /A, /AA (6.3.3 + 6.4.1),
        //    plus Link with forbidden Named /Print and SetOCGState (6.5.1).
        let mut ap_form_d = Dict::new();
        ap_form_d.set("Type", Object::name("XObject"));
        ap_form_d.set("Subtype", Object::name("Form"));
        ap_form_d.set("FormType", 1);
        ap_form_d.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(40),
                Object::Int(20),
            ],
        );
        ap_form_d.set("Resources", Dict::new());
        let ap_stream_ref = edit.add(Stream::new(ap_form_d, Vec::new()));

        let mut n_sub = Dict::new();
        n_sub.set("Normal", ap_stream_ref);
        let mut ap = Dict::new();
        ap.set("N", n_sub);
        ap.set("R", ap_stream_ref);
        ap.set("D", ap_stream_ref);
        let mut go_to = Dict::new();
        go_to.set("S", Object::name("GoTo"));
        let mut widget = Dict::new();
        widget.set("Type", Object::name("Annot"));
        widget.set("Subtype", Object::name("Widget"));
        widget.set("FT", Object::name("Tx"));
        widget.set("F", 4);
        widget.set("AS", Object::name("Normal"));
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

        // 4. Dirty /Info with /Trapped /False and broken XMP with invalid locale (6.6.2.3.1).
        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Repair Test"));
        info.set("Trapped", Object::name("False"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));

        let mut bad_xmp = XmpPacket::new();
        bad_xmp.languages = vec!["en_US".to_owned(), "not valid lang!".to_owned()];
        bad_xmp.write_to_edit(&mut edit);

        let mut fonts_res = Dict::new();
        fonts_res.set("F1", simple_font_ref);
        fonts_res.set("F2", type0_ref);
        let mut gs_res = Dict::new();
        gs_res.set("GS1", gs_ref);
        let mut res = Dict::new();
        res.set("Font", fonts_res);
        res.set("ExtGState", gs_res);

        let gid_be = (gid_a.0 as u16).to_be_bytes();
        let content_bytes = format!(
            "/GS1 gs 1 0 0 rg 0 0 10 10 re f 0 0 0 1 k 20 0 10 10 re f BT /F1 12 Tf (A) Tj /F2 12 Tf <{:02X}{:02X}> Tj ET",
            gid_be[0], gid_be[1]
        );
        let content_ref = edit.add(Stream::new(Dict::new(), content_bytes.into_bytes()));
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
            d.set(
                "Annots",
                vec![Object::Reference(widget_ref), Object::Reference(link_ref)],
            );
        })
        .expect("update page");

        let dirty = edit.commit();
        let (converted, report) =
            convert_to_pdfa(&dirty, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b))
                .expect("convert succeeds");
        assert!(
            report.converted,
            "expected all U-03 faults to be repaired cleanly, remaining violations: {:?}",
            report.remaining_violations
        );
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::RepairedFontWidths { count: 2 })),
            "expected RepairedFontWidths for both simple and CID fonts: {:?}",
            report.actions_taken
        );
        assert!(
            report
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::SanitizedOverprintMode { count: 1 })),
            "expected SanitizedOverprintMode: {:?}",
            report.actions_taken
        );

        // Verify clean regenerated XMP: normalized BCP 47 language, no pdf:Trapped, no /Info /Trapped.
        let out_xmp = XmpPacket::from_file(&converted).expect("clean XMP");
        assert_eq!(out_xmp.languages, vec!["en-US".to_owned()]);
        assert!(out_xmp.trapped.is_none());
        let out_info = converted
            .get(converted.trailer(), "Info")
            .as_dict()
            .cloned()
            .expect("Info dict");
        assert!(!out_info.contains_key("Trapped"));
    }

    #[test]
    fn v12_repairs_charset_cidset_ocg_indirect_extgstate_intents_and_tounicode() {
        // 1. Verify /ToUnicode sanitizer replaces U+0000, U+FEFF, U+FFFE in bfchar & bfrange.
        let dirty_cmap = b"/CIDInit /ProcSet findresource begin\n\
            12 dict begin\n\
            begincmap\n\
            1 begincodespacerange\n\
            <0000> <FFFF>\n\
            endcodespacerange\n\
            3 beginbfchar\n\
            <0001> <0000>\n\
            <0002> <FEFF>\n\
            <0003> <0041>\n\
            endbfchar\n\
            1 beginbfrange\n\
            <0010> <0013> <FEFE>\n\
            endbfrange\n\
            endcmap\n\
            end\n\
            end\n";
        let clean_cmap = sanitize_tounicode_cmap_bytes(dirty_cmap).expect("must sanitize cmap");
        let clean_text = std::str::from_utf8(&clean_cmap).expect("utf8");
        assert!(
            !clean_text.contains("<0001> <0000>")
                && !clean_text.contains("<FEFF>")
                && !clean_text.contains("<FFFE>"),
            "forbidden destinations 0000/FEFF/FFFE must not remain: {clean_text}"
        );
        assert!(
            clean_text.contains("<0001> <FFFD>") && clean_text.contains("<0002> <FFFD>"),
            "FFFD replacement expected in bfchar: {clean_text}"
        );
        assert!(
            clean_text.contains("<0010> <0010> <FEFE>")
                && clean_text.contains("<0011> <0011> <FFFD>")
                && clean_text.contains("<0012> <0013> <FF00>"),
            "bfrange spanning FEFF must split cleanly: {clean_text}"
        );

        // 2. Build a PDF with ALL V-12 faults:
        //    - Subset Type1 font missing /CharSet (6.3.5 in PDF/A-1),
        //    - /OCProperties with missing /D /Name, /Configs /BaseState /Unchanged, /Configs /Order
        //      missing an OCG, and /AS (6.9 in PDF/A-2; stripped in PDF/A-1),
        //    - Indirect /ExtGState resource dict holding inline GS with /OPM 1, /BM /BogusMode,
        //      and /RI /BadIntent (6.2.4.4 / 6.2.9),
        //    - Image with invalid /Intent /CustomIntent + content stream `/BogusIntent ri` (6.2.9),
        //    - Form XObject without /Resources painting DeviceCMYK on an RGB page (6.2.6),
        //    - /ToUnicode CMap mapping to U+0000 and U+FEFF (6.2.11.6).
        let base = page_file("", "", "");
        let mut edit = Edit::new(&base);
        let page_id = base.page(0).expect("page 0").id().expect("page id");

        let raw_t1 = b"%!PS-AdobeFont-1.0: SubV12 001.000\n\
            /FontName /SubV12 def\n\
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
        let mut t1_d = Dict::new();
        t1_d.set("Length1", raw_t1.len() as i64);
        t1_d.set("Length2", 0);
        t1_d.set("Length3", 0);
        let t1_file_ref = edit.add(Stream::new(t1_d, raw_t1));
        let mut t1_fd = Dict::new();
        t1_fd.set("Type", Object::name("FontDescriptor"));
        t1_fd.set("FontName", Object::name("ABCDEF+SubV12"));
        t1_fd.set("Flags", 32);
        t1_fd.set("FontFile", t1_file_ref);
        let t1_fd_ref = edit.add(t1_fd);
        let tu_ref = edit.add(Stream::new(Dict::new(), dirty_cmap.to_vec()));
        let mut t1_font = Dict::new();
        t1_font.set("Type", Object::name("Font"));
        t1_font.set("Subtype", Object::name("Type1"));
        t1_font.set("BaseFont", Object::name("ABCDEF+SubV12"));
        t1_font.set("Encoding", Object::name("WinAnsiEncoding"));
        t1_font.set("FontDescriptor", t1_fd_ref);
        t1_font.set("ToUnicode", tu_ref);
        let t1_font_ref = edit.add(t1_font);

        // Indirect /ExtGState map with inline GS dict.
        let mut inline_gs = Dict::new();
        inline_gs.set("Type", Object::name("ExtGState"));
        inline_gs.set("OP", true);
        inline_gs.set("op", true);
        inline_gs.set("OPM", 1);
        inline_gs.set("BM", Object::name("BogusMode"));
        inline_gs.set("RI", Object::name("BadIntent"));
        let mut extgs_map = Dict::new();
        extgs_map.set("GS1", inline_gs);
        let extgs_map_ref = edit.add(extgs_map);

        // Image with invalid /Intent.
        let mut img_d = Dict::new();
        img_d.set("Type", Object::name("XObject"));
        img_d.set("Subtype", Object::name("Image"));
        img_d.set("Width", 1);
        img_d.set("Height", 1);
        img_d.set("BitsPerComponent", 8);
        img_d.set("ColorSpace", Object::name("DeviceRGB"));
        img_d.set("Intent", Object::name("CustomIntent"));
        let img_ref = edit.add(Stream::new(img_d, vec![0x80, 0x40, 0x20]));

        // Form XObject WITHOUT /Resources painting DeviceCMYK.
        let mut fm_d = Dict::new();
        fm_d.set("Type", Object::name("XObject"));
        fm_d.set("Subtype", Object::name("Form"));
        fm_d.set("FormType", 1);
        fm_d.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(20),
                Object::Int(20),
            ],
        );
        let fm_ref = edit.add(Stream::new(
            fm_d,
            b"/BogusIntent ri 0 0 0 1 k 0 0 10 10 re f".to_vec(),
        ));

        let mut fonts = Dict::new();
        fonts.set("F1", t1_font_ref);
        let mut xobjs = Dict::new();
        xobjs.set("Im1", img_ref);
        xobjs.set("Fm1", fm_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        res.set("ExtGState", extgs_map_ref);
        res.set("XObject", xobjs);

        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"/GS1 gs /BogusIntent ri 1 0 0 rg 0 0 10 10 re f /Im1 Do /Fm1 Do".to_vec(),
        ));
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
        })
        .expect("page");

        // OCG layers with /AS, /BaseState /Unchanged, and incomplete /Configs /Order.
        let mut ocg1 = Dict::new();
        ocg1.set("Type", Object::name("OCG"));
        let ocg1_ref = edit.add(ocg1);
        let mut ocg2 = Dict::new();
        ocg2.set("Type", Object::name("OCG"));
        ocg2.set("Name", PdfString::from_text("Layer Two"));
        let ocg2_ref = edit.add(ocg2);

        let mut d_cfg = Dict::new();
        d_cfg.set("BaseState", Object::name("Unchanged"));
        d_cfg.set("AS", Vec::<Object>::new());
        d_cfg.set("Order", vec![Object::Reference(ocg1_ref)]);
        let mut alt_cfg = Dict::new();
        alt_cfg.set("BaseState", Object::name("Unchanged"));
        alt_cfg.set("Order", vec![Object::Reference(ocg1_ref)]);
        let mut oc_props = Dict::new();
        oc_props.set(
            "OCGs",
            vec![Object::Reference(ocg1_ref), Object::Reference(ocg2_ref)],
        );
        oc_props.set("D", d_cfg);
        oc_props.set("Configs", vec![Object::from(alt_cfg)]);
        edit.update_root(|r| {
            r.set("OCProperties", oc_props);
        });
        let dirty = edit.commit();

        // Convert to PDF/A-2u -> ALL 6.2.4.4, 6.2.6, 6.2.9, 6.2.11.6, 6.9 faults repaired!
        let (conv_2u, rep_2u) =
            convert_to_pdfa(&dirty, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2u))
                .expect("convert A2u");
        assert!(
            rep_2u.converted,
            "PDF/A-2u conversion must repair all V-12 faults: {:?}",
            rep_2u.remaining_violations
        );
        assert!(
            rep_2u
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::SanitizedToUnicodeCmaps { count: 1 })),
            "expected SanitizedToUnicodeCmaps action: {:?}",
            rep_2u.actions_taken
        );
        assert!(
            check_conformance(&conv_2u, Conformance::pdf_a(PdfALevel::A2u)).is_conformant(),
            "converted A2u file must pass check_conformance"
        );

        // Convert to PDF/A-1b -> /OCProperties stripped AND subset Type1 /CharSet built!
        let (conv_1b, rep_1b) =
            convert_to_pdfa(&dirty, &PdfAConvertOptions::new(ExtendedPdfAProfile::A1b))
                .expect("convert A1b");
        assert!(
            rep_1b.converted,
            "PDF/A-1b conversion must strip /OCProperties and build /CharSet: {:?}",
            rep_1b.remaining_violations
        );
        assert!(
            !conv_1b.root().contains_key("OCProperties"),
            "PDF/A-1b must strip /OCProperties"
        );
        assert!(
            rep_1b
                .actions_taken
                .iter()
                .any(|a| matches!(a, ConversionAction::RepairedCharSet { count: 1 })),
            "expected RepairedCharSet action for PDF/A-1b subset Type1: {:?}",
            rep_1b.actions_taken
        );
    }

    #[test]
    fn v11_pdfa_convert_preserves_pdfua1_claim_struct_tree_scope_note_id_and_display_title() {
        use crate::writer::PdfUaLevel;

        let mut edit = Edit::new(&File::empty());
        let content = edit.add(Stream::new(
            Dict::new(),
            b"/P << /MCID 0 >> BDC 0 g 0 0 10 10 re f EMC".to_vec(),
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
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");

        let mut th_attr = Dict::new();
        th_attr.set("O", Object::name("Table"));
        th_attr.set("Scope", Object::name("Column"));
        let mut th = Dict::new();
        th.set("Type", Object::name("StructElem"));
        th.set("S", Object::name("TH"));
        th.set("A", th_attr);
        let th_ref = edit.add(th);
        let mut tr = Dict::new();
        tr.set("Type", Object::name("StructElem"));
        tr.set("S", Object::name("TR"));
        tr.set("K", th_ref);
        let tr_ref = edit.add(tr);
        let mut table = Dict::new();
        table.set("Type", Object::name("StructElem"));
        table.set("S", Object::name("Table"));
        table.set("K", tr_ref);
        let table_ref = edit.add(table);

        let mut note = Dict::new();
        note.set("Type", Object::name("StructElem"));
        note.set("S", Object::name("Note"));
        note.set("ID", PdfString::from_text("fn-1"));
        let note_ref = edit.add(note);

        let mut p_el = Dict::new();
        p_el.set("Type", Object::name("StructElem"));
        p_el.set("S", Object::name("CustomPara"));
        p_el.set("Pg", page_id);
        p_el.set("K", 0);
        let p_ref = edit.add(p_el);

        let mut doc_el = Dict::new();
        doc_el.set("Type", Object::name("StructElem"));
        doc_el.set("S", Object::name("Document"));
        doc_el.set(
            "K",
            vec![
                Object::Reference(p_ref),
                Object::Reference(table_ref),
                Object::Reference(note_ref),
            ],
        );
        let doc_ref = edit.add(doc_el);

        let mut role_map = Dict::new();
        role_map.set("CustomPara", Object::name("P"));
        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("RoleMap", role_map);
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
        xmp.title = Some("Accessible Archive Source".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let src = edit.commit();
        let src_ua = check_conformance(&src, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            src_ua.is_conformant(),
            "source PDF/UA-1 must start valid: {src_ua}"
        );

        let (converted, report) =
            convert_to_pdfa(&src, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b))
                .expect("convert A2b");
        assert!(
            report.converted,
            "converted file must be valid PDF/A-2b: {:?}",
            report.remaining_violations
        );
        let out_a2b = check_conformance(&converted, Conformance::pdf_a(PdfALevel::A2b));
        assert!(out_a2b.is_conformant(), "must pass PDF/A-2b: {out_a2b}");
        let out_ua1 = check_conformance(&converted, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            out_ua1.is_conformant(),
            "converted file must preserve full PDF/UA-1 conformance (V-11): {out_ua1}"
        );
        let out_xmp = XmpPacket::from_file(&converted).expect("output XMP");
        assert_eq!(out_xmp.pdfua_part, Some(1));
        assert_eq!(out_xmp.pdfa_part, Some(2));
    }
}
