//! Extended `PDF` security and progressive loading features:
//!
//! - **`ISO/TS 32004` `MAC` integrity code (`E-59`):** [`MacLocation`], [`PdfMacInfo`],
//!   [`compute_pdf_mac`], [`embed_pdf_mac`], and [`verify_pdf_mac`].
//! - **`X.509` `/PubSec` certificate encryption (`E-60`):** [`PubSecRecipient`], [`RecipientKey`],
//!   [`RecipientEnvelope`], [`EncryptMetadataPolicy`], [`PubSecOptions`],
//!   [`encrypt_for_certificates`], and [`decrypt_with_recipient_key`].
//! - **`/EFF` deferred attachment authentication (`E-61`):** [`AttachmentAuthHandler`],
//!   [`ProtectedAttachmentOptions`], [`attach_protected_file`], and [`read_protected_attachment`].
//! - **Library-level progressive byte-range loader (`E-90`):** [`ProgressiveOutcome`] and
//!   [`ProgressivePdfLoader`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use hmac::{Hmac, KeyInit, Mac};
use pbkdf2::pbkdf2_hmac;
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, Generate, PrivateKey as RsaPrivateKey, PublicKey as RsaPublicKey};
use rupdf_codec::crypto::{
    Padding, aes_cbc_decrypt, aes_cbc_encrypt, constant_time_eq, random_bytes, sha256,
};
use rupdf_codec::encode_flate;
use rupdf_core::{Diagnostics, Limits};
use sha2::Sha256;

use super::crypt::Permissions;
use super::edit::Edit;
use super::error::SyntaxError;
use super::file::{File, OpenOptions};
use super::filespec::FileSpec;
use super::lexer::{Lexer, Token};
use super::object::{Dict, Name, ObjRef, Object, Stream};
use super::parser::{Parser, parse_indirect};
use super::serialize::{Style, write_dict, write_object};
use super::string::PdfString;
use super::trees::{read_name_tree, write_name_tree};
use super::xref::{self, Available, Location};

// =========================================================================
// ISO/TS 32004 MAC Integrity Code (E-59)
// =========================================================================

/// Dictionary location where an `ISO/TS 32004` `/MAC` integrity token is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum MacLocation {
    /// Stored inside the `/Encrypt` dictionary (`/MAC` entry, `ISO/TS 32004` Clause 5).
    #[default]
    EncryptDict,
    /// Stored inside the document `/Catalog` dictionary (`/MAC` entry).
    Catalog,
}

impl MacLocation {
    const fn domain_tag(self) -> u8 {
        match self {
            Self::EncryptDict => 0x01,
            Self::Catalog => 0x02,
        }
    }
}

/// Metadata and verification outcome for an `ISO/TS 32004` `/MAC` integrity token.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfMacInfo {
    /// Dictionary where the `/MAC` token was located or embedded.
    pub location: MacLocation,
    /// 32-byte `HMAC-SHA-256` token stored in the `PDF`.
    pub embedded_mac: [u8; 32],
    /// 32-byte `HMAC-SHA-256` token freshly computed over the file bytes.
    pub computed_mac: [u8; 32],
    /// Whether `embedded_mac` matches `computed_mac` in constant time.
    pub valid: bool,
}

/// Derives the `ISO/TS 32004` `MAC` key from the 32-byte file encryption key via `HMAC-SHA-256`.
fn derive_mac_key(file_key: &[u8; 32], location: MacLocation) -> Result<[u8; 32], SyntaxError> {
    let mut kdf = <Hmac<Sha256> as KeyInit>::new_from_slice(file_key)
        .map_err(|_| SyntaxError::Encryption("failed to initialize MAC KDF".into()))?;
    kdf.update(b"ISO/TS 32004 PDF MAC");
    kdf.update(&[location.domain_tag(), 0x01]);
    let bytes = kdf.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Computes the 32-byte `ISO/TS 32004` `HMAC-SHA-256` integrity code over `pdf_bytes`.
///
/// When `pdf_bytes` already contains a `/MAC <hex>` entry, the `<hex>` token itself is excluded
/// from the authenticated byte stream (matching `ISO/TS 32004` Clause 5); otherwise the entire
/// byte slice is authenticated.
///
/// # Errors
///
/// Returns [`SyntaxError::Encryption`] if the `HMAC` state cannot be initialized.
pub fn compute_pdf_mac(
    pdf_bytes: &[u8],
    key: &[u8; 32],
    location: MacLocation,
) -> Result<[u8; 32], SyntaxError> {
    let mac_key = derive_mac_key(key, location)?;
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&mac_key)
        .map_err(|_| SyntaxError::Encryption("failed to initialize HMAC-SHA-256".into()))?;

    if let Some(span) = find_structural_mac_token(pdf_bytes, Some(location)) {
        mac.update(&pdf_bytes[..span.token_start]);
        mac.update(&pdf_bytes[span.token_end..]);
    } else {
        mac.update(pdf_bytes);
    }

    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Embeds an `ISO/TS 32004` `/MAC` entry encoded as DER CMS `AuthenticatedData` (RFC 5652
/// Section 9, `id-ct-authData` with `id-hmacWithSHA256`) into `pdf_bytes` at `location` and
/// returns the updated `PDF` bytes together with [`PdfMacInfo`].
///
/// Works on both unencrypted and encrypted `PDF` byte buffers by appending a valid incremental
/// update when no `/MAC` placeholder is already present, then patching the fixed-size DER hex
/// token in place without disturbing cross-reference offsets.
///
/// # Errors
///
/// Fails if `pdf_bytes` lacks a valid cross-reference structure, if `MacLocation::EncryptDict` is
/// requested on a file without an `/Encrypt` dictionary, or if `MAC` computation fails.
pub fn embed_pdf_mac(
    pdf_bytes: &[u8],
    key: &[u8; 32],
    location: MacLocation,
) -> Result<(Vec<u8>, PdfMacInfo), SyntaxError> {
    let mut out = pdf_bytes.to_vec();
    let placeholder_der = encode_cms_authenticated_data(&[0u8; 32]);
    let expected_hex_len = placeholder_der.len() * 2;
    let expected_token_len = expected_hex_len + 2;

    // Reuse an existing DER CMS AuthenticatedData hex placeholder if present at `location`.
    let existing = find_structural_mac_token(&out, Some(location)).filter(|span| {
        span.is_hex_token
            && span.hex_len == expected_hex_len
            && span.token_end - span.token_start == expected_token_len
    });

    if existing.is_none() {
        let header = find_pdf_header(&out).ok_or(SyntaxError::NotPdf)?;
        let limits = Limits::default();
        let diagnostics = Diagnostics::new();
        let source = xref::Source {
            data: &out,
            header,
            available: None,
            limits: &limits,
            diagnostics: &diagnostics,
        };
        let loaded = xref::load(&source, None)?;

        let target_ref = match location {
            MacLocation::EncryptDict => loaded
                .trailer
                .get("Encrypt")
                .and_then(Object::as_reference)
                .ok_or(SyntaxError::InvalidOption(
                    "EncryptDict MAC location requires an indirect /Encrypt dictionary",
                ))?,
            MacLocation::Catalog => loaded
                .trailer
                .get("Root")
                .and_then(Object::as_reference)
                .ok_or(SyntaxError::Damaged("trailer has no indirect /Root"))?,
        };

        let target_entry = loaded
            .entries
            .get(&target_ref.number)
            .ok_or(SyntaxError::Damaged("MAC target object not in xref"))?;
        let offset = match target_entry.location {
            Location::Offset(offset) => offset,
            _ => {
                return Err(SyntaxError::InvalidOption(
                    "MAC target dictionary must be stored uncompressed at a direct offset",
                ));
            }
        };

        let parsed = parse_indirect(&out, offset, 256)
            .ok_or(SyntaxError::Damaged("cannot parse MAC target dictionary"))?;
        let mut dict = parsed
            .object
            .as_dict()
            .cloned()
            .ok_or(SyntaxError::WrongObject("MAC target is not a dictionary"))?;
        dict.set("MAC", PdfString::new_hex(&placeholder_der));

        append_incremental_dict_update(&mut out, target_ref, &dict, &loaded)?;
    }

    let mac = compute_pdf_mac(&out, key, location)?;
    let cms_der = encode_cms_authenticated_data(&mac);
    let span = find_structural_mac_token(&out, Some(location)).ok_or(SyntaxError::Damaged(
        "embedded /MAC token not found after write",
    ))?;
    if !span.is_hex_token || span.token_end - span.token_start != cms_der.len() * 2 + 2 {
        return Err(SyntaxError::Damaged("unexpected /MAC hex token length"));
    }
    let hex_upper = encode_hex_upper(&cms_der);
    out[span.token_start + 1..span.token_end - 1].copy_from_slice(hex_upper.as_bytes());

    let info = PdfMacInfo {
        location,
        embedded_mac: mac,
        computed_mac: mac,
        valid: true,
    };
    Ok((out, info))
}

/// Verifies an embedded `ISO/TS 32004` `/MAC` integrity token (DER CMS `AuthenticatedData`)
/// resolved structurally from `/Encrypt` or `/Root` via the PDF cross-reference table.
///
/// # Errors
///
/// Returns [`SyntaxError::Damaged`] if `pdf_bytes` has no valid `/MAC` entry in `/Encrypt` or
/// `/Root`.
pub fn verify_pdf_mac(pdf_bytes: &[u8], key: &[u8; 32]) -> Result<PdfMacInfo, SyntaxError> {
    let span = find_structural_mac_token(pdf_bytes, None)
        .ok_or(SyntaxError::Damaged("PDF contains no /MAC entry"))?;
    let embedded_mac = span.decoded_32.ok_or(SyntaxError::Damaged(
        "/MAC value is not a valid CMS AuthenticatedData token",
    ))?;
    let computed_mac = compute_pdf_mac(pdf_bytes, key, span.location)?;
    let valid = constant_time_eq(&embedded_mac, &computed_mac);
    Ok(PdfMacInfo {
        location: span.location,
        embedded_mac,
        computed_mac,
        valid,
    })
}

/// Encodes a 32-byte HMAC-SHA-256 tag as a fixed-size DER RFC 5652 CMS `ContentInfo` wrapping
/// `AuthenticatedData` (`id-ct-authData`, `id-hmacWithSHA256`, detached `id-data`).
fn encode_cms_authenticated_data(mac: &[u8; 32]) -> Vec<u8> {
    let mac_alg = der_sequence(&[&der_oid(OID_HMAC_WITH_SHA256), &der_tlv(0x05, &[])]);
    let encap_content = der_sequence(&[&der_oid(OID_DATA)]);
    let recipient_infos = der_tlv(0x31, &[]);
    let auth_data = der_sequence(&[
        &der_integer(&[0]),
        &recipient_infos,
        &mac_alg,
        &encap_content,
        &der_tlv(0x04, mac),
    ]);
    der_sequence(&[&der_oid(OID_AUTH_DATA), &der_tlv(0xA0, &auth_data)])
}

/// Extracts the 32-byte HMAC-SHA-256 value from a strictly validated DER CMS `AuthenticatedData`
/// `ContentInfo`. Rejects unexpected or unverified `digestAlgorithm` / `authAttrs` / trailing
/// fields.
fn decode_cms_authenticated_data(der: &[u8]) -> Option<[u8; 32]> {
    let (content_info, rem) = der_parse(der)?;
    if content_info.tag != 0x30 || !rem.is_empty() {
        return None;
    }
    let (oid_elem, rest) = der_parse(content_info.content)?;
    if oid_elem.tag != 0x06 || oid_elem.content != OID_AUTH_DATA {
        return None;
    }
    let (ctx0, ctx_rem) = der_parse(rest)?;
    if ctx0.tag != 0xA0 || !ctx_rem.is_empty() {
        return None;
    }
    let (auth_data, auth_rem) = der_parse(ctx0.content)?;
    if auth_data.tag != 0x30 || !auth_rem.is_empty() {
        return None;
    }
    let mut cur = auth_data.content;
    let (version, next) = der_parse(cur)?;
    if version.tag != 0x02 {
        return None;
    }
    cur = next;
    let (recipient_infos, next) = der_parse(cur)?;
    if recipient_infos.tag != 0x31 {
        return None;
    }
    cur = next;
    let (mac_alg, next) = der_parse(cur)?;
    if mac_alg.tag != 0x30 {
        return None;
    }
    cur = next;
    let (mac_alg_oid, _) = der_parse(mac_alg.content)?;
    if mac_alg_oid.tag != 0x06 || mac_alg_oid.content != OID_HMAC_WITH_SHA256 {
        return None;
    }
    // Reject unexpected digestAlgorithm [1] (0xA1) or unverified authAttrs [2] (0xA2): expect
    // encapContentInfo (SEQUENCE containing detached id-data) followed directly by mac.
    let (encap, next) = der_parse(cur)?;
    if encap.tag != 0x30 {
        return None;
    }
    let (encap_oid, encap_rest) = der_parse(encap.content)?;
    if encap_oid.tag != 0x06 || encap_oid.content != OID_DATA || !encap_rest.is_empty() {
        return None;
    }
    let (mac_elem, tail) = der_parse(next)?;
    if mac_elem.tag != 0x04 || !tail.is_empty() {
        return None;
    }
    <[u8; 32]>::try_from(mac_elem.content).ok()
}

struct MacTokenSpan {
    token_start: usize,
    token_end: usize,
    hex_len: usize,
    is_hex_token: bool,
    decoded_32: Option<[u8; 32]>,
    location: MacLocation,
}

/// Structurally resolves `/Encrypt` and/or `/Root` through the PDF xref table and locates the
/// top-level `/MAC` string token inside that dictionary's exact byte span.
fn find_structural_mac_token(data: &[u8], requested: Option<MacLocation>) -> Option<MacTokenSpan> {
    let header = find_pdf_header(data)?;
    let limits = Limits::default();
    let diagnostics = Diagnostics::new();
    let source = xref::Source {
        data,
        header,
        available: None,
        limits: &limits,
        diagnostics: &diagnostics,
    };
    let loaded = xref::load(&source, None).ok()?;

    let locations: &[MacLocation] = match requested {
        Some(MacLocation::EncryptDict) => &[MacLocation::EncryptDict],
        Some(MacLocation::Catalog) => &[MacLocation::Catalog],
        None => &[MacLocation::EncryptDict, MacLocation::Catalog],
    };

    for &location in locations {
        let key = match location {
            MacLocation::EncryptDict => "Encrypt",
            MacLocation::Catalog => "Root",
        };
        let Some(target_ref) = loaded.trailer.get(key).and_then(Object::as_reference) else {
            continue;
        };
        let Some(entry) = loaded.entries.get(&target_ref.number) else {
            continue;
        };
        let Location::Offset(offset) = entry.location else {
            continue;
        };
        if let Some(span) = find_mac_entry_in_indirect_dict(data, offset, location) {
            return Some(span);
        }
    }
    None
}

/// Scans only the top-level key-value pairs of the indirect dictionary at `offset` to find the
/// exact byte span of its `/MAC` string value.
fn find_mac_entry_in_indirect_dict(
    data: &[u8],
    offset: usize,
    location: MacLocation,
) -> Option<MacTokenSpan> {
    let parsed = parse_indirect(data, offset, 256)?;
    let end = parsed.end.min(data.len());
    if offset >= end {
        return None;
    }
    let slice = &data[..end];
    let mut lexer = Lexer::new(slice, offset);
    // Consume `<num> <gen> obj`.
    let Token::Int(_) = lexer.next_token() else {
        return None;
    };
    let Token::Int(_) = lexer.next_token() else {
        return None;
    };
    let Token::Keyword(b"obj") = lexer.next_token() else {
        return None;
    };
    let Token::DictOpen = lexer.next_token() else {
        return None;
    };

    let mut found: Option<MacTokenSpan> = None;
    loop {
        match lexer.next_token() {
            Token::DictClose | Token::Eof => break,
            Token::Name(key_name) => {
                lexer.skip_whitespace();
                let val_start = lexer.position();
                let mut val_parser = Parser::new(slice, val_start, 256);
                let Some(val_obj) = val_parser.parse_object() else {
                    break;
                };
                let val_end = val_parser.position();
                lexer.seek(val_end);

                if key_name.as_bytes() == b"MAC"
                    && let Object::String(mac_str) = val_obj
                {
                    let raw_token = slice.get(val_start..val_end)?;
                    let is_hex_token = raw_token.len() >= 2
                        && raw_token.first() == Some(&b'<')
                        && raw_token.get(1) != Some(&b'<')
                        && raw_token.last() == Some(&b'>');
                    let hex_len = if is_hex_token {
                        raw_token[1..raw_token.len() - 1]
                            .iter()
                            .filter(|b| b.is_ascii_hexdigit())
                            .count()
                    } else {
                        0
                    };
                    let decoded_32 = decode_cms_authenticated_data(mac_str.as_bytes());
                    found = Some(MacTokenSpan {
                        token_start: val_start,
                        token_end: val_end,
                        hex_len,
                        is_hex_token,
                        decoded_32,
                        location,
                    });
                }
            }
            _ => break,
        }
    }
    found
}

fn append_incremental_dict_update(
    out: &mut Vec<u8>,
    target_ref: ObjRef,
    dict: &Dict,
    loaded: &xref::Xref,
) -> Result<(), SyntaxError> {
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let obj_offset = out.len();
    let header = format!("{} {} obj\n", target_ref.number, target_ref.generation);
    out.extend_from_slice(header.as_bytes());
    write_dict(out, dict, &Style::compact());
    out.extend_from_slice(b"\nendobj\n");

    let xref_offset = out.len();
    let xref_text = format!(
        "xref\n{} 1\n{:010} {:05} n \n",
        target_ref.number, obj_offset, target_ref.generation
    );
    out.extend_from_slice(xref_text.as_bytes());

    let max_num = loaded
        .entries
        .keys()
        .copied()
        .max()
        .unwrap_or(0)
        .max(target_ref.number);
    let mut trailer = loaded.trailer.clone();
    trailer.set("Size", i64::from(max_num) + 1);
    trailer.set("Prev", loaded.start as i64);

    out.extend_from_slice(b"trailer\n");
    write_dict(out, &trailer, &Style::compact());
    let footer = format!("\nstartxref\n{xref_offset}\n%%EOF\n");
    out.extend_from_slice(footer.as_bytes());
    Ok(())
}

// =========================================================================
// X.509 /PubSec Certificate Encryption (ISO 32000-2 Clause 7.6.5) (E-60)
// =========================================================================

/// Controls whether `/Metadata` streams are encrypted under `/PubSec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum EncryptMetadataPolicy {
    /// Encrypt document `XMP` metadata streams along with all other streams (default).
    #[default]
    EncryptMetadata,
    /// Leave document `XMP` metadata streams unencrypted (`/EncryptMetadata false`).
    PlainMetadata,
}

/// Options for [`encrypt_for_certificates`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct PubSecOptions {
    /// Whether `/Metadata` streams are encrypted.
    pub metadata: EncryptMetadataPolicy,
    /// Optional explicit 20-byte encryption seed; random bytes are generated when `None`.
    pub seed: Option<[u8; 20]>,
}

