//! `rupdf clean` -- repair, rewrite, garbage-collect, compress/decompress, sanitize, linearize,
//! encrypt/decrypt, rewrite images, deduplicate, and subset fonts/pages of a PDF file.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use rupdf_codec::encode_zlib_optimal;
use rupdf_codec::image::encode::Jpeg2000Quality;
use rupdf_pdf::content::{Sanitizer, rewrite_pages};
use rupdf_pdf::interactive::{Appearances, annotations};
use rupdf_pdf::protect::{
    DeduplicateOptions, ImageCompression, ImageRewriteOptions, ImageSubSettings, KeepLarger,
    ResubsetOptions, deduplicate, resubset_fonts, rewrite_images,
};
use rupdf_pdf::resource::Loader;
use rupdf_pdf::syntax::write::{
    Compression, EncryptionChange, Garbage, StreamMode, WriteMode, WriteOptions, replace_file, save,
};
use rupdf_pdf::syntax::{
    Edit, EncryptMetadataPolicy, EncryptionMethod, EncryptionSettings, File, Object, OpenOptions,
    Permissions, PubSecOptions, PubSecRecipient, RecipientKey, Stream, check,
    decrypt_with_recipient_key, encrypt_for_certificates,
};
use rupdf_pdf::writer::{copy_encryption_settings, remove_usage_restrictions};
use serde_json::json;

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::error::{CliError, CliResult};
use crate::output_fmt::{RunIo, build_loader_options};
use crate::pages::parse_page_ranges;

const CLEAN_SHORT: &str = "p:gzfidacslSDE:O:U:u:o:P:Ite:AmvLZ";
const CLEAN_LONG: &[LongFlag] = &[
    LongFlag::switch("pretty"),
    LongFlag::switch("decrypt"),
    LongFlag::switch("incremental"),
    LongFlag::switch("objstms"),
    LongFlag::switch("object-streams"),
    LongFlag::switch("subset-fonts"),
    LongFlag::switch("deduplicate"),
    LongFlag::switch("deterministic"),
    LongFlag::switch("brotli"),
    LongFlag::switch("zopfli"),
    LongFlag::value("copy-encryption"),
    LongFlag::switch("remove-restrictions"),
    LongFlag::switch("verbose"),
    LongFlag::switch("structure"),
    LongFlag::value("user-password"),
    LongFlag::value("owner-password"),
    LongFlag::value("pubsec-cert"),
    LongFlag::value("pubsec-key"),
    LongFlag::value("font-dir"),
    LongFlag::value("cmap-dir"),
    LongFlag::value("recompress-images-when"),
    LongFlag::value("downsample-dpi"),
    LongFlag::value("jpeg-quality"),
    LongFlag::value("color-lossy-image-recompression-method"),
    LongFlag::value("color-lossy-image-recompression-quality"),
    LongFlag::value("color-lossy-image-subsample-method"),
    LongFlag::value("color-lossy-image-subsample-threshold"),
    LongFlag::value("color-lossy-image-subsample-to"),
    LongFlag::value("color-lossless-image-recompression-method"),
    LongFlag::value("color-lossless-image-recompression-quality"),
    LongFlag::value("color-lossless-image-subsample-method"),
    LongFlag::value("color-lossless-image-subsample-threshold"),
    LongFlag::value("color-lossless-image-subsample-to"),
    LongFlag::value("gray-lossy-image-recompression-method"),
    LongFlag::value("gray-lossy-image-recompression-quality"),
    LongFlag::value("gray-lossy-image-subsample-method"),
    LongFlag::value("gray-lossy-image-subsample-threshold"),
    LongFlag::value("gray-lossy-image-subsample-to"),
    LongFlag::value("gray-lossless-image-recompression-method"),
    LongFlag::value("gray-lossless-image-recompression-quality"),
    LongFlag::value("gray-lossless-image-subsample-method"),
    LongFlag::value("gray-lossless-image-subsample-threshold"),
    LongFlag::value("gray-lossless-image-subsample-to"),
    LongFlag::value("bitonal-image-recompression-method"),
    LongFlag::value("bitonal-image-subsample-method"),
    LongFlag::value("bitonal-image-subsample-threshold"),
    LongFlag::value("bitonal-image-subsample-to"),
];

