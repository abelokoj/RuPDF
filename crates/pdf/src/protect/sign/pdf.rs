//! Signing PDF documents (CMS and `PAdES` B-B, B-T, B-LT, B-LTA), clearing signatures, and
//! verifying signatures with byte-range, chain, time stamp, and post-signing change checks
//! (ISO 32000-2, 12.8; ETSI EN 319 142-1).

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::{SystemTime, UNIX_EPOCH};

use rupdf_core::Rect;

use super::appearance::{
    AppearanceInfo, VisibleAppearance, build_appearance_stream, signature_description,
};
use super::asn1::Element;
use super::certificate::Certificate;
use super::chain::{self, CertificateChain, Usage};
use super::cms::{self, MessageOptions, SignedMessage, Timestamp};
use super::dss::{DssData, collect_validation, merge_dss, read_dss, vri_key};
use super::key::{DigestAlgorithm, SignatureCheck};
use super::revisions::{RevisionChange, diff_revisions, find_revision_ends, read_byte_range};
use super::signer::{Signer, TimestampSource, ValidationSource};
use crate::protect::ProtectError;
use crate::protect::fields::{Field, form, read_fields};
use crate::protect::read;
use crate::syntax::write::{WriteMode, WriteOptions, write};
use crate::syntax::{
    Dict, Edit, File, ObjRef, Object, OpenOptions, PdfDate, PdfString, PdfVersion,
    read_number_tree, write_number_tree,
};

/// Minimum reserved size in bytes for `/Contents` DER payloads.
const MIN_RESERVED_BYTES: usize = 4_096;

/// Default reserved size in bytes for `/Contents` DER payloads.
const DEFAULT_RESERVED_BYTES: usize = 16_384;

/// Placeholder integer used for `/ByteRange` lengths (10 digits, up to ~10 GB files).
const PLACEHOLDER_BOUND: i64 = 9_999_999_999;

/// Exact ASCII representation of the placeholder `/ByteRange` array serialized by compact writer.
const PLACEHOLDER_BYTE_RANGE: &[u8] = b"[0 9999999999 9999999999 9999999999]";

/// Signature profile / conformance level to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SignatureLevel {
    /// Detached CMS (`adbe.pkcs7.detached`) with signing time inside the CMS message.
    Cms,
    /// `PAdES` Baseline B (`ETSI.CAdES.detached`) with `SigningCertificateV2` and `/M`.
    #[default]
    PadesBB,
    /// `PAdES` Baseline T: B-B plus an RFC 3161 signature time stamp token.
    PadesBT,
    /// `PAdES` Baseline LT: B-T (or B-B if no time stamp source is given) plus `/DSS` and `/VRI`.
    PadesLt,
    /// `PAdES` Baseline LTA: LT plus a `/DocTimeStamp` incremental revision.
    PadesLta,
}

/// Certification permission level (`/DocMDP` `/P`, ISO 32000-2, table 257).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Certification {
    /// `/P 1`: no changes to the document are permitted.
    NoChanges,
    /// `/P 2`: filling in forms, instantiating page templates, and signing are permitted.
    FillAndSign,
    /// `/P 3`: annotation creation/modification, form filling, and signing are permitted.
    AnnotateFillAndSign,
}

impl Certification {
    const fn pdf_value(self) -> i64 {
        match self {
            Self::NoChanges => 1,
            Self::FillAndSign => 2,
            Self::AnnotateFillAndSign => 3,
        }
    }

    const fn from_pdf_value(value: i64) -> Option<Self> {
        match value {
            1 => Some(Self::NoChanges),
            2 => Some(Self::FillAndSign),
            3 => Some(Self::AnnotateFillAndSign),
            _ => None,
        }
    }
}

/// Which form fields a signature locks (`/FieldMDP` and `/Lock`, ISO 32000-2, table 237 & 258).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldLock {
    /// Locks every form field in the document.
    All,
    /// Locks only the named form fields.
    Include(Vec<String>),
    /// Locks every form field except those named.
    Exclude(Vec<String>),
}

impl FieldLock {
    /// Returns whether `field_name` is locked by this policy.
    #[must_use]
    pub fn locks(&self, field_name: &str) -> bool {
        match self {
            Self::All => true,
            Self::Include(fields) => fields.iter().any(|name| name == field_name),
            Self::Exclude(fields) => !fields.iter().any(|name| name == field_name),
        }
    }

    fn to_dict(&self, kind: &str, version: bool) -> Dict {
        let mut dict = Dict::new();
        dict.set("Type", Object::name(kind));
        match self {
            Self::All => dict.set("Action", Object::name("All")),
            Self::Include(fields) => {
                dict.set("Action", Object::name("Include"));
                let items: Vec<Object> = fields
                    .iter()
                    .map(|name| PdfString::from_text(name).into())
                    .collect();
                dict.set("Fields", items);
            }
            Self::Exclude(fields) => {
                dict.set("Action", Object::name("Exclude"));
                let items: Vec<Object> = fields
                    .iter()
                    .map(|name| PdfString::from_text(name).into())
                    .collect();
                dict.set("Fields", items);
            }
        }
        if version {
            dict.set("V", Object::name("1.2"));
        }
        dict
    }

    fn from_dict(file: &File, dict: &Dict) -> Option<Self> {
        let action = read::name(file, dict, "Action")?;
        let fields = || {
            read::array(file, dict, "Fields")
                .into_iter()
                .filter_map(|item| file.resolve(&item).as_string().map(PdfString::to_text))
                .collect::<Vec<String>>()
        };
        match action.as_str() {
            "All" => Some(Self::All),
            "Include" => Some(Self::Include(fields())),
            "Exclude" => Some(Self::Exclude(fields())),
            _ => None,
        }
    }
}

/// Options for [`sign_document`].
#[non_exhaustive]
pub struct SignOptions<'a> {
    /// Target signature field name. Signs an existing unsigned `/FT /Sig` field if found, or
    /// creates a new field with this name. When `None`, allocates `"Signature1"`, `"Signature2"`,
    /// and so on.
    pub field_name: Option<String>,
    /// Signature format and `PAdES` level.
    pub level: SignatureLevel,
    /// Certifies the document with `/DocMDP` permissions (only allowed as the first signature).
    pub certification: Option<Certification>,
    /// Locks form fields via `/FieldMDP` and `/Lock`.
    pub field_lock: Option<FieldLock>,
    /// Optional visible widget rectangle and appearance on a page.
    pub appearance: Option<VisibleAppearance>,
    /// Reason for signing (`/Reason`).
    pub reason: Option<String>,
    /// Location of signing (`/Location`).
    pub location: Option<String>,
    /// Signer contact information (`/ContactInfo`).
    pub contact: Option<String>,
    /// Signing time as Unix seconds. Defaults to the current system clock when `None`.
    pub signing_time: Option<i64>,
    /// RFC 3161 time stamp authority, required for [`SignatureLevel::PadesBT`] and
    /// [`SignatureLevel::PadesLta`] and used for [`SignatureLevel::PadesLt`] when present.
    pub timestamps: Option<&'a dyn TimestampSource>,
    /// Revocation and AIA issuer fetcher for [`SignatureLevel::PadesLt`] and
    /// [`SignatureLevel::PadesLta`].
    pub validation: Option<&'a dyn ValidationSource>,
    /// Extra certificates to embed in `/DSS` for LT/LTA signatures.
    pub extra_certificates: Vec<Certificate>,
    /// Bytes reserved for the DER CMS signature in `/Contents`.
    pub reserved_bytes: usize,
    /// Password used to reopen an encrypted file after signing.
    pub password: Option<String>,
}

impl Default for SignOptions<'_> {
    fn default() -> Self {
        Self {
            field_name: None,
            level: SignatureLevel::PadesBB,
            certification: None,
            field_lock: None,
            appearance: None,
            reason: None,
            location: None,
            contact: None,
            signing_time: None,
            timestamps: None,
            validation: None,
            extra_certificates: Vec::new(),
            reserved_bytes: DEFAULT_RESERVED_BYTES,
            password: None,
        }
    }
}

impl std::fmt::Debug for SignOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignOptions")
            .field("field_name", &self.field_name)
            .field("level", &self.level)
            .field("certification", &self.certification)
            .field("field_lock", &self.field_lock)
            .field("appearance", &self.appearance)
            .field("reason", &self.reason)
            .field("location", &self.location)
            .field("contact", &self.contact)
            .field("signing_time", &self.signing_time)
            .field("has_timestamps", &self.timestamps.is_some())
            .field("has_validation", &self.validation.is_some())
            .field("extra_certificates", &self.extra_certificates.len())
            .field("reserved_bytes", &self.reserved_bytes)
            .field("has_password", &self.password.is_some())
            .finish()
    }
}

/// Result of signing a PDF document via [`sign_document_with_report`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SignResult {
    /// The signed PDF file snapshot (exact signed bytes are available via [`File::source`]).
    pub file: File,
    /// Non-fatal warnings recorded during signing (for example when the signing certificate is
    /// expired or not yet valid at the signing time).
    pub warnings: Vec<String>,
}

fn format_utc_timestamp(unix_seconds: i64) -> String {
    PdfDate::from_unix(unix_seconds).map_or_else(
        || unix_seconds.to_string(),
        |d| {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                d.year, d.month, d.day, d.hour, d.minute, d.second
            )
        },
    )
}

fn check_signing_certificate_validity(certs: &[Certificate], signing_time: i64) -> Vec<String> {
    let mut warnings = Vec::new();
    let now_str = format_utc_timestamp(signing_time);
    for (idx, cert) in certs.iter().enumerate() {
        let (not_before, not_after) = cert.validity();
        let role = if idx == 0 {
            "signing certificate"
        } else {
            "chain certificate"
        };
        let label = {
            let subj = cert.subject();
            if subj.is_empty() {
                cert.common_name()
            } else {
                subj
            }
        };
        if signing_time > not_after {
            warnings.push(format!(
                "{role} '{label}' expired on {} (signing time: {now_str})",
                format_utc_timestamp(not_after)
            ));
        } else if signing_time < not_before {
            warnings.push(format!(
                "{role} '{label}' is not yet valid until {} (signing time: {now_str})",
                format_utc_timestamp(not_before)
            ));
        }
    }
    warnings
}

/// Signs `file` incrementally with `signer` and returns the signed [`File`].
///
/// Any non-fatal warnings (such as signing with an expired or not-yet-valid certificate) are
/// recorded on [`File::diagnostics`]. Use [`sign_document_with_report`] to inspect those warnings
/// directly in a structured [`SignResult`].
///
/// The exact signed PDF bytes are available via [`File::source`] on the returned snapshot.
///
/// # Errors
///
/// Fails if the signer uses SHA-1, existing locks forbid signing, a required [`TimestampSource`]
/// is missing, the DER signature exceeds `options.reserved_bytes`
/// ([`ProtectError::SignatureTooLarge`]), or the file cannot be written.
pub fn sign_document(
    file: &File,
    signer: &dyn Signer,
    options: &SignOptions<'_>,
) -> Result<File, ProtectError> {
    sign_document_with_report(file, signer, options).map(|result| result.file)
}