/// A recipient authorized to decrypt a `/PubSec` (`adbe.pkcs7.s5`) certificate-encrypted `PDF`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PubSecRecipient {
    /// `DER`-encoded `X.509` recipient certificate containing an `RSA` public key.
    pub certificate_der: Vec<u8>,
    /// Permissions granted when decrypted by this recipient.
    pub permissions: Permissions,
}

impl PubSecRecipient {
    /// Creates a new `/PubSec` recipient entry.
    #[must_use]
    pub const fn new(certificate_der: Vec<u8>, permissions: Permissions) -> Self {
        Self {
            certificate_der,
            permissions,
        }
    }
}

/// Decoded `CMS` `EnvelopedData` recipient entry stored inside `/Recipients`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RecipientEnvelope {
    /// `DER`-encoded `IssuerAndSerialNumber` identifying the recipient certificate.
    pub issuer_and_serial_der: Vec<u8>,
    /// `RSA-OAEP` (`SHA-256`) wrapped 32-byte content-encryption key (`CEK`).
    pub encrypted_key: Vec<u8>,
    /// 16-byte `AES-256-CBC` initialization vector.
    pub iv: [u8; 16],
    /// `AES-256-CBC` encrypted 20-byte seed + 4-byte permissions payload.
    pub encrypted_payload: Vec<u8>,
    /// Complete `DER`-encoded `CMS` `EnvelopedData` `ContentInfo`.
    pub cms_der: Vec<u8>,
}

/// Recipient `RSA` private key used by [`decrypt_with_recipient_key`].
#[derive(Clone)]
pub struct RecipientKey {
    private_key: RsaPrivateKey,
}

impl fmt::Debug for RecipientKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecipientKey")
            .field("bits", &(self.private_key.size() * 8))
            .finish_non_exhaustive()
    }
}

impl RecipientKey {
    /// Generates a fresh `RSA` private key (3072-bit) for certificate encryption testing or setup.
    #[must_use]
    pub fn generate() -> Self {
        Self {
            private_key: RsaPrivateKey::generate(),
        }
    }

    /// Parses a `DER`-encoded `PKCS#8` `RSA` private key.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::InvalidOption`] if `der` is not a valid `PKCS#8` `RSA` private key.
    pub fn from_pkcs8_der(der: &[u8]) -> Result<Self, SyntaxError> {
        const BAD: SyntaxError = SyntaxError::InvalidOption("invalid PKCS#8 RSA private key DER");
        let (outer, _) = der_parse(der).ok_or(BAD)?;
        if outer.tag != 0x30 {
            return Err(BAD);
        }
        let (_ver, rest) = der_parse(outer.content).ok_or(BAD)?;
        let (alg, rest) = der_parse(rest).ok_or(BAD)?;
        let (alg_oid, _) = der_parse(alg.content).ok_or(BAD)?;
        if alg_oid.tag != 0x06 || alg_oid.content != OID_RSA_ENCRYPTION {
            return Err(BAD);
        }
        let (octets, _) = der_parse(rest).ok_or(BAD)?;
        if octets.tag != 0x04 {
            return Err(BAD);
        }
        Self::from_pkcs1_der(octets.content)
    }

    /// Parses a `DER`-encoded `PKCS#1` `RSAPrivateKey`.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::InvalidOption`] if `der` is not a valid `PKCS#1` `RSA` private key.
    pub fn from_pkcs1_der(der: &[u8]) -> Result<Self, SyntaxError> {
        const BAD: SyntaxError = SyntaxError::InvalidOption("invalid PKCS#1 RSA private key DER");
        let (seq, _) = der_parse(der).ok_or(BAD)?;
        if seq.tag != 0x30 {
            return Err(BAD);
        }
        let mut cur = seq.content;
        let (_version, next) = der_parse(cur).ok_or(BAD)?;
        cur = next;

        let mut ints = Vec::with_capacity(5);
        for _ in 0..5 {
            let (elem, next) = der_parse(cur).ok_or(BAD)?;
            if elem.tag != 0x02 {
                return Err(BAD);
            }
            ints.push(strip_leading_zero(elem.content));
            cur = next;
        }
        let n_len = ints[0].len();
        let n = uint_be(ints[0], n_len).ok_or(BAD)?;
        let e = uint_be(ints[1], ints[1].len()).ok_or(BAD)?;
        let d = uint_be(ints[2], n_len).ok_or(BAD)?;
        let p = uint_be(ints[3], n_len).ok_or(BAD)?;
        let q = uint_be(ints[4], n_len).ok_or(BAD)?;
        let private_key = RsaPrivateKey::from_components(n, e, d, vec![p, q]).map_err(|_| BAD)?;
        Ok(Self { private_key })
    }