/// Runs the `clean` command.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, unreadable PDF, or write errors.
pub(crate) fn run(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: CLEAN_SHORT,
        long: CLEAN_LONG,
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        write_help(io)?;
        return Ok(());
    }

    let input_path = &parsed.positionals()[0];
    let copy_enc_path = parsed.long_value("copy-encryption");
    let pubsec_certs = parsed.long_values("pubsec-cert");
    let pubsec_key_path = parsed.long_value("pubsec-key");
    let explicit_encrypt_method = parsed.value('E');
    let decrypt_requested =
        parsed.has('D') || parsed.has_long("decrypt") || parsed.has_long("remove-restrictions");
    let has_explicit_password = parsed.value('U').is_some()
        || parsed.value('u').is_some()
        || parsed.long_value("user-password").is_some()
        || parsed.value('O').is_some()
        || parsed.long_value("owner-password").is_some();
    let has_explicit_encrypt = explicit_encrypt_method.is_some() || copy_enc_path.is_some();
    let defaulted_encryption = explicit_encrypt_method.is_none()
        && copy_enc_path.is_none()
        && pubsec_certs.is_empty()
        && !decrypt_requested
        && has_explicit_password;
    let preserve_metadata = parsed.has('m');
    let preserve_structure = parsed.has_long("structure");

    if !pubsec_certs.is_empty()
        && (has_explicit_encrypt || parsed.has('D') || parsed.has_long("decrypt"))
    {
        return Err(CliError::usage(
            "--pubsec-cert cannot be combined with -E, --copy-encryption, or -D / --decrypt",
        ));
    }

    let raw_effort: u8 = match parsed.value('e') {
        None => 6,
        Some(raw) => raw
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|&lvl| lvl <= 100)
            .ok_or_else(|| {
                CliError::usage(format!(
                    "invalid compression effort {raw:?} for '-e'; expected 0..100"
                ))
            })?,
    };
    let effort_level: u8 = if raw_effort <= 10 {
        raw_effort
    } else {
        ((u16::from(raw_effort) + 5) / 10).min(10) as u8
    };

    // Determine output path: positional[1] (unless omitted, defaulting to `out.pdf`), or `-o`
    // when `-E` / `--copy-encryption` is not explicitly set.
    let (output_path, page_specs): (String, &[String]) =
        if let Some(pos_out) = parsed.positionals().get(1) {
            (pos_out.clone(), &parsed.positionals()[2..])
        } else if !has_explicit_encrypt && let Some(o_val) = parsed.value('o') {
            (o_val.to_owned(), &[])
        } else {
            ("out.pdf".to_owned(), &[])
        };

    let cancel = io.cancel_token();
    let raw_bytes: Arc<[u8]> = fs::read(input_path)?.into();
    let input_len = raw_bytes.len();
    let opened = if let Some(key_path) = pubsec_key_path {
        let key_bytes = fs::read(key_path).map_err(|err| {
            CliError::runtime(format!("cannot read --pubsec-key {key_path:?}: {err}"))
        })?;
        let key_der = decode_single_pem_or_der(&key_bytes, "RSA private key")?;
        let recipient_key = RecipientKey::from_pkcs8_der(&key_der)
            .or_else(|_| RecipientKey::from_pkcs1_der(&key_der))?;
        decrypt_with_recipient_key(&raw_bytes, &recipient_key)?
    } else {
        let open_opts = OpenOptions {
            password: parsed.value('p').map(str::to_owned),
            cancel: cancel.clone(),
            ..OpenOptions::default()
        };
        File::open(raw_bytes, &open_opts)?
    };
    let verbose = parsed.has('v') || parsed.has_long("verbose");
    let (mut file, problems_found) = if opened.was_repaired() || verbose || json_mode {
        let checked = check(&opened)?;
        (checked.file, checked.problems.len())
    } else {
        (opened, 0)
    };

    // Optional page subsetting.
    let orig_page_count = file.page_count();
    if !page_specs.is_empty() {
        let selected = parse_page_ranges(page_specs, orig_page_count)?;
        let mut edit = Edit::new(&file);
        edit.rearrange_pages(&selected)?;
        file = edit.commit();
    }

    // Optional annotation & form widget appearance regeneration (`-A` missing only, `-AA` all).
    let appearance_count = parsed.count('A');
    if appearance_count > 0 {
        let force_all = appearance_count >= 2;
        let loader_opts = build_loader_options(io, &parsed)?;
        let mut appearances = Appearances::new(loader_opts);
        let mut edit = Edit::new(&file);
        let mut touched = false;
        for page_idx in 0..file.page_count() {
            if let Ok(page_annots) = annotations(&file, page_idx) {
                for annot in page_annots {
                    if (force_all || !annot.has_appearance())
                        && let Some(id) = annot.id()
                        && appearances.update(&mut edit, id).is_ok()
                    {
                        touched = true;
                    }
                }
            }
        }
        if touched {
            appearances.finish(&mut edit)?;
            file = edit.commit();
        }
    }

    // Optional content-stream cleaning / sanitization (-c or -s).
    if parsed.has('c') || parsed.has('s') {
        let loader = Loader::new(file.clone(), build_loader_options(io, &parsed)?);
        let all_pages: Vec<usize> = (0..file.page_count()).collect();
        let mut edit = Edit::new(&file);
        let mut sanitizer = Sanitizer::new();
        rewrite_pages(&mut edit, &loader, &all_pages, &mut sanitizer, &cancel)?;
        if parsed.has('s') {
            if !preserve_metadata {
                edit.set_trailer_entry("Info", None);
                edit.update_root(|root| {
                    root.remove("Metadata");
                });
            }
            if !preserve_structure {
                edit.update_root(|root| {
                    root.remove("StructTreeRoot");
                    root.remove("MarkInfo");
                });
            }
        }
        file = edit.commit();
    }

    // Optional image rewriting (`--recompress-images-when`, `--color-lossy-image-*`, etc.).
    let mut images_rewritten = 0_usize;
    if let Some(img_opts) = build_clean_image_rewrite_options(&parsed, effort_level)? {
        let loader = Loader::new(file.clone(), build_loader_options(io, &parsed)?);
        let (rewritten, rep) = rewrite_images(&file, &loader, &img_opts, &cancel)?;
        images_rewritten = rep.images_rewritten;
        file = rewritten;
    }

    // Optional font resubsetting (`-S` or `--subset-fonts`).
    let subset_fonts = parsed.has('S') || parsed.has_long("subset-fonts");
    if subset_fonts {
        let loader = Loader::new(file.clone(), build_loader_options(io, &parsed)?);
        let (resub, _) = resubset_fonts(&file, &loader, &ResubsetOptions::default(), &cancel)?;
        file = resub;
    }

    // Optional removal of encryption and catalog usage restrictions (`--remove-restrictions`).
    let removed_restrictions = parsed.has_long("remove-restrictions");
    if removed_restrictions {
        file = remove_usage_restrictions(&file)?;
    }

    // Optional explicit deduplication pass (`--deduplicate`).
    if parsed.has_long("deduplicate") {
        let (deduped, _) = deduplicate(&file, &DeduplicateOptions::default(), &cancel)?;
        file = deduped;
    }

    // Optional optimal Zopfli flate recompression (`-Z` / `--zopfli`).
    let use_zopfli = parsed.has('Z') || parsed.has_long("zopfli");
    let zopfli_streams_optimized = if use_zopfli && !parsed.has('d') {
        let iterations = usize::from(raw_effort.clamp(1, 50));
        let (opt_file, count) = zopfli_recompress_streams(&file, iterations);
        file = opt_file;
        count
    } else {
        0
    };

    let mut garbage = match parsed.count('g') {
        0 => Garbage::None,
        1 => Garbage::Unused,
        2 => Garbage::Compact,
        3 => Garbage::MergeDuplicates,
        _ => Garbage::MergeStreams,
    };
    if parsed.has_long("deduplicate") {
        garbage = garbage.max(Garbage::MergeStreams);
    }

    let streams = if parsed.has('d') {
        StreamMode::Decompress
    } else if use_zopfli {
        StreamMode::Keep
    } else if parsed.has('z') {
        StreamMode::Compress
    } else {
        StreamMode::Keep
    };

    let compress_fonts = (!parsed.has('d') && !use_zopfli && parsed.has('f')).then_some(true);
    let compress_images = (!parsed.has('d') && !use_zopfli && parsed.has('i')).then_some(true);

    let compression = if parsed.has_long("brotli") {
        Compression::Brotli(effort_level)
    } else {
        Compression::Flate(effort_level)
    };

    let mut effective_encryption_method: Option<&'static str> = None;
    let encryption = if parsed.has('D') || parsed.has_long("decrypt") || removed_restrictions {
        EncryptionChange::Remove
    } else if let Some(src_path) = copy_enc_path {
        let src_bytes: Arc<[u8]> = fs::read(src_path)?.into();
        let src_file = File::open(
            src_bytes,
            &OpenOptions {
                password: parsed.value('p').map(str::to_owned),
                cancel: cancel.clone(),
                ..OpenOptions::default()
            },
        )?;
        let mut settings = copy_encryption_settings(&src_file).ok_or_else(|| {
            CliError::usage(format!(
                "source PDF {src_path:?} passed to --copy-encryption is not encrypted"
            ))
        })?;
        if let Some(u) = parsed
            .value('U')
            .or_else(|| parsed.value('u'))
            .or_else(|| parsed.long_value("user-password"))
        {
            settings.user_password = u.to_owned();
        }
        if let Some(o) = parsed
            .value('O')
            .or_else(|| parsed.value('o'))
            .or_else(|| parsed.long_value("owner-password"))
        {
            settings.owner_password = o.to_owned();
        }
        if let Some(p_str) = parsed.value('P') {
            settings.permissions = parse_permissions(p_str)?;
        }
        effective_encryption_method = Some(encryption_method_label(settings.method));
        EncryptionChange::Set(settings)
    } else if explicit_encrypt_method.is_some() || defaulted_encryption {
        let method = match explicit_encrypt_method {
            Some(enc_name) => parse_encryption_method(enc_name)?,
            None => EncryptionMethod::Aes256,
        };
        effective_encryption_method = Some(encryption_method_label(method));
        let user_pw = parsed
            .value('U')
            .or_else(|| parsed.value('u'))
            .or_else(|| parsed.long_value("user-password"))
            .unwrap_or("")
            .to_owned();
        let owner_pw = if explicit_encrypt_method.is_some() {
            parsed
                .value('O')
                .or_else(|| parsed.value('o'))
                .or_else(|| parsed.long_value("owner-password"))
        } else {
            parsed
                .value('O')
                .or_else(|| parsed.long_value("owner-password"))
        }
        .unwrap_or("")
        .to_owned();
        let permissions = match parsed.value('P') {
            Some(p_str) => parse_permissions(p_str)?,
            None => Permissions::ALL,
        };
        EncryptionChange::Set(EncryptionSettings {
            method,
            user_password: user_pw,
            owner_password: owner_pw,
            permissions,
            plain_metadata: preserve_metadata,
        })
    } else {
        EncryptionChange::Keep
    };

    let linearize = parsed.has('l') || parsed.has('L');
    let object_streams =
        (parsed.has_long("object-streams") || parsed.has_long("objstms")) && !linearize;
    let pretty = parsed.has_long("pretty") || (!parsed.has('t') && parsed.has('d'));
    let mode = if parsed.has('I') || parsed.has_long("incremental") {
        WriteMode::Incremental
    } else {
        WriteMode::Rewrite
    };

    let write_opts = WriteOptions {
        mode,
        streams,
        compression,
        garbage,
        encryption,
        object_streams,
        linearize,
        pretty,
        ascii: parsed.has('a'),
        deterministic: parsed.has_long("deterministic"),
        compress_fonts,
        compress_images,
        ..WriteOptions::default()
    };

    if !pubsec_certs.is_empty() {
        let permissions = match parsed.value('P') {
            Some(p_str) => parse_permissions(p_str)?,
            None => Permissions::ALL,
        };
        let mut recipients = Vec::new();
        for cert_path in pubsec_certs {
            let raw_cert = fs::read(cert_path).map_err(|err| {
                CliError::runtime(format!("cannot read --pubsec-cert {cert_path:?}: {err}"))
            })?;
            for cert_der in decode_all_pem_or_der(&raw_cert, "X.509 certificate")? {
                recipients.push(PubSecRecipient::new(cert_der, permissions));
            }
        }
        let mut pubsec_opts = PubSecOptions::default();
        pubsec_opts.metadata = if preserve_metadata {
            EncryptMetadataPolicy::PlainMetadata
        } else {
            EncryptMetadataPolicy::EncryptMetadata
        };
        let encrypted = encrypt_for_certificates(&file, &recipients, &pubsec_opts)?;
        replace_file(Path::new(&output_path), &encrypted)?;
    } else {
        save(&file, &output_path, &write_opts)?;
    }
    let output_len = fs::metadata(&output_path).map(|m| m.len()).unwrap_or(0);

    if verbose && !json_mode {
        if defaulted_encryption {
            writeln!(
                io.stderr,
                "clean: password specified without -E; defaulted encryption method to aes-256"
            )?;
        }
        writeln!(
            io.stderr,
            "clean: {input_path} -> {output_path} ({input_len} -> {output_len} bytes, {} pages, zopfli_streams={zopfli_streams_optimized})",
            file.page_count()
        )?;
    }

    if json_mode {
        io.write_json(&json!({
            "command": "clean",
            "input": input_path,
            "output": output_path,
            "input_bytes": input_len,
            "output_bytes": output_len,
            "input_pages": orig_page_count,
            "output_pages": file.page_count(),
            "structural_problems_checked": problems_found,
            "garbage_level": parsed.count('g').min(4),
            "linearized": linearize,
            "object_streams": object_streams,
            "subset_fonts": subset_fonts,
            "images_rewritten": images_rewritten,
            "zopfli": use_zopfli,
            "zopfli_streams_optimized": zopfli_streams_optimized,
            "removed_restrictions": removed_restrictions,
            "preserve_metadata": preserve_metadata,
            "preserve_structure": preserve_structure,
            "encryption_method": effective_encryption_method,
            "encryption_defaulted": defaulted_encryption,
            "pubsec_encrypted": !pubsec_certs.is_empty(),
            "pubsec_decrypted": pubsec_key_path.is_some(),
        }))?;
    }

    Ok(())
}