/// Signs `file` incrementally with `signer` and returns both the signed [`File`] and any
/// structured signing warnings (such as signing with an expired or not-yet-valid certificate).
///
/// # Errors
///
/// Returns the same errors as [`sign_document`].
pub fn sign_document_with_report(
    file: &File,
    signer: &dyn Signer,
    options: &SignOptions<'_>,
) -> Result<SignResult, ProtectError> {
    if signer.algorithm().digest() == DigestAlgorithm::Sha1 {
        return Err(ProtectError::Unsupported("new signatures with SHA-1"));
    }
    if signer.certificates().is_empty() {
        return Err(ProtectError::InvalidInput("the signer has no certificate"));
    }
    if matches!(
        options.level,
        SignatureLevel::PadesBT | SignatureLevel::PadesLt | SignatureLevel::PadesLta
    ) && options.timestamps.is_none()
    {
        return Err(ProtectError::InvalidInput(
            "a TimestampSource is required for B-T, B-LT, and B-LTA signatures",
        ));
    }
    if matches!(
        options.level,
        SignatureLevel::PadesLt | SignatureLevel::PadesLta
    ) && options.validation.is_none()
    {
        return Err(ProtectError::InvalidInput(
            "a ValidationSource is required for B-LT and B-LTA signatures",
        ));
    }

    let base = materialize_base(file, options.password.as_deref())?;
    let existing_sigs = collect_existing_signatures(&base);

    if options.certification.is_some() && !existing_sigs.is_empty() {
        return Err(ProtectError::Locked(
            "cannot certify a document that already has a signature",
        ));
    }
    for sig in &existing_sigs {
        if sig.certification == Some(Certification::NoChanges) {
            return Err(ProtectError::Locked(
                "document is certified with no changes allowed",
            ));
        }
    }

    let fields = read_fields(&base);
    let target_name = options
        .field_name
        .clone()
        .unwrap_or_else(|| next_signature_name(&fields, "Signature"));

    let existing_field = fields.iter().find(|field| field.name == target_name);
    if let Some(field) = existing_field {
        if !field.is("Sig") {
            return Err(ProtectError::InvalidInput(
                "target field exists and is not a signature field",
            ));
        }
        if base
            .resolve(&field.value)
            .as_dict()
            .is_some_and(|dict| dict.contains_key("Contents"))
        {
            return Err(ProtectError::Locked("signature field is already signed"));
        }
    }
    for sig in &existing_sigs {
        if let Some(lock) = &sig.field_lock
            && lock.locks(&target_name)
        {
            return Err(ProtectError::Locked(
                "target signature field is locked by an earlier signature",
            ));
        }
    }

    let signing_time = options.signing_time.unwrap_or_else(current_unix_time);
    let warnings = check_signing_certificate_validity(signer.certificates(), signing_time);
    let reserved = options.reserved_bytes.max(MIN_RESERVED_BYTES);
    let signer_cn = signer.certificates()[0].common_name();

    let mut edit = Edit::new(&base);

    // Build signature dictionary with fixed-width placeholders.
    let subfilter = match options.level {
        SignatureLevel::Cms => "adbe.pkcs7.detached",
        SignatureLevel::PadesBB
        | SignatureLevel::PadesBT
        | SignatureLevel::PadesLt
        | SignatureLevel::PadesLta => "ETSI.CAdES.detached",
    };
    let mut sig_dict = Dict::new();
    sig_dict.set("Type", Object::name("Sig"));
    sig_dict.set("Filter", Object::name("Adobe.PPKLite"));
    sig_dict.set("SubFilter", Object::name(subfilter));
    sig_dict.set(
        "ByteRange",
        vec![
            Object::Int(0),
            Object::Int(PLACEHOLDER_BOUND),
            Object::Int(PLACEHOLDER_BOUND),
            Object::Int(PLACEHOLDER_BOUND),
        ],
    );
    sig_dict.set("Contents", PdfString::new_hex(vec![0_u8; reserved]));
    if !signer_cn.is_empty() {
        sig_dict.set("Name", PdfString::from_text(&signer_cn));
    }
    if let Some(date) = PdfDate::from_unix(signing_time) {
        sig_dict.set("M", date.to_pdf_string());
    }
    if let Some(reason) = &options.reason {
        sig_dict.set("Reason", PdfString::from_text(reason));
    }
    if let Some(location) = &options.location {
        sig_dict.set("Location", PdfString::from_text(location));
    }
    if let Some(contact) = &options.contact {
        sig_dict.set("ContactInfo", PdfString::from_text(contact));
    }

    let mut references = Vec::new();
    if let Some(cert) = options.certification {
        let mut params = Dict::new();
        params.set("Type", Object::name("TransformParams"));
        params.set("P", cert.pdf_value());
        params.set("V", Object::name("1.2"));

        let mut sig_ref = Dict::new();
        sig_ref.set("Type", Object::name("SigRef"));
        sig_ref.set("TransformMethod", Object::name("DocMDP"));
        sig_ref.set("TransformParams", params);
        references.push(sig_ref.into());
    }
    if let Some(lock) = &options.field_lock {
        let mut sig_ref = Dict::new();
        sig_ref.set("Type", Object::name("SigRef"));
        sig_ref.set("TransformMethod", Object::name("FieldMDP"));
        sig_ref.set("TransformParams", lock.to_dict("TransformParams", true));
        references.push(sig_ref.into());
    }
    if !references.is_empty() {
        sig_dict.set("Reference", references);
    }

    let sig_obj_ref = edit.add(sig_dict);

    if options.certification.is_some() {
        let mut perms = read::dict(edit.file(), &edit.file().root(), "Perms");
        perms.set("DocMDP", sig_obj_ref);
        edit.update_root(|root| root.set("Perms", perms));
    }

    // Attach to existing signature field or create a new widget/field.
    let appearance_info = AppearanceInfo {
        signer_name: &signer_cn,
        reason: options.reason.as_deref(),
        location: options.location.as_deref(),
        signing_time: Some(signing_time),
    };

    if let Some(field) = existing_field
        && let Some(field_id) = field.id
    {
        let mut field_dict = Dict::clone(&field.dict);
        field_dict.set("V", sig_obj_ref);
        if let Some(lock) = &options.field_lock {
            field_dict.set("Lock", lock.to_dict("SigFieldLock", false));
        }
        let mut visible_tag: Option<(usize, String)> = None;
        if let Some(vis) = &options.appearance {
            let page = base.page(vis.page)?;
            let pdf_rect = page.geometry(&base).to_pdf().transform_rect(vis.rect);
            let form_ref = build_appearance_stream(&mut edit, vis, pdf_rect, &appearance_info);
            let mut ap = Dict::new();
            ap.set("N", form_ref);
            field_dict.set("AP", ap);
            field_dict.set("Rect", read::rect_object(pdf_rect));
            // Ensure PDF/A-compliant annotation flags: Print (4) set; Invisible (1), Hidden (2),
            // NoView (32), and ToggleNoView (256) cleared.
            let cur_flags = base.get(&field_dict, "F").as_int().unwrap_or(0);
            field_dict.set("F", (cur_flags | 4) & !(1 | 2 | 32 | 256));
            let desc = signature_description(vis, &appearance_info);
            if read::text(&base, &field_dict, "Contents").is_none_or(|c| c.trim().is_empty()) {
                field_dict.set("Contents", PdfString::from_text(&desc));
            }
            if read::text(&base, &field_dict, "TU").is_none_or(|c| c.trim().is_empty()) {
                field_dict.set("TU", PdfString::from_text(&desc));
            }
            visible_tag = Some((vis.page, desc));
        }
        edit.set(field_id, field_dict);
        if let Some((vis_page, desc)) = visible_tag {
            tag_visible_signature_widget(&mut edit, field_id, vis_page, &desc)?;
        }
    } else {
        let (page_index, pdf_rect, ap_ref, visible_desc) = match &options.appearance {
            Some(vis) => {
                let page = base.page(vis.page)?;
                let pdf_rect = page.geometry(&base).to_pdf().transform_rect(vis.rect);
                let form_ref = build_appearance_stream(&mut edit, vis, pdf_rect, &appearance_info);
                let desc = signature_description(vis, &appearance_info);
                (vis.page, pdf_rect, Some(form_ref), Some(desc))
            }
            None => (0, Rect::new(0.0, 0.0, 0.0, 0.0), None, None),
        };
        let widget_ref = attach_new_signature_field(
            &mut edit,
            &NewSignatureWidget {
                field_name: &target_name,
                sig_obj_ref,
                page_index,
                pdf_rect,
                ap_ref,
                field_lock: options.field_lock.as_ref(),
                description: visible_desc.as_deref(),
            },
        )?;
        if let Some(desc) = visible_desc {
            tag_visible_signature_widget(&mut edit, widget_ref, page_index, &desc)?;
        }
    }

    set_sig_flags(&mut edit, 3);
    if !matches!(options.level, SignatureLevel::Cms) {
        let ver = edit.file().version();
        if ver < PdfVersion::new(1, 7) {
            edit.update_root(|root| root.set("Version", Object::name("1.7")));
        }
    }

    let prepared = edit.commit();
    let base_len = base.source().len();
    let mut written = write(
        &prepared,
        &WriteOptions {
            mode: WriteMode::Incremental,
            ..WriteOptions::default()
        },
    )?;

    let (contents_lt, contents_after_gt) = patch_byte_range(&mut written, base_len, sig_obj_ref)?;
    let digest = signer
        .algorithm()
        .digest()
        .digest(&[&written[..contents_lt], &written[contents_after_gt..]]);

    let cms_time = matches!(options.level, SignatureLevel::Cms).then_some(signing_time);
    let sig_timestamps = match options.level {
        SignatureLevel::PadesBT | SignatureLevel::PadesLt | SignatureLevel::PadesLta => {
            options.timestamps
        }
        SignatureLevel::Cms | SignatureLevel::PadesBB => None,
    };
    let cms_der = cms::sign_message(
        signer,
        &digest,
        &MessageOptions {
            signing_time: cms_time,
            timestamps: sig_timestamps,
        },
    )?;

    write_contents_hex(&mut written, contents_lt, contents_after_gt, &cms_der)?;
    let mut signed = open_with_password(written, options.password.as_deref())?;

    if matches!(
        options.level,
        SignatureLevel::PadesLt | SignatureLevel::PadesLta
    ) {
        let mut vri_entries = Vec::new();
        let mut chain_certs = signer.certificates().to_vec();
        // Also collect TSA certificates if a signature time stamp was attached.
        if let Some(parsed) = SignedMessage::parse(&cms_der)
            && let Some(first) = parsed.signers.first()
            && let Some(ts_token) = first.timestamp()
            && let Some(ts) = Timestamp::read(&ts_token)
        {
            for cert in ts.message.certificates {
                if !chain_certs.contains(&cert) {
                    chain_certs.push(cert);
                }
            }
        }
        let val_source = options.validation.ok_or(ProtectError::InvalidInput(
            "a ValidationSource is required for B-LT and B-LTA signatures",
        ))?;
        let vri = collect_validation(&chain_certs, &options.extra_certificates, val_source);
        let has_revocation = !vri.ocsps.is_empty() || !vri.crls.is_empty();
        if !has_revocation {
            return Err(ProtectError::InvalidInput(
                "ValidationSource returned no revocation material (OCSP response or CRL) for B-LT/B-LTA",
            ));
        }
        vri_entries.push((vri_key(&cms_der), vri));
        let mut dss_edit = Edit::new(&signed);
        merge_dss(
            &mut dss_edit,
            &vri_entries,
            PdfDate::from_unix(signing_time),
        )?;
        let dss_bytes = write(
            &dss_edit.commit(),
            &WriteOptions {
                mode: WriteMode::Incremental,
                ..WriteOptions::default()
            },
        )?;
        signed = open_with_password(dss_bytes, options.password.as_deref())?;
    }

    if options.level == SignatureLevel::PadesLta {
        let ts_source = options.timestamps.ok_or(ProtectError::InvalidInput(
            "a TimestampSource is required for PAdES-LTA",
        ))?;
        signed = add_document_timestamp(&signed, ts_source, reserved, options.password.as_deref())?;
    }

    for warning in &warnings {
        signed.diagnostics().warn(warning.clone());
    }

    Ok(SignResult {
        file: signed,
        warnings,
    })
}

/// Appends validation data (`/DSS` and `/VRI`) for every signature in `file` as an incremental
/// update (upgrading a signed file to `PAdES` B-LT).
///
/// # Errors
///
/// Fails if the file has no signatures or cannot be written incrementally.
pub fn add_ltv(
    file: &File,
    validation: &dyn ValidationSource,
    extra_certificates: &[Certificate],
    password: Option<&str>,
) -> Result<File, ProtectError> {
    let base = materialize_base(file, password)?;
    let sigs = collect_existing_signatures(&base);
    if sigs.is_empty() {
        return Err(ProtectError::NotFound(
            "no signatures found in document".into(),
        ));
    }

    let mut vri_entries = Vec::new();
    for sig in &sigs {
        let Some(der) = sig.raw_der.as_deref() else {
            continue;
        };
        let mut initial = Vec::new();
        if let Some(msg) = SignedMessage::parse(der) {
            initial.extend(msg.certificates);
            if let Some(first) = msg.signers.first()
                && let Some(ts_token) = first.timestamp()
                && let Some(ts) = Timestamp::read(&ts_token)
            {
                for cert in ts.message.certificates {
                    if !initial.contains(&cert) {
                        initial.push(cert);
                    }
                }
            }
        }
        let vri = collect_validation(&initial, extra_certificates, validation);
        vri_entries.push((vri_key(der), vri));
    }

    let mut edit = Edit::new(&base);
    merge_dss(
        &mut edit,
        &vri_entries,
        PdfDate::from_unix(current_unix_time()),
    )?;
    let bytes = write(
        &edit.commit(),
        &WriteOptions {
            mode: WriteMode::Incremental,
            ..WriteOptions::default()
        },
    )?;
    open_with_password(bytes, password)
}