    /// Builds a minimal self-signed `X.509` `DER` certificate carrying this key's `RSA` public key
    /// (useful for generating recipient certificates in workflows and tests).
    #[must_use]
    pub fn self_signed_certificate_der(&self, common_name: &str) -> Vec<u8> {
        let pub_key = self.private_key.to_public_key();
        let n_bytes = pub_key.n().to_be_bytes();
        let e_bytes = pub_key.e().to_be_bytes();
        let pkcs1_pub = der_sequence(&[&der_integer(&n_bytes), &der_integer(&e_bytes)]);
        let rsa_alg = der_sequence(&[&der_oid(OID_RSA_ENCRYPTION), &der_tlv(0x05, &[])]);
        let mut bit_string = Vec::with_capacity(pkcs1_pub.len() + 1);
        bit_string.push(0);
        bit_string.extend_from_slice(&pkcs1_pub);
        let spki = der_sequence(&[&rsa_alg, &der_tlv(0x03, &bit_string)]);

        let cn_pair = der_sequence(&[
            &der_oid(OID_COMMON_NAME),
            &der_tlv(0x0C, common_name.as_bytes()),
        ]);
        let name = der_sequence(&[&der_tlv(0x31, &cn_pair)]);
        let validity = der_sequence(&[
            &der_tlv(0x17, b"260101000000Z"),
            &der_tlv(0x17, b"360101000000Z"),
        ]);
        let sha256_rsa_alg = der_sequence(&[&der_oid(OID_SHA256_WITH_RSA), &der_tlv(0x05, &[])]);
        let tbs = der_sequence(&[
            &der_tlv(0xA0, &der_integer(&[2])),
            &der_integer(&[1]),
            &sha256_rsa_alg,
            &name,
            &validity,
            &name,
            &spki,
        ]);
        let sig_bits = der_tlv(0x03, &[0x00, 0x00]);
        der_sequence(&[&tbs, &sha256_rsa_alg, &sig_bits])
    }
}

/// Encrypts `file` for one or more `X.509` `/PubSec` (`adbe.pkcs7.s5`, `AES-256-CBC`) recipients
/// according to `ISO 32000-2` Clause 7.6.5.
///
/// Each recipient receives an `RSA-OAEP` (`SHA-256`) `CMS` `EnvelopedData` entry wrapping a
/// 20-byte shared seed and that recipient's 4-byte permissions mask. The 32-byte file encryption
/// key is derived with `SHA-256` over the seed and all recipient envelopes.
///
/// # Errors
///
/// Returns [`SyntaxError::InvalidOption`] if `recipients` is empty or any certificate lacks a
/// valid `RSA` public key, or [`SyntaxError::Encryption`] if random generation or cipher
/// encryption fails.
pub fn encrypt_for_certificates(
    file: &File,
    recipients: &[PubSecRecipient],
    options: &PubSecOptions,
) -> Result<Vec<u8>, SyntaxError> {
    if recipients.is_empty() {
        return Err(SyntaxError::InvalidOption(
            "certificate encryption requires at least one recipient",
        ));
    }

    let seed = match options.seed {
        Some(seed) => seed,
        None => {
            let mut buf = [0u8; 20];
            random_bytes(&mut buf).map_err(|err| SyntaxError::Encryption(err.to_string()))?;
            buf
        }
    };

    let mut envelopes = Vec::with_capacity(recipients.len());
    for recipient in recipients {
        envelopes.push(build_recipient_envelope(recipient, &seed)?);
    }

    // ISO 32000-2 Clause 7.6.5: SHA-256(seed || recipient_0 || ... || [0xFF; 4 if !EncryptMetadata]).
    let encrypt_metadata = options.metadata == EncryptMetadataPolicy::EncryptMetadata;
    let fek = derive_pubsec_fek(&seed, &envelopes, encrypt_metadata);

    let metadata_ref = file.root().get("Metadata").and_then(Object::as_reference);
    let old_encrypt_num = file
        .trailer()
        .get("Encrypt")
        .and_then(Object::as_reference)
        .map(|id| id.number);

    let ids = file.object_ids();
    let max_num = ids.iter().map(|id| id.number).max().unwrap_or(0);
    let encrypt_ref = ObjRef::new(max_num + 1, 0);

    let mut encrypted_objects: BTreeMap<u32, (u16, Object, Option<Vec<u8>>)> = BTreeMap::new();
    for id in ids {
        if Some(id.number) == old_encrypt_num {
            continue;
        }
        let obj = file.object(id);
        let skip_metadata = !encrypt_metadata
            && (Some(id) == metadata_ref
                || obj.as_stream().is_some_and(|s| s.dict.is_type("Metadata")));

        if skip_metadata {
            if let Object::Stream(stream) = obj {
                let raw = file.stream_raw(&stream);
                let mut dict = stream.dict.clone();
                dict.set("Length", raw.len() as i64);
                encrypted_objects.insert(id.number, (id.generation, Object::from(dict), Some(raw)));
            } else {
                encrypted_objects.insert(id.number, (id.generation, obj, None));
            }
            continue;
        }

        match obj {
            Object::Stream(stream) => {
                let raw = file.stream_raw(&stream);
                let enc_stream = aes256_cbc_encrypt_with_iv(&fek, &raw)?;
                let mut dict = encrypt_dict_strings(&stream.dict, &fek)?;
                dict.set("Length", enc_stream.len() as i64);
                encrypted_objects.insert(
                    id.number,
                    (id.generation, Object::from(dict), Some(enc_stream)),
                );
            }
            other => {
                let enc_obj = encrypt_object_strings(&other, &fek)?;
                encrypted_objects.insert(id.number, (id.generation, enc_obj, None));
            }
        }
    }

    // Build /Encrypt dictionary conforming to /Filter /Adobe.PubSec /SubFilter /adbe.pkcs7.s5.
    let recipient_objects: Vec<Object> = envelopes
        .iter()
        .map(|env| Object::String(PdfString::new_hex(&env.cms_der)))
        .collect();

    let mut default_cf = Dict::new();
    default_cf.set("Type", Object::name("CryptFilter"));
    default_cf.set("CFM", Object::name("AESV3"));
    default_cf.set("AuthEvent", Object::name("DocOpen"));
    default_cf.set("Length", 32i64);
    default_cf.set("Recipients", recipient_objects.clone());
    default_cf.set("EncryptMetadata", encrypt_metadata);

    let mut cf_map = Dict::new();
    cf_map.set("DefaultCryptFilter", default_cf);

    let mut encrypt_dict = Dict::new();
    encrypt_dict.set("Filter", Object::name("Adobe.PubSec"));
    encrypt_dict.set("SubFilter", Object::name("adbe.pkcs7.s5"));
    encrypt_dict.set("V", 5i64);
    encrypt_dict.set("R", 5i64);
    encrypt_dict.set("Length", 256i64);
    encrypt_dict.set("CF", cf_map);
    encrypt_dict.set("StmF", Object::name("DefaultCryptFilter"));
    encrypt_dict.set("StrF", Object::name("DefaultCryptFilter"));
    encrypt_dict.set("EncryptMetadata", encrypt_metadata);
    encrypt_dict.set("Recipients", recipient_objects);

    encrypted_objects.insert(encrypt_ref.number, (0, Object::from(encrypt_dict), None));

    let mut trailer = file.trailer().clone();
    trailer.set("Encrypt", encrypt_ref);
    if !trailer.contains_key("ID") {
        let mut id_bytes = [0u8; 16];
        random_bytes(&mut id_bytes).map_err(|err| SyntaxError::Encryption(err.to_string()))?;
        let id_str = Object::String(PdfString::new_hex(id_bytes));
        trailer.set("ID", vec![id_str.clone(), id_str]);
    }

    Ok(serialize_complete_pdf(
        b"%PDF-2.0\n",
        &encrypted_objects,
        &trailer,
    ))
}

/// Decrypts a `/PubSec` (`adbe.pkcs7.s5`) certificate-encrypted `PDF` using `recipient_key` and
/// returns the opened decrypted [`File`].
///
/// # Errors
///
/// Returns [`SyntaxError::UnsupportedEncryption`] if the file does not use `/Adobe.PubSec`,
/// [`SyntaxError::WrongPassword`] if `recipient_key` cannot unwrap any recipient envelope, or
/// [`SyntaxError::Damaged`] if the file structure or ciphertext is corrupt.
pub fn decrypt_with_recipient_key(
    bytes: &[u8],
    recipient_key: &RecipientKey,
) -> Result<File, SyntaxError> {
    let header = find_pdf_header(bytes).ok_or(SyntaxError::NotPdf)?;
    let limits = Limits::default();
    let diagnostics = Diagnostics::new();
    let source = xref::Source {
        data: bytes,
        header,
        available: None,
        limits: &limits,
        diagnostics: &diagnostics,
    };
    let loaded = xref::load(&source, None)?;

    let encrypt_ref = loaded
        .trailer
        .get("Encrypt")
        .and_then(Object::as_reference)
        .ok_or_else(|| {
            SyntaxError::UnsupportedEncryption("PDF has no /Encrypt dictionary".into())
        })?;
    let encrypt_obj = parse_object_from_xref(bytes, &loaded, encrypt_ref.number)
        .ok_or(SyntaxError::Damaged("cannot parse /Encrypt dictionary"))?;
    let encrypt_dict = encrypt_obj
        .0
        .as_dict()
        .ok_or(SyntaxError::Damaged("/Encrypt is not a dictionary"))?;

    let filter = encrypt_dict
        .get("Filter")
        .and_then(Object::as_name)
        .map(Name::as_bytes);
    if filter != Some(b"Adobe.PubSec") {
        return Err(SyntaxError::UnsupportedEncryption(
            "PDF is not encrypted with /Adobe.PubSec".into(),
        ));
    }

    let (recipient_cms_list, encrypt_metadata) = extract_pubsec_params(encrypt_dict)?;
    if recipient_cms_list.is_empty() {
        return Err(SyntaxError::Damaged("/PubSec /Encrypt has no /Recipients"));
    }

    let mut recovered: Option<([u8; 20], Permissions)> = None;
    for cms_der in &recipient_cms_list {
        if let Ok((seed, perms)) = unwrap_recipient_envelope(cms_der, recipient_key) {
            recovered = Some((seed, perms));
            break;
        }
    }
    let (seed, recipient_permissions) = recovered.ok_or(SyntaxError::WrongPassword)?;

    let fek = derive_pubsec_fek_raw(&seed, &recipient_cms_list, encrypt_metadata);

    // Pre-decrypt any `/ObjStm` object streams so compressed indirect objects are recovered cleanly.
    let mut objstm_objects: BTreeMap<u32, Object> = BTreeMap::new();
    let mut objstm_numbers: BTreeSet<u32> = BTreeSet::new();
    for (&number, entry) in &loaded.entries {
        if number == encrypt_ref.number || entry.location == Location::Free {
            continue;
        }
        let Location::Offset(_) = entry.location else {
            continue;
        };
        let Some((obj, Some(stream_bytes))) = parse_object_from_xref(bytes, &loaded, number) else {
            continue;
        };
        let Some(dict) = obj.as_dict() else {
            continue;
        };
        if !dict.is_type("ObjStm") {
            continue;
        }
        objstm_numbers.insert(number);
        let plain_stream = aes256_cbc_decrypt_with_iv(&fek, &stream_bytes)?;
        let decoded = decode_objstm_bytes(dict, &plain_stream)?;
        for (inner_num, inner_obj) in parse_objstm_entries(dict, &decoded) {
            objstm_objects.insert(inner_num, inner_obj);
        }
    }

    let mut decrypted_objects: BTreeMap<u32, (u16, Object, Option<Vec<u8>>)> = BTreeMap::new();
    for (&number, entry) in &loaded.entries {
        if number == encrypt_ref.number
            || entry.location == Location::Free
            || objstm_numbers.contains(&number)
        {
            continue;
        }
        if let Location::Compressed { .. } = entry.location {
            if let Some(plain_obj) = objstm_objects.get(&number) {
                decrypted_objects.insert(number, (0, plain_obj.clone(), None));
            }
            continue;
        }
        let Some((obj, raw_stream)) = parse_object_from_xref(bytes, &loaded, number) else {
            continue;
        };
        if obj.as_dict().is_some_and(|dict| dict.is_type("XRef")) {
            continue;
        }

        let is_plain_metadata =
            !encrypt_metadata && obj.as_dict().is_some_and(|dict| dict.is_type("Metadata"));

        if is_plain_metadata {
            decrypted_objects.insert(number, (entry.generation, obj, raw_stream));
            continue;
        }

        if let Some(stream_bytes) = raw_stream {
            let mut dict = obj
                .as_dict()
                .cloned()
                .ok_or(SyntaxError::Damaged("stream lacks dictionary"))?;
            dict = decrypt_dict_strings(&dict, &fek)?;
            let plain_stream = aes256_cbc_decrypt_with_iv(&fek, &stream_bytes)?;
            dict.set("Length", plain_stream.len() as i64);
            decrypted_objects.insert(
                number,
                (entry.generation, Object::from(dict), Some(plain_stream)),
            );
        } else {
            let plain_obj = decrypt_object_strings(&obj, &fek)?;
            decrypted_objects.insert(number, (entry.generation, plain_obj, None));
        }
    }

    let mut trailer = loaded.trailer.clone();
    trailer.remove("Encrypt");
    let plain_pdf = serialize_complete_pdf(b"%PDF-2.0\n", &decrypted_objects, &trailer);
    File::open_with_permissions(
        Arc::from(plain_pdf),
        &OpenOptions::default(),
        recipient_permissions,
    )
}