pub(crate) fn zopfli_recompress_streams(file: &File, iterations: usize) -> (File, usize) {
    let mut edit = Edit::new(file);
    let mut optimized = 0_usize;
    let iters = iterations.max(1);
    for id in file.object_ids() {
        let Object::Stream(stream) = file.object(id) else {
            continue;
        };
        // Never compress XMP `/Type /Metadata` streams (ISO 19005-1 6.7.2 / ISO 32000-1 14.3.2)
        // or PDF layout streams (`/Type /ObjStm`, `/Type /XRef`).
        if stream.dict.is_type("Metadata")
            || stream.dict.is_type("ObjStm")
            || stream.dict.is_type("XRef")
        {
            continue;
        }
        if stream
            .dict
            .get("Subtype")
            .and_then(Object::as_name)
            .is_some_and(|n| n.as_bytes() == b"Image")
        {
            continue;
        }
        if stream.dict.contains_key("DecodeParms") || stream.dict.contains_key("DP") {
            continue;
        }
        let eligible_filter = match stream.dict.get("Filter") {
            None => true,
            Some(Object::Name(n)) => n.as_bytes() == b"FlateDecode",
            _ => false,
        };
        if !eligible_filter {
            continue;
        }
        let decoded = file.stream_bytes(&stream).data;
        if decoded.is_empty() {
            continue;
        }
        let compressed = encode_zlib_optimal(&decoded, iters);
        if compressed.len() < stream.data.len()
            || stream.dict.get("Filter").is_none() && compressed.len() < decoded.len()
        {
            let mut new_dict = stream.dict.clone();
            new_dict.set("Filter", Object::name("FlateDecode"));
            new_dict.set("Length", Object::Int(compressed.len() as i64));
            edit.set(
                id,
                Object::Stream(Arc::new(Stream::new(new_dict, compressed))),
            );
            optimized += 1;
        }
    }
    if optimized > 0 {
        (edit.commit(), optimized)
    } else {
        (file.clone(), 0)
    }
}