/// Appends an RFC 3161 document time stamp (`/Type /DocTimeStamp`, `/SubFilter /ETSI.RFC3161`)
/// as an incremental update (`PAdES` B-LTA).
///
/// # Errors
///
/// Fails if `timestamps` returns an unusable response, the token exceeds `reserved_bytes`, or the
/// file cannot be written.
pub fn add_document_timestamp(
    file: &File,
    timestamps: &dyn TimestampSource,
    reserved_bytes: usize,
    password: Option<&str>,
) -> Result<File, ProtectError> {
    let base = materialize_base(file, password)?;
    let reserved = reserved_bytes.max(MIN_RESERVED_BYTES);
    let fields = read_fields(&base);
    let field_name = next_signature_name(&fields, "DocTimeStamp");

    let mut edit = Edit::new(&base);
    let mut ts_dict = Dict::new();
    ts_dict.set("Type", Object::name("DocTimeStamp"));
    ts_dict.set("Filter", Object::name("Adobe.PPKLite"));
    ts_dict.set("SubFilter", Object::name("ETSI.RFC3161"));
    ts_dict.set(
        "ByteRange",
        vec![
            Object::Int(0),
            Object::Int(PLACEHOLDER_BOUND),
            Object::Int(PLACEHOLDER_BOUND),
            Object::Int(PLACEHOLDER_BOUND),
        ],
    );
    ts_dict.set("Contents", PdfString::new_hex(vec![0_u8; reserved]));
    let ts_obj_ref = edit.add(ts_dict);

    attach_new_signature_field(
        &mut edit,
        &NewSignatureWidget {
            field_name: &field_name,
            sig_obj_ref: ts_obj_ref,
            page_index: 0,
            pdf_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            ap_ref: None,
            field_lock: None,
            description: None,
        },
    )?;
    set_sig_flags(&mut edit, 3);

    let base_len = base.source().len();
    let mut written = write(
        &edit.commit(),
        &WriteOptions {
            mode: WriteMode::Incremental,
            ..WriteOptions::default()
        },
    )?;

    let (contents_lt, contents_after_gt) = patch_byte_range(&mut written, base_len, ts_obj_ref)?;
    let token_der = cms::request_timestamp(timestamps, DigestAlgorithm::Sha256, |hash| {
        hash.digest(&[&written[..contents_lt], &written[contents_after_gt..]])
    })?;
    write_contents_hex(&mut written, contents_lt, contents_after_gt, &token_der)?;
    open_with_password(written, password)
}

/// Clears the signature value from the named signature field and returns a new [`File`] snapshot.
///
/// The field itself remains as an unsigned signature placeholder, its appearance is cleared, and
/// `/Perms /DocMDP` is removed if it pointed to that signature.
///
/// # Errors
///
/// Returns [`ProtectError::NotFound`] if no signature field has `field_name`.
pub fn clear_signature(file: &File, field_name: &str) -> Result<File, ProtectError> {
    let fields = read_fields(file);
    let target = fields
        .iter()
        .find(|field| field.is("Sig") && field.name == field_name)
        .ok_or_else(|| ProtectError::NotFound(format!("signature field {field_name}")))?;
    let field_id = target.id.ok_or(ProtectError::InvalidInput(
        "signature field is not indirect",
    ))?;
    let old_sig_ref = target.value.as_reference();

    let mut edit = Edit::new(file);
    edit.update_dict(field_id, |dict| {
        dict.remove("V");
        dict.remove("AP");
        dict.remove("Lock");
    })?;

    // Clear widget appearances if separate from the field.
    for (widget_id, _) in &target.widgets {
        if let Some(wid) = widget_id
            && *wid != field_id
        {
            let _ = edit.update_dict(*wid, |dict| {
                dict.remove("AP");
            });
        }
    }

    // Remove /Perms /DocMDP if it referenced this cleared signature.
    if let Some(sig_ref) = old_sig_ref {
        let root = edit.file().root();
        let mut perms = read::dict(edit.file(), &root, "Perms");
        if perms
            .get("DocMDP")
            .and_then(Object::as_reference)
            .is_some_and(|r| r.number == sig_ref.number)
        {
            perms.remove("DocMDP");
            edit.update_root(|root| {
                if perms.is_empty() {
                    root.remove("Perms");
                } else {
                    root.set("Perms", perms);
                }
            });
        }
    }

    // Update /SigFlags if no signed signature fields remain.
    let still_signed = read_fields(edit.file()).iter().any(|field| {
        field.is("Sig")
            && edit
                .file()
                .resolve(&field.value)
                .as_dict()
                .is_some_and(|dict| dict.contains_key("Contents"))
    });
    if !still_signed {
        let mut acro = form(edit.file());
        if !acro.is_empty() {
            acro.set("SigFlags", 1);
            edit.update_root(|root| root.set("AcroForm", acro));
        }
    }

    Ok(edit.commit())
}

// =========================================================================
// Verification
// =========================================================================

/// Inputs controlling signature verification.
///
/// Verification reports objective facts and **never** treats a signature as trusted unless
/// [`Self::roots`] contains a root certificate to which the certificate chain validates.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct VerifyOptions {
    /// Caller-supplied trust-anchor root certificates for document signers.
    pub roots: Vec<Certificate>,
    /// Optional separate trust-anchor root certificates for RFC 3161 time stamp authorities.
    /// When `None`, [`Self::roots`] is used.
    pub timestamp_roots: Option<Vec<Certificate>>,
    /// Additional intermediate certificates to assist chain building.
    pub extra_certificates: Vec<Certificate>,
    /// Additional DER-encoded CRLs supplied by the caller.
    pub extra_crls: Vec<Vec<u8>>,
    /// Additional DER-encoded OCSP responses supplied by the caller.
    pub extra_ocsps: Vec<Vec<u8>>,
    /// Explicit evaluation time in Unix seconds. When `None`, uses a trusted RFC 3161 time
    /// stamp's time (or covering trusted `DocTimeStamp`), falling back to the current clock.
    /// Unauthenticated claimed signing time (`/M` or CMS `signingTime`) is never used.
    pub validation_time: Option<i64>,
    /// Password used when opening earlier revisions of an encrypted PDF.
    pub password: Option<String>,
}

/// How much of the file a signature's `/ByteRange` covers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ByteRangeCoverage {
    /// Covers the entire file from byte 0 to the end, omitting only the `/Contents` hex token.
    WholeFile,
    /// Covers the complete signed revision `0..revision_end`, followed by later incremental
    /// updates up to `file_len`.
    SignedRevision {
        /// Byte offset where the signed revision ends.
        revision_end: usize,
        /// Total byte length of the current file.
        file_len: usize,
    },
    /// Leaves unsigned bytes outside the `/Contents` token or does not end at a revision boundary.
    Incomplete {
        /// Byte ranges not covered by the signature.
        gaps: Vec<Range<usize>>,
        /// Total byte length of the current file.
        file_len: usize,
    },
    /// The `/ByteRange` is missing, malformed, or out of bounds.
    Invalid(&'static str),
}

/// Verification report for an RFC 3161 time stamp token (B-T or LTA).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimestampReport {
    /// Time attested by the time stamp authority, in seconds since 1970.
    pub time: i64,
    /// Digest algorithm used in the time stamp imprint.
    pub digest_algorithm: Option<DigestAlgorithm>,
    /// Whether the time stamp's digest matches the expected bytes (signature value for B-T,
    /// document byte range for LTA).
    pub digest_matches: bool,
    /// Result of verifying the time stamp authority's cryptographic signature.
    pub signature_check: SignatureCheck,
    /// Certificate of the time stamp authority, if found.
    pub signer: Option<Certificate>,
    /// Certificate chain of the time stamp authority to caller-supplied roots.
    pub chain: Option<CertificateChain>,
}

/// Analysis of changes made to the document after a signature was applied.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct LaterChanges {
    /// Whether the file has bytes or changes after the signed revision.
    pub has_changes: bool,
    /// Whether every detected change after signing is permitted by the signature's locks
    /// (`DocMDP` / `FieldMDP`) and incremental-update rules.
    pub allowed_by_locks: bool,
    /// Semantic changes between the signed revision and the current file.
    pub changes: Vec<RevisionChange>,
    /// Human-readable explanations for any changes not permitted by locks.
    pub disallowed_reasons: Vec<String>,
}

/// Factual verification report for one digital signature or document time stamp.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SignatureReport {
    /// Fully qualified name of the signature field (or `"DocMDP"` if detached from `AcroForm`).
    pub field_name: String,
    /// Indirect object reference of the signature dictionary, if indirect.
    pub object: Option<ObjRef>,
    /// `/SubFilter` name, such as `"ETSI.CAdES.detached"` or `"ETSI.RFC3161"`.
    pub subfilter: String,
    /// Whether this entry is a `/DocTimeStamp` (`ETSI.RFC3161`).
    pub is_document_timestamp: bool,
    /// Signer name stated in `/Name` or the signer certificate's common name.
    pub signer_name: Option<String>,
    /// `/Reason` entry from the signature dictionary.
    pub reason: Option<String>,
    /// `/Location` entry from the signature dictionary.
    pub location: Option<String>,
    /// `/ContactInfo` entry from the signature dictionary.
    pub contact: Option<String>,
    /// Signing time claimed by the signer (`/M` or CMS `signingTime`), in seconds since 1970.
    pub claimed_signing_time: Option<i64>,
    /// Time at which certificate validity was checked, in seconds since 1970.
    pub validation_time: i64,
    /// Digest algorithm applied to the signed byte ranges.
    pub digest_algorithm: Option<DigestAlgorithm>,
    /// Raw `/ByteRange` `[offset0, len0, offset1, len1]`, if readable.
    pub byte_range: Option<[usize; 4]>,
    /// How much of the file the byte range covers.
    pub coverage: ByteRangeCoverage,
    /// Whether the computed digest over `/ByteRange` equals the signed message digest.
    pub digest_matches: bool,
    /// Result of verifying the cryptographic signature with the signer's public key.
    pub signature_check: SignatureCheck,
    /// Signer's certificate, if found.
    pub signer_certificate: Option<Certificate>,
    /// Built certificate chain and its factual problems / end status.
    pub chain: Option<CertificateChain>,
    /// Signature time stamp report (for B-T signatures), or document time stamp details (for LTA).
    pub timestamp: Option<TimestampReport>,
    /// `/DocMDP` certification permissions on this signature, if any.
    pub certification: Option<Certification>,
    /// `/FieldMDP` / `/Lock` field lock policy on this signature, if any.
    pub field_lock: Option<FieldLock>,
    /// Changes made in later incremental revisions and whether locks permit them.
    pub later_changes: LaterChanges,
    /// Factual warnings (such as SHA-1 usage or absence of caller-supplied roots).
    pub warnings: Vec<String>,
}

/// Verifies every signature and document time stamp in `file`.
///
/// Reports objective cryptographic and structural facts for every signature; never claims trust
/// without caller-supplied roots in `options.roots`.
///
/// # Errors
///
/// Fails if `file` has no raw source bytes to hash when signatures are present.
pub fn verify(file: &File, options: &VerifyOptions) -> Result<Vec<SignatureReport>, ProtectError> {
    let sigs = collect_existing_signatures(file);
    let dss = read_dss(file);
    let rev_ends = find_revision_ends(file.source());
    let doc_ts_anchors = compute_trusted_doc_timestamps(file, &sigs, &dss, &rev_ends, options);
    let mut reports = Vec::with_capacity(sigs.len());
    for sig in &sigs {
        let covering = covering_doc_timestamp_time(file, sig, &doc_ts_anchors);
        reports.push(verify_one(file, sig, &dss, &rev_ends, options, covering));
    }
    Ok(reports)
}

/// Verifies a single signature identified by its field name.
///
/// # Errors
///
/// Returns [`ProtectError::NotFound`] if no signed signature field has `field_name`.
pub fn verify_signature(
    file: &File,
    field_name: &str,
    options: &VerifyOptions,
) -> Result<SignatureReport, ProtectError> {
    let sigs = collect_existing_signatures(file);
    let sig = sigs
        .iter()
        .find(|sig| sig.field_name == field_name)
        .ok_or_else(|| ProtectError::NotFound(format!("signature {field_name}")))?;
    let dss = read_dss(file);
    let rev_ends = find_revision_ends(file.source());
    let doc_ts_anchors = compute_trusted_doc_timestamps(file, &sigs, &dss, &rev_ends, options);
    let covering = covering_doc_timestamp_time(file, sig, &doc_ts_anchors);
    Ok(verify_one(file, sig, &dss, &rev_ends, options, covering))
}