fn build_recipient_envelope(
    recipient: &PubSecRecipient,
    seed: &[u8; 20],
) -> Result<RecipientEnvelope, SyntaxError> {
    let (issuer_and_serial_der, rsa_pub) =
        extract_cert_issuer_serial_and_rsa_key(&recipient.certificate_der)?;

    let mut payload = [0u8; 24];
    payload[..20].copy_from_slice(seed);
    payload[20..24].copy_from_slice(&recipient.permissions.to_entry().to_be_bytes());

    let mut cek = [0u8; 32];
    let mut iv = [0u8; 16];
    random_bytes(&mut cek).map_err(|err| SyntaxError::Encryption(err.to_string()))?;
    random_bytes(&mut iv).map_err(|err| SyntaxError::Encryption(err.to_string()))?;

    let encrypted_payload = aes_cbc_encrypt(&cek, &iv, &payload, Padding::Pkcs7)
        .map_err(|err| SyntaxError::Encryption(err.to_string()))?;
    let encrypted_key = rsa_pub
        .oaep_encrypt::<Sha256>(&cek)
        .map_err(|err| SyntaxError::Encryption(format!("RSA-OAEP encryption failed: {err}")))?;

    // Encode RFC 5652 EnvelopedData with id-RSAES-OAEP (SHA-256) and id-aes256-CBC.
    let sha256_alg = der_sequence(&[&der_oid(OID_SHA256), &der_tlv(0x05, &[])]);
    let mgf1_sha256 = der_sequence(&[&der_oid(OID_MGF1), &sha256_alg]);
    let oaep_params = der_sequence(&[&der_tlv(0xA0, &sha256_alg), &der_tlv(0xA1, &mgf1_sha256)]);
    let key_enc_alg = der_sequence(&[&der_oid(OID_RSAES_OAEP), &oaep_params]);
    let ktri = der_sequence(&[
        &der_integer(&[0]),
        &issuer_and_serial_der,
        &key_enc_alg,
        &der_tlv(0x04, &encrypted_key),
    ]);
    let recipient_infos = der_tlv(0x31, &ktri);

    let content_enc_alg = der_sequence(&[&der_oid(OID_AES256_CBC), &der_tlv(0x04, &iv)]);
    let enc_content_info = der_sequence(&[
        &der_oid(OID_DATA),
        &content_enc_alg,
        &der_tlv(0x80, &encrypted_payload),
    ]);

    let enveloped_data = der_sequence(&[&der_integer(&[0]), &recipient_infos, &enc_content_info]);
    let cms_der = der_sequence(&[
        &der_oid(OID_ENVELOPED_DATA),
        &der_tlv(0xA0, &enveloped_data),
    ]);

    Ok(RecipientEnvelope {
        issuer_and_serial_der,
        encrypted_key,
        iv,
        encrypted_payload,
        cms_der,
    })
}

fn unwrap_recipient_envelope(
    cms_der: &[u8],
    recipient_key: &RecipientKey,
) -> Result<([u8; 20], Permissions), SyntaxError> {
    const BAD: SyntaxError = SyntaxError::Damaged("malformed PubSec CMS EnvelopedData");
    let (content_info, _) = der_parse(cms_der).ok_or(BAD)?;
    if content_info.tag != 0x30 {
        return Err(BAD);
    }
    let (oid_elem, rest) = der_parse(content_info.content).ok_or(BAD)?;
    if oid_elem.tag != 0x06 || oid_elem.content != OID_ENVELOPED_DATA {
        return Err(BAD);
    }
    let (ctx0, _) = der_parse(rest).ok_or(BAD)?;
    if ctx0.tag != 0xA0 {
        return Err(BAD);
    }
    let (enveloped, _) = der_parse(ctx0.content).ok_or(BAD)?;
    if enveloped.tag != 0x30 {
        return Err(BAD);
    }

    let mut cur = enveloped.content;
    let (_version, next) = der_parse(cur).ok_or(BAD)?;
    cur = next;
    let (recipient_infos, next) = der_parse(cur).ok_or(BAD)?;
    let (enc_content_info, _) = der_parse(next).ok_or(BAD)?;

    // Parse EncryptedContentInfo -> validate id-data, id-aes256-CBC, IV, and encrypted payload.
    let (data_oid, eci_rest) = der_parse(enc_content_info.content).ok_or(BAD)?;
    if data_oid.tag != 0x06 || data_oid.content != OID_DATA {
        return Err(BAD);
    }
    let (content_alg, eci_rest) = der_parse(eci_rest).ok_or(BAD)?;
    let (enc_payload_elem, _) = der_parse(eci_rest).ok_or(BAD)?;
    let (cipher_oid, alg_rest) = der_parse(content_alg.content).ok_or(BAD)?;
    if cipher_oid.tag != 0x06 || cipher_oid.content != OID_AES256_CBC {
        return Err(SyntaxError::UnsupportedEncryption(
            "PubSec recipient envelope must use AES-256-CBC".into(),
        ));
    }
    let (iv_elem, _) = der_parse(alg_rest).ok_or(BAD)?;
    if iv_elem.tag != 0x04 {
        return Err(BAD);
    }
    let iv = <[u8; 16]>::try_from(iv_elem.content).map_err(|_| BAD)?;

    // Try each KeyTransRecipientInfo entry in recipientInfos.
    let mut ri_cur = recipient_infos.content;
    while !ri_cur.is_empty() {
        let (ktri, next_ri) = der_parse(ri_cur).ok_or(BAD)?;
        ri_cur = next_ri;
        if ktri.tag != 0x30 {
            continue;
        }
        let mut kc = ktri.content;
        let (_ktri_ver, next) = der_parse(kc).ok_or(BAD)?;
        kc = next;
        let (_rid, next) = der_parse(kc).ok_or(BAD)?;
        kc = next;
        let (key_alg, next) = der_parse(kc).ok_or(BAD)?;
        if key_alg.tag != 0x30 {
            continue;
        }
        let (key_alg_oid, _) = der_parse(key_alg.content).ok_or(BAD)?;
        if key_alg_oid.tag != 0x06 || key_alg_oid.content != OID_RSAES_OAEP {
            continue;
        }
        let (enc_key_elem, _) = der_parse(next).ok_or(BAD)?;
        if enc_key_elem.tag != 0x04 {
            continue;
        }
        if let Ok(cek) = recipient_key
            .private_key
            .oaep_decrypt::<Sha256>(enc_key_elem.content)
            && let Ok(plain) = aes_cbc_decrypt(&cek, &iv, enc_payload_elem.content, Padding::Pkcs7)
            && plain.len() == 24
        {
            let mut seed = [0u8; 20];
            seed.copy_from_slice(&plain[..20]);
            let perm_bytes: [u8; 4] = plain[20..24].try_into().map_err(|_| BAD)?;
            let perms = Permissions::from_entry(i32::from_be_bytes(perm_bytes));
            return Ok((seed, perms));
        }
    }

    Err(SyntaxError::WrongPassword)
}

fn extract_cert_issuer_serial_and_rsa_key(
    cert_der: &[u8],
) -> Result<(Vec<u8>, RsaPublicKey), SyntaxError> {
    const BAD: SyntaxError = SyntaxError::InvalidOption("invalid X.509 RSA recipient certificate");
    let (cert_seq, _) = der_parse(cert_der).ok_or(BAD)?;
    let (tbs, _) = der_parse(cert_seq.content).ok_or(BAD)?;
    let mut cur = tbs.content;
    let (first, rest) = der_parse(cur).ok_or(BAD)?;
    cur = if first.tag == 0xA0 { rest } else { cur };

    let (serial, cur) = der_parse(cur).ok_or(BAD)?;
    if serial.tag != 0x02 {
        return Err(BAD);
    }
    let (_sig_alg, cur) = der_parse(cur).ok_or(BAD)?;
    let (issuer, cur) = der_parse(cur).ok_or(BAD)?;
    let (_validity, cur) = der_parse(cur).ok_or(BAD)?;
    let (_subject, cur) = der_parse(cur).ok_or(BAD)?;
    let (spki, _) = der_parse(cur).ok_or(BAD)?;
    let (_spki_alg, spki_rest) = der_parse(spki.content).ok_or(BAD)?;
    let (bit_string, _) = der_parse(spki_rest).ok_or(BAD)?;
    if bit_string.tag != 0x03 || bit_string.content.is_empty() || bit_string.content[0] != 0 {
        return Err(BAD);
    }

    let (rsa_seq, _) = der_parse(&bit_string.content[1..]).ok_or(BAD)?;
    let (mod_elem, rsa_rest) = der_parse(rsa_seq.content).ok_or(BAD)?;
    let (exp_elem, _) = der_parse(rsa_rest).ok_or(BAD)?;
    if mod_elem.tag != 0x02 || exp_elem.tag != 0x02 {
        return Err(BAD);
    }
    let mod_bytes = strip_leading_zero(mod_elem.content);
    let exp_bytes = strip_leading_zero(exp_elem.content);
    let modulus = uint_be(mod_bytes, mod_bytes.len()).ok_or(BAD)?;
    let exponent = uint_be(exp_bytes, exp_bytes.len()).ok_or(BAD)?;
    let public_key =
        RsaPublicKey::new_with_size_limits(modulus, exponent, RsaPublicKey::MIN_SIZE..=16_384)
            .map_err(|_| BAD)?;

    let issuer_and_serial = der_sequence(&[issuer.raw, serial.raw]);
    Ok((issuer_and_serial, public_key))
}