pub(crate) fn build_clean_image_rewrite_options(
    parsed: &ParsedArgs,
    flate_effort: u8,
) -> CliResult<Option<ImageRewriteOptions>> {
    let when = parsed.long_value("recompress-images-when");
    if let Some(w) = when
        && w.trim().eq_ignore_ascii_case("never")
    {
        return Ok(None);
    }

    let keep_larger = match when.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("smaller") => KeepLarger::Never,
        Some("always") => KeepLarger::Always,
        Some(other) => {
            return Err(CliError::usage(format!(
                "invalid --recompress-images-when {other:?}; expected never, smaller, or always"
            )));
        }
    };

    let global_dpi = match parsed.long_value("downsample-dpi") {
        Some(raw) => Some(parse_positive_dpi(raw, "--downsample-dpi")?),
        None => None,
    };
    let global_jpeg_q = match parsed.long_value("jpeg-quality") {
        Some(raw) => Some(parse_quality_1_100(raw, "--jpeg-quality")?),
        None => None,
    };

    let mut any_flag = when.is_some() || global_dpi.is_some() || global_jpeg_q.is_some();
    let mut opts = ImageRewriteOptions::default();

    let configure_sub = |sub: &mut ImageSubSettings,
                         prefix: &str,
                         allow_jpeg_alias: bool,
                         is_bitonal: bool|
     -> CliResult<bool> {
        let mut touched = false;
        sub.keep_larger = keep_larger;
        if let Some(dpi) = global_dpi {
            sub.target_dpi = Some(dpi);
            sub.threshold_dpi = Some((dpi * 1.5).max(dpi));
            touched = true;
        }
        if allow_jpeg_alias && let Some(q) = global_jpeg_q {
            sub.compression = ImageCompression::Jpeg(q);
            touched = true;
        }

        let method_flag = format!("{prefix}-recompression-method");
        let qual_flag = format!("{prefix}-recompression-quality");
        let sub_method_flag = format!("{prefix}-subsample-method");
        let thresh_flag = format!("{prefix}-subsample-threshold");
        let to_flag = format!("{prefix}-subsample-to");

        if let Some(sm) = parsed.long_value(&sub_method_flag) {
            validate_subsample_method(sm, &sub_method_flag)?;
            touched = true;
        }
        let explicit_quality = if !is_bitonal {
            match parsed.long_value(&qual_flag) {
                Some(q_raw) => {
                    touched = true;
                    Some(parse_quality_1_100(q_raw, &qual_flag)?)
                }
                None => global_jpeg_q,
            }
        } else {
            None
        };
        if let Some(m_raw) = parsed.long_value(&method_flag) {
            sub.compression = parse_image_compression(
                m_raw,
                explicit_quality.unwrap_or(80),
                flate_effort.max(1),
                is_bitonal,
                &method_flag,
            )?;
            touched = true;
        } else if !is_bitonal && parsed.long_value(&qual_flag).is_some() {
            sub.compression = ImageCompression::Jpeg(explicit_quality.unwrap_or(80));
        }

        if let Some(th_raw) = parsed.long_value(&thresh_flag) {
            sub.threshold_dpi = Some(parse_positive_dpi(th_raw, &thresh_flag)?);
            touched = true;
        }
        if let Some(to_raw) = parsed.long_value(&to_flag) {
            let to_dpi = parse_positive_dpi(to_raw, &to_flag)?;
            sub.target_dpi = Some(to_dpi);
            if sub.threshold_dpi.is_none() {
                sub.threshold_dpi = Some(to_dpi);
            } else if let Some(th) = sub.threshold_dpi
                && th < to_dpi
            {
                sub.threshold_dpi = Some(to_dpi);
            }
            touched = true;
        } else if let Some(th) = sub.threshold_dpi
            && sub.target_dpi.is_none()
        {
            sub.target_dpi = Some(th);
        }
        Ok(touched)
    };

    any_flag |= configure_sub(&mut opts.color.lossy, "color-lossy-image", true, false)?;
    any_flag |= configure_sub(
        &mut opts.color.lossless,
        "color-lossless-image",
        false,
        false,
    )?;
    any_flag |= configure_sub(&mut opts.gray.lossy, "gray-lossy-image", true, false)?;
    any_flag |= configure_sub(&mut opts.gray.lossless, "gray-lossless-image", false, false)?;
    any_flag |= configure_sub(&mut opts.monochrome.lossless, "bitonal-image", false, true)?;
    opts.monochrome.lossy = opts.monochrome.lossless.clone();

    Ok(any_flag.then_some(opts))
}