/// Verified trusted `DocTimeStamp` anchor: `(covered_prefix_end, tsa_time)`.
///
/// Any earlier revision ending at or before `covered_prefix_end` was cryptographically sealed by
/// this trusted `DocTimeStamp`.
fn compute_trusted_doc_timestamps(
    file: &File,
    sigs: &[FoundSignature],
    dss: &DssData,
    rev_ends: &[usize],
    options: &VerifyOptions,
) -> Vec<(usize, i64)> {
    let source = file.source();
    let ts_roots = options.timestamp_roots.as_deref().unwrap_or(&options.roots);
    if ts_roots.is_empty() {
        return Vec::new();
    }

    // Gather all DocTimeStamp signatures with valid byte ranges starting at offset 0.
    let mut candidates: Vec<(usize, usize, usize)> = Vec::new();
    for (idx, sig) in sigs.iter().enumerate() {
        let subfilter = read::name(file, &sig.dict, "SubFilter").unwrap_or_default();
        let is_doc_ts = read::name(file, &sig.dict, "Type").as_deref() == Some("DocTimeStamp")
            || subfilter == "ETSI.RFC3161";
        if !is_doc_ts {
            continue;
        }
        let byte_range = read_byte_range(file, &sig.dict);
        let Some([0, l0, o1, l1]) = byte_range else {
            continue;
        };
        let Some(rev_end) = o1.checked_add(l1) else {
            continue;
        };
        let coverage = evaluate_coverage(source, byte_range, &sig.raw_contents, rev_ends);
        if !matches!(
            coverage,
            ByteRangeCoverage::WholeFile | ByteRangeCoverage::SignedRevision { .. }
        ) {
            continue;
        }
        candidates.push((rev_end, l0, idx));
    }

    // Validate outermost/latest DocTimeStamps first so each trusted outer timestamp can anchor
    // earlier covered timestamps.
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut base_pool = dss.all_certificates();
    for extra in &options.extra_certificates {
        if !base_pool.contains(extra) {
            base_pool.push(extra.clone());
        }
    }

    let mut anchors: Vec<(usize, i64)> = Vec::new();
    for (rev_end, l0, idx) in candidates {
        let sig = &sigs[idx];
        let Some([o0, len0, o1, len1]) = read_byte_range(file, &sig.dict) else {
            continue;
        };
        let (Some(s0), Some(s1)) = (
            o0.checked_add(len0).and_then(|end| source.get(o0..end)),
            o1.checked_add(len1).and_then(|end| source.get(o1..end)),
        ) else {
            continue;
        };
        let Some(der) = sig.raw_der.as_deref() else {
            continue;
        };
        let Some(ts) = Timestamp::read(der) else {
            continue;
        };
        let Some(hash) = ts.hash else {
            continue;
        };
        if hash.digest(&[s0, s1]) != ts.digest {
            continue;
        }
        let (tsa_cert, check) = ts.check();
        if check != SignatureCheck::Valid {
            continue;
        }
        let Some(tsa_cert) = tsa_cert else {
            continue;
        };

        let covering_time = anchors
            .iter()
            .filter(|&&(prefix_end, _)| prefix_end >= rev_end)
            .map(|&(_, time)| time)
            .min();
        let ts_eval_time = options
            .validation_time
            .or(covering_time)
            .unwrap_or_else(current_unix_time);

        let mut ts_pool = base_pool.clone();
        for cert in &ts.message.certificates {
            if !ts_pool.contains(cert) {
                ts_pool.push(cert.clone());
            }
        }
        let vri_hash = sig.raw_der.as_deref().map(vri_key);
        let mut evidence = dss.evidence_for(vri_hash.as_deref());
        evidence.lists.extend(options.extra_crls.iter().cloned());
        evidence
            .responses
            .extend(options.extra_ocsps.iter().cloned());

        let tsa_chain = chain::build(
            tsa_cert,
            &ts_pool,
            ts_roots,
            &evidence,
            ts_eval_time,
            Usage::Timestamps,
        );
        if tsa_chain.leads_to_supplied_root() {
            anchors.push((l0, ts.time));
        }
    }

    anchors
}

/// Returns the earliest trusted `DocTimeStamp` time covering `sig`'s signed revision, if any.
fn covering_doc_timestamp_time(
    file: &File,
    sig: &FoundSignature,
    anchors: &[(usize, i64)],
) -> Option<i64> {
    let [0, _, o1, l1] = read_byte_range(file, &sig.dict)? else {
        return None;
    };
    let rev_end = o1.checked_add(l1)?;
    anchors
        .iter()
        .filter(|&&(prefix_end, _)| prefix_end >= rev_end)
        .map(|&(_, time)| time)
        .min()
}

/// Extracted signature dictionary and context found in a PDF.
struct FoundSignature {
    field_name: String,
    object: Option<ObjRef>,
    dict: Dict,
    raw_contents: Vec<u8>,
    raw_der: Option<Vec<u8>>,
    certification: Option<Certification>,
    field_lock: Option<FieldLock>,
}

fn collect_existing_signatures(file: &File) -> Vec<FoundSignature> {
    let mut found = Vec::new();
    let mut seen_objects: HashSet<u32> = HashSet::new();

    for field in read_fields(file) {
        if !field.is("Sig") {
            continue;
        }
        let value_ref = field.value.as_reference();
        let resolved = file.resolve(&field.value);
        let Some(dict) = resolved.as_dict() else {
            continue;
        };
        if !dict.contains_key("Contents") {
            continue;
        }
        if let Some(id) = value_ref {
            seen_objects.insert(id.number);
        }
        found.push(extract_found_signature(
            file,
            field.name.clone(),
            value_ref,
            dict,
            Some(&field),
        ));
    }

    // Also inspect /Perms /DocMDP if a certifying signature is not linked from /AcroForm /Fields.
    let root = file.root();
    let perms = read::dict(file, &root, "Perms");
    if let Some(doc_mdp) = perms.get("DocMDP") {
        let obj_ref = doc_mdp.as_reference();
        if obj_ref.is_none_or(|id| !seen_objects.contains(&id.number))
            && let Object::Dict(dict) = file.resolve(doc_mdp)
            && dict.contains_key("Contents")
        {
            found.push(extract_found_signature(
                file,
                "DocMDP".to_owned(),
                obj_ref,
                &dict,
                None,
            ));
        }
    }

    found
}

fn extract_found_signature(
    file: &File,
    field_name: String,
    object: Option<ObjRef>,
    dict: &Dict,
    field: Option<&Field>,
) -> FoundSignature {
    let raw_contents = file
        .get(dict, "Contents")
        .as_string()
        .map(|s| s.as_bytes().to_vec())
        .unwrap_or_default();
    let raw_der = Element::parse(&raw_contents).map(|el| el.raw.to_vec());

    let mut certification = None;
    let mut field_lock = None;
    for item in read::array(file, dict, "Reference") {
        let resolved = file.resolve(&item);
        let Some(ref_dict) = resolved.as_dict() else {
            continue;
        };
        let method = read::name(file, ref_dict, "TransformMethod");
        let params = read::dict(file, ref_dict, "TransformParams");
        match method.as_deref() {
            Some("DocMDP") => {
                let p = read::int(file, &params, "P").unwrap_or(2);
                certification = Certification::from_pdf_value(p);
            }
            Some("FieldMDP") => {
                field_lock = FieldLock::from_dict(file, &params);
            }
            _ => {}
        }
    }
    if field_lock.is_none()
        && let Some(field) = field
    {
        let lock_dict = read::dict(file, &field.dict, "Lock");
        if !lock_dict.is_empty() {
            field_lock = FieldLock::from_dict(file, &lock_dict);
        }
    }

    FoundSignature {
        field_name,
        object,
        dict: dict.clone(),
        raw_contents,
        raw_der,
        certification,
        field_lock,
    }
}

fn verify_one(
    file: &File,
    sig: &FoundSignature,
    dss: &DssData,
    rev_ends: &[usize],
    options: &VerifyOptions,
    covering_doc_ts_time: Option<i64>,
) -> SignatureReport {
    let mut warnings = Vec::new();
    let subfilter = read::name(file, &sig.dict, "SubFilter").unwrap_or_default();
    let is_doc_ts = read::name(file, &sig.dict, "Type").as_deref() == Some("DocTimeStamp")
        || subfilter == "ETSI.RFC3161";

    let mut signer_name = read::text(file, &sig.dict, "Name");
    let reason = read::text(file, &sig.dict, "Reason");
    let location = read::text(file, &sig.dict, "Location");
    let contact = read::text(file, &sig.dict, "ContactInfo");
    let mut claimed_signing_time =
        read::text(file, &sig.dict, "M").and_then(|s| PdfDate::parse(&s).map(|d| d.to_unix()));

    let source = file.source();
    let byte_range = read_byte_range(file, &sig.dict);
    let coverage = evaluate_coverage(source, byte_range, &sig.raw_contents, rev_ends);

    if options.roots.is_empty() {
        warnings.push("no root certificates were supplied; chain trust is not established".into());
    }

    let signed_slices: Option<(&[u8], &[u8])> = byte_range.and_then(|[o0, l0, o1, l1]| {
        let s0 = source.get(o0..o0.checked_add(l0)?)?;
        let s1 = source.get(o1..o1.checked_add(l1)?)?;
        Some((s0, s1))
    });

    let ts_roots = options.timestamp_roots.as_deref().unwrap_or(&options.roots);
    let vri_hash = sig.raw_der.as_deref().map(vri_key);

    let mut digest_algorithm = None;
    let mut digest_matches = false;
    let mut signature_check = SignatureCheck::Invalid;
    let mut signer_certificate = None;
    let mut chain = None;
    let mut timestamp_report = None;
    // Never anchor certificate validity to unauthenticated `/M` or CMS `signingTime`.
    let base_eval_time = options
        .validation_time
        .or(covering_doc_ts_time)
        .unwrap_or_else(current_unix_time);
    let mut validation_time = base_eval_time;

    let mut cert_pool = dss.all_certificates();
    for extra in &options.extra_certificates {
        if !cert_pool.contains(extra) {
            cert_pool.push(extra.clone());
        }
    }

    let mut evidence = dss.evidence_for(vri_hash.as_deref());
    evidence.lists.extend(options.extra_crls.iter().cloned());
    evidence
        .responses
        .extend(options.extra_ocsps.iter().cloned());

    if is_doc_ts {
        if let Some(der) = sig.raw_der.as_deref()
            && let Some(ts) = Timestamp::read(der)
        {
            digest_algorithm = ts.hash;
            if digest_algorithm == Some(DigestAlgorithm::Sha1) {
                warnings.push("document time stamp uses weak SHA-1 digest".into());
            }
            if let (Some(hash), Some((s0, s1))) = (ts.hash, signed_slices) {
                let computed = hash.digest(&[s0, s1]);
                digest_matches = computed == ts.digest;
            }
            let (tsa_cert, check) = ts.check();
            signature_check = check;
            // Evaluate outermost TSA chain at caller validation_time (or current clock), never at
            // the TSA's own self-asserted genTime, unless covered by a later trusted DocTimeStamp.
            validation_time = base_eval_time;
            claimed_signing_time = claimed_signing_time.or(Some(ts.time));

            let mut ts_pool = cert_pool.clone();
            for cert in &ts.message.certificates {
                if !ts_pool.contains(cert) {
                    ts_pool.push(cert.clone());
                }
            }
            let tsa_chain = tsa_cert.map(|cert| {
                chain::build(
                    cert,
                    &ts_pool,
                    ts_roots,
                    &evidence,
                    validation_time,
                    Usage::Timestamps,
                )
            });
            signer_certificate = tsa_cert.cloned();
            if signer_name.is_none() {
                signer_name = signer_certificate.as_ref().map(Certificate::common_name);
            }
            chain = tsa_chain.clone();
            timestamp_report = Some(TimestampReport {
                time: ts.time,
                digest_algorithm: ts.hash,
                digest_matches,
                signature_check: check,
                signer: tsa_cert.cloned(),
                chain: tsa_chain,
            });
        } else {
            warnings.push("document time stamp token could not be parsed".into());
        }
    } else if let Some(der) = sig.raw_der.as_deref()
        && let Some(message) = SignedMessage::parse(der)
    {
        if message.signers.len() > 1 {
            warnings
                .push("signature contains multiple SignerInfo entries; verifying the first".into());
        }
        for cert in &message.certificates {
            if !cert_pool.contains(cert) {
                cert_pool.push(cert.clone());
            }
        }
        evidence
            .lists
            .extend(message.revocation_lists.iter().cloned());

        if let Some(info) = message.signers.first() {
            let (arch_crls, arch_ocsps) = info.revocation_archive();
            evidence.lists.extend(arch_crls);
            evidence.responses.extend(arch_ocsps);

            if claimed_signing_time.is_none() {
                claimed_signing_time = info.signing_time();
            }
            digest_algorithm = info.hash;
            if digest_algorithm == Some(DigestAlgorithm::Sha1) {
                warnings.push("signature uses weak SHA-1 digest".into());
            }

            // Check optional B-T signature time stamp token.
            if let Some(ts_token) = info.timestamp()
                && let Some(ts) = Timestamp::read(&ts_token)
            {
                let ts_digest_ok = ts
                    .hash
                    .is_some_and(|hash| hash.digest(&[&info.signature]) == ts.digest);
                let (tsa_cert, ts_check) = ts.check();
                let mut ts_pool = cert_pool.clone();
                for cert in &ts.message.certificates {
                    if !ts_pool.contains(cert) {
                        ts_pool.push(cert.clone());
                    }
                }
                // Evaluate TSA chain at caller validation_time, covering trusted DocTimeStamp, or
                // current clock, never at the TSA's own self-asserted genTime.
                let ts_eval_time = base_eval_time;
                let ts_chain = tsa_cert.map(|cert| {
                    chain::build(
                        cert,
                        &ts_pool,
                        ts_roots,
                        &evidence,
                        ts_eval_time,
                        Usage::Timestamps,
                    )
                });
                let ts_trusted = ts_chain
                    .as_ref()
                    .is_some_and(CertificateChain::leads_to_supplied_root);
                if ts_digest_ok && ts_check == SignatureCheck::Valid {
                    if ts_trusted {
                        if options.validation_time.is_none() {
                            validation_time = ts.time;
                        }
                    } else {
                        warnings.push(
                            "signature time stamp authority certificate chain is not trusted; \
                             time stamp signing time was not used to anchor certificate validity"
                                .into(),
                        );
                    }
                }
                timestamp_report = Some(TimestampReport {
                    time: ts.time,
                    digest_algorithm: ts.hash,
                    digest_matches: ts_digest_ok,
                    signature_check: ts_check,
                    signer: tsa_cert.cloned(),
                    chain: ts_chain,
                });
            }

            // Compute digest of the signed byte ranges.
            let computed_digest = match (info.hash, signed_slices) {
                (Some(hash), Some((s0, s1))) => Some(hash.digest(&[s0, s1])),
                _ => None,
            };

            let holder = info.certificate(&cert_pool);
            if let Some(cert) = holder {
                signer_certificate = Some(cert.clone());
                if signer_name.is_none() {
                    signer_name = Some(cert.common_name());
                }
                if let Some(computed) = &computed_digest {
                    let check_digest = if subfilter == "adbe.pkcs7.sha1" {
                        message
                            .content
                            .as_deref()
                            .and_then(|c| info.hash.map(|h| h.digest(&[c])))
                            .unwrap_or_else(|| computed.clone())
                    } else {
                        computed.clone()
                    };
                    signature_check = info.check(cert, &check_digest);
                }
                chain = Some(chain::build(
                    cert,
                    &cert_pool,
                    &options.roots,
                    &evidence,
                    validation_time,
                    Usage::Documents,
                ));
            } else {
                signature_check = SignatureCheck::Unsupported;
                warnings.push("signer certificate was not found in the signature or store".into());
            }

            // Compare digest of the signed byte ranges. When signedAttrs is absent, the signature
            // covers the content digest directly, so digest integrity holds iff signature is valid.
            if let Some(computed) = &computed_digest {
                if subfilter == "adbe.pkcs7.sha1" {
                    // Legacy SHA-1 encapsulation puts the SHA-1 digest inside eContent.
                    let sha1_digest = DigestAlgorithm::Sha1.digest(&[
                        signed_slices.map_or(&[][..], |(s0, _)| s0),
                        signed_slices.map_or(&[][..], |(_, s1)| s1),
                    ]);
                    digest_matches = message.content.as_deref() == Some(sha1_digest.as_slice());
                    if let Some(content) = message.content.as_deref()
                        && let Some(hash) = info.hash
                    {
                        let content_hash = hash.digest(&[content]);
                        match info.digest_matches(&content_hash) {
                            Some(matched) => digest_matches &= matched,
                            None => digest_matches &= signature_check == SignatureCheck::Valid,
                        }
                    }
                } else {
                    digest_matches = info
                        .digest_matches(computed)
                        .unwrap_or(signature_check == SignatureCheck::Valid);
                }
            }
        } else {
            warnings.push("CMS SignedData contains no SignerInfo".into());
        }
    } else {
        warnings.push("signature /Contents could not be parsed as CMS SignedData".into());
    }

    let later_changes = analyze_later_changes(file, sig, &coverage, options.password.as_deref());
    let unused_added: Vec<u32> = later_changes
        .changes
        .iter()
        .filter_map(|change| match change {
            RevisionChange::UnusedObjectAdded { number } => Some(*number),
            _ => None,
        })
        .collect();
    if !unused_added.is_empty() {
        let list: Vec<String> = unused_added.iter().map(u32::to_string).collect();
        warnings.push(format!(
            "later incremental update added unused unreferenced object(s) ({}); \
             reachable document content is unchanged",
            list.join(", ")
        ));
    }

    SignatureReport {
        field_name: sig.field_name.clone(),
        object: sig.object,
        subfilter,
        is_document_timestamp: is_doc_ts,
        signer_name,
        reason,
        location,
        contact,
        claimed_signing_time,
        validation_time,
        digest_algorithm,
        byte_range,
        coverage,
        digest_matches,
        signature_check,
        signer_certificate,
        chain,
        timestamp: timestamp_report,
        certification: sig.certification,
        field_lock: sig.field_lock.clone(),
        later_changes,
        warnings,
    }
}