fn extract_pubsec_params(encrypt_dict: &Dict) -> Result<(Vec<Vec<u8>>, bool), SyntaxError> {
    let default_cf = encrypt_dict
        .get("CF")
        .and_then(Object::as_dict)
        .and_then(|cf| cf.get("DefaultCryptFilter"))
        .and_then(Object::as_dict);

    let encrypt_metadata = default_cf
        .and_then(|cf| cf.get("EncryptMetadata"))
        .or_else(|| encrypt_dict.get("EncryptMetadata"))
        .and_then(Object::as_bool)
        .unwrap_or(true);

    let recipients_arr = default_cf
        .and_then(|cf| cf.get("Recipients"))
        .or_else(|| encrypt_dict.get("Recipients"))
        .and_then(Object::as_array)
        .ok_or(SyntaxError::Damaged(
            "missing /Recipients in /PubSec /Encrypt",
        ))?;

    let mut list = Vec::with_capacity(recipients_arr.len());
    for item in recipients_arr {
        if let Some(s) = item.as_string() {
            list.push(s.as_bytes().to_vec());
        }
    }
    Ok((list, encrypt_metadata))
}

fn derive_pubsec_fek(
    seed: &[u8; 20],
    envelopes: &[RecipientEnvelope],
    encrypt_metadata: bool,
) -> [u8; 32] {
    let raw: Vec<Vec<u8>> = envelopes.iter().map(|env| env.cms_der.clone()).collect();
    derive_pubsec_fek_raw(seed, &raw, encrypt_metadata)
}

fn derive_pubsec_fek_raw(
    seed: &[u8; 20],
    recipient_cms_list: &[Vec<u8>],
    encrypt_metadata: bool,
) -> [u8; 32] {
    let mut input = Vec::new();
    input.extend_from_slice(seed);
    for cms in recipient_cms_list {
        input.extend_from_slice(cms);
    }
    if !encrypt_metadata {
        input.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    }
    sha256(&input)
}

fn aes256_cbc_encrypt_with_iv(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, SyntaxError> {
    let mut iv = [0u8; 16];
    random_bytes(&mut iv).map_err(|err| SyntaxError::Encryption(err.to_string()))?;
    let ct = aes_cbc_encrypt(key, &iv, plaintext, Padding::Pkcs7)
        .map_err(|err| SyntaxError::Encryption(err.to_string()))?;
    let mut out = Vec::with_capacity(16 + ct.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&ct);
    Ok(out)
}

fn aes256_cbc_decrypt_with_iv(key: &[u8; 32], ciphertext: &[u8]) -> Result<Vec<u8>, SyntaxError> {
    if ciphertext.len() < 16 {
        return Err(SyntaxError::Damaged("AES-256-CBC payload shorter than IV"));
    }
    let iv: [u8; 16] = ciphertext[..16]
        .try_into()
        .map_err(|_| SyntaxError::Damaged("invalid IV slice"))?;
    aes_cbc_decrypt(key, &iv, &ciphertext[16..], Padding::Pkcs7)
        .map_err(|_| SyntaxError::WrongPassword)
}

fn encrypt_object_strings(object: &Object, key: &[u8; 32]) -> Result<Object, SyntaxError> {
    match object {
        Object::String(s) => {
            let enc = aes256_cbc_encrypt_with_iv(key, s.as_bytes())?;
            Ok(Object::String(PdfString::new_hex(&enc)))
        }
        Object::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(encrypt_object_strings(item, key)?);
            }
            Ok(Object::from(out))
        }
        Object::Dict(dict) => Ok(Object::from(encrypt_dict_strings(dict, key)?)),
        other => Ok(other.clone()),
    }
}

fn encrypt_dict_strings(dict: &Dict, key: &[u8; 32]) -> Result<Dict, SyntaxError> {
    let mut out = Dict::new();
    for (k, v) in dict.iter() {
        out.insert(k.clone(), encrypt_object_strings(v, key)?);
    }
    Ok(out)
}

fn decrypt_object_strings(object: &Object, key: &[u8; 32]) -> Result<Object, SyntaxError> {
    match object {
        Object::String(s) => {
            let dec = aes256_cbc_decrypt_with_iv(key, s.as_bytes())?;
            Ok(Object::String(PdfString::new(&dec)))
        }
        Object::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(decrypt_object_strings(item, key)?);
            }
            Ok(Object::from(out))
        }
        Object::Dict(dict) => Ok(Object::from(decrypt_dict_strings(dict, key)?)),
        other => Ok(other.clone()),
    }
}

fn decrypt_dict_strings(dict: &Dict, key: &[u8; 32]) -> Result<Dict, SyntaxError> {
    let mut out = Dict::new();
    for (k, v) in dict.iter() {
        out.insert(k.clone(), decrypt_object_strings(v, key)?);
    }
    Ok(out)
}

const MAX_XREF_OBJECT_DEPTH: usize = 16;

fn parse_object_from_xref(
    bytes: &[u8],
    loaded: &xref::Xref,
    number: u32,
) -> Option<(Object, Option<Vec<u8>>)> {
    let mut visited = BTreeSet::new();
    parse_object_from_xref_bounded(bytes, loaded, number, 0, &mut visited)
}

fn parse_object_from_xref_bounded(
    bytes: &[u8],
    loaded: &xref::Xref,
    number: u32,
    depth: usize,
    visited: &mut BTreeSet<u32>,
) -> Option<(Object, Option<Vec<u8>>)> {
    if depth >= MAX_XREF_OBJECT_DEPTH || !visited.insert(number) {
        return None;
    }
    let result = (|| {
        let entry = loaded.entries.get(&number)?;
        let Location::Offset(offset) = entry.location else {
            return None;
        };
        let parsed = parse_indirect(bytes, offset, 256)?;
        let stream_bytes = if let Some(start) = parsed.stream_start {
            let len_opt = parsed
                .object
                .as_dict()
                .and_then(|dict| match dict.get("Length") {
                    Some(Object::Int(n)) => usize::try_from(*n).ok(),
                    Some(Object::Reference(len_ref)) => {
                        let (len_obj, _) = parse_object_from_xref_bounded(
                            bytes,
                            loaded,
                            len_ref.number,
                            depth + 1,
                            visited,
                        )?;
                        len_obj.as_int().and_then(|n| usize::try_from(n).ok())
                    }
                    _ => None,
                });
            let end = match len_opt {
                Some(len) if start.saturating_add(len) <= bytes.len() => start + len,
                _ => bytes
                    .get(start..)?
                    .windows(9)
                    .position(|w| w == b"endstream")
                    .map(|rel| trim_stream_eol(&bytes[start..start + rel]) + start)?,
            };
            Some(bytes.get(start..end)?.to_vec())
        } else {
            None
        };
        Some((parsed.object, stream_bytes))
    })();
    visited.remove(&number);
    result
}

fn trim_stream_eol(slice: &[u8]) -> usize {
    if slice.ends_with(b"\r\n") {
        slice.len() - 2
    } else if slice.ends_with(b"\n") || slice.ends_with(b"\r") {
        slice.len() - 1
    } else {
        slice.len()
    }
}

fn serialize_complete_pdf(
    header: &[u8],
    objects: &BTreeMap<u32, (u16, Object, Option<Vec<u8>>)>,
    trailer: &Dict,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(header);
    out.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");

    let max_num = objects.keys().copied().max().unwrap_or(0);
    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();

    for (&number, (generation, object, stream_bytes)) in objects {
        offsets.insert(number, (out.len(), *generation));
        let obj_hdr = format!("{number} {generation} obj\n");
        out.extend_from_slice(obj_hdr.as_bytes());
        write_object(&mut out, object, &Style::compact());
        if let Some(data) = stream_bytes {
            out.extend_from_slice(b"\nstream\n");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\nendstream");
        }
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = out.len();
    let size = max_num + 1;
    let xref_hdr = format!("xref\n0 {size}\n0000000000 65535 f \n");
    out.extend_from_slice(xref_hdr.as_bytes());
    for num in 1..size {
        if let Some(&(off, gen_num)) = offsets.get(&num) {
            let line = format!("{off:010} {gen_num:05} n \n");
            out.extend_from_slice(line.as_bytes());
        } else {
            out.extend_from_slice(b"0000000000 65535 f \n");
        }
    }

    let mut final_trailer = trailer.clone();
    final_trailer.set("Size", i64::from(size));
    out.extend_from_slice(b"trailer\n");
    write_dict(&mut out, &final_trailer, &Style::compact());
    let footer = format!("\nstartxref\n{xref_offset}\n%%EOF\n");
    out.extend_from_slice(footer.as_bytes());
    out
}

// =========================================================================
// /EFF Deferred Attachment Authentication (ISO 32000-2 Clause 7.6.6) (E-61)
// =========================================================================

const EFF_PBKDF2_ROUNDS: u32 = 100_000;

/// Callback supplying credentials on demand when opening a crypt-filter protected attachment
/// (`/EFF` with `/AuthEvent /EFOpen`, `ISO 32000-2` Clause 7.6.6).
pub trait AttachmentAuthHandler: Send + Sync {
    /// Returns the password/passphrase for `filename` protected by crypt filter `filter_name`,
    /// or `None` if the user cancels or has no credential.
    fn authenticate_attachment(&self, filename: &str, filter_name: &str) -> Option<String>;
}

/// Options for [`attach_protected_file`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ProtectedAttachmentOptions {
    /// Crypt filter name referenced in `/DecodeParms` and `/EFF` (defaults to `"StdCF"`).
    pub filter_name: String,
    /// Optional `MIME` media type (`/Subtype` on the embedded file stream).
    pub mime_type: Option<String>,
    /// Optional human-readable description (`/Desc` on the file specification).
    pub description: Option<String>,
}

impl Default for ProtectedAttachmentOptions {
    fn default() -> Self {
        Self {
            filter_name: "StdCF".to_owned(),
            mime_type: None,
            description: None,
        }
    }
}