fn parse_positive_dpi(raw: &str, flag: &str) -> CliResult<f32> {
    raw.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| CliError::usage(format!("invalid DPI {raw:?} for {flag}")))
}

fn parse_quality_1_100(raw: &str, flag: &str) -> CliResult<u8> {
    raw.trim()
        .parse::<u8>()
        .ok()
        .filter(|&q| (1..=100).contains(&q))
        .ok_or_else(|| {
            CliError::usage(format!(
                "invalid quality {raw:?} for {flag}; expected 1..100"
            ))
        })
}

fn validate_subsample_method(raw: &str, flag: &str) -> CliResult<()> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "average" | "box" => Ok(()),
        other => Err(CliError::usage(format!(
            "unsupported subsample method {other:?} for {flag}; only 'average' (area box filter) is supported"
        ))),
    }
}

fn decode_single_pem_or_der(raw: &[u8], label: &str) -> CliResult<Vec<u8>> {
    let items = decode_all_pem_or_der(raw, label)?;
    items
        .into_iter()
        .next()
        .ok_or_else(|| CliError::usage(format!("{label} file contains no DER/PEM data")))
}

fn decode_all_pem_or_der(raw: &[u8], label: &str) -> CliResult<Vec<Vec<u8>>> {
    if raw.first() == Some(&0x30) {
        return Ok(vec![raw.to_vec()]);
    }
    let text = str::from_utf8(raw)
        .map_err(|_| CliError::usage(format!("{label} is neither valid DER nor UTF-8 PEM")))?;
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(begin) = rest.find("-----BEGIN ") {
        let after_begin = &rest[begin..];
        let Some(nl) = after_begin.find('\n') else {
            break;
        };
        let body = &after_begin[nl + 1..];
        let Some(end) = body.find("-----END ") else {
            break;
        };
        if let Some(der) = decode_base64_pem(&body[..end])
            && der.first() == Some(&0x30)
        {
            out.push(der);
        }
        rest = &body[end + 9..];
    }
    if out.is_empty() {
        return Err(CliError::usage(format!(
            "{label} is neither valid DER nor PEM"
        )));
    }
    Ok(out)
}

