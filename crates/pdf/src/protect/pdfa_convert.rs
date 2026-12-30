//! Archival `PDF/A` conversion, declarative compliance policy checking, and `/Info` to `XMP`
//! metadata synchronization repair (ISO 19005-1..4; ISO 16684-1).
//!
//! - [`convert_to_pdfa`] transforms an existing [`File`] toward a target [`ExtendedPdfAProfile`]
//!   (`1b`, `1a`, `2b`, `2u`, `2a`, `3b`, `3u`, `3a`, `4`, `4e`, `4f`), recording every
//!   [`ConversionAction`] taken and any remaining [`ConformanceViolation`] or [`ConversionBlocker`].
//! - [`check_policy`] evaluates declarative [`PolicyRule`] constraints and returns a [`PolicyReport`].
//! - [`fix_metadata_sync`] repairs `/Info` to `XMP` discrepancies and normalizes malformed `XMP` dates.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use rupdf_codec::crypto::sha256;
use rupdf_codec::encode_flate;
use rupdf_color::{IccProfile, IccSpace, IccVersion, ProfileModel, ProfileSpec, write_profile};
use rupdf_core::Rect;
use rupdf_font::encoding::{BaseEncoding, Encoding};
use rupdf_font::subset::{CffContainer, CffKeying, CmapPolicy, EmbedOptions, font_file};
use rupdf_font::{
    FallbackQuery, Font, FontFormat, FontLibrary, GlyphId, WritingMode, standard_font_name,
};