/// Embeds `data` as an `/AuthEvent /EFOpen` crypt-filter protected attachment named `filename`
/// using standard `AES-256-CBC` (`/CFM /AESV3`, 16-byte IV prefix + PKCS#7 padding) stream
/// encryption, leaving the rest of the document readable without prompting until
/// [`read_protected_attachment`] opens this attachment.
///
/// # Errors
///
/// Returns [`SyntaxError::InvalidOption`] if `filename` or `options.filter_name` is empty, or
/// [`SyntaxError::Encryption`] if random generation or encryption fails.
pub fn attach_protected_file(
    file: &File,
    filename: &str,
    data: &[u8],
    password: &str,
    options: &ProtectedAttachmentOptions,
) -> Result<File, SyntaxError> {
    if filename.is_empty() || options.filter_name.is_empty() {
        return Err(SyntaxError::InvalidOption(
            "protected attachment requires non-empty filename and filter name",
        ));
    }

    let compressed = encode_flate(data, 6);
    let mut salt = [0u8; 16];
    random_bytes(&mut salt).map_err(|err| SyntaxError::Encryption(err.to_string()))?;

    let mut derived_key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        &salt,
        EFF_PBKDF2_ROUNDS,
        &mut derived_key,
    );

    // Standard PDF AESV3 stream payload: 16-byte random IV followed by AES-256-CBC-PKCS7 ciphertext.
    let payload = aes256_cbc_encrypt_with_iv(&derived_key, &compressed)?;
    let key_tag = compute_eff_key_tag(&derived_key, &options.filter_name, filename, &payload)?;

    let mut crypt_parms = Dict::new();
    crypt_parms.set("Type", Object::name("CryptFilterDecodeParms"));
    crypt_parms.set("Name", Object::name(&options.filter_name));

    let mut ef_stream_dict = Dict::new();
    ef_stream_dict.set("Type", Object::name("EmbeddedFile"));
    if let Some(mime) = &options.mime_type {
        ef_stream_dict.set("Subtype", Object::name(mime));
    }
    ef_stream_dict.set(
        "Filter",
        vec![Object::name("Crypt"), Object::name("FlateDecode")],
    );
    ef_stream_dict.set("DecodeParms", vec![Object::from(crypt_parms), Object::Null]);
    let mut params = Dict::new();
    params.set("Size", data.len() as i64);
    params.set("CheckSum", PdfString::new_hex(key_tag));
    ef_stream_dict.set("Params", params);

    let mut edit = Edit::new(file);
    let stream_ref = edit.add(Stream::new(ef_stream_dict, payload));

    let mut ef_dict = Dict::new();
    ef_dict.set("UF", stream_ref);
    ef_dict.set("F", stream_ref);

    let mut filespec = Dict::new();
    filespec.set("Type", Object::name("Filespec"));
    filespec.set("F", PdfString::from_text(filename));
    filespec.set("UF", PdfString::from_text(filename));
    filespec.set("EF", ef_dict);
    if let Some(desc) = &options.description {
        filespec.set("Desc", PdfString::from_text(desc));
    }
    let filespec_ref = edit.add(filespec);

    // Insert into /Names /EmbeddedFiles name tree.
    let root = file.root();
    let mut names_dict = file
        .get(&root, "Names")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    let existing_tree = names_dict
        .get("EmbeddedFiles")
        .map(|obj| file.resolve(obj))
        .unwrap_or(Object::Null);
    let mut entries = read_name_tree(file, &existing_tree);
    entries.retain(|(k, _)| k.to_text() != filename);
    entries.push((
        PdfString::from_text(filename),
        Object::Reference(filespec_ref),
    ));
    let new_tree_ref = write_name_tree(&mut edit, entries);
    names_dict.set("EmbeddedFiles", new_tree_ref);

    // Record /EFF crypt filter descriptor (ISO 32000-2 /AESV3 with /AuthEvent /EFOpen).
    let mut cf_entry = Dict::new();
    cf_entry.set("Type", Object::name("CryptFilter"));
    cf_entry.set("CFM", Object::name("AESV3"));
    cf_entry.set("AuthEvent", Object::name("EFOpen"));
    cf_entry.set("Length", 32i64);
    cf_entry.set("Salt", PdfString::new_hex(salt));

    let mut eff_cf = file
        .get(&root, "EFF")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    eff_cf.set(&options.filter_name, cf_entry);

    edit.update_root(|catalog| {
        catalog.set("Names", names_dict);
        catalog.set("EFF", eff_cf);
    });

    Ok(edit.commit())
}

/// Reads the embedded attachment `filename` from `file`, invoking `auth` only when the attachment
/// stream uses deferred `/Crypt` (`/AuthEvent /EFOpen`) protection.
///
/// Unprotected attachments are returned directly without calling `auth`.
///
/// # Errors
///
/// Returns [`SyntaxError::Damaged`] if the attachment is missing or malformed,
/// [`SyntaxError::PasswordRequired`] if `auth` returns `None`, or [`SyntaxError::WrongPassword`]
/// if decryption or authentication fails.
pub fn read_protected_attachment(
    file: &File,
    filename: &str,
    auth: &dyn AttachmentAuthHandler,
) -> Result<Vec<u8>, SyntaxError> {
    let root = file.root();
    let names_dict = file
        .get(&root, "Names")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    let tree = names_dict
        .get("EmbeddedFiles")
        .map(|obj| file.resolve(obj))
        .unwrap_or(Object::Null);
    let entries = read_name_tree(file, &tree);

    let mut target_spec_obj = None;
    for (key, value) in &entries {
        if key.to_text() == filename {
            target_spec_obj = Some(file.resolve(value));
            break;
        }
        if let Some(spec) = FileSpec::read(file, value)
            && spec.name == filename
        {
            target_spec_obj = Some(file.resolve(value));
            break;
        }
    }

    let spec_obj =
        target_spec_obj.ok_or(SyntaxError::Damaged("named embedded attachment not found"))?;
    let spec_dict = spec_obj.as_dict().ok_or(SyntaxError::WrongObject(
        "attachment entry is not a Filespec",
    ))?;
    let ef_dict = file
        .get(spec_dict, "EF")
        .as_dict()
        .cloned()
        .ok_or(SyntaxError::Damaged("Filespec lacks /EF dictionary"))?;

    let stream = ["UF", "F", "Unix", "DOS", "Mac"]
        .into_iter()
        .find_map(|key| match file.get(&ef_dict, key) {
            Object::Stream(stream) => Some(stream),
            _ => None,
        })
        .ok_or(SyntaxError::Damaged("Filespec /EF lacks embedded stream"))?;

    if let Some((filter_name, has_flate)) = detect_crypt_filter(file, &stream.dict) {
        let password = auth
            .authenticate_attachment(filename, &filter_name)
            .ok_or(SyntaxError::PasswordRequired)?;

        let raw = file.stream_raw(&stream);
        if raw.len() < 32 {
            return Err(SyntaxError::Damaged(
                "protected attachment stream is shorter than AES-256-CBC IV + block",
            ));
        }

        let eff_dict = file
            .get(&root, "EFF")
            .as_dict()
            .and_then(|eff| eff.get(&filter_name))
            .and_then(|entry| file.resolve(entry).as_dict().cloned())
            .ok_or(SyntaxError::Damaged(
                "protected attachment /EFF crypt filter is missing",
            ))?;
        let cfm_obj = file.get(&eff_dict, "CFM");
        let cfm = cfm_obj.as_name().map(Name::as_bytes);
        if cfm != Some(b"AESV3") {
            return Err(SyntaxError::UnsupportedEncryption(
                "protected attachment /EFF crypt filter must use /CFM /AESV3".into(),
            ));
        }
        let salt = file
            .get(&eff_dict, "Salt")
            .as_string()
            .map(|s| s.as_bytes().to_vec())
            .ok_or(SyntaxError::Damaged(
                "protected attachment /EFF crypt filter lacks /Salt",
            ))?;

        let mut derived_key = [0u8; 32];
        pbkdf2_hmac::<Sha256>(
            password.as_bytes(),
            &salt,
            EFF_PBKDF2_ROUNDS,
            &mut derived_key,
        );

        let params =
            file.get(&stream.dict, "Params")
                .as_dict()
                .cloned()
                .ok_or(SyntaxError::Damaged(
                    "protected attachment stream lacks /Params dictionary",
                ))?;
        let stored_tag = file
            .get(&params, "CheckSum")
            .as_string()
            .map(|s| s.as_bytes().to_vec())
            .ok_or(SyntaxError::Damaged(
                "protected attachment /Params lacks /CheckSum",
            ))?;
        if stored_tag.len() != 32 {
            return Err(SyntaxError::Damaged(
                "protected attachment /Params /CheckSum must be 32 bytes",
            ));
        }
        let expected_tag = compute_eff_key_tag(&derived_key, &filter_name, filename, &raw)?;
        if !constant_time_eq(&stored_tag, &expected_tag) {
            return Err(SyntaxError::WrongPassword);
        }

        let decrypted = aes256_cbc_decrypt_with_iv(&derived_key, &raw)?;
        if has_flate {
            let limit = file.limits().max_decoded_stream;
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&decrypted, limit).map_err(
                |err| match err.status {
                    miniz_oxide::inflate::TINFLStatus::HasMoreOutput => SyntaxError::LimitExceeded(
                        "protected attachment exceeds max decoded stream size",
                    ),
                    _ => SyntaxError::WrongPassword,
                },
            )
        } else {
            Ok(decrypted)
        }
    } else {
        let decoded = file.stream_bytes(&stream);
        Ok(decoded.data)
    }
}

fn compute_eff_key_tag(
    key: &[u8; 32],
    filter_name: &str,
    filename: &str,
    ciphertext: &[u8],
) -> Result<[u8; 32], SyntaxError> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key)
        .map_err(|_| SyntaxError::Encryption("failed to initialize EFF HMAC".into()))?;
    mac.update(filter_name.as_bytes());
    mac.update(b":");
    mac.update(filename.as_bytes());
    mac.update(b":");
    mac.update(ciphertext);
    let mut out = [0u8; 32];
    out.copy_from_slice(&mac.finalize().into_bytes());
    Ok(out)
}

fn decode_objstm_bytes(dict: &Dict, plain_stream: &[u8]) -> Result<Vec<u8>, SyntaxError> {
    let filter_name = match dict.get("Filter") {
        Some(Object::Name(n)) => Some(n.as_bytes()),
        Some(Object::Array(items)) if items.len() == 1 => items[0].as_name().map(Name::as_bytes),
        _ => None,
    };
    match filter_name {
        None => Ok(plain_stream.to_vec()),
        Some(b"FlateDecode" | b"Fl") => {
            let decoded = rupdf_codec::decode(
                plain_stream,
                &rupdf_codec::Filter::Flate(rupdf_codec::Predictor::default()),
                64 * 1024 * 1024,
            );
            if decoded.error.is_some() && decoded.data.is_empty() {
                return Err(SyntaxError::Damaged("failed to decompress /ObjStm"));
            }
            Ok(decoded.data)
        }
        _ => Err(SyntaxError::UnsupportedEncryption(
            "unsupported filter on encrypted /ObjStm".into(),
        )),
    }
}

fn parse_objstm_entries(dict: &Dict, decoded: &[u8]) -> Vec<(u32, Object)> {
    let Some(n_i) = dict.get("N").and_then(Object::as_int) else {
        return Vec::new();
    };
    let Some(first_i) = dict.get("First").and_then(Object::as_int) else {
        return Vec::new();
    };
    let (Ok(count), Ok(first)) = (usize::try_from(n_i), usize::try_from(first_i)) else {
        return Vec::new();
    };
    if first > decoded.len() {
        return Vec::new();
    }
    let mut header_parser = Parser::new(&decoded[..first], 0, 32);
    let mut pairs = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let Some(Object::Int(obj_num)) = header_parser.parse_object() else {
            break;
        };
        let Some(Object::Int(rel_off)) = header_parser.parse_object() else {
            break;
        };
        if let (Ok(num), Ok(off)) = (u32::try_from(obj_num), usize::try_from(rel_off)) {
            pairs.push((num, off));
        }
    }
    let mut out = Vec::with_capacity(pairs.len());
    for (num, rel_off) in pairs {
        if let Some(pos) = first.checked_add(rel_off)
            && pos < decoded.len()
        {
            let mut obj_parser = Parser::new(decoded, pos, 128);
            if let Some(obj) = obj_parser.parse_object() {
                out.push((num, obj));
            }
        }
    }
    out
}