fn decode_base64_pem(text: &str) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc = 0_u32;
    let mut bits = 0_u8;
    for b in text.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            buf.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(buf)
}

fn parse_image_compression(
    raw: &str,
    quality: u8,
    flate_effort: u8,
    is_bitonal: bool,
    flag: &str,
) -> CliResult<ImageCompression> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "keep" | "same" | "none" => Ok(ImageCompression::Keep),
        "flate" | "zlib" | "zip" => Ok(ImageCompression::Flate(flate_effort.clamp(1, 10))),
        "fax" | "ccitt" | "g4" | "ccitt-g4" => {
            if !is_bitonal {
                return Err(CliError::usage(format!(
                    "CCITT Group 4 fax compression is only valid for bitonal images ({flag})"
                )));
            }
            Ok(ImageCompression::CcittG4)
        }
        "jpeg" | "jpg" | "dct" if !is_bitonal => Ok(ImageCompression::Jpeg(quality)),
        "j2k" | "jp2" | "jpx" | "jpeg2000" if !is_bitonal => {
            Ok(ImageCompression::Jpeg2000(Jpeg2000Quality::Lossy(quality)))
        }
        "j2k-lossless" | "jpx-lossless" if !is_bitonal => {
            Ok(ImageCompression::Jpeg2000(Jpeg2000Quality::Lossless))
        }
        other => Err(CliError::usage(format!(
            "unknown image recompression method {other:?} for {flag}"
        ))),
    }
}