fn evaluate_coverage(
    source: &[u8],
    byte_range: Option<[usize; 4]>,
    raw_contents: &[u8],
    rev_ends: &[usize],
) -> ByteRangeCoverage {
    let Some([o0, l0, o1, l1]) = byte_range else {
        return ByteRangeCoverage::Invalid("missing or malformed /ByteRange");
    };
    let (Some(end0), Some(end1)) = (o0.checked_add(l0), o1.checked_add(l1)) else {
        return ByteRangeCoverage::Invalid("/ByteRange arithmetic overflow");
    };
    if end0 > o1 || end1 > source.len() {
        return ByteRangeCoverage::Invalid("/ByteRange is out of bounds or overlapping");
    }
    let gap = &source[end0..o1];
    let gap_is_contents = is_hex_contents_token(gap, raw_contents);

    let mut gaps = Vec::new();
    if o0 > 0 {
        gaps.push(0..o0);
    }
    if !gap_is_contents {
        gaps.push(end0..o1);
    }
    if !gaps.is_empty() {
        if end1 < source.len() {
            gaps.push(end1..source.len());
        }
        return ByteRangeCoverage::Incomplete {
            gaps,
            file_len: source.len(),
        };
    }
    if end1 == source.len() {
        return ByteRangeCoverage::WholeFile;
    }
    // Check whether end1 aligns with an incremental revision boundary (allowing trailing whitespace).
    let aligns_revision = rev_ends.iter().any(|&rev_end| {
        rev_end == end1
            || (end1 < rev_end && source[end1..rev_end].iter().all(u8::is_ascii_whitespace))
            || (rev_end < end1 && source[rev_end..end1].iter().all(u8::is_ascii_whitespace))
    });
    if aligns_revision {
        ByteRangeCoverage::SignedRevision {
            revision_end: end1,
            file_len: source.len(),
        }
    } else {
        ByteRangeCoverage::Incomplete {
            gaps: std::iter::once(end1..source.len()).collect(),
            file_len: source.len(),
        }
    }
}

/// Checks that `gap` is the exact `<HEX>` token encoding `raw_contents`.
fn is_hex_contents_token(gap: &[u8], raw_contents: &[u8]) -> bool {
    let Some(inner) = gap.strip_prefix(b"<").and_then(|s| s.strip_suffix(b">")) else {
        return false;
    };
    let mut decoded = Vec::with_capacity(inner.len() / 2 + 1);
    let mut high: Option<u8> = None;
    for &byte in inner {
        if byte.is_ascii_whitespace() {
            continue;
        }
        let nibble = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return false,
        };
        match high.take() {
            None => high = Some(nibble),
            Some(hi) => decoded.push((hi << 4) | nibble),
        }
    }
    if let Some(hi) = high {
        decoded.push(hi << 4);
    }
    decoded == raw_contents
}

fn analyze_later_changes(
    file: &File,
    sig: &FoundSignature,
    coverage: &ByteRangeCoverage,
    password: Option<&str>,
) -> LaterChanges {
    let revision_end = match coverage {
        ByteRangeCoverage::WholeFile => {
            return LaterChanges {
                has_changes: false,
                allowed_by_locks: true,
                changes: Vec::new(),
                disallowed_reasons: Vec::new(),
            };
        }
        ByteRangeCoverage::SignedRevision { revision_end, .. } => *revision_end,
        ByteRangeCoverage::Incomplete { .. } | ByteRangeCoverage::Invalid(_) => {
            return LaterChanges {
                has_changes: true,
                allowed_by_locks: false,
                changes: Vec::new(),
                disallowed_reasons: vec![
                    "byte range does not cleanly cover a complete revision".into(),
                ],
            };
        }
    };

    let Some(rev_bytes) = file.source().get(..revision_end) else {
        return LaterChanges {
            has_changes: true,
            allowed_by_locks: false,
            changes: Vec::new(),
            disallowed_reasons: vec!["signed revision bytes are unavailable".into()],
        };
    };

    let open_opts = OpenOptions {
        password: password.map(str::to_owned),
        ..OpenOptions::default()
    };
    let Ok(older) = File::open(Arc::from(rev_bytes), &open_opts) else {
        return LaterChanges {
            has_changes: true,
            allowed_by_locks: false,
            changes: Vec::new(),
            disallowed_reasons: vec!["signed revision could not be opened for comparison".into()],
        };
    };

    let diff = diff_revisions(&older, file);
    let mut disallowed_reasons = Vec::new();

    for change in &diff.changes {
        if let Some(reason) =
            check_change_against_locks(change, sig.certification, sig.field_lock.as_ref())
        {
            disallowed_reasons.push(reason);
        }
    }

    LaterChanges {
        has_changes: !diff.changes.is_empty(),
        allowed_by_locks: disallowed_reasons.is_empty(),
        changes: diff.changes,
        disallowed_reasons,
    }
}

fn check_change_against_locks(
    change: &RevisionChange,
    certification: Option<Certification>,
    field_lock: Option<&FieldLock>,
) -> Option<String> {
    match change {
        // Adding validation data (DSS/VRI), a document time stamp, or strictly unreferenced
        // trailing objects that leave the reachable document graph unchanged is permitted.
        RevisionChange::DssAndVri
        | RevisionChange::DocumentTimestampAdded { .. }
        | RevisionChange::UnusedObjectAdded { .. } => None,

        RevisionChange::SignatureAdded { field } => {
            if certification == Some(Certification::NoChanges) {
                return Some(format!(
                    "signature added in field '{field}' despite DocMDP NoChanges"
                ));
            }
            if let Some(lock) = field_lock
                && lock.locks(field)
            {
                return Some(format!("signature added in locked field '{field}'"));
            }
            None
        }

        RevisionChange::FormFieldChanged { field } => {
            if certification == Some(Certification::NoChanges) {
                return Some(format!(
                    "form field '{field}' changed despite DocMDP NoChanges"
                ));
            }
            if let Some(lock) = field_lock
                && lock.locks(field)
            {
                return Some(format!("locked form field '{field}' was modified"));
            }
            None
        }

        RevisionChange::AnnotationChanged { page } => match certification {
            Some(Certification::NoChanges | Certification::FillAndSign) => Some(format!(
                "annotations on page {} changed despite certification level",
                page + 1
            )),
            Some(Certification::AnnotateFillAndSign) | None => None,
        },

        RevisionChange::PageContentChanged { page } => {
            Some(format!("page {} content changed after signing", page + 1))
        }

        RevisionChange::PageCountChanged { before, after } => Some(format!(
            "page count changed from {before} to {after} after signing"
        )),

        RevisionChange::MetadataChanged => {
            if certification == Some(Certification::NoChanges) {
                Some("metadata changed despite DocMDP NoChanges".into())
            } else {
                Some("document metadata changed after signing".into())
            }
        }

        RevisionChange::CatalogEntryChanged { key } => {
            Some(format!("catalog entry /{key} changed after signing"))
        }

        RevisionChange::OtherObjectChanged { number } => {
            Some(format!("object {number} changed after signing"))
        }
    }
}

// =========================================================================
// Internal helpers
// =========================================================================

fn materialize_base(file: &File, password: Option<&str>) -> Result<File, ProtectError> {
    if !file.source().is_empty() && !file.is_changed() {
        return Ok(file.clone());
    }
    let mode = if file.source().is_empty() {
        WriteMode::Rewrite
    } else {
        WriteMode::Incremental
    };
    let bytes = write(
        file,
        &WriteOptions {
            mode,
            ..WriteOptions::default()
        },
    )?;
    open_with_password(bytes, password)
}

fn open_with_password(bytes: Vec<u8>, password: Option<&str>) -> Result<File, ProtectError> {
    let options = OpenOptions {
        password: password.map(str::to_owned),
        ..OpenOptions::default()
    };
    Ok(File::open(Arc::from(bytes), &options)?)
}

struct NewSignatureWidget<'a> {
    field_name: &'a str,
    sig_obj_ref: ObjRef,
    page_index: usize,
    pdf_rect: Rect,
    ap_ref: Option<ObjRef>,
    field_lock: Option<&'a FieldLock>,
    description: Option<&'a str>,
}