fn detect_crypt_filter(file: &File, stream_dict: &Dict) -> Option<(String, bool)> {
    let filter_obj = file.get(stream_dict, "Filter");
    let filters: Vec<String> = match &filter_obj {
        Object::Name(name) => vec![name.to_text().into_owned()],
        Object::Array(items) => items
            .iter()
            .filter_map(|item| {
                file.resolve(item)
                    .as_name()
                    .map(|name| name.to_text().into_owned())
            })
            .collect(),
        _ => Vec::new(),
    };
    let crypt_idx = filters.iter().position(|f| f == "Crypt")?;
    let has_flate = filters.iter().any(|f| f == "FlateDecode");

    let parms_obj = file.get(stream_dict, "DecodeParms");
    let crypt_parms = match &parms_obj {
        Object::Dict(dict) if crypt_idx == 0 => Some(Dict::clone(dict)),
        Object::Array(items) => items
            .get(crypt_idx)
            .and_then(|item| file.resolve(item).as_dict().cloned()),
        _ => None,
    };

    let filter_name = crypt_parms
        .as_ref()
        .and_then(|dict| {
            file.get(dict, "Name")
                .as_name()
                .map(|n| n.to_text().into_owned())
        })
        .or_else(|| {
            file.trailer()
                .get("Encrypt")
                .map(|obj| file.resolve(obj))
                .and_then(|obj| obj.as_dict().cloned())
                .and_then(|enc| {
                    file.get(&enc, "EFF")
                        .as_name()
                        .map(|n| n.to_text().into_owned())
                })
        })
        .unwrap_or_else(|| "Identity".to_owned());

    if filter_name == "Identity" {
        return None;
    }
    Some((filter_name, has_flate))
}

// =========================================================================
// Library-Level Progressive Byte-Range PDF Loader (E-90)
// =========================================================================

/// Result of attempting to open a partially downloaded `PDF` in [`ProgressivePdfLoader`].
#[derive(Debug)]
#[non_exhaustive]
pub enum ProgressiveOutcome {
    /// Enough bytes are present to open the [`File`] snapshot.
    Ready(File),
    /// Additional bytes in `start..end` must be fetched before opening can continue.
    NeedRange {
        /// Inclusive byte offset where missing data begins.
        start: usize,
        /// Exclusive byte offset where missing data ends.
        end: usize,
    },
}

/// Pure-Rust sparse byte-range accumulator for progressively opening `PDF` documents over
/// `HTTP Range` or chunked streams across `CLI`, viewer, and language bindings.
#[derive(Debug, Clone)]
pub struct ProgressivePdfLoader {
    total_len: usize,
    buffer: Vec<u8>,
    ranges: Vec<Range<usize>>,
}

impl ProgressivePdfLoader {
    /// Creates an empty loader expecting a `PDF` of `total_len` bytes.
    #[must_use]
    pub const fn new(total_len: usize) -> Self {
        Self {
            total_len,
            buffer: Vec::new(),
            ranges: Vec::new(),
        }
    }

    /// Returns the total byte length of the complete `PDF`.
    #[must_use]
    pub const fn total_len(&self) -> usize {
        self.total_len
    }

    /// Returns the total number of distinct bytes received so far.
    #[must_use]
    pub fn received_bytes(&self) -> usize {
        self.ranges
            .iter()
            .map(|range| range.end - range.start)
            .sum()
    }

    /// Returns `true` when every byte in `0..self.total_len()` has been received.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.total_len == 0
            || matches!(self.ranges.as_slice(), [only] if *only == (0..self.total_len))
    }

    /// Appends a received byte slice starting at file byte `offset`, coalescing overlapping or
    /// adjacent ranges.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError::InvalidOption`] if `offset + bytes.len()` exceeds [`Self::total_len`].
    pub fn append_range(&mut self, offset: usize, bytes: &[u8]) -> Result<(), SyntaxError> {
        let end = offset
            .checked_add(bytes.len())
            .ok_or(SyntaxError::InvalidOption("byte range arithmetic overflow"))?;
        if end > self.total_len {
            return Err(SyntaxError::InvalidOption(
                "byte range exceeds declared total PDF length",
            ));
        }
        if bytes.is_empty() {
            return Ok(());
        }
        if self.buffer.len() < end {
            self.buffer.resize(end, 0);
        }
        self.buffer[offset..end].copy_from_slice(bytes);

        self.ranges.push(offset..end);
        self.ranges.sort_by_key(|range| range.start);
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(self.ranges.len());
        for range in self.ranges.drain(..) {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => {
                    last.end = last.end.max(range.end);
                }
                _ => merged.push(range),
            }
        }
        self.ranges = merged;
        Ok(())
    }

    /// Returns all byte ranges in `0..self.total_len()` that have not yet been received.
    #[must_use]
    pub fn missing_ranges(&self) -> Vec<Range<usize>> {
        let mut missing = Vec::new();
        let mut cursor = 0usize;
        for range in &self.ranges {
            if cursor < range.start {
                missing.push(cursor..range.start);
            }
            cursor = cursor.max(range.end);
        }
        if cursor < self.total_len {
            missing.push(cursor..self.total_len);
        }
        missing
    }

    /// Builds an [`Available`] descriptor reflecting the ranges currently loaded.
    #[must_use]
    pub fn available(&self) -> Available {
        Available {
            total_len: self.total_len,
            ranges: self.ranges.clone(),
        }
    }

    /// Attempts to open the partially loaded `PDF` with `options`.
    ///
    /// Returns [`ProgressiveOutcome::Ready`] once enough structure (header, cross-reference, and
    /// catalog) has arrived, or [`ProgressiveOutcome::NeedRange`] specifying the next byte window
    /// required by the parser.
    ///
    /// # Errors
    ///
    /// Propagates non-`MissingData` [`SyntaxError`] failures such as invalid headers, wrong
    /// passwords, or cancellation.
    pub fn try_open(&self, options: &OpenOptions) -> Result<ProgressiveOutcome, SyntaxError> {
        let mut opts = options.clone();
        opts.available = Some(self.available());
        match File::open(Arc::from(self.buffer.as_slice()), &opts) {
            Ok(file) => Ok(ProgressiveOutcome::Ready(file)),
            Err(SyntaxError::MissingData { start, end }) => {
                Ok(ProgressiveOutcome::NeedRange { start, end })
            }
            Err(other) => Err(other),
        }
    }
}

// =========================================================================
// Shared Internal Helpers (DER, Hex, Header Scan)
// =========================================================================

const OID_RSA_ENCRYPTION: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
const OID_RSAES_OAEP: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x07];
const OID_MGF1: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x08];
const OID_SHA256_WITH_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B];
const OID_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01];
const OID_ENVELOPED_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x03];
const OID_AUTH_DATA: &[u8] = &[
    0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x10, 0x01, 0x02,
];
const OID_HMAC_WITH_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x09];
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
const OID_AES256_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2A];
const OID_COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03];

struct DerElem<'a> {
    tag: u8,
    content: &'a [u8],
    raw: &'a [u8],
}

fn der_parse(data: &[u8]) -> Option<(DerElem<'_>, &[u8])> {
    let &tag = data.first()?;
    let &len_byte = data.get(1)?;
    let (len, header_len) = if len_byte & 0x80 == 0 {
        (usize::from(len_byte), 2usize)
    } else {
        let count = usize::from(len_byte & 0x7F);
        if count == 0 || count > 4 || data.len() < 2 + count {
            return None;
        }
        let mut len = 0usize;
        for &b in &data[2..2 + count] {
            len = (len << 8) | usize::from(b);
        }
        (len, 2 + count)
    };
    let end = header_len.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    Some((
        DerElem {
            tag,
            content: &data[header_len..end],
            raw: &data[..end],
        },
        &data[end..],
    ))
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 6);
    out.push(tag);
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        let bytes = (len as u32).to_be_bytes();
        let first = bytes.iter().position(|&b| b != 0).unwrap_or(3);
        out.push(0x80 | ((4 - first) as u8));
        out.extend_from_slice(&bytes[first..]);
    }
    out.extend_from_slice(content);
    out
}

fn der_sequence(items: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_oid(arcs: &[u8]) -> Vec<u8> {
    der_tlv(0x06, arcs)
}

fn der_integer(unsigned_be: &[u8]) -> Vec<u8> {
    let trimmed = unsigned_be
        .iter()
        .position(|&b| b != 0)
        .map_or(&unsigned_be[unsigned_be.len().saturating_sub(1)..], |i| {
            &unsigned_be[i..]
        });
    if trimmed.is_empty() {
        return der_tlv(0x02, &[0]);
    }
    if trimmed[0] & 0x80 != 0 {
        let mut padded = Vec::with_capacity(trimmed.len() + 1);
        padded.push(0);
        padded.extend_from_slice(trimmed);
        der_tlv(0x02, &padded)
    } else {
        der_tlv(0x02, trimmed)
    }
}

fn strip_leading_zero(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0]).unwrap_or(bytes)
}

fn uint_be(bytes: &[u8], min_len: usize) -> Option<BoxedUint> {
    let bits = u32::try_from(bytes.len().max(min_len).max(1))
        .ok()?
        .checked_mul(8)?;
    BoxedUint::from_be_slice(bytes, bits).ok()
}

fn find_pdf_header(bytes: &[u8]) -> Option<usize> {
    let limit = bytes.len().min(1024);
    bytes[..limit].windows(5).position(|w| w == b"%PDF-")
}