const fn encryption_method_label(method: EncryptionMethod) -> &'static str {
    match method {
        EncryptionMethod::Rc4Bits40 => "rc4-40",
        EncryptionMethod::Rc4Bits128 => "rc4-128",
        EncryptionMethod::Aes128 => "aes-128",
        EncryptionMethod::Aes256 => "aes-256",
        EncryptionMethod::Aes256Gcm => "aes-256-gcm",
        _ => "unknown",
    }
}

fn parse_encryption_method(name: &str) -> CliResult<EncryptionMethod> {
    match name.trim().to_ascii_lowercase().as_str() {
        "rc4-40" | "rc440" => Ok(EncryptionMethod::Rc4Bits40),
        "rc4-128" | "rc4128" | "rc4" => Ok(EncryptionMethod::Rc4Bits128),
        "aes-128" | "aes128" => Ok(EncryptionMethod::Aes128),
        "aes-256" | "aes256" | "aes" => Ok(EncryptionMethod::Aes256),
        "aes-256-gcm" | "aes256-gcm" | "aes-gcm" | "gcm" => Ok(EncryptionMethod::Aes256Gcm),
        "none" => Err(CliError::usage("use -D / --decrypt to remove encryption")),
        other => Err(CliError::usage(format!(
            "unknown encryption method {other:?}; expected rc4-40, rc4-128, aes-128, aes-256, or aes-256-gcm"
        ))),
    }
}

fn parse_permissions(spec: &str) -> CliResult<Permissions> {
    if let Ok(raw) = spec.trim().parse::<i32>() {
        return Ok(Permissions::from_entry(raw));
    }
    // Keep screen-reader accessibility text extraction permitted on all named permission specs
    // (ISO 14289-1 §7.16 / ISO 32000-2 §7.6.4.2; V-11).
    let mut perms = Permissions::NONE.with(Permissions::ACCESSIBILITY);
    for token in spec.split(',') {
        match token.trim().to_ascii_lowercase().as_str() {
            "all" => perms = Permissions::ALL,
            "none" => perms = Permissions::NONE.with(Permissions::ACCESSIBILITY),
            "print" => perms = perms.with(Permissions::PRINT),
            "print-hq" | "hqprint" => {
                perms = perms
                    .with(Permissions::PRINT)
                    .with(Permissions::PRINT_HIGH_QUALITY);
            }
            "modify" => perms = perms.with(Permissions::MODIFY),
            "copy" => perms = perms.with(Permissions::COPY),
            "annotate" => perms = perms.with(Permissions::ANNOTATE),
            "forms" | "fill-forms" => perms = perms.with(Permissions::FILL_FORMS),
            "accessibility" => perms = perms.with(Permissions::ACCESSIBILITY),
            "assemble" => perms = perms.with(Permissions::ASSEMBLE),
            other => {
                return Err(CliError::usage(format!(
                    "invalid permission token {other:?}; expected integer bitmask or comma-separated names"
                )));
            }
        }
    }
    Ok(perms)
}