use super::ProtectError;
use super::metadata::{Trapped as ProtectTrapped, read_metadata};
use super::read;
use crate::content::{Operation, OperationParser};
use crate::syntax::write::{
    EncryptionChange, Garbage, WriteMode, WriteOptions, write as write_pdf_bytes,
};
use crate::syntax::{
    Dict, Edit, File, Name, ObjRef, Object, OpenOptions, PdfDate, PdfString, PdfVersion, Stream,
    read_name_tree,
};
use crate::writer::{
    Conformance, ConformanceViolation, ExtendedProfile, PdfALevel, Trapped as WriterTrapped,
    XmpPacket, check_conformance, check_extended_conformance, validate_xmp_for_pdfa,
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
    /// Stripped undeclared custom XMP properties outside predefined PDF/A schemas.
    StrippedUndeclaredXmpProperties {
        /// Number of undeclared XMP properties removed.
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
    // ExtGState /BM, /RI, /SMask /TR, and /HT entries.
    strip_transfer_functions(&mut edit, target, &mut actions_taken);

    // 4e. Repair annotation /F flags and missing /AP appearance streams.
    repair_annotations_for_pdfa(&mut edit, target, &mut actions_taken);

    // 4f. Remove forbidden `/AcroForm /NeedAppearances` and repair `/OCProperties` for PDF/A-2+.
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

    // 5b. Remove (PDF/A-2/3/4) or rebuild (PDF/A-1) incomplete /CIDSet streams on CIDFonts.
    repair_cid_sets(&mut edit, target, &mut actions_taken);

    // 6. Ensure /AFRelationship, MIME /Subtype, and catalog /AF for PDF/A-3 / PDF/A-4e / PDF/A-4f.
    if target.allows_arbitrary_attachments() {
        fix_associated_files(&mut edit, &mut actions_taken);
    }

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

    // 8. Language tag if requested.
    if let Some(lang) = &options.language
        && !lang.trim().is_empty()
    {
        edit.update_root(|root| {
            root.set("Lang", PdfString::from_text(lang.trim()));
        });
        actions_taken.push(ConversionAction::SetCatalogLanguage {
            language: lang.trim().to_owned(),
        });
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
    for page_idx in 0..snap.page_count() {
        let Ok(page) = snap.page(page_idx) else {
            continue;
        };
        let Some(page_id) = page.id() else {
            continue;
        };
        let mut res = page
            .attribute("Resources")
            .and_then(|o| snap.resolve(o).as_dict().cloned())
            .unwrap_or_default();
        let mut cs_dict = snap
            .get(&res, "ColorSpace")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        if cs_dict.contains_key(default_key) {
            continue;
        }
        cs_dict.set(default_key, cs_array.clone());
        res.set("ColorSpace", cs_dict);
        let _ = edit.update_dict(page_id, |dict| {
            dict.set("Resources", res);
        });
    }

    // Also update any Form XObject or Tiling Pattern stream that carries its own /Resources dict.
    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        let Object::Stream(stream) = snap.object(id) else {
            continue;
        };
        let is_form_or_pattern = snap
            .get(&stream.dict, "Subtype")
            .as_name()
            .is_some_and(|n| *n == "Form")
            || snap.get(&stream.dict, "PatternType").as_int() == Some(1);
        if !is_form_or_pattern || !stream.dict.contains_key("Resources") {
            continue;
        }
        let Some(mut res) = snap.get(&stream.dict, "Resources").as_dict().cloned() else {
            continue;
        };
        let mut cs_dict = snap
            .get(&res, "ColorSpace")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        if cs_dict.contains_key(default_key) {
            continue;
        }
        cs_dict.set(default_key, cs_array.clone());
        res.set("ColorSpace", cs_dict);
        let mut updated = Stream::clone(&stream);
        updated.dict.set("Resources", res);
        edit.set(id, updated);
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
        let has_oci = read::text(file, dict, "OutputConditionIdentifier")
            .is_some_and(|s| !s.trim().is_empty());
        if !has_oci {
            return false;
        }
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

fn is_forbidden_pdfa_action(name: &Name, target: ExtendedPdfAProfile) -> bool {
    match name.as_bytes() {
        b"Launch" | b"Sound" | b"Movie" | b"ResetForm" | b"ImportData" | b"JavaScript"
        | b"SetState" | b"NOP" => true,
        b"Hide" if target.part() >= 2 => true,
        b"GoTo3DView" if target != ExtendedPdfAProfile::A4e => true,
        _ => false,
    }
}

fn forbidden_action_type_name(
    snap: &File,
    obj: &Object,
    target: ExtendedPdfAProfile,
) -> Option<String> {
    let resolved = snap.resolve(obj);
    let dict = resolved.as_dict()?;
    let s_obj = snap.get(dict, "S");
    let s = s_obj.as_name()?;
    is_forbidden_pdfa_action(s, target).then(|| s.to_text().into_owned())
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
            if let Some(s) = snap.get(dict, "S").as_name()
                && is_forbidden_pdfa_action(s, target)
            {
                actions_taken.push(ConversionAction::StrippedForbiddenAction {
                    action_type: s.to_text().into_owned(),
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

    if let Some(a_obj) = updated.get("A").cloned()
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
            && let Some(s) = snap.get(dict, "S").as_name()
            && is_forbidden_pdfa_action(s, target)
        {
            forbidden_ids.insert(id.number);
            forbidden_entries.push((id, s.to_text().into_owned()));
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
    let mut xmp = XmpPacket::from_file(&snap).unwrap_or_default();

    // Strip undeclared custom XMP properties outside predefined PDF/A schemas so converted
    // files never leak unregistered extension properties.
    if !xmp.custom.is_empty() {
        let count = xmp.custom.len();
        xmp.custom.clear();
        actions_taken.push(ConversionAction::StrippedUndeclaredXmpProperties { count });
    }

    let title = options
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or(meta.title)
        .or_else(|| xmp.title.clone());
    xmp.title = title.clone();
    if let Some(author) = &meta.author {
        xmp.creators = split_authors(author);
    }
    if let Some(subject) = &meta.subject {
        xmp.description = Some(subject.clone());
    }
    if let Some(keywords) = &meta.keywords {
        xmp.keywords = Some(keywords.clone());
    }
    if let Some(creator) = &meta.creator {
        xmp.creator_tool = Some(creator.clone());
    }
    xmp.producer = Some(meta.producer.clone().unwrap_or_else(|| "RuPDF".to_owned()));
    if let Some(created) = meta.creation_date {
        xmp.create_date = Some(format_iso8601(created));
    } else if let Some(raw) = xmp.create_date.clone() {
        xmp.create_date = parse_lenient_date(&raw).map(format_iso8601);
    }
    if let Some(modified) = meta.modification_date {
        xmp.modify_date = Some(format_iso8601(modified));
    } else if let Some(raw) = xmp.modify_date.clone() {
        xmp.modify_date = parse_lenient_date(&raw).map(format_iso8601);
    }
    if let Some(raw) = xmp.metadata_date.clone() {
        xmp.metadata_date = parse_lenient_date(&raw).map(format_iso8601);
    }
    if target.part() == 1 {
        // XMP 2004 (PDF/A-1) does not define pdf:Trapped or xmpMM:InstanceID.
        xmp.trapped = None;
        xmp.instance_id = None;
    } else if let Some(trapped) = meta.trapped {
        xmp.trapped = Some(match trapped {
            ProtectTrapped::True => WriterTrapped::True,
            ProtectTrapped::False => WriterTrapped::False,
            ProtectTrapped::Unknown => WriterTrapped::Unknown,
        });
    }
    if let Some(lang) = options
        .language
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(meta.language.as_deref())
    {
        xmp.languages = vec![lang.to_owned()];
    }
    xmp.format = Some("application/pdf".to_owned());
    xmp.pdf_version = Some(target.pdf_version().to_string());
    xmp.pdfa_part = Some(target.part());
    xmp.pdfa_conformance = target.conformance_letter().map(str::to_owned);
    xmp.pdfa_rev = target.revision().map(str::to_owned);

    // Update or clean /Info depending on PDF/A part.
    if target.part() == 4 {
        let has_piece_info = has_any_piece_info(&snap);
        let mut clean_info = Dict::new();
        let mut removed_keys = Vec::new();
        if let Object::Dict(existing_info) = snap.get(snap.trailer(), "Info") {
            for (k, v) in existing_info.iter() {
                if has_piece_info && *k == "ModDate" {
                    clean_info.insert(k.clone(), v.clone());
                } else {
                    removed_keys.push(k.to_text().into_owned());
                }
            }
        }
        if has_piece_info
            && !clean_info.contains_key("ModDate")
            && let Some(d) = meta.modification_date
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
        // Rebuild `/Info` strictly from the 8 standard keys (plus `/Trapped` for PDF/A-2/3) so
        // unmapped custom `/Info` entries (such as `/PTEX.Fullbanner` or `/Company`) never cause
        // veraPDF Info/XMP sync failures (ISO 19005-1 6.7.3, ISO 19005-2 6.6.2.3.1).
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
        let created_date = meta
            .creation_date
            .or_else(|| xmp.create_date.as_deref().and_then(parse_lenient_date));
        if let Some(d) = created_date {
            info.set("CreationDate", d.to_pdf_string());
        }
        let modified_date = meta
            .modification_date
            .or_else(|| xmp.modify_date.as_deref().and_then(parse_lenient_date));
        if let Some(d) = modified_date {
            info.set("ModDate", d.to_pdf_string());
        }
        if target.part() >= 2
            && let Some(trapped) = xmp.trapped.and_then(WriterTrapped::xmp_value)
        {
            info.set("Trapped", Object::name(trapped));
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

/// Removes non-conforming optional `/Metadata` streams attached to non-catalog objects (pages,
/// images, forms) so broken embedded Adobe/third-party XMP metadata cannot fail PDF/A validation.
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
    let xmp_level = target.xmp_validation_level();

    let is_bad_meta = |meta_obj: &Object| -> bool {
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
        !validate_xmp_for_pdfa(&raw_xmp, xmp_level).is_empty()
    };

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        if Some(id.number) == root_id {
            continue;
        }
        match snap.object(id) {
            Object::Dict(dict) => {
                if let Some(meta_obj) = dict.get("Metadata")
                    && is_bad_meta(meta_obj)
                {
                    let mut updated = Dict::clone(&dict);
                    updated.remove("Metadata");
                    edit.set(id, updated);
                }
            }
            Object::Stream(stream) => {
                if let Some(meta_obj) = stream.dict.get("Metadata")
                    && is_bad_meta(meta_obj)
                {
                    let mut updated = Stream::clone(&stream);
                    updated.dict.remove("Metadata");
                    edit.set(id, updated);
                }
            }
            _ => {}
        }
    }
}

/// Removes forbidden `/AcroForm /NeedAppearances` and repairs `/OCProperties` entries for PDF/A-2+.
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

    // Ensure every OCG has a non-empty `/Name`.
    let mut all_ocg_refs: Vec<ObjRef> = Vec::new();
    if let Object::Array(ocgs) = snap.get(&oc, "OCGs") {
        for (idx, item) in ocgs.iter().enumerate() {
            if let Some(r) = item.as_reference() {
                all_ocg_refs.push(r);
                if let Some(ocg_dict) = snap.object(r).as_dict().cloned() {
                    let has_name =
                        read::text(&snap, &ocg_dict, "Name").is_some_and(|s| !s.trim().is_empty());
                    if !has_name {
                        let mut updated = ocg_dict;
                        updated.set("Name", PdfString::from_text(&format!("Layer {}", idx + 1)));
                        edit.set(r, updated);
                    }
                }
            }
        }
    }

    let has_configs = matches!(snap.get(&oc, "Configs"), Object::Array(arr) if !arr.is_empty());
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
            } else if has_configs {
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
    }

    if let Some(configs_obj) = oc.get("Configs").cloned()
        && let Object::Array(configs) = snap.resolve(&configs_obj)
    {
        let mut updated_configs = Vec::clone(&configs);
        let mut configs_changed = false;
        for (idx, cfg_item) in updated_configs.iter_mut().enumerate() {
            let cfg_ref = cfg_item.as_reference();
            let Some(mut cfg_dict) = snap.resolve(cfg_item).as_dict().cloned() else {
                continue;
            };
            let mut changed = cfg_dict.remove("AS").is_some();
            let cur_name = read::text(&snap, &cfg_dict, "Name").filter(|s| !s.trim().is_empty());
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
            oc.set("Configs", updated_configs);
            oc_changed = true;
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
/// and repairs invalid `ExtGState` `/BM`, `/RI`, `/SMask /TR`, and halftone keys.
fn strip_transfer_functions(
    edit: &mut Edit,
    target: ExtendedPdfAProfile,
    actions_taken: &mut Vec<ConversionAction>,
) {
    let snap = edit.file().clone();
    let mut count = 0usize;

    for id in snap.object_ids().into_iter().take(MAX_WALK) {
        match snap.object(id) {
            Object::Dict(dict) => {
                let mut updated = Dict::clone(&dict);
                let (removed, repaired_gs) =
                    scrub_transfer_in_container(&snap, &mut updated, target);
                if removed > 0 || repaired_gs {
                    edit.set(id, updated);
                    count += removed;
                }
            }
            Object::Stream(stream) => {
                let mut updated_dict = stream.dict.clone();
                let (removed, repaired_gs) =
                    scrub_transfer_in_container(&snap, &mut updated_dict, target);
                if removed > 0 || repaired_gs {
                    let mut updated = Stream::clone(&stream);
                    updated.dict = updated_dict;
                    edit.set(id, updated);
                    count += removed;
                }
            }
            _ => {}
        }
    }

    if count > 0 {
        actions_taken.push(ConversionAction::StrippedTransferFunctions { count });
    }
}

fn scrub_transfer_in_container(
    snap: &File,
    dict: &mut Dict,
    target: ExtendedPdfAProfile,
) -> (usize, bool) {
    let mut removed = 0usize;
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
    if is_soft_mask_dict {
        if let Some(tr) = dict.get("TR") {
            let resolved = snap.resolve(tr);
            if !resolved.is_null() && resolved.as_name().is_none_or(|n| *n != "Identity") {
                dict.set("TR", Object::name("Identity"));
                repaired = true;
            }
        }
    } else if !is_image_dict
        && (dict.is_type("ExtGState")
            || dict.contains_key("TR")
            || dict.contains_key("TR2")
            || dict.contains_key("BM")
            || dict.contains_key("RI")
            || dict.contains_key("SMask"))
    {
        let (r, g) = scrub_transfer_in_gs(snap, dict, target);
        removed += r;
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
                let (r, g) = scrub_transfer_in_gs(snap, &mut cleaned, target);
                if r > 0 || g {
                    new_ext_gs.insert(key, Object::from(cleaned));
                    removed += r;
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
        let (r, g) = scrub_transfer_in_container(snap, &mut new_res, target);
        if r > 0 || g {
            dict.set("Resources", new_res);
            removed += r;
            repaired |= g;
        }
    }
    (removed, repaired)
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

fn scrub_transfer_in_gs(snap: &File, gs: &mut Dict, target: ExtendedPdfAProfile) -> (usize, bool) {
    let mut removed = 0usize;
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
    if let Some(bm_raw) = gs.get("BM") {
        let resolved = snap.resolve(bm_raw);
        let bm_ok = match &resolved {
            Object::Null => true,
            Object::Name(n) => VALID_BLEND_MODES.contains(&n.as_bytes()),
            _ => false,
        };
        if !bm_ok && target.part() >= 2 {
            // Normalize invalid or array `/BM` values to the first valid blend mode or `/Normal`.
            let fallback = match &resolved {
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
            };
            gs.set("BM", Object::Name(fallback));
            repaired = true;
        }
    }
    if let Some(ri) = gs.get("RI") {
        let resolved = snap.resolve(ri);
        let ri_ok = resolved.is_null()
            || resolved.as_name().is_some_and(|n| {
                matches!(
                    n.as_bytes(),
                    b"RelativeColorimetric"
                        | b"AbsoluteColorimetric"
                        | b"Perceptual"
                        | b"Saturation"
                )
            });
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
    (removed, repaired)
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

            if target.part() == 1
                && let Some(ap) = ap_dict.as_mut()
            {
                if ap.remove("R").is_some() {
                    ap_changed = true;
                }
                if ap.remove("D").is_some() {
                    ap_changed = true;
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

/// Repairs incomplete `/CIDSet` streams on `CIDFont` descriptors: removes the optional `/CIDSet`
/// entry for PDF/A-2/3/4 (recommended by ISO 19005-2 6.2.11.4.2), or rebuilds a complete
/// `/CIDSet` bitset from the embedded font program for PDF/A-1.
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
        let is_cid = snap
            .get(&font_dict, "Subtype")
            .as_name()
            .is_some_and(|n| matches!(n.as_bytes(), b"CIDFontType0" | b"CIDFontType2"));
        if !is_cid {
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
        if !fd_orig.contains_key("CIDSet") {
            continue;
        }

        let mut fd = Dict::clone(&fd_orig);
        if target.part() >= 2 {
            fd.remove("CIDSet");
        } else if let Some(cidset_bytes) = build_complete_cidset_bytes(&snap, &font_dict, &fd) {
            let mut cs_dict = Dict::new();
            cs_dict.set("Filter", Object::name("FlateDecode"));
            let cs_ref = edit.add(Stream::new(
                cs_dict,
                encode_flate(&cidset_bytes, FLATE_LEVEL),
            ));
            fd.set("CIDSet", cs_ref);
        } else {
            fd.remove("CIDSet");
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

fn build_complete_cidset_bytes(file: &File, font_dict: &Dict, fd: &Dict) -> Option<Vec<u8>> {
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
}