#[cfg(test)]
fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn encode_hex_upper(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0F)] as char);
    }
    out
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}

    assert_shared::<MacLocation>();
    assert_shared::<PdfMacInfo>();
    assert_shared::<EncryptMetadataPolicy>();
    assert_shared::<PubSecOptions>();
    assert_shared::<PubSecRecipient>();
    assert_shared::<RecipientEnvelope>();
    assert_shared::<RecipientKey>();
    assert_shared::<ProtectedAttachmentOptions>();
    assert_shared::<ProgressiveOutcome>();
    assert_shared::<ProgressivePdfLoader>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::crypt::{EncryptionMethod, EncryptionSettings};
    use crate::syntax::write::{EncryptionChange, WriteOptions, write};

    fn sample_file() -> File {
        let mut edit = Edit::new(&File::empty());
        let stream_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 10 50 Td (Confidential PDF Payload) Tj ET".to_vec(),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(612),
                Object::Int(792),
            ],
        );
        page.set("Contents", stream_ref);
        edit.insert_page(0, page).expect("inserts page");
        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Security Extensions Test"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));
        edit.commit()
    }

    // -----------------------------------------------------------------
    // E-59: ISO/TS 32004 MAC Tests
    // -----------------------------------------------------------------

    #[test]
    fn pdf_mac_embed_verify_and_detect_tampering_on_catalog_and_encrypt_dict() {
        let file = sample_file();
        let plain_bytes = write(&file, &WriteOptions::default()).expect("writes PDF");
        let key = [0x42u8; 32];

        // Catalog MAC
        let (with_mac, info) =
            embed_pdf_mac(&plain_bytes, &key, MacLocation::Catalog).expect("embeds catalog MAC");
        assert!(info.valid);
        assert_eq!(info.location, MacLocation::Catalog);

        let verified = verify_pdf_mac(&with_mac, &key).expect("verifies catalog MAC");
        assert!(verified.valid);
        assert_eq!(verified.embedded_mac, info.embedded_mac);

        // Tamper 1 byte -> MAC verification fails.
        let mut tampered = with_mac.clone();
        tampered[20] ^= 0xFF;
        let bad = verify_pdf_mac(&tampered, &key).expect("runs MAC check on tampered PDF");
        assert!(!bad.valid);

        // EncryptDict MAC on an AES-256-GCM encrypted PDF.
        let enc_opts = WriteOptions {
            encryption: EncryptionChange::Set(EncryptionSettings {
                method: EncryptionMethod::Aes256Gcm,
                user_password: "secret".to_owned(),
                owner_password: "owner".to_owned(),
                ..EncryptionSettings::default()
            }),
            ..WriteOptions::default()
        };
        let enc_bytes = write(&file, &enc_opts).expect("writes AES-GCM PDF");
        let (enc_with_mac, enc_info) =
            embed_pdf_mac(&enc_bytes, &key, MacLocation::EncryptDict).expect("embeds Encrypt MAC");
        assert!(enc_info.valid);
        assert_eq!(enc_info.location, MacLocation::EncryptDict);
        let enc_verified = verify_pdf_mac(&enc_with_mac, &key).expect("verifies Encrypt MAC");
        assert!(enc_verified.valid);
        assert_eq!(enc_verified.location, MacLocation::EncryptDict);
    }

    // -----------------------------------------------------------------
    // E-60: /PubSec Certificate Encryption Tests
    // -----------------------------------------------------------------

    #[test]
    fn pubsec_certificate_encryption_roundtrip_and_wrong_key_rejection() {
        let file = sample_file();
        let alice_key = RecipientKey::generate();
        let bob_key = RecipientKey::generate();
        let mallory_key = RecipientKey::generate();

        let alice_cert = alice_key.self_signed_certificate_der("Alice");
        let bob_cert = bob_key.self_signed_certificate_der("Bob");

        let recipients = vec![
            PubSecRecipient::new(alice_cert, Permissions::ALL),
            PubSecRecipient::new(bob_cert, Permissions::PRINT),
        ];

        let encrypted = encrypt_for_certificates(&file, &recipients, &PubSecOptions::default())
            .expect("encrypts for two X.509 recipients");
        assert!(contains_subslice(&encrypted, b"/Adobe.PubSec"));
        assert!(contains_subslice(&encrypted, b"/adbe.pkcs7.s5"));

        // Alice decrypts cleanly with her Permissions::ALL preserved.
        let alice_file =
            decrypt_with_recipient_key(&encrypted, &alice_key).expect("Alice decrypts PDF");
        assert_eq!(alice_file.page_count(), 1);
        assert!(alice_file.is_encrypted());
        assert_eq!(alice_file.permissions(), Permissions::ALL);
        let title = alice_file
            .get(alice_file.trailer(), "Info")
            .as_dict()
            .and_then(|dict| dict.get("Title"))
            .and_then(Object::as_string)
            .map(PdfString::to_text);
        assert_eq!(title.as_deref(), Some("Security Extensions Test"));

        // Bob decrypts cleanly and receives ONLY his restricted Permissions::PRINT.
        let bob_file = decrypt_with_recipient_key(&encrypted, &bob_key).expect("Bob decrypts PDF");
        assert_eq!(bob_file.page_count(), 1);
        assert!(bob_file.is_encrypted());
        assert_eq!(bob_file.permissions(), Permissions::PRINT);
        assert!(bob_file.permissions().can_print());
        assert!(!bob_file.permissions().can_copy());
        assert!(!bob_file.permissions().can_modify());

        // Mallory is rejected with WrongPassword.
        let mallory_res = decrypt_with_recipient_key(&encrypted, &mallory_key);
        assert!(matches!(mallory_res, Err(SyntaxError::WrongPassword)));
    }

    #[test]
    fn mac_ignores_comment_spoofing_and_rejects_unverified_auth_attrs() {
        let file = sample_file();
        let plain_bytes = write(&file, &WriteOptions::default()).expect("writes PDF");
        let key = [0x42u8; 32];

        // A fake /MAC in a trailing comment must NOT be treated as a structural /MAC token.
        let mut spoofed = plain_bytes;
        let fake_cms = encode_hex_upper(&encode_cms_authenticated_data(&[0x11; 32]));
        spoofed.extend_from_slice(format!("\n% /MAC <{fake_cms}>\n").as_bytes());
        assert!(matches!(
            verify_pdf_mac(&spoofed, &key),
            Err(SyntaxError::Damaged(_))
        ));

        // CMS AuthenticatedData carrying unexpected authAttrs [2] must be rejected.
        let mac_alg = der_sequence(&[&der_oid(OID_HMAC_WITH_SHA256), &der_tlv(0x05, &[])]);
        let encap = der_sequence(&[&der_oid(OID_DATA)]);
        let bogus_auth_attrs = der_tlv(0xA2, &[0x30, 0x00]);
        let auth_data = der_sequence(&[
            &der_integer(&[0]),
            &der_tlv(0x31, &[]),
            &mac_alg,
            &encap,
            &bogus_auth_attrs,
            &der_tlv(0x04, &[0x22; 32]),
        ]);
        let cms_with_attrs = der_sequence(&[&der_oid(OID_AUTH_DATA), &der_tlv(0xA0, &auth_data)]);
        assert!(decode_cms_authenticated_data(&cms_with_attrs).is_none());
    }

    #[test]
    fn eff_enforces_checksum_cfm_and_decompression_limit() {
        let base = sample_file();
        let payload = vec![0x55_u8; 16_384];
        let with_att = attach_protected_file(
            &base,
            "bomb.bin",
            &payload,
            "ef-pass",
            &ProtectedAttachmentOptions::default(),
        )
        .expect("attaches");

        // 1. Decompression limit exceeded returns LimitExceeded instead of OOM.
        let raw_bytes = write(&with_att, &WriteOptions::default()).expect("writes");
        let mut limits = Limits::default();
        limits.max_decoded_stream = 1_024;
        let tight = File::open(
            Arc::from(raw_bytes),
            &OpenOptions {
                limits,
                ..OpenOptions::default()
            },
        )
        .expect("opens");
        let bomb_res =
            read_protected_attachment(&tight, "bomb.bin", &StaticAuth(Some("ef-pass".into())));
        assert!(matches!(bomb_res, Err(SyntaxError::LimitExceeded(_))));

        // 2. Stripping /Params /CheckSum must fail rather than bypassing HMAC authentication.
        let mut stripped_edit = Edit::new(&with_att);
        let ef_ids: Vec<ObjRef> = with_att
            .object_ids()
            .into_iter()
            .filter(|&id| {
                with_att
                    .object(id)
                    .as_stream()
                    .is_some_and(|s| s.dict.is_type("EmbeddedFile"))
            })
            .collect();
        assert_eq!(ef_ids.len(), 1);
        let Object::Stream(ef_stream) = with_att.object(ef_ids[0]) else {
            panic!("expected EmbeddedFile stream");
        };
        let mut ef_stream = Stream::clone(&ef_stream);
        ef_stream.dict.remove("Params");
        stripped_edit.set(ef_ids[0], ef_stream);
        let stripped = stripped_edit.commit();
        let no_cs =
            read_protected_attachment(&stripped, "bomb.bin", &StaticAuth(Some("ef-pass".into())));
        assert!(matches!(no_cs, Err(SyntaxError::Damaged(_))));

        // 3. Changing /EFF /StdCF /CFM away from /AESV3 must be rejected.
        let mut bad_cfm_edit = Edit::new(&with_att);
        bad_cfm_edit.update_root(|root| {
            if let Some(mut eff) = root.get("EFF").and_then(Object::as_dict).cloned()
                && let Some(mut cf) = eff.get("StdCF").and_then(Object::as_dict).cloned()
            {
                cf.set("CFM", Object::name("V2"));
                eff.set("StdCF", cf);
                root.set("EFF", eff);
            }
        });
        let bad_cfm = bad_cfm_edit.commit();
        let cfm_res =
            read_protected_attachment(&bad_cfm, "bomb.bin", &StaticAuth(Some("ef-pass".into())));
        assert!(matches!(
            cfm_res,
            Err(SyntaxError::UnsupportedEncryption(_))
        ));
    }

    #[test]
    fn parse_object_from_xref_breaks_self_referential_length_cycle() {
        let mut raw = b"%PDF-1.7\n".to_vec();
        let o1 = raw.len();
        raw.extend_from_slice(b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n");
        let o2 = raw.len();
        raw.extend_from_slice(b"2 0 obj\n<</Type/Pages/Kids[]/Count 0>>\nendobj\n");
        let o3 = raw.len();
        raw.extend_from_slice(b"3 0 obj\n<</Length 3 0 R>>\nstream\nabc\nendstream\nendobj\n");
        let xref_pos = raw.len();
        raw.extend_from_slice(
            format!(
                "xref\n0 4\n0000000000 65535 f \n{o1:010} 00000 n \n{o2:010} 00000 n \n{o3:010} 00000 n \n\
                 trailer\n<</Size 4/Root 1 0 R>>\nstartxref\n{xref_pos}\n%%EOF\n"
            )
            .as_bytes(),
        );
        let limits = Limits::default();
        let diagnostics = Diagnostics::new();
        let loaded = xref::load(
            &xref::Source {
                data: &raw,
                header: 0,
                available: None,
                limits: &limits,
                diagnostics: &diagnostics,
            },
            None,
        )
        .expect("loads xref");
        let parsed = parse_object_from_xref(&raw, &loaded, 3).expect("does not stack overflow");
        assert_eq!(parsed.1.as_deref(), Some(&b"abc"[..]));
    }

    // -----------------------------------------------------------------
    // E-61: /EFF Deferred Attachment Auth Tests
    // -----------------------------------------------------------------

    struct StaticAuth(Option<String>);

    impl AttachmentAuthHandler for StaticAuth {
        fn authenticate_attachment(&self, _filename: &str, _filter_name: &str) -> Option<String> {
            self.0.clone()
        }
    }

    #[test]
    fn eff_deferred_attachment_auth_requires_password_and_decrypts_cleanly() {
        let base = sample_file();
        let secret_payload = b"Top-secret spreadsheet attachment payload 2026!";
        let with_att = attach_protected_file(
            &base,
            "secret.csv",
            secret_payload,
            "ef-pass-123",
            &ProtectedAttachmentOptions::default(),
        )
        .expect("attaches protected file");

        // No password -> PasswordRequired.
        let cancelled = read_protected_attachment(&with_att, "secret.csv", &StaticAuth(None));
        assert!(matches!(cancelled, Err(SyntaxError::PasswordRequired)));

        // Wrong password -> WrongPassword.
        let wrong = read_protected_attachment(
            &with_att,
            "secret.csv",
            &StaticAuth(Some("wrong-pass".to_owned())),
        );
        assert!(matches!(wrong, Err(SyntaxError::WrongPassword)));

        // Correct password -> exact plaintext restored.
        let ok = read_protected_attachment(
            &with_att,
            "secret.csv",
            &StaticAuth(Some("ef-pass-123".to_owned())),
        )
        .expect("decrypts protected attachment");
        assert_eq!(ok, secret_payload);
    }

    // -----------------------------------------------------------------
    // E-90: Library-Level ProgressivePdfLoader Tests
    // -----------------------------------------------------------------

    #[test]
    fn progressive_pdf_loader_fetches_requested_ranges_until_ready() {
        let file = sample_file();
        let full_bytes = write(&file, &WriteOptions::default()).expect("writes PDF");

        let mut loader = ProgressivePdfLoader::new(full_bytes.len());
        assert_eq!(loader.received_bytes(), 0);
        assert!(!loader.is_complete());
        assert_eq!(loader.missing_ranges(), vec![0..full_bytes.len()]);

        // Drive loader by feeding only the byte ranges it requests.
        let opts = OpenOptions::default();
        let mut iterations = 0usize;
        let opened = loop {
            iterations += 1;
            assert!(iterations < 32, "progressive loader did not converge");
            match loader
                .try_open(&opts)
                .expect("progressive try_open succeeds")
            {
                ProgressiveOutcome::Ready(ready) => break ready,
                ProgressiveOutcome::NeedRange { start, end } => {
                    let clamped_end = end.min(full_bytes.len());
                    loader
                        .append_range(start, &full_bytes[start..clamped_end])
                        .expect("appends requested range");
                }
            }
        };
        assert_eq!(opened.page_count(), 1);
    }
}