fn write_help(io: &mut RunIo<'_>) -> CliResult<()> {
    writeln!(
        io.stdout,
        "Usage: {} clean [options] <input.pdf> [output.pdf] [pages...]\n\
         \n\
         Repair, rewrite, garbage-collect, compress/decompress, sanitize, linearize,\n\
         encrypt/decrypt, rewrite images, and subset fonts/pages of a PDF file.\n\
         Supports linearized saving (-l), ISO/TS 32003 AES-256-GCM (-E aes-256-gcm),\n\
         and ISO 32000-2 X.509 /PubSec certificate encryption (--pubsec-cert / --pubsec-key).\n\
         \n\
         Options:\n\
           -p <password>  Password for encrypted input PDF\n\
           -g             Garbage collect unused objects (-gg compact, -ggg dedup, -gggg dedup streams)\n\
           -z             Compress streams (Flate; add --brotli for Brotli)\n\
           -f             Compress font streams\n\
           -i             Compress image streams\n\
           -e <0..100>    Compression effort level (default 6; 11..100 scales to Flate 1..10 or Zopfli iterations)\n\
           -Z / --zopfli  Optimal Zopfli Flate stream recompression (preserves XMP /Metadata)\n\
           -m             Preserve document /Info and /Metadata during sanitize (-s) or leave metadata plain when encrypting\n\
           --structure    Preserve /StructTreeRoot and /MarkInfo during sanitize (-s)\n\
           --pubsec-cert <pem|der>  Encrypt output PDF with X.509 /PubSec certificate(s) (repeatable)\n\
           --pubsec-key <pem|der>   Decrypt input /PubSec PDF using recipient RSA private key\n\
           -v / --verbose Print input/output size summary to stderr\n\
           -L             Alias for -l (linearize output PDF)\n\
           --copy-encryption <src.pdf>  Copy encryption algorithm and permissions from another PDF\n\
           --remove-restrictions        Remove encryption and catalog /Perms usage restrictions\n\
           -d             Decompress streams\n\
           -a             ASCII-hex encode streams\n\
           -c             Clean/normalize content streams\n\
           -s             Sanitize content streams\n\
           -S             Re-subset embedded fonts to used glyphs (alias: --subset-fonts)\n\
           -A             Create missing annotation appearances (-AA recreates all appearances)\n\
           -l             Linearize output PDF for fast web view\n\
           -I             Incremental update save (alias: --incremental)\n\
           -D             Decrypt (remove encryption; alias: --decrypt)\n\
           -E <method>    Encrypt: rc4-40, rc4-128, aes-128, aes-256 (recommended), aes-256-gcm\n\
                          Note: aes-256-gcm (ISO/TS 32003) is an experimental PDF 2.0 extension with\n\
                          limited third-party viewer interoperability (qpdf, PDFium, MuPDF, and most\n\
                          viewers cannot open it yet); use aes-256 for maximum compatibility.\n\
           -U <password>  User password when encrypting (aliases: -u, --user-password; defaults -E to aes-256)\n\
           -O <password>  Owner password when encrypting (also -o when -E is set; defaults -E to aes-256)\n\
           -P <perms>     Permission bitmask or names (print,copy,modify,annotate,forms,assemble;\n\
                          named lists always keep screen-reader accessibility enabled per ISO 14289-1)\n\
           -t             Compact object formatting\n\
           --object-streams  Compress objects into PDF 1.5 object streams (alias: --objstms)\n\
           --deduplicate     Deduplicate identical objects and streams\n\
           --downsample-dpi <dpi>  Downsample images above 1.5x <dpi> down to <dpi>\n\
           --jpeg-quality <1..100> Recompress lossy images as JPEG at <quality>\n\
           --recompress-images-when <never|smaller|always>\n\
           --color-lossy-image-recompression-method <keep|flate|jpeg|j2k>\n\
           --color-lossy-image-recompression-quality <1..100>\n\
           --color-lossy-image-subsample-method <average|box>\n\
           --color-lossy-image-subsample-threshold <dpi>\n\
           --color-lossy-image-subsample-to <dpi>\n\
           --color-lossless-image-* / --gray-lossy-image-* / --gray-lossless-image-* / --bitonal-image-*\n\
           --pretty          Pretty-print PDF dictionaries\n\
           --deterministic   Produce repeatable byte-identical output\n\
           --json            Emit JSON summary",
        io.program
    )?;
    Ok(())
}