fn attach_new_signature_field(
    edit: &mut Edit,
    spec: &NewSignatureWidget<'_>,
) -> Result<ObjRef, ProtectError> {
    let page = edit.file().page(spec.page_index)?;
    let page_id = page.id().ok_or(ProtectError::Unsupported(
        "signing a file with inline page dictionary",
    ))?;

    let mut widget = Dict::new();
    widget.set("Type", Object::name("Annot"));
    widget.set("Subtype", Object::name("Widget"));
    widget.set("FT", Object::name("Sig"));
    widget.set("T", PdfString::from_text(spec.field_name));
    widget.set("V", spec.sig_obj_ref);
    widget.set("Rect", read::rect_object(spec.pdf_rect));
    // Print (4) | Locked (128) = 132.
    widget.set("F", 132);
    widget.set("P", page_id);
    if let Some(desc) = spec.description.filter(|s| !s.trim().is_empty()) {
        widget.set("Contents", PdfString::from_text(desc));
        widget.set("TU", PdfString::from_text(desc));
    }
    if let Some(ap_form) = spec.ap_ref {
        let mut ap = Dict::new();
        ap.set("N", ap_form);
        widget.set("AP", ap);
    }
    if let Some(lock) = spec.field_lock {
        widget.set("Lock", lock.to_dict("SigFieldLock", false));
    }
    let field_ref = edit.add(widget);

    // Add to page /Annots.
    let mut annots = read::array(edit.file(), page.dict(), "Annots");
    annots.push(field_ref.into());
    edit.update_dict(page_id, |dict| dict.set("Annots", annots))?;

    // Add to catalog /AcroForm /Fields.
    let mut acro = form(edit.file());
    let mut fields = read::array(edit.file(), &acro, "Fields");
    fields.push(field_ref.into());
    acro.set("Fields", fields);
    let acro_ref = edit
        .file()
        .root()
        .get("AcroForm")
        .and_then(Object::as_reference);
    match acro_ref {
        Some(id) => edit.set(id, acro),
        None => edit.update_root(|root| root.set("AcroForm", acro)),
    }

    Ok(field_ref)
}

/// Wires a visible signature widget into an existing `/StructTreeRoot` as a `Form` structure
/// element with an `/OBJR` child, assigns `/StructParent` on the widget, updates `/ParentTree`
/// and `/ParentTreeNextKey`, and ensures the target page specifies `/Tabs /S`.
fn tag_visible_signature_widget(
    edit: &mut Edit,
    widget_ref: ObjRef,
    page_index: usize,
    description: &str,
) -> Result<(), ProtectError> {
    let snap = edit.file().clone();
    let root = snap.root();
    let Some(mut sr_dict) = snap.get(&root, "StructTreeRoot").as_dict().cloned() else {
        return Ok(());
    };
    let page = snap.page(page_index)?;
    let Some(page_id) = page.id() else {
        return Ok(());
    };

    // Ensure `/Tabs /S` on the page holding the visible signature annotation (ISO 14289-1, 7.18.3).
    if read::name(&snap, page.dict(), "Tabs").as_deref() != Some("S") {
        edit.update_dict(page_id, |d| d.set("Tabs", Object::name("S")))?;
    }

    // Do not duplicate if the existing signature field was already tagged via `/OBJR`.
    if struct_tree_references_annot(&snap, &sr_dict, widget_ref.number) {
        return Ok(());
    }

    let (sr_ref, sr_was_inline) = match root.get("StructTreeRoot").and_then(Object::as_reference) {
        Some(r) if snap.object(r).as_dict().is_some() => (r, false),
        _ => (edit.allocate(), true),
    };

    // Attach inside the top-level `Document` element when present so PDF/UA-2's single-root
    // `Document` invariant and PDF/UA-1 hierarchy both stay valid.
    let single_doc_ref = sr_dict
        .get("K")
        .and_then(Object::as_reference)
        .filter(|&r| {
            snap.object(r)
                .as_dict()
                .and_then(|d| read::name(&snap, d, "S"))
                .is_some_and(|s| matches!(s.as_str(), "Document" | "Part" | "Sect"))
        });

    let (attach_parent, inherited_ns) = match single_doc_ref {
        Some(doc_ref) => {
            let ns = snap
                .object(doc_ref)
                .as_dict()
                .and_then(|d| d.get("NS").cloned());
            (doc_ref, ns)
        }
        None => (sr_ref, None),
    };

    let mut objr = Dict::new();
    objr.set("Type", Object::name("OBJR"));
    objr.set("Pg", page_id);
    objr.set("Obj", widget_ref);

    let mut form_elem = Dict::new();
    form_elem.set("Type", Object::name("StructElem"));
    form_elem.set("S", Object::name("Form"));
    form_elem.set("P", attach_parent);
    form_elem.set("Pg", page_id);
    if !description.trim().is_empty() {
        form_elem.set("Alt", PdfString::from_text(description));
    }
    if let Some(ns) = inherited_ns {
        form_elem.set("NS", ns);
    }
    form_elem.set("K", objr);
    let form_elem_ref = edit.add(form_elem);

    if let Some(doc_ref) = single_doc_ref {
        let mut kids: Vec<Object> = match snap
            .object(doc_ref)
            .as_dict()
            .and_then(|d| d.get("K").cloned())
        {
            Some(Object::Array(arr)) => Vec::clone(&arr),
            Some(single) => vec![single],
            None => Vec::new(),
        };
        kids.push(Object::Reference(form_elem_ref));
        edit.update_dict(doc_ref, |d| {
            if kids.len() == 1 {
                d.set("K", kids.remove(0));
            } else {
                d.set("K", kids);
            }
        })?;
    } else {
        let mut kids: Vec<Object> = match sr_dict.get("K").cloned() {
            Some(Object::Array(arr)) => Vec::clone(&arr),
            Some(single) => vec![single],
            None => Vec::new(),
        };
        kids.push(Object::Reference(form_elem_ref));
        if kids.len() == 1 {
            sr_dict.set("K", kids.remove(0));
        } else {
            sr_dict.set("K", kids);
        }
    }

    // Allocate a fresh `/StructParent` key in `/ParentTree` and write it onto the widget.
    let mut pt_entries = sr_dict
        .get("ParentTree")
        .map(|pt| read_number_tree(&snap, pt))
        .unwrap_or_default();
    let mut next_key = snap
        .get(&sr_dict, "ParentTreeNextKey")
        .as_int()
        .unwrap_or(0)
        .max(0);
    for &(k, _) in &pt_entries {
        if k >= next_key {
            next_key = k.saturating_add(1);
        }
    }
    pt_entries.push((next_key, Object::Reference(form_elem_ref)));
    let new_pt_obj = write_number_tree(edit, pt_entries);
    let new_pt_ref = match new_pt_obj {
        Object::Reference(r) => r,
        other => edit.add(other),
    };

    edit.update_dict(widget_ref, |d| d.set("StructParent", next_key))?;
    sr_dict.set("ParentTree", new_pt_ref);
    sr_dict.set("ParentTreeNextKey", next_key.saturating_add(1));
    edit.set(sr_ref, sr_dict);
    if sr_was_inline {
        edit.update_root(|r| r.set("StructTreeRoot", sr_ref));
    }

    Ok(())
}

fn struct_tree_references_annot(file: &File, sr_dict: &Dict, annot_num: u32) -> bool {
    let mut visited = HashSet::new();
    let mut stack: Vec<(Object, usize)> = Vec::new();
    if let Some(k) = sr_dict.get("K") {
        stack.push((k.clone(), 0));
    }
    while let Some((item, depth)) = stack.pop() {
        if depth >= 256 {
            continue;
        }
        if let Some(r) = item.as_reference()
            && !visited.insert(r.number)
        {
            continue;
        }
        match file.resolve(&item) {
            Object::Array(items) => {
                for child in items.iter() {
                    stack.push((child.clone(), depth + 1));
                }
            }
            Object::Dict(dict) => {
                if read::name(file, &dict, "Type").as_deref() == Some("OBJR")
                    && dict
                        .get("Obj")
                        .and_then(Object::as_reference)
                        .is_some_and(|r| r.number == annot_num)
                {
                    return true;
                }
                if let Some(k) = dict.get("K") {
                    stack.push((k.clone(), depth + 1));
                }
            }
            _ => {}
        }
    }
    false
}

fn set_sig_flags(edit: &mut Edit, flags: i64) {
    let mut acro = form(edit.file());
    acro.set("SigFlags", flags);
    let acro_ref = edit
        .file()
        .root()
        .get("AcroForm")
        .and_then(Object::as_reference);
    match acro_ref {
        Some(id) => edit.set(id, acro),
        None => edit.update_root(|root| root.set("AcroForm", acro)),
    }
}

fn next_signature_name(fields: &[Field], prefix: &str) -> String {
    let used: HashSet<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    for n in 1..1_000_000_usize {
        let candidate = format!("{prefix}{n}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
    }
    format!("{prefix}_new")
}

/// Locates the placeholder `/ByteRange` and `/Contents` inside `sig_ref` written after
/// `search_from`, patches `/ByteRange` in-place, and returns `(contents_lt, contents_after_gt)`.
fn patch_byte_range(
    written: &mut [u8],
    search_from: usize,
    sig_ref: ObjRef,
) -> Result<(usize, usize), ProtectError> {
    let header = format!("{} {} obj", sig_ref.number, sig_ref.generation);
    let header_bytes = header.as_bytes();
    let tail = written
        .get(search_from..)
        .ok_or(ProtectError::InvalidInput("cannot locate signature object"))?;
    let rel_obj = tail
        .windows(header_bytes.len())
        .enumerate()
        .find(|&(i, w)| {
            w == header_bytes
                && (i == 0 || matches!(tail[i - 1], b'\n' | b'\r'))
                && tail
                    .get(i + header_bytes.len())
                    .is_some_and(|b| b.is_ascii_whitespace())
        })
        .map(|(i, _)| i)
        .ok_or(ProtectError::InvalidInput(
            "signature object header not found",
        ))?;
    let obj_start = search_from + rel_obj;
    let rel_end = written[obj_start..]
        .windows(6)
        .enumerate()
        .find(|&(i, w)| {
            w == b"endobj"
                && (i == 0 || written[obj_start + i - 1].is_ascii_whitespace())
                && written
                    .get(obj_start + i + 6)
                    .is_none_or(u8::is_ascii_whitespace)
        })
        .map(|(i, _)| i)
        .ok_or(ProtectError::InvalidInput(
            "signature object endobj not found",
        ))?;
    let obj_end = obj_start + rel_end;
    let obj_slice = &written[obj_start..obj_end];

    let rel_br = obj_slice
        .windows(PLACEHOLDER_BYTE_RANGE.len())
        .position(|w| w == PLACEHOLDER_BYTE_RANGE)
        .ok_or(ProtectError::InvalidInput(
            "placeholder /ByteRange not found",
        ))?;
    let br_start = obj_start + rel_br;

    const CONTENTS_KEY: &[u8] = b"/Contents<";
    let rel_contents = obj_slice
        .windows(CONTENTS_KEY.len())
        .position(|w| w == CONTENTS_KEY)
        .ok_or(ProtectError::InvalidInput(
            "placeholder /Contents not found",
        ))?;
    let contents_lt = obj_start + rel_contents + b"/Contents".len();
    let rel_gt = written[contents_lt..obj_end]
        .iter()
        .position(|&b| b == b'>')
        .ok_or(ProtectError::InvalidInput(
            "unterminated /Contents hex string",
        ))?;
    let contents_after_gt = contents_lt + rel_gt + 1;

    let after_len = written
        .len()
        .checked_sub(contents_after_gt)
        .ok_or(ProtectError::InvalidInput("invalid /ByteRange length"))?;
    let formatted = format!("[0 {contents_lt} {contents_after_gt} {after_len}");
    let width = PLACEHOLDER_BYTE_RANGE.len();
    if formatted.len() + 1 > width {
        return Err(ProtectError::LimitExceeded(
            "file exceeds /ByteRange placeholder width",
        ));
    }
    let mut replacement = vec![b' '; width];
    replacement[..formatted.len()].copy_from_slice(formatted.as_bytes());
    replacement[width - 1] = b']';
    written[br_start..br_start + width].copy_from_slice(&replacement);

    Ok((contents_lt, contents_after_gt))
}

/// Writes `der` as uppercase hex into `written[contents_lt + 1 .. contents_after_gt - 1]`,
/// leaving trailing zeros for any remaining reserved space.
fn write_contents_hex(
    written: &mut [u8],
    contents_lt: usize,
    contents_after_gt: usize,
    der: &[u8],
) -> Result<(), ProtectError> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let hex_slice = &mut written[contents_lt + 1..contents_after_gt - 1];
    let capacity = hex_slice.len() / 2;
    if der.len() > capacity {
        return Err(ProtectError::SignatureTooLarge { needed: der.len() });
    }
    hex_slice.fill(b'0');
    for (index, &byte) in der.iter().enumerate() {
        hex_slice[index * 2] = HEX[usize::from(byte >> 4)];
        hex_slice[index * 2 + 1] = HEX[usize::from(byte & 0x0F)];
    }
    Ok(())
}

fn current_unix_time() -> i64 {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        0
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_secs()).ok())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::chain::{ChainEnd, ChainProblem};
    use super::super::testing;
    use super::*;
    use crate::protect::testing::page_file;
    use crate::syntax::Stream;

    fn test_root() -> Certificate {
        Certificate::from_bytes(&testing::authority().certificate).expect("root cert")
    }

    #[test]
    fn signs_pades_bb_bt_lt_lta_and_verifies_facts() {
        let doc = page_file("", "BT ET", "");
        let signer = testing::signer();
        let root = test_root();

        // 1. PAdES B-B with visible appearance and certification (FillAndSign).
        let opts = SignOptions {
            level: SignatureLevel::PadesBB,
            certification: Some(Certification::FillAndSign),
            appearance: Some(VisibleAppearance::new(
                0,
                Rect::new(10.0, 10.0, 180.0, 50.0),
            )),
            reason: Some("Contract approval".into()),
            location: Some("London".into()),
            signing_time: Some(testing::NOW),
            ..SignOptions::default()
        };
        let signed = sign_document(&doc, &signer, &opts).expect("signs B-B");

        // Verify WITHOUT roots: never claims trusted; chain ends at UnknownRoot.
        let no_roots = verify(
            &signed,
            &VerifyOptions {
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert_eq!(no_roots.len(), 1);
        let r0 = &no_roots[0];
        assert_eq!(r0.subfilter, "ETSI.CAdES.detached");
        assert!(r0.digest_matches);
        assert_eq!(r0.signature_check, SignatureCheck::Valid);
        assert_eq!(r0.coverage, ByteRangeCoverage::WholeFile);
        assert_eq!(r0.certification, Some(Certification::FillAndSign));
        assert!(!r0.chain.as_ref().expect("chain").leads_to_supplied_root());
        assert_eq!(r0.chain.as_ref().expect("chain").end, ChainEnd::UnknownRoot);
        assert!(!r0.warnings.is_empty());

        // Verify WITH caller-supplied root.
        let with_root = verify(
            &signed,
            &VerifyOptions {
                roots: vec![root.clone()],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert!(
            with_root[0]
                .chain
                .as_ref()
                .expect("chain")
                .leads_to_supplied_root()
        );
        assert!(with_root[0].later_changes.allowed_by_locks);
        assert!(!with_root[0].later_changes.has_changes);

        // 2. PAdES B-LTA (B-T + DSS/VRI + DocTimeStamp).
        let lta_opts = SignOptions {
            level: SignatureLevel::PadesLta,
            signing_time: Some(testing::NOW),
            timestamps: Some(&testing::TestAuthority),
            validation: Some(&testing::TestAuthority),
            ..SignOptions::default()
        };
        let lta = sign_document(&doc, &signer, &lta_opts).expect("signs LTA");
        let lta_reports = verify(
            &lta,
            &VerifyOptions {
                roots: vec![root],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies LTA");
        assert_eq!(lta_reports.len(), 2);
        let sig_rep = &lta_reports[0];
        let ts_rep = &lta_reports[1];
        assert!(sig_rep.digest_matches);
        assert_eq!(sig_rep.signature_check, SignatureCheck::Valid);
        assert!(sig_rep.timestamp.as_ref().expect("B-T ts").digest_matches);
        assert!(
            sig_rep
                .chain
                .as_ref()
                .expect("chain")
                .leads_to_supplied_root()
        );
        // DSS/VRI and DocTimeStamp added after the signature are allowed later changes!
        assert!(sig_rep.later_changes.has_changes);
        assert!(
            sig_rep.later_changes.allowed_by_locks,
            "{:?}",
            sig_rep.later_changes
        );

        assert!(ts_rep.is_document_timestamp);
        assert!(ts_rep.digest_matches);
        assert_eq!(ts_rep.signature_check, SignatureCheck::Valid);
        assert_eq!(ts_rep.coverage, ByteRangeCoverage::WholeFile);
    }

    #[test]
    fn detects_tampering_and_disallowed_post_signing_changes() {
        let doc = page_file("", "BT ET", "");
        let signer = testing::signer();
        let root = test_root();

        let signed = sign_document(
            &doc,
            &signer,
            &SignOptions {
                certification: Some(Certification::NoChanges),
                signing_time: Some(testing::NOW),
                ..SignOptions::default()
            },
        )
        .expect("signs");

        // Signing again after NoChanges certification is refused.
        assert!(matches!(
            sign_document(
                &signed,
                &signer,
                &SignOptions {
                    signing_time: Some(testing::NOW),
                    ..SignOptions::default()
                }
            ),
            Err(ProtectError::Locked(_))
        ));

        // Flip a byte in the signed portion -> digest mismatch.
        let mut tampered = signed.source().to_vec();
        let pos = tampered
            .windows(5)
            .position(|w| w == b"BT ET")
            .expect("content");
        tampered[pos] = b'X';
        let tampered_file =
            File::open(Arc::from(tampered), &OpenOptions::default()).expect("opens");
        let rep = verify(
            &tampered_file,
            &VerifyOptions {
                roots: vec![root.clone()],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert!(!rep[0].digest_matches);

        // Append an incremental update modifying page content -> allowed_by_locks is false.
        let mut edit = Edit::new(&signed);
        let new_stream = edit.add(Stream::new(Dict::new(), b"0 g".to_vec()));
        let page_id = signed.page(0).expect("page").id().expect("id");
        edit.update_dict(page_id, |dict| dict.set("Contents", new_stream))
            .expect("updates page");
        let modified_bytes = write(
            &edit.commit(),
            &WriteOptions {
                mode: WriteMode::Incremental,
                ..WriteOptions::default()
            },
        )
        .expect("writes");
        let modified =
            File::open(Arc::from(modified_bytes), &OpenOptions::default()).expect("opens");
        let rep = verify(
            &modified,
            &VerifyOptions {
                roots: vec![root],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert!(rep[0].digest_matches);
        assert!(rep[0].later_changes.has_changes);
        assert!(!rep[0].later_changes.allowed_by_locks);
    }

    #[test]
    fn expired_certificate_and_signature_clearing_and_field_locks() {
        let doc = page_file("", "BT ET", "");
        let expired = testing::expired_signer();
        let signed = sign_document(
            &doc,
            &expired,
            &SignOptions {
                field_name: Some("SigA".into()),
                field_lock: Some(FieldLock::Include(vec!["LockedField".into()])),
                signing_time: Some(testing::NOW),
                ..SignOptions::default()
            },
        )
        .expect("signs");

        let report = verify_signature(
            &signed,
            "SigA",
            &VerifyOptions {
                roots: vec![test_root()],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert!(
            report
                .chain
                .as_ref()
                .expect("chain")
                .problems
                .contains(&ChainProblem::Expired { index: 0 })
        );
        assert_eq!(
            report.field_lock,
            Some(FieldLock::Include(vec!["LockedField".into()]))
        );

        let cleared = clear_signature(&signed, "SigA").expect("clears");
        let remaining = verify(&cleared, &VerifyOptions::default()).expect("verifies");
        assert!(remaining.is_empty());
    }

    #[test]
    fn signature_too_large_reports_needed_bytes() {
        let doc = page_file("", "BT ET", "");
        let signer = testing::signer();
        // Craft a tiny reserved buffer directly via internal check.
        let mut buf = vec![b'0'; 20];
        buf[0] = b'<';
        buf[19] = b'>';
        let err = write_contents_hex(&mut buf, 0, 20, &[1_u8; 50]);
        assert!(matches!(
            err,
            Err(ProtectError::SignatureTooLarge { needed: 50 })
        ));
        // Normal default reserved size succeeds.
        assert!(sign_document(&doc, &signer, &SignOptions::default()).is_ok());
    }

    #[test]
    fn pades_lt_and_lta_reject_missing_or_empty_validation_material() {
        use crate::protect::ValidationRequest;
        use crate::protect::error::ExternalError;

        struct EmptyValidation;
        impl ValidationSource for EmptyValidation {
            fn fetch(&self, _request: &ValidationRequest) -> Result<Vec<u8>, ExternalError> {
                Err("no network".into())
            }
        }

        let doc = page_file("", "BT ET", "");
        let signer = testing::signer();

        // Missing ValidationSource for B-LT must return an error rather than writing B-B.
        let err_none = sign_document(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesLt,
                signing_time: Some(testing::NOW),
                timestamps: Some(&testing::TestAuthority),
                validation: None,
                ..SignOptions::default()
            },
        );
        assert!(matches!(err_none, Err(ProtectError::InvalidInput(_))));

        // ValidationSource returning zero OCSP/CRL/issuer material with no existing DSS must fail.
        let err_empty = sign_document(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesLt,
                signing_time: Some(testing::NOW),
                timestamps: Some(&testing::TestAuthority),
                validation: Some(&EmptyValidation),
                ..SignOptions::default()
            },
        );
        assert!(matches!(err_empty, Err(ProtectError::InvalidInput(_))));
    }

    #[test]
    fn untrusted_timestamp_does_not_anchor_expired_signer_certificate() {
        let doc = page_file("", "BT ET", "");
        // Expired signer certificate: valid way in the past (before NOW), expired at NOW and today.
        let expired = testing::expired_signer();
        let signed = sign_document(
            &doc,
            &expired,
            &SignOptions {
                level: SignatureLevel::PadesBT,
                signing_time: Some(1_580_000_000),
                timestamps: Some(&testing::TestAuthority),
                ..SignOptions::default()
            },
        )
        .expect("signs B-T");

        // Supplying signer root in `roots` while `timestamp_roots` is empty means the TSA chain is
        // NOT trusted (`ChainEnd::UnknownRoot`), so `genTime` must NOT make the expired cert valid!
        let reports = verify(
            &signed,
            &VerifyOptions {
                roots: vec![test_root()],
                timestamp_roots: Some(Vec::new()),
                validation_time: None,
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert_eq!(reports.len(), 1);
        let rep = &reports[0];
        let chain = rep.chain.as_ref().expect("signer chain");
        assert!(
            chain.problems.contains(&ChainProblem::Expired { index: 0 }),
            "expired signer cert must not be rescued by untrusted TSA: {:?}",
            chain.problems
        );
        assert!(
            rep.warnings.iter().any(|w| w.contains("not trusted")),
            "expected untrusted TSA warning, got {:?}",
            rep.warnings
        );
    }

    #[test]
    fn backdated_claimed_signing_time_never_rescues_expired_certificate() {
        let doc = page_file("", "BT ET", "");
        let expired = testing::expired_signer();
        // Backdate /M inside the expired certificate's historical validity window (NOW - 1.5*YEAR).
        let backdated = testing::NOW - (3 * testing::YEAR) / 2;
        let signed = sign_document(
            &doc,
            &expired,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                signing_time: Some(backdated),
                ..SignOptions::default()
            },
        )
        .expect("signs B-B with backdated /M");

        // With validation_time: None and no trusted RFC 3161 timestamp, validation_time must fall
        // back to current_unix_time() rather than trusting /M.
        let reports = verify(
            &signed,
            &VerifyOptions {
                roots: vec![test_root()],
                validation_time: None,
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert_eq!(reports.len(), 1);
        let rep = &reports[0];
        assert_eq!(rep.claimed_signing_time, Some(backdated));
        assert!(rep.validation_time > backdated);
        let chain = rep.chain.as_ref().expect("chain");
        assert!(
            chain.problems.contains(&ChainProblem::Expired { index: 0 }),
            "backdated /M must not rescue expired certificate: {:?}",
            chain.problems
        );
        assert!(!chain.leads_to_supplied_root());
    }

    #[test]
    fn expired_tsa_cannot_validate_itself_via_backdated_gentime() {
        use super::super::asn1;
        use super::super::oid;
        use crate::protect::error::ExternalError;

        struct BackdatedExpiredTsa;
        impl TimestampSource for BackdatedExpiredTsa {
            fn timestamp(&self, request: &[u8]) -> Result<Vec<u8>, ExternalError> {
                let usage = asn1::sequence([asn1::oid(oid::USE_TIMESTAMPING)]);
                let ext = testing::extension(oid::EXTENDED_KEY_USAGE, &usage);
                // TSA certificate expired a year before NOW (valid 2024..2025).
                let tsa_cert = testing::issue(
                    ("Expired Clock", 41),
                    testing::ROOT,
                    (
                        testing::NOW - 2 * testing::YEAR,
                        testing::NOW - testing::YEAR,
                    ),
                    vec![ext],
                );
                // Self-asserted genTime backdated into 2024-06-01 (within TSA's old window).
                testing::custom_timestamp_response(request, &tsa_cert, b"20240601000000Z")
            }
        }

        let doc = page_file("", "BT ET", "");
        let expired_signer = testing::expired_signer();

        // 1. B-T signature with expired TSA backdating genTime: TSA chain evaluated at current
        // clock fails with Expired, so the expired signer cert is NOT rescued.
        let signed_bt = sign_document(
            &doc,
            &expired_signer,
            &SignOptions {
                level: SignatureLevel::PadesBT,
                signing_time: Some(testing::NOW - (3 * testing::YEAR) / 2),
                timestamps: Some(&BackdatedExpiredTsa),
                ..SignOptions::default()
            },
        )
        .expect("signs B-T");
        let bt_reports = verify(
            &signed_bt,
            &VerifyOptions {
                roots: vec![test_root()],
                validation_time: None,
                ..VerifyOptions::default()
            },
        )
        .expect("verifies B-T");
        let bt = &bt_reports[0];
        let ts_chain = bt
            .timestamp
            .as_ref()
            .expect("ts report")
            .chain
            .as_ref()
            .expect("tsa chain");
        assert!(
            ts_chain
                .problems
                .contains(&ChainProblem::Expired { index: 0 })
        );
        assert!(!ts_chain.leads_to_supplied_root());
        let signer_chain = bt.chain.as_ref().expect("signer chain");
        assert!(
            signer_chain
                .problems
                .contains(&ChainProblem::Expired { index: 0 })
        );

        // 2. Standalone DocTimeStamp from expired TSA backdating genTime: outermost DocTimeStamp
        // is evaluated at current clock, NOT its self-asserted genTime.
        let doc_ts = add_document_timestamp(&doc, &BackdatedExpiredTsa, 16_384, None)
            .expect("adds DocTimeStamp");
        let ts_reports = verify(
            &doc_ts,
            &VerifyOptions {
                roots: vec![test_root()],
                validation_time: None,
                ..VerifyOptions::default()
            },
        )
        .expect("verifies DocTimeStamp");
        assert_eq!(ts_reports.len(), 1);
        let tsa = ts_reports[0].chain.as_ref().expect("DocTS chain");
        assert!(tsa.problems.contains(&ChainProblem::Expired { index: 0 }));
        assert!(!tsa.leads_to_supplied_root());
    }

    #[test]
    fn missing_signed_attrs_ties_digest_matches_to_signature_validity() {
        use super::super::asn1::{self, INTEGER, SEQUENCE, SET, context, encode};
        use super::super::oid;

        let doc = page_file("", "BT ET", "");
        let signer = testing::signer();
        let signed = sign_document(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                signing_time: Some(testing::NOW),
                ..SignOptions::default()
            },
        )
        .expect("signs");

        // Replace /Contents with a CMS SignedData whose SignerInfo has NO signedAttrs and an
        // invalid signature -> digest_matches MUST be false, not default to true.
        let leaf = &signer.certificates()[0];
        let issuer = asn1::sequence([
            leaf.issuer_name().to_vec(),
            encode(INTEGER, leaf.serial_bytes()),
        ]);
        let signer_info = asn1::join(
            SEQUENCE,
            vec![
                asn1::integer(&[1]),
                issuer,
                DigestAlgorithm::Sha256.identifier(),
                signer.algorithm().identifier(),
                asn1::octets(&[0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01]),
            ],
        );
        let message = asn1::sequence([
            asn1::integer(&[1]),
            encode(SET, &DigestAlgorithm::Sha256.identifier()),
            asn1::sequence([asn1::oid(oid::DATA)]),
            asn1::set_of(context(0), vec![leaf.der().to_vec()]),
            encode(SET, &signer_info),
        ]);
        let cms = asn1::sequence([asn1::oid(oid::SIGNED_DATA), encode(context(0), &message)]);

        let mut bytes = signed.source().to_vec();
        let needle = b"/Contents<";
        let pos = bytes
            .windows(needle.len())
            .position(|w| w == needle)
            .expect("Contents");
        let lt = pos + b"/Contents".len();
        let gt = bytes[lt..]
            .iter()
            .position(|&b| b == b'>')
            .map(|r| lt + r)
            .expect(">");
        write_contents_hex(&mut bytes, lt, gt + 1, &cms).expect("writes hex");

        let mutated = File::open(Arc::from(bytes), &OpenOptions::default()).expect("opens");
        let reports = verify(
            &mutated,
            &VerifyOptions {
                roots: vec![test_root()],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].signature_check, SignatureCheck::Invalid);
        assert!(!reports[0].digest_matches);
    }

    #[test]
    fn unused_trailing_object_after_signing_remains_valid_while_overlay_attack_fails() {
        let doc = page_file("", "BT /F1 12 Tf (Original) Tj ET", "");
        let signer = testing::signer();
        let root = test_root();
        let signed = sign_document(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                certification: Some(Certification::NoChanges),
                signing_time: Some(testing::NOW),
                ..SignOptions::default()
            },
        )
        .expect("signs");

        // 1. Append a harmless incremental update containing ONLY a new unreferenced object.
        let mut harmless_edit = Edit::new(&signed);
        let unused_id = harmless_edit.add({
            let mut d = Dict::new();
            d.set("Note", PdfString::from_text("unused trailing object"));
            d
        });
        let with_unused_bytes = write(
            &harmless_edit.commit(),
            &WriteOptions {
                mode: WriteMode::Incremental,
                ..WriteOptions::default()
            },
        )
        .expect("writes incremental");
        let with_unused =
            File::open(Arc::from(with_unused_bytes), &OpenOptions::default()).expect("opens");
        let reports = verify(
            &with_unused,
            &VerifyOptions {
                roots: vec![root.clone()],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].signature_check, SignatureCheck::Valid);
        assert!(reports[0].digest_matches);
        assert!(
            reports[0].later_changes.allowed_by_locks,
            "unused trailing object must remain allowed: {:?}",
            reports[0].later_changes
        );
        assert_eq!(
            reports[0].later_changes.changes,
            vec![RevisionChange::UnusedObjectAdded {
                number: unused_id.number
            }]
        );
        assert!(
            reports[0]
                .warnings
                .iter()
                .any(|w| w.contains("unused unreferenced object")),
            "expected informational warning, got {:?}",
            reports[0].warnings
        );

        // 2. Append a malicious incremental overlay modifying page 0's content stream.
        let mut attack_edit = Edit::new(&signed);
        let overlay = attack_edit.add(Stream::new(
            Dict::new(),
            b"q 1 1 1 rg 0 0 612 792 re f Q".to_vec(),
        ));
        let page0 = signed.page(0).expect("page 0");
        let page0_id = page0.id().expect("page 0 id");
        let existing_contents = page0.dict().get("Contents").cloned().expect("contents");
        attack_edit
            .update_dict(page0_id, |d| {
                d.set(
                    "Contents",
                    vec![existing_contents, Object::Reference(overlay)],
                );
            })
            .expect("updates page 0");
        let attacked_bytes = write(
            &attack_edit.commit(),
            &WriteOptions {
                mode: WriteMode::Incremental,
                ..WriteOptions::default()
            },
        )
        .expect("writes attack");
        let attacked =
            File::open(Arc::from(attacked_bytes), &OpenOptions::default()).expect("opens");
        let attack_reports = verify(
            &attacked,
            &VerifyOptions {
                roots: vec![root],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies attack");
        assert_eq!(attack_reports.len(), 1);
        assert!(
            !attack_reports[0].later_changes.allowed_by_locks,
            "overlay attack must be rejected: {:?}",
            attack_reports[0].later_changes
        );
    }

    #[test]
    fn signing_with_expired_or_future_certificate_records_structured_warning() {
        let doc = page_file("", "BT /F1 12 Tf (Contract) Tj ET", "");
        let signer = testing::signer();

        // 1. Inside validity window -> zero warnings.
        let valid = sign_document_with_report(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                signing_time: Some(testing::NOW),
                ..SignOptions::default()
            },
        )
        .expect("signs with valid cert");
        assert!(
            valid.warnings.is_empty(),
            "valid cert must emit no warnings, got {:?}",
            valid.warnings
        );

        // 2. Past `not_after` -> expired certificate warning in both `SignResult` and diagnostics.
        let expired = sign_document_with_report(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                signing_time: Some(testing::NOW + 2 * testing::YEAR),
                ..SignOptions::default()
            },
        )
        .expect("signs with expired cert");
        assert!(
            expired
                .warnings
                .iter()
                .any(|w| w.contains("signing certificate") && w.contains("expired on")),
            "expected expired certificate warning, got {:?}",
            expired.warnings
        );
        let diags = expired.file.diagnostics().take();
        assert!(
            diags.iter().any(|w| w.contains("expired on")),
            "expected expired warning in File::diagnostics, got {diags:?}"
        );

        // 3. Before `not_before` -> not-yet-valid certificate warning.
        let not_yet_valid = sign_document_with_report(
            &doc,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                signing_time: Some(testing::NOW - 2 * testing::YEAR),
                ..SignOptions::default()
            },
        )
        .expect("signs with not-yet-valid cert");
        assert!(
            not_yet_valid
                .warnings
                .iter()
                .any(|w| w.contains("signing certificate") && w.contains("not yet valid until")),
            "expected not-yet-valid certificate warning, got {:?}",
            not_yet_valid.warnings
        );
    }

    #[test]
    fn visible_signature_on_tagged_pdfua1_tags_form_objr_contents_and_stays_conformant() {
        use crate::writer::{Conformance, PdfUaLevel, XmpPacket, check_conformance};

        let mut edit = Edit::new(&File::empty());
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            read::rect_object(Rect::new(0.0, 0.0, 612.0, 792.0)),
        );
        let stm_ref = edit.add(Stream::new(Dict::new(), b"/Artifact BMC q Q EMC".to_vec()));
        page.set("Contents", stm_ref);
        let _ = edit.insert_page(0, page).expect("page 0");

        let sr_ref = edit.allocate();
        let doc_ref = edit.allocate();
        let mut doc_elem = Dict::new();
        doc_elem.set("Type", Object::name("StructElem"));
        doc_elem.set("S", Object::name("Document"));
        doc_elem.set("P", sr_ref);
        edit.set(doc_ref, doc_elem);

        let pt_obj = write_number_tree(&mut edit, Vec::new());
        let pt_ref = edit.add(pt_obj);
        let mut sr = Dict::new();
        sr.set("Type", Object::name("StructTreeRoot"));
        sr.set("K", doc_ref);
        sr.set("ParentTree", pt_ref);
        sr.set("ParentTreeNextKey", 0_i64);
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
        xmp.title = Some("Signed Accessible Document".to_owned());
        xmp.pdfua_part = Some(1);
        xmp.write_to_edit(&mut edit);

        let base_bytes = write(&edit.commit(), &WriteOptions::default()).expect("writes base");
        let base = File::open(Arc::from(base_bytes), &OpenOptions::default()).expect("opens base");

        let signer = testing::signer();
        let signed = sign_document(
            &base,
            &signer,
            &SignOptions {
                level: SignatureLevel::PadesBB,
                appearance: Some(VisibleAppearance::new(
                    0,
                    Rect::new(36.0, 36.0, 240.0, 100.0),
                )),
                reason: Some("Approved".to_owned()),
                signing_time: Some(testing::NOW),
                ..SignOptions::default()
            },
        )
        .expect("visibly signs tagged PDF/UA-1");

        // 1. Cryptographic signature verifies cleanly over the entire signed file.
        let verify_reports = verify(
            &signed,
            &VerifyOptions {
                roots: vec![test_root()],
                validation_time: Some(testing::NOW),
                ..VerifyOptions::default()
            },
        )
        .expect("verifies");
        assert_eq!(verify_reports.len(), 1);
        assert!(verify_reports[0].digest_matches);
        assert_eq!(verify_reports[0].signature_check, SignatureCheck::Valid);
        assert_eq!(verify_reports[0].coverage, ByteRangeCoverage::WholeFile);

        // 2. Visible widget has /Contents, /TU, /StructParent, /Tabs /S, and Form /OBJR in /ParentTree.
        let base_p0_id = base.page(0).expect("base page 0").id();
        let p0 = signed.page(0).expect("page 0");
        assert_eq!(p0.id(), base_p0_id);
        assert_eq!(read::name(&signed, p0.dict(), "Tabs").as_deref(), Some("S"));
        let annots = read::array(&signed, p0.dict(), "Annots");
        assert_eq!(annots.len(), 1);
        let w_ref = annots[0].as_reference().expect("widget ref");
        let w_dict = signed
            .object(w_ref)
            .as_dict()
            .cloned()
            .expect("widget dict");
        let contents = read::text(&signed, &w_dict, "Contents").expect("/Contents");
        assert!(contents.contains("Digital signature"), "got {contents:?}");
        let sp = read::int(&signed, &w_dict, "StructParent").expect("/StructParent");

        let clean_sr = signed
            .get(&signed.root(), "StructTreeRoot")
            .as_dict()
            .cloned()
            .expect("StructTreeRoot");
        let pt = read_number_tree(&signed, clean_sr.get("ParentTree").expect("ParentTree"));
        let form_ref = pt
            .iter()
            .find(|(k, _)| *k == sp)
            .and_then(|(_, v)| v.as_reference())
            .expect("ParentTree Form entry");
        let form_dict = signed
            .object(form_ref)
            .as_dict()
            .cloned()
            .expect("Form StructElem");
        assert_eq!(
            read::name(&signed, &form_dict, "S").as_deref(),
            Some("Form")
        );
        let objr = signed
            .get(&form_dict, "K")
            .as_dict()
            .cloned()
            .expect("OBJR dict");
        assert_eq!(read::name(&signed, &objr, "Type").as_deref(), Some("OBJR"));
        assert_eq!(objr.get("Obj").and_then(Object::as_reference), Some(w_ref));

        // 3. Visibly signed PDF/UA-1 passes conformance with 0 violations!
        let ua_rep = check_conformance(&signed, Conformance::pdf_ua(PdfUaLevel::Ua1));
        assert!(
            ua_rep.violations.is_empty(),
            "visibly signed PDF/UA-1 must have 0 violations: {:?}",
            ua_rep.violations
        );
    }
}
