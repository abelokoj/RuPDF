//! Phase 19 & 20 CLI commands and pre-press helpers:
//!
//! - `redact`: search, regex, `PII`, and rectangle redaction with `--preview` (`E-62`).
//! - `pdfa-convert`: `PDF/A` (`1b`/`1a`/`2b`/`2u`/`2a`/`3b`/`3u`/`3a`/`4`/`4e`/`4f`) archival
//!   conversion (`E-46`).
//! - `tag`: structure tree inspection (`--dump`), heuristic auto-tagging (`--auto`), human
//!   accessibility todo export/import (`--report`, `--answers`), and attribute editing (`--set-alt`,
//!   `--set-role`, `--title`) (`E-50`, `E-51`, `V-05`).
//! - `pdfua`: end-to-end `PDF/UA` remediation workflow that tags untagged `PDF`s without inventing
//!   fake `"Figure"` alt text, applies human answers, checks conformance, and stamps the `pdfuaid`
//!   `XMP` marker only when zero open items remain.
//! - [`export_separations`]: `CMYK` + spot-plate `PNG` separation export for `draw --separations`
//!   (`E-65`).
//! - [`compute_ink_report`]: per-page `CMYK` ink coverage report for `info --ink` (`E-66`).
//! - [`run_recolor_profile`]: `ICC` output-profile recoloring for `recolor --profile <icc>`
//!   (`E-68`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rupdf_codec::encode_flate;
use rupdf_codec::image::encode::png;
use rupdf_codec::image::{AlphaMode, ImageData, SampleModel};
use rupdf_color::{ColorSpace, SeparationBehavior, Separations};
use rupdf_core::{CancelToken, Matrix, Rect};
use rupdf_display::{DisplayList, PageOptions, PagedDocument};
use rupdf_pdf::PdfDocument;
use rupdf_pdf::content::{Operation, OperationParser, Properties, page_usage, write_operations};
use rupdf_pdf::interactive::{
    AutoTagOptions, TagChild, TagEditor, TagNodeId, TagOverwritePolicy, auto_tag_pdf,
    upgrade_tags_to_pdf2,
};
use rupdf_pdf::protect::{
    ActionPolicy, AttachmentCheck, ExtendedPdfAProfile, IccRecolorOptions, PdfAConvertOptions,
    PiiPattern, RedactOptions, RedactOverlay, RedactionArea, RedactionPreviewMatch, RedactionQuery,
    collect_all_attachment_names, convert_to_pdfa, preview_redaction_matches,
    recolor_to_icc_profile, redact, verify_redacted_bytes_with_options,
};
use rupdf_pdf::resource::Loader;
use rupdf_pdf::syntax::write::{WriteOptions, save, write as write_pdf_bytes};
use rupdf_pdf::syntax::{Dict, Edit, File, Name, Object, OpenOptions, PdfString, Stream};
use rupdf_pdf::writer::{Conformance, ConformanceReport, PdfUaLevel, XmpPacket, check_conformance};
use rupdf_render::{AlphaChannel, Background, Depth, RenderOptions, Renderer, Samples};
use serde_json::{Value, json};

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::error::{CliError, CliResult, EXIT_CHECK_FAILED, EXIT_OK, EXIT_RUNTIME};
use crate::output_fmt::{
    AtomicOutputPath, RunIo, build_loader_options, is_null_output, save_pdf_atomic,
    write_output_bytes,
};

const PROCESS_PLATES: [&str; 4] = ["Cyan", "Magenta", "Yellow", "Black"];

/// Single-quote and apostrophe variants treated as equivalent in `redact --text` matching (F-04).
const SINGLE_QUOTE_VARIANTS: &[char] = &[
    '\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}', '\u{02BC}',
];
/// Double-quote variants treated as equivalent in `redact --text` matching (F-04).
const DOUBLE_QUOTE_VARIANTS: &[char] = &['"', '\u{201C}', '\u{201D}', '\u{201E}', '\u{201F}'];
/// Dash and hyphen variants treated as equivalent in `redact --text` matching (F-04).
const DASH_VARIANTS: &[char] = &[
    '-', '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}', '\u{2212}',
];

/// Builds a [`RedactionQuery`] from a `--text` literal, normalizing straight/curly quotes,
/// apostrophes, and dash variants so searching `O'Neil` matches `O’Neil` (F-04).
pub(crate) fn build_redact_text_query(literal: &str) -> RedactionQuery {
    let trimmed = literal.trim();
    let has_typographic = trimmed.chars().any(|ch| {
        SINGLE_QUOTE_VARIANTS.contains(&ch)
            || DOUBLE_QUOTE_VARIANTS.contains(&ch)
            || DASH_VARIANTS.contains(&ch)
    });
    if has_typographic && !trimmed.is_empty() {
        RedactionQuery::Regex(literal_to_typographic_regex(trimmed))
    } else {
        RedactionQuery::Literal(literal.to_owned())
    }
}

/// Converts a literal phrase into a case-insensitive NFA regex that matches straight/curly
/// apostrophes, double quotes, and Unicode dash/hyphen variants interchangeably.
pub(crate) fn literal_to_typographic_regex(literal: &str) -> String {
    let trimmed = literal.trim();
    let mut out = String::with_capacity(trimmed.len() + 32);
    out.push_str("(?i)");
    let mut in_space = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            if !in_space {
                out.push_str(r"\s+");
                in_space = true;
            }
            continue;
        }
        in_space = false;
        if SINGLE_QUOTE_VARIANTS.contains(&ch) {
            out.push_str("['\u{2018}\u{2019}\u{201A}\u{201B}\u{02BC}]");
        } else if DOUBLE_QUOTE_VARIANTS.contains(&ch) {
            out.push_str("[\"\u{201C}\u{201D}\u{201E}\u{201F}]");
        } else if DASH_VARIANTS.contains(&ch) {
            out.push_str("[\\-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{2212}]");
        } else if matches!(
            ch,
            '\\' | '.' | '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
        ) {
            out.push('\\');
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out
}

/// Collects display names of embedded files, `/Catalog /AF`, page `/AF`, object `/AF`, and
/// `/FileAttachment` annotations in `file`.
fn collect_file_attachment_names(file: &File) -> Vec<String> {
    collect_all_attachment_names(file)
}

// =========================================================================
// redact (E-62)
// =========================================================================

/// Runs the `redact` subcommand supporting literal text, regex, built-in `PII` patterns,
/// explicit page rectangles, attachment scrubbing, dry-run `--preview`, and overlay labels.
///
/// Returns [`EXIT_RUNTIME`] (`1`) when redaction fails or post-save verification detects surviving
/// redacted text in the `PDF` itself, and [`EXIT_CHECK_FAILED`] (`3`) when `0` matches are found
/// (unless `--allow-empty` is passed) or when uninspected embedded attachments remain.
///
/// # Errors
///
/// Returns [`CliError`] if flags are invalid, the `PDF` cannot be opened, or redaction fails.
pub(crate) fn run_redact(args: &[String], io: &mut RunIo<'_>) -> CliResult<u8> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("text"),
            LongFlag::value("regex"),
            LongFlag::value("pii"),
            LongFlag::switch("preview"),
            LongFlag::switch("scrub-attachments"),
            LongFlag::switch("allow-empty"),
            LongFlag::value("rect"),
            LongFlag::value("overlay"),
            LongFlag::value("font-dir"),
            LongFlag::value("cmap-dir"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} redact [options] <input.pdf>\n\
             \n\
             Permanently redact text, regex matches, PII patterns, or rectangles from a PDF.\n\
             Exits with code {EXIT_RUNTIME} if redaction fails or surviving redacted text is\n\
             detected in the output PDF (including metadata, structure, or non-standard PDF names),\n\
             and code {EXIT_CHECK_FAILED} if 0 matches are found (without --allow-empty) or\n\
             uninspected attachments remain.\n\
             \n\
             Options:\n\
               --text <literal>           Case-insensitive text to redact (repeatable; normalizes\n\
                                          straight/curly quotes, apostrophes, and dash variants)\n\
               --regex <pattern>          Regular expression to redact (repeatable)\n\
               --pii <list>               Comma-separated PII rules: email,card,ssn,phone,iban,ipv4,all\n\
               --rect <page:x0,y0,x1,y1>  Explicit 1-based page rectangle in points (repeatable)\n\
               --overlay <label>          Text drawn on top of black redaction boxes\n\
               --scrub-attachments        Remove all embedded files, /AF associated files, and\n\
                                          /FileAttachment annotations (text, Office, ZIP, PDF, images)\n\
               --allow-empty              Allow exit code 0 when 0 matches are found\n\
               --preview                  Report matched regions without modifying the PDF\n\
               -o, --output <out.pdf>     Output PDF path (default: redacted.pdf)\n\
               -p, --password <pw>        Password for encrypted PDFs\n\
               --json                     Emit machine-readable JSON output",
            io.program
        )?;
        return Ok(EXIT_OK);
    }

    let input_path = &parsed.positionals()[0];
    let password = parsed.value('p').or_else(|| parsed.long_value("password"));
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("redacted.pdf");
    let scrub_attachments = parsed.has_long("scrub-attachments");
    let allow_empty = parsed.has_long("allow-empty");

    let mut queries: Vec<RedactionQuery> = Vec::new();
    for literal in parsed.long_values("text") {
        queries.push(build_redact_text_query(literal));
    }
    for pattern in parsed.long_values("regex") {
        queries.push(RedactionQuery::Regex(pattern.clone()));
    }
    for pii_group in parsed.long_values("pii") {
        for token in pii_group.split(',') {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.eq_ignore_ascii_case("all") {
                for pat in [
                    PiiPattern::Email,
                    PiiPattern::CreditCard,
                    PiiPattern::UsSsn,
                    PiiPattern::Phone,
                    PiiPattern::Iban,
                    PiiPattern::Ipv4,
                ] {
                    queries.push(RedactionQuery::Pii(pat));
                }
            } else if let Some(pat) = PiiPattern::from_name(trimmed) {
                queries.push(RedactionQuery::Pii(pat));
            } else {
                return Err(CliError::usage(format!(
                    "unknown --pii rule {trimmed:?}; expected email, card, ssn, phone, iban, ipv4, or all"
                )));
            }
        }
    }

    let mut explicit_areas: Vec<RedactionArea> = Vec::new();
    for rect_spec in parsed.long_values("rect") {
        explicit_areas.push(parse_rect_arg(rect_spec)?);
    }

    if queries.is_empty() && explicit_areas.is_empty() {
        return Err(CliError::usage(
            "redact requires at least one of --text, --regex, --pii, or --rect",
        ));
    }

    let cancel = io.cancel_token();
    let raw: Arc<[u8]> = fs::read(input_path)?.into();
    let file = File::open(
        Arc::clone(&raw),
        &OpenOptions {
            password: password.map(str::to_owned),
            cancel: cancel.clone(),
            ..OpenOptions::default()
        },
    )?;
    let loader_opts = build_loader_options(io, &parsed)?;
    let loader = Loader::new(file.clone(), loader_opts);

    let preview_matches = if queries.is_empty() {
        Vec::new()
    } else {
        preview_redaction_matches(&file, &loader, &queries, &cancel)?
    };

    if parsed.has_long("preview") {
        let uninspected = collect_file_attachment_names(&file);
        emit_redact_preview(
            io,
            input_path,
            &preview_matches,
            &explicit_areas,
            &uninspected,
            json_mode,
        )?;
        let no_matches = preview_matches.is_empty() && explicit_areas.is_empty();
        return Ok(if no_matches && !allow_empty {
            EXIT_CHECK_FAILED
        } else {
            EXIT_OK
        });
    }

    let mut redact_opts = RedactOptions::default();
    redact_opts.password = password.map(str::to_owned);
    redact_opts.scrub_attachments = scrub_attachments;
    if let Some(label) = parsed.long_value("overlay") {
        redact_opts.default_overlay = Some(RedactOverlay::with_text(
            [0.0, 0.0, 0.0],
            label,
            [1.0, 1.0, 1.0],
        ));
    }

    let mut all_areas = explicit_areas;
    for hit in &preview_matches {
        all_areas.push(RedactionArea::quads(hit.page, hit.quads.clone()));
        if !redact_opts.extra_terms.contains(&hit.matched_text) {
            redact_opts.extra_terms.push(hit.matched_text.clone());
        }
    }
    // Always forward explicit `--text` terms into `extra_terms` so metadata, link targets
    // (`/Dest`/`/Dests`), stream-valued form `/V`, OCG layer names, page labels, and (when
    // enabled) attachments are scrubbed even if a page match used a typographic variant or had
    // zero visible page glyphs.
    for literal in parsed.long_values("text") {
        let trimmed = literal.trim();
        if !trimmed.is_empty() && !redact_opts.extra_terms.iter().any(|t| t == trimmed) {
            redact_opts.extra_terms.push(trimmed.to_owned());
        }
    }

    let verify_terms: Vec<String> = redact_opts.extra_terms.clone();

    let initial_attachments = collect_file_attachment_names(&file);
    let term_present_in_input = !verify_terms.is_empty()
        && verify_redacted_bytes_with_options(
            &raw,
            &verify_terms,
            AttachmentCheck::Include,
            password,
            &cancel,
        )
        .is_err();
    if all_areas.is_empty() && !allow_empty && !term_present_in_input {
        return emit_redact_no_matches(
            io,
            input_path,
            output_path,
            &initial_attachments,
            scrub_attachments,
            json_mode,
        );
    }

    let (redacted_file, report) = redact(&file, &loader, &all_areas, &redact_opts, &cancel)?;
    let (staged_output, saved_bytes) = if is_null_output(output_path) {
        (
            None,
            write_pdf_bytes(&redacted_file, &WriteOptions::default())?,
        )
    } else {
        let staging = AtomicOutputPath::new(output_path)?;
        save(
            &redacted_file,
            staging.temp_path(),
            &WriteOptions::default(),
        )?;
        let bytes = fs::read(staging.temp_path())?;
        (Some(staging), bytes)
    };

    let mut warnings = report.warnings.clone();
    if !report.uninspected_attachments.is_empty() {
        let hint = if scrub_attachments {
            "remove remaining attachment(s) explicitly with `rupdf attach --remove <name>` or inspect separately"
        } else {
            "re-run with --scrub-attachments to remove all attachments, or remove selectively with `rupdf attach --remove <name>`"
        };
        warnings.push(format!(
            "uninspected attachment(s) remain in {output_path} and may still contain sensitive data ({hint}): {}",
            report.uninspected_attachments.join(", ")
        ));
    }

    // S-01 / V-16: Mandatory post-save re-open verification over the serialized staged PDF bytes
    // (scanning pages, metadata, structure, `/AF`, `/EmbeddedFiles`, `/FileAttachment`, and raw
    // streams). Commit to `output_path` ONLY after verification passes; dropping `staged_output`
    // unlinks the temp file so an unsafe output never appears at `output_path`.
    if let Err(verify_err) = verify_redacted_bytes_with_options(
        &saved_bytes,
        &verify_terms,
        AttachmentCheck::Include,
        password,
        &cancel,
    ) {
        drop(staged_output);
        let hint = if scrub_attachments {
            "output not written because redacted text survived verification"
        } else {
            "output not written because redacted text survived verification (pass --scrub-attachments to scrub embedded/associated files)"
        };
        let detail = format!("post-save redaction verification failed: {verify_err}; {hint}");
        warnings.push(detail.clone());
        for warning in &warnings {
            io.emit_warning(warning.clone())?;
        }
        if json_mode {
            io.write_json(&json!({
                "command": "redact",
                "input": input_path,
                "output": output_path,
                "written": false,
                "verification_failed": true,
                "verification_error": detail,
                "matches": preview_matches.len(),
                "areas_applied": all_areas.len(),
                "removed_glyphs": report.removed_glyphs,
                "blanked_images": report.blanked_images,
                "removed_images": report.removed_images,
                "removed_paths": report.removed_paths,
                "removed_annotations": report.removed_annotations,
                "scrubbed_structure_entries": report.scrubbed_structure_entries,
                "scrubbed_metadata_entries": report.scrubbed_metadata_entries,
                "removed_attachments": report.removed_attachments,
                "uninspected_attachments": report.uninspected_attachments,
                "warnings": warnings,
            }))?;
        } else {
            writeln!(io.stderr, "error: {detail}")?;
        }
        // F-04: exit code 3 when uninspected attachments remain; exit code 1 when redacted text
        // survives in the PDF itself.
        return Ok(if report.uninspected_attachments.is_empty() {
            EXIT_RUNTIME
        } else {
            EXIT_CHECK_FAILED
        });
    }

    if let Some(staging) = staged_output {
        staging.commit()?;
    }

    for warning in &warnings {
        io.emit_warning(warning.clone())?;
    }

    let exit_code = if !report.uninspected_attachments.is_empty() {
        EXIT_CHECK_FAILED
    } else {
        EXIT_OK
    };

    if json_mode {
        io.write_json(&json!({
            "command": "redact",
            "input": input_path,
            "output": output_path,
            "written": true,
            "verification_failed": false,
            "matches": preview_matches.len(),
            "areas_applied": all_areas.len(),
            "removed_glyphs": report.removed_glyphs,
            "blanked_images": report.blanked_images,
            "removed_images": report.removed_images,
            "removed_paths": report.removed_paths,
            "removed_annotations": report.removed_annotations,
            "scrubbed_structure_entries": report.scrubbed_structure_entries,
            "scrubbed_metadata_entries": report.scrubbed_metadata_entries,
            "removed_attachments": report.removed_attachments,
            "uninspected_attachments": report.uninspected_attachments,
            "warnings": warnings,
        }))?;
        return Ok(exit_code);
    }

    writeln!(
        io.stdout,
        "Redacted {} match(es) / {} area(s) -> {output_path} (glyphs removed: {}, images blanked: {}, paths removed: {}, attachments removed: {}, uninspected attachments: {})",
        preview_matches.len(),
        all_areas.len(),
        report.removed_glyphs,
        report.blanked_images,
        report.removed_paths,
        report.removed_attachments,
        report.uninspected_attachments.len()
    )?;
    Ok(exit_code)
}

fn emit_redact_no_matches(
    io: &mut RunIo<'_>,
    input_path: &str,
    output_path: &str,
    uninspected: &[String],
    scrub_attachments: bool,
    json_mode: bool,
) -> CliResult<u8> {
    let mut warnings = vec![
        "redact found 0 matches; no areas redacted (pass --allow-empty to allow an unchanged output PDF)"
            .to_owned(),
    ];
    if !uninspected.is_empty() {
        let hint = if scrub_attachments {
            "remove remaining attachment(s) with `rupdf attach --remove <name>` or inspect separately"
        } else {
            "re-run with --scrub-attachments to remove all attachments, or remove selectively with `rupdf attach --remove <name>`"
        };
        warnings.push(format!(
            "uninspected attachment(s) present in input and may contain sensitive data ({hint}): {}",
            uninspected.join(", ")
        ));
    }
    for warning in &warnings {
        io.emit_warning(warning.clone())?;
    }
    if json_mode {
        io.write_json(&json!({
            "command": "redact",
            "input": input_path,
            "output": output_path,
            "written": false,
            "matches": 0,
            "areas_applied": 0,
            "removed_glyphs": 0,
            "blanked_images": 0,
            "removed_images": 0,
            "removed_paths": 0,
            "removed_annotations": 0,
            "scrubbed_structure_entries": 0,
            "scrubbed_metadata_entries": 0,
            "removed_attachments": 0,
            "uninspected_attachments": uninspected,
            "warnings": warnings,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Redacted 0 match(es) / 0 area(s) -> not written (use --allow-empty to permit zero matches)"
        )?;
    }
    Ok(EXIT_CHECK_FAILED)
}

fn emit_redact_preview(
    io: &mut RunIo<'_>,
    input_path: &str,
    matches: &[RedactionPreviewMatch],
    explicit_areas: &[RedactionArea],
    uninspected_attachments: &[String],
    json_mode: bool,
) -> CliResult<()> {
    let mut warnings = Vec::new();
    if !uninspected_attachments.is_empty() {
        let msg = format!(
            "input contains attachment(s) not covered by page-content preview (pass --scrub-attachments when applying redactions, or remove with `rupdf attach --remove <name>`): {}",
            uninspected_attachments.join(", ")
        );
        io.emit_warning(msg.clone())?;
        warnings.push(msg);
    }
    if json_mode {
        let items: Vec<Value> = matches
            .iter()
            .map(|m| {
                let rects: Vec<Value> = m
                    .quads
                    .iter()
                    .map(|q| {
                        let b = q.bounds();
                        json!([b.x0, b.y0, b.x1, b.y1])
                    })
                    .collect();
                json!({
                    "page": m.page + 1,
                    "rule": m.rule_label,
                    "text": m.matched_text,
                    "rects": rects,
                })
            })
            .collect();
        io.write_json(&json!({
            "command": "redact",
            "mode": "preview",
            "input": input_path,
            "match_count": matches.len(),
            "explicit_rect_count": explicit_areas.len(),
            "matches": items,
            "uninspected_attachments": uninspected_attachments,
            "warnings": warnings,
        }))?;
        return Ok(());
    }

    writeln!(
        io.stdout,
        "Redaction preview for {input_path}: {} query match(es), {} explicit rect(s)",
        matches.len(),
        explicit_areas.len()
    )?;
    for hit in matches {
        writeln!(
            io.stdout,
            "  page {:>4}  [{}]  {:?}  ({} quad(s))",
            hit.page + 1,
            hit.rule_label,
            hit.matched_text,
            hit.quads.len()
        )?;
    }
    Ok(())
}

fn parse_rect_arg(spec: &str) -> CliResult<RedactionArea> {
    let Some((page_str, coords_str)) = spec.split_once(':') else {
        return Err(CliError::usage(format!(
            "invalid --rect {spec:?}; expected <page:x0,y0,x1,y1>"
        )));
    };
    let page_1based: usize = page_str
        .trim()
        .parse()
        .map_err(|_| CliError::usage(format!("invalid page number in --rect {spec:?}")))?;
    if page_1based == 0 {
        return Err(CliError::usage("--rect page numbers are 1-based"));
    }
    let nums: Vec<f32> = coords_str
        .split(',')
        .map(|part| {
            part.trim()
                .parse::<f32>()
                .map_err(|_| CliError::usage(format!("invalid coordinate in --rect {spec:?}")))
        })
        .collect::<CliResult<Vec<f32>>>()?;
    if nums.len() != 4 || nums.iter().any(|v| !v.is_finite()) {
        return Err(CliError::usage(format!(
            "invalid --rect {spec:?}; expected 4 finite numbers x0,y0,x1,y1"
        )));
    }
    let rect = Rect::new(
        nums[0].min(nums[2]),
        nums[1].min(nums[3]),
        nums[0].max(nums[2]),
        nums[1].max(nums[3]),
    );
    Ok(RedactionArea::rect(page_1based - 1, rect))
}

// =========================================================================
// pdfa-convert (E-46)
// =========================================================================

/// Runs the `pdfa-convert` subcommand converting an existing `PDF` to `PDF/A`.
///
/// # Errors
///
/// Returns [`CliError`] if arguments are invalid, input or `ICC` files cannot be read, or saving fails.
pub(crate) fn run_pdfa_convert(args: &[String], io: &mut RunIo<'_>) -> CliResult<u8> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("level"),
            LongFlag::value("icc"),
            LongFlag::value("title"),
            LongFlag::value("lang"),
            LongFlag::switch("keep-actions"),
            LongFlag::value("font-dir"),
            LongFlag::value("cmap-dir"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} pdfa-convert [options] <input.pdf>\n\
             \n\
             Convert a PDF toward archival PDF/A conformance and report remediation results.\n\
             \n\
             Options:\n\
               --level <profile>      Target level: 1b|1a|2b|2u|2a|3b|3u|3a|4|4e|4f (default: 2b)\n\
               --icc <profile.icc>    Custom ICC output-intent profile file\n\
               --title <title>        Document title written to Info and XMP\n\
               --lang <bcp47>         Document language tag (e.g. en-US)\n\
               --keep-actions         Keep non-archival actions instead of stripping them\n\
               -o, --output <out.pdf> Output PDF path (default: pdfa.pdf)\n\
               -p, --password <pw>    Password for encrypted input PDFs\n\
               --json                 Emit JSON conversion report",
            io.program
        )?;
        return Ok(EXIT_OK);
    }

    let input_path = &parsed.positionals()[0];
    let password = parsed.value('p').or_else(|| parsed.long_value("password"));
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("pdfa.pdf");

    let level_str = parsed.long_value("level").unwrap_or("2b");
    let target = ExtendedPdfAProfile::parse_label(level_str).ok_or_else(|| {
        CliError::usage(format!(
            "unknown --level {level_str:?}; expected 1b, 1a, 2b, 2u, 2a, 3b, 3u, 3a, 4, 4e, or 4f"
        ))
    })?;

    let icc_bytes = parsed
        .long_value("icc")
        .map(fs::read)
        .transpose()
        .map_err(CliError::from)?;

    let loader_opts = build_loader_options(io, &parsed)?;
    let mut opts = PdfAConvertOptions::new(target);
    opts.output_intent_icc = icc_bytes;
    opts.title = parsed.long_value("title").map(str::to_owned);
    opts.language = parsed.long_value("lang").map(str::to_owned);
    opts.strip_forbidden_actions = if parsed.has_long("keep-actions") {
        ActionPolicy::KeepForbidden
    } else {
        ActionPolicy::StripForbidden
    };
    opts.font_library = Some(loader_opts.fonts);

    let raw: Arc<[u8]> = fs::read(input_path)?.into();
    let file = File::open(
        raw,
        &OpenOptions {
            password: password.map(str::to_owned),
            ..OpenOptions::default()
        },
    )?;

    let (converted, report) = convert_to_pdfa(&file, &opts)?;
    save_pdf_atomic(&converted, output_path, &WriteOptions::default())?;

    if json_mode {
        let actions: Vec<String> = report
            .actions_taken
            .iter()
            .map(|a| format!("{a:?}"))
            .collect();
        let blockers: Vec<Value> = report
            .blockers
            .iter()
            .map(|b| {
                json!({
                    "clause": b.clause,
                    "reason": b.reason,
                    "object": b.object.map(|id| id.number),
                })
            })
            .collect();
        io.write_json(&json!({
            "command": "pdfa-convert",
            "input": input_path,
            "output": output_path,
            "target": report.target.label(),
            "converted": report.converted,
            "actions_taken": actions,
            "remaining_violations": report.remaining_violations.len(),
            "blockers": blockers,
        }))?;
        return Ok(if report.converted {
            EXIT_OK
        } else {
            EXIT_CHECK_FAILED
        });
    }

    writeln!(
        io.stdout,
        "PDF/A Conversion ({}) -> {output_path}: {}",
        report.target.label(),
        if report.converted {
            "CONFORMANT"
        } else {
            "PARTIAL (blockers remain)"
        }
    )?;
    writeln!(io.stdout, "Actions taken: {}", report.actions_taken.len())?;
    for blocker in &report.blockers {
        writeln!(
            io.stdout,
            "  blocker [{}]: {}",
            blocker.clause, blocker.reason
        )?;
    }
    Ok(if report.converted {
        EXIT_OK
    } else {
        EXIT_CHECK_FAILED
    })
}

// =========================================================================
// tag (E-50, E-51)
// =========================================================================

/// Structure element requiring human-authored `/Alt` (or `/ActualText`) before claiming `PDF/UA`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MissingAltItem {
    id: usize,
    role: String,
    page: Option<usize>,
}

/// Summary of human-provided edits applied from a `--answers <todo.json>` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TagAnswersApplied {
    applied_alts: usize,
    applied_roles: usize,
    applied_artifacts: usize,
    artifact_mcids: Vec<(usize, i64)>,
    language: Option<String>,
    title: Option<String>,
    editor_modified: bool,
}

fn collect_subtree_mcids(
    editor: &TagEditor,
    id: TagNodeId,
    out: &mut Vec<(usize, i64)>,
    visited: &mut HashSet<TagNodeId>,
) {
    if !visited.insert(id) {
        return;
    }
    let Some(node) = editor.node(id) else {
        return;
    };
    if let Some(pg) = node.page_index {
        for &mcid in &node.mcids {
            out.push((pg, mcid));
        }
    }
    for kid in &node.kids {
        match *kid {
            TagChild::Mcid { page, mcid } => out.push((page, i64::from(mcid))),
            TagChild::Elem(child_id) => collect_subtree_mcids(editor, child_id, out, visited),
            TagChild::Objr { .. } => {}
        }
    }
    for &child_id in &node.children {
        collect_subtree_mcids(editor, child_id, out, visited);
    }
}

/// Rewrites marked-content sequences matching `artifact_mcids` (`(page_index, mcid)`) in page
/// content streams to `/Artifact BMC` so removed structure elements remain properly marked as
/// artifacts without leaving an invalid `/S /Artifact` `StructElem` inside `/StructTreeRoot`.
fn convert_mcids_to_artifacts(file: &File, artifact_mcids: &[(usize, i64)]) -> CliResult<File> {
    if artifact_mcids.is_empty() {
        return Ok(file.clone());
    }
    let mut by_page: BTreeMap<usize, HashSet<i64>> = BTreeMap::new();
    for &(page_idx, mcid) in artifact_mcids {
        by_page.entry(page_idx).or_default().insert(mcid);
    }

    let mut edit = Edit::new(file);
    let mut any_changed = false;

    for (page_idx, target_mcids) in by_page {
        let Ok(page) = file.page(page_idx) else {
            continue;
        };
        let Some(page_id) = page.id() else {
            continue;
        };

        // Resolve named `/Resources /Properties` entries carrying an `/MCID` value.
        let mut named_mcids: HashMap<Name, i64> = HashMap::new();
        if let Some(res_obj) = page.attribute("Resources")
            && let Some(res_dict) = file.resolve(res_obj).as_dict()
            && let Some(props_dict) = file.get(res_dict, "Properties").as_dict()
        {
            for (name, val) in props_dict.iter() {
                if let Some(prop_dict) = file.resolve(val).as_dict()
                    && let Some(mcid) = file.get(prop_dict, "MCID").as_int()
                {
                    named_mcids.insert(name.clone(), mcid);
                }
            }
        }

        // Read all content streams for this page.
        let contents = file.get(page.dict(), "Contents");
        let parts = match &contents {
            Object::Array(arr) => arr.as_slice(),
            single => std::slice::from_ref(single),
        };
        let mut raw_content = Vec::new();
        for part in parts {
            if let Object::Stream(stream) = file.resolve(part) {
                raw_content.extend_from_slice(&file.stream_bytes(&stream).data);
                raw_content.push(b'\n');
            }
        }
        if raw_content.is_empty() {
            continue;
        }

        let mut ops: Vec<Operation> = OperationParser::new(&raw_content, 64).collect();
        let mut page_changed = false;
        for op in &mut ops {
            if let Operation::BeginMarked { tag, properties } = op {
                let matched_mcid = match properties {
                    Some(Properties::Inline(dict)) => file.get(dict, "MCID").as_int(),
                    Some(Properties::Named(name)) => named_mcids.get(name).copied(),
                    None => None,
                };
                if matched_mcid.is_some_and(|mcid| target_mcids.contains(&mcid)) {
                    *tag = Name::new("Artifact");
                    *properties = None;
                    page_changed = true;
                }
            }
        }

        if page_changed {
            let encoded = write_operations(&ops);
            let mut stm_dict = Dict::new();
            let compressed = encode_flate(&encoded, 6);
            let stream = if compressed.len() < encoded.len() {
                stm_dict.set("Filter", Object::name("FlateDecode"));
                Stream::new(stm_dict, compressed)
            } else {
                Stream::new(stm_dict, encoded)
            };
            let stm_ref = edit.add(stream);
            edit.update_dict(page_id, |dict| {
                dict.set("Contents", Object::Reference(stm_ref));
            })?;
            any_changed = true;
        }
    }

    Ok(if any_changed {
        edit.commit()
    } else {
        file.clone()
    })
}

fn collect_missing_alt_figures(editor: &TagEditor) -> Vec<MissingAltItem> {
    let mut missing = Vec::new();
    for (_depth, node) in editor.preorder() {
        if !matches!(node.role.as_str(), "Figure" | "Formula") {
            continue;
        }
        let has_alt = node.alt.as_deref().is_some_and(|s| !s.trim().is_empty());
        let has_actual = node
            .actual_text
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        if !has_alt && !has_actual {
            missing.push(MissingAltItem {
                id: node.id.0,
                role: node.role.clone(),
                page: node.page_index.map(|p| p + 1),
            });
        }
    }
    missing
}

fn read_document_title(file: &File) -> Option<String> {
    if let Some(info) = file.get(file.trailer(), "Info").as_dict()
        && let Object::String(raw) = file.get(info, "Title")
    {
        let text = raw.to_text();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    XmpPacket::from_file(file)
        .and_then(|xmp| xmp.title)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn read_document_lang(file: &File) -> Option<String> {
    let root = file.root();
    if let Object::String(raw) = file.get(&root, "Lang") {
        let text = raw.to_text();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

fn apply_document_title_and_xmp(
    file: &File,
    title: Option<&str>,
    claim_pdfua: Option<PdfUaLevel>,
) -> File {
    if title.is_none() && claim_pdfua.is_none() {
        return file.clone();
    }
    let mut edit = Edit::new(file);
    if let Some(title_text) = title {
        let mut info = file
            .get(file.trailer(), "Info")
            .as_dict()
            .cloned()
            .unwrap_or_default();
        info.set("Title", Object::String(PdfString::from_text(title_text)));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(Object::Reference(info_ref)));
    }
    let mut vp = file
        .get(&file.root(), "ViewerPreferences")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    vp.set("DisplayDocTitle", Object::Bool(true));
    edit.update_root(|root| {
        root.set("ViewerPreferences", vp);
    });

    let mut xmp = XmpPacket::from_file(file).unwrap_or_default();
    if let Some(title_text) = title {
        xmp.title = Some(title_text.to_owned());
    }
    if let Some(level) = claim_pdfua {
        xmp.set_conformance(Conformance::pdf_ua(level));
    }
    xmp.write_to_edit(&mut edit);
    edit.commit()
}

pub(crate) fn parse_pdfua_level(raw: &str) -> CliResult<PdfUaLevel> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "ua1" | "ua-1" | "pdfua-1" | "pdf/ua-1" => Ok(PdfUaLevel::Ua1),
        "2" | "ua2" | "ua-2" | "pdfua-2" | "pdf/ua-2" => Ok(PdfUaLevel::Ua2),
        other => Err(CliError::usage(format!(
            "unknown --level {other:?}; expected 1 or 2"
        ))),
    }
}

fn apply_tag_answers_value(editor: &mut TagEditor, root: &Value) -> CliResult<TagAnswersApplied> {
    let obj = root
        .as_object()
        .ok_or_else(|| CliError::usage("--answers JSON root must be an object"))?;
    let mut applied = TagAnswersApplied::default();

    let doc_obj = obj.get("document").and_then(Value::as_object);
    let lang_val = doc_obj
        .and_then(|d| d.get("language").or_else(|| d.get("lang")))
        .or_else(|| obj.get("language").or_else(|| obj.get("lang")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(language) = lang_val {
        editor.set_document_lang(Some(language.to_owned()));
        applied.language = Some(language.to_owned());
        applied.editor_modified = true;
    }

    let title_val = doc_obj
        .and_then(|d| d.get("title"))
        .or_else(|| obj.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(title) = title_val {
        applied.title = Some(title.to_owned());
    }

    let figure_items = obj
        .get("figures_missing_alt")
        .or_else(|| obj.get("figures"))
        .or_else(|| obj.get("items"))
        .and_then(Value::as_array);
    if let Some(items) = figure_items {
        for item in items {
            let Some(entry) = item.as_object() else {
                return Err(CliError::usage(
                    "each entry in --answers figures_missing_alt must be an object",
                ));
            };
            let id_u64 = entry
                .get("id")
                .and_then(Value::as_u64)
                .ok_or_else(|| CliError::usage("--answers figure entry is missing numeric 'id'"))?;
            let id = TagNodeId(usize::try_from(id_u64).map_err(|_| {
                CliError::usage(format!("--answers node id {id_u64} exceeds usize"))
            })?);

            if entry
                .get("mark_artifact")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                // Remove the element from `/StructTreeRoot` instead of setting `/S /Artifact`
                // (invalid in PDF/UA-1 ISO 14289-1 §7.1), recording its `(page, mcid)` sequences
                // so page content streams are rewritten to `/Artifact BMC`.
                let mut visited = HashSet::new();
                collect_subtree_mcids(editor, id, &mut applied.artifact_mcids, &mut visited);
                editor.remove_node(id)?;
                applied.applied_artifacts += 1;
                applied.editor_modified = true;
                continue;
            }
            if let Some(alt) = entry
                .get("alt")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                editor.set_alt_text(id, Some(alt.to_owned()))?;
                applied.applied_alts += 1;
                applied.editor_modified = true;
            }
            if let Some(role) = entry
                .get("role")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                && editor.node(id).is_some_and(|n| n.role != role)
            {
                editor.set_role(id, role)?;
                applied.applied_roles += 1;
                applied.editor_modified = true;
            }
        }
    }

    if let Some(overrides) = obj.get("role_overrides").and_then(Value::as_array) {
        for item in overrides {
            let Some(entry) = item.as_object() else {
                return Err(CliError::usage(
                    "each entry in --answers role_overrides must be an object",
                ));
            };
            let id_u64 = entry.get("id").and_then(Value::as_u64).ok_or_else(|| {
                CliError::usage("--answers role_overrides entry is missing numeric 'id'")
            })?;
            let role = entry
                .get("role")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    CliError::usage("--answers role_overrides entry is missing 'role'")
                })?;
            let id = TagNodeId(usize::try_from(id_u64).map_err(|_| {
                CliError::usage(format!("--answers node id {id_u64} exceeds usize"))
            })?);
            editor.set_role(id, role)?;
            applied.applied_roles += 1;
            applied.editor_modified = true;
        }
    }

    Ok(applied)
}

fn apply_tag_answers_file(editor: &mut TagEditor, path: &str) -> CliResult<TagAnswersApplied> {
    let text = fs::read_to_string(path)
        .map_err(|err| CliError::runtime(format!("cannot read --answers file {path:?}: {err}")))?;
    let value: Value = serde_json::from_str(&text)?;
    apply_tag_answers_value(editor, &value)
}

fn answers_applied_json(applied: &TagAnswersApplied) -> Value {
    json!({
        "applied_alts": applied.applied_alts,
        "applied_artifacts": applied.applied_artifacts,
        "applied_roles": applied.applied_roles,
        "language": applied.language,
        "title": applied.title,
    })
}

fn missing_alt_json_list(items: &[MissingAltItem]) -> Vec<Value> {
    items
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "role": item.role,
                "page": item.page,
                "alt": "",
                "mark_artifact": false,
            })
        })
        .collect()
}

fn build_pdfua_todo_report(
    input_path: &str,
    target_level: Option<PdfUaLevel>,
    title: Option<&str>,
    language: Option<&str>,
    missing_alt: &[MissingAltItem],
    conformance: Option<&ConformanceReport>,
) -> Value {
    let violations_json: Vec<Value> = conformance.map_or_else(Vec::new, |rep| {
        rep.violations
            .iter()
            .map(|v| {
                json!({
                    "standard": v.standard,
                    "clause": v.clause,
                    "message": v.message,
                    "object": v.object.map(|id| id.number),
                })
            })
            .collect()
    });
    json!({
        "schema": "rupdf-pdfua-todo-v1",
        "input": input_path,
        "target": target_level.map(PdfUaLevel::label),
        "instructions": "Fill in document title/language and each non-decorative figure's 'alt' text (or set 'mark_artifact': true for decorative figures), then re-run with --answers <this-file>.",
        "document": {
            "title": title.unwrap_or(""),
            "missing_title": title.is_none(),
            "language": language.unwrap_or(""),
            "missing_language": language.is_none(),
        },
        "figures_missing_alt": missing_alt_json_list(missing_alt),
        "role_overrides": [],
        "remaining_violations": violations_json,
    })
}

fn write_missing_alt_summary(io: &mut RunIo<'_>, missing_alt: &[MissingAltItem]) -> CliResult<()> {
    if missing_alt.is_empty() {
        return Ok(());
    }
    writeln!(
        io.stdout,
        "Human review required: {} Figure/Formula element(s) still lack /Alt text (RuPDF never fabricates placeholder \"Figure\" descriptions):",
        missing_alt.len()
    )?;
    for item in missing_alt.iter().take(20) {
        match item.page {
            Some(page) => writeln!(io.stdout, "  - #{} <{}> (page {page})", item.id, item.role)?,
            None => writeln!(io.stdout, "  - #{} <{}>", item.id, item.role)?,
        }
    }
    if missing_alt.len() > 20 {
        writeln!(io.stdout, "  ... and {} more", missing_alt.len() - 20)?;
    }
    writeln!(
        io.stdout,
        "Tip: export --report todo.json, fill in descriptions (or mark_artifact), then apply with --answers todo.json (or --set-alt <id=text>)."
    )?;
    Ok(())
}

/// Runs the `tag` subcommand for heuristic auto-tagging, structure tree editing, human todo
/// export/import, and tree dumping.
///
/// # Errors
///
/// Returns [`CliError`] if arguments are invalid, node IDs are missing, or file I/O fails.
pub(crate) fn run_tag(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::switch("auto"),
            LongFlag::switch("force"),
            LongFlag::value("lang"),
            LongFlag::value("title"),
            LongFlag::value("set-alt"),
            LongFlag::value("set-role"),
            LongFlag::value("report"),
            LongFlag::value("answers"),
            LongFlag::switch("dump"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} tag [options] <input.pdf>\n\
             \n\
             Auto-tag untagged PDFs, edit logical structure attributes, export/apply human\n\
             accessibility todo lists, or dump the tag tree.\n\
             Note: --auto never invents fake \"Figure\" alt text; figures without human-authored\n\
             descriptions are reported so you can fill them in via --report / --answers or --set-alt.\n\
             \n\
             Options:\n\
               --auto                 Heuristically auto-tag an untagged PDF\n\
               --force                Replace existing tags when used with --auto\n\
               --lang <bcp47>         Set document language tag (/Catalog /Lang)\n\
               --title <text>         Set document title (/Info /Title, XMP dc:title, DisplayDocTitle)\n\
               --set-alt <id=text>    Set /Alt text on structure node <id> (repeatable)\n\
               --set-role <id=role>   Set structure role /S on node <id> (repeatable)\n\
               --report <todo.json>   Write human-actionable missing-/Alt and metadata todo JSON\n\
               --answers <todo.json>  Apply filled-in alt text, artifact flags, roles, lang, and title\n\
               --dump                 Print the document logical structure tree\n\
               -o, --output <out.pdf> Save modified PDF atomically (required when modifying)\n\
               -p, --password <pw>    Password for encrypted PDFs\n\
               --json                 Emit JSON structure summary",
            io.program
        )?;
        return Ok(());
    }

    let input_path = &parsed.positionals()[0];
    let password = parsed.value('p').or_else(|| parsed.long_value("password"));
    let output_path = parsed.value('o').or_else(|| parsed.long_value("output"));
    let do_auto = parsed.has_long("auto");
    let do_dump = parsed.has_long("dump");
    let set_alts = parsed.long_values("set-alt");
    let set_roles = parsed.long_values("set-role");
    let lang = parsed.long_value("lang");
    let cli_title = parsed.long_value("title");
    let report_path = parsed.long_value("report");
    let answers_path = parsed.long_value("answers");

    let raw: Arc<[u8]> = fs::read(input_path)?.into();
    let mut file = File::open(
        raw,
        &OpenOptions {
            password: password.map(str::to_owned),
            ..OpenOptions::default()
        },
    )?;

    let mut auto_report = None;
    let mut modified = false;

    if do_auto {
        let mut opts = AutoTagOptions::default();
        opts.language = lang.map(str::to_owned);
        opts.overwrite = if parsed.has_long("force") {
            TagOverwritePolicy::ReplaceExisting
        } else {
            TagOverwritePolicy::PreserveExisting
        };
        let (tagged, report) = auto_tag_pdf(&file, &opts)?;
        modified = !report.skipped_already_tagged;
        if modified {
            file = tagged;
        }
        auto_report = Some(report);
    }

    let mut editor = TagEditor::load(&file);
    let mut editor_dirty = false;
    let mut answers_title: Option<String> = None;
    let mut answers_applied: Option<TagAnswersApplied> = None;

    if let Some(ans_path) = answers_path {
        let applied = apply_tag_answers_file(&mut editor, ans_path)?;
        if applied.editor_modified {
            editor_dirty = true;
        }
        answers_title = applied.title.clone();
        answers_applied = Some(applied);
    }

    if let Some(language) = lang
        && (!do_auto
            || answers_path.is_some()
            || read_document_lang(&file).as_deref() != Some(language))
    {
        editor.set_document_lang(Some(language.to_owned()));
        editor_dirty = true;
    }
    for spec_str in set_roles {
        let (id, role) = parse_node_assignment(spec_str, "--set-role")?;
        editor.set_role(id, role)?;
        editor_dirty = true;
    }
    for spec_str in set_alts {
        let (id, alt) = parse_node_assignment(spec_str, "--set-alt")?;
        editor.set_alt_text(id, Some(alt.to_owned()))?;
        editor_dirty = true;
    }
    if editor_dirty {
        file = editor.commit(&file)?;
        if let Some(ref applied) = answers_applied
            && !applied.artifact_mcids.is_empty()
        {
            file = convert_mcids_to_artifacts(&file, &applied.artifact_mcids)?;
        }
        modified = true;
    }

    let title_override = cli_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or(answers_title);
    if let Some(ref title_text) = title_override {
        file = apply_document_title_and_xmp(&file, Some(title_text), None);
        modified = true;
    }

    let missing_alt = collect_missing_alt_figures(&editor);
    let current_title = read_document_title(&file);
    let current_lang = read_document_lang(&file);

    if let Some(rep_path) = report_path {
        let todo_json = build_pdfua_todo_report(
            input_path,
            None,
            current_title.as_deref(),
            current_lang.as_deref(),
            &missing_alt,
            None,
        );
        let mut bytes = serde_json::to_vec_pretty(&todo_json)?;
        bytes.push(b'\n');
        write_output_bytes(io, Some(rep_path), &bytes)?;
    }

    let saved_output = if modified {
        let dest = output_path.ok_or_else(|| {
            CliError::usage("tag requires -o / --output <out.pdf> when modifying a PDF")
        })?;
        save_pdf_atomic(&file, dest, &WriteOptions::default())?;
        Some(dest)
    } else {
        None
    };

    let show_dump = do_dump || (!modified && report_path.is_none());
    if json_mode {
        let nodes: Vec<Value> = editor
            .preorder()
            .into_iter()
            .map(|(depth, node)| {
                json!({
                    "id": node.id.0,
                    "depth": depth,
                    "role": node.role,
                    "page": node.page_index.map(|p| p + 1),
                    "mcids": node.mcids,
                    "alt": node.alt,
                    "actual_text": node.actual_text,
                    "lang": node.lang,
                })
            })
            .collect();
        let auto_json = auto_report.as_ref().map(|r| {
            json!({
                "pages_tagged": r.pages_tagged,
                "headings": r.headings,
                "paragraphs": r.paragraphs,
                "lists": r.lists,
                "list_items": r.list_items,
                "figures": r.figures,
                "total_mcids": r.total_mcids,
                "skipped_already_tagged": r.skipped_already_tagged,
            })
        });
        io.write_json(&json!({
            "command": "tag",
            "input": input_path,
            "output": saved_output,
            "report": report_path,
            "title": current_title,
            "language": current_lang,
            "node_count": nodes.len(),
            "figures_missing_alt_count": missing_alt.len(),
            "figures_missing_alt": missing_alt_json_list(&missing_alt),
            "answers_applied": answers_applied.as_ref().map(answers_applied_json),
            "auto_tag": auto_json,
            "nodes": if show_dump { Value::Array(nodes) } else { Value::Null },
        }))?;
        return Ok(());
    }

    if let Some(ref applied) = answers_applied {
        writeln!(
            io.stdout,
            "Applied --answers: {} alt(s), {} artifact(s), {} role override(s)",
            applied.applied_alts, applied.applied_artifacts, applied.applied_roles
        )?;
    }

    if let Some(report) = auto_report {
        if report.skipped_already_tagged {
            writeln!(
                io.stdout,
                "Document already has structure tags (preserved; pass --force to re-tag)."
            )?;
        } else {
            writeln!(
                io.stdout,
                "Auto-tagged {} page(s): {} headings, {} paragraphs, {} lists ({} items), {} figures ({} MCIDs)",
                report.pages_tagged,
                report.headings,
                report.paragraphs,
                report.lists,
                report.list_items,
                report.figures,
                report.total_mcids
            )?;
        }
    }
    write_missing_alt_summary(io, &missing_alt)?;
    if let Some(rep_path) = report_path {
        writeln!(io.stdout, "Wrote accessibility todo report -> {rep_path}")?;
    }
    if let Some(dest) = saved_output {
        writeln!(io.stdout, "Saved tagged PDF -> {dest}")?;
    }
    if show_dump {
        write!(io.stdout, "{}", editor.dump_tree())?;
    }
    Ok(())
}

// =========================================================================
// pdfua (V-05 / Audit Sec 9.3 Step 7)
// =========================================================================

/// Runs the `pdfua` guided `PDF/UA` remediation workflow: auto-tags untagged `PDF`s (without
/// fabricating `"Figure"` alt text), applies human answers (`--answers`, `--lang`, `--title`),
/// exports remaining human todo items (`--report`), checks built-in `PDF/UA` conformance, and
/// stamps the `pdfuaid` `XMP` marker ONLY when zero open items and zero built-in violations remain.
///
/// Returns [`EXIT_OK`] (`0`) when ready (zero open items and zero built-in violations), or
/// [`EXIT_CHECK_FAILED`] (`3`) when human answers or conformance violations remain.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, unreadable input/answers files, or I/O failures.
pub(crate) fn run_pdfua(args: &[String], io: &mut RunIo<'_>) -> CliResult<u8> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("level"),
            LongFlag::value("report"),
            LongFlag::value("answers"),
            LongFlag::value("lang"),
            LongFlag::value("title"),
            LongFlag::switch("force"),
            LongFlag::switch("no-auto-tag"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} pdfua [options] <input.pdf>\n\
             \n\
             Prepare a PDF toward PDF/UA accessibility, export remaining human-authored todo items\n\
             (--report todo.json), apply answers (--answers todo.json), and validate.\n\
             The pdfuaid XMP conformance marker is written ONLY when zero missing figure /Alt\n\
             descriptions, zero missing metadata items, and zero built-in PDF/UA violations remain.\n\
             Exit codes: 0 = no built-in issues detected (verify externally with veraPDF),\n\
             3 = human review items or conformance violations remain.\n\
             \n\
             Options:\n\
               --level <1|2>          Target PDF/UA level: 1 (PDF/UA-1, default) or 2 (PDF/UA-2)\n\
               --report <todo.json>   Write human-actionable todo JSON (missing /Alt, title, lang, violations)\n\
               --answers <todo.json>  Apply filled-in alt text, artifact flags, roles, lang, and title\n\
               --lang <bcp47>         Set document language tag (/Catalog /Lang, e.g. en-US)\n\
               --title <text>         Set document title (/Info /Title, XMP dc:title, DisplayDocTitle)\n\
               --force                Replace existing structure tags during auto-tagging\n\
               --no-auto-tag          Skip automatic tagging; only apply answers and check conformance\n\
               -o, --output <out.pdf> Save remediated PDF atomically\n\
               -p, --password <pw>    Password for encrypted input PDFs\n\
               --json                 Emit JSON PDF/UA workflow summary",
            io.program
        )?;
        return Ok(EXIT_OK);
    }

    let input_path = &parsed.positionals()[0];
    let password = parsed.value('p').or_else(|| parsed.long_value("password"));
    let output_path = parsed.value('o').or_else(|| parsed.long_value("output"));
    let target_level = parsed
        .long_value("level")
        .map(parse_pdfua_level)
        .transpose()?
        .unwrap_or(PdfUaLevel::Ua1);
    let report_path = parsed.long_value("report");
    let answers_path = parsed.long_value("answers");
    let cli_lang = parsed.long_value("lang");
    let cli_title = parsed.long_value("title");
    let no_auto_tag = parsed.has_long("no-auto-tag");

    let raw: Arc<[u8]> = fs::read(input_path)?.into();
    let mut file = File::open(
        raw,
        &OpenOptions {
            password: password.map(str::to_owned),
            ..OpenOptions::default()
        },
    )?;

    let mut auto_report = None;
    if !no_auto_tag {
        let mut opts = AutoTagOptions::default();
        opts.language = cli_lang.map(str::to_owned);
        opts.overwrite = if parsed.has_long("force") {
            TagOverwritePolicy::ReplaceExisting
        } else {
            TagOverwritePolicy::PreserveExisting
        };
        let (tagged, report) = auto_tag_pdf(&file, &opts)?;
        if !report.skipped_already_tagged {
            file = tagged;
        }
        auto_report = Some(report);
    }

    let mut editor = TagEditor::load(&file);
    let mut editor_dirty = editor.normalize_headings() > 0;
    let mut answers_title: Option<String> = None;
    let mut answers_applied: Option<TagAnswersApplied> = None;
    if let Some(ans_path) = answers_path {
        let applied = apply_tag_answers_file(&mut editor, ans_path)?;
        if applied.editor_modified {
            editor_dirty = true;
        }
        answers_title = applied.title.clone();
        answers_applied = Some(applied);
    }
    if let Some(language) = cli_lang
        && (answers_path.is_some() || read_document_lang(&file).as_deref() != Some(language))
    {
        editor.set_document_lang(Some(language.to_owned()));
        editor_dirty = true;
    }
    if editor_dirty {
        file = editor.commit(&file)?;
        if let Some(ref applied) = answers_applied
            && !applied.artifact_mcids.is_empty()
        {
            file = convert_mcids_to_artifacts(&file, &applied.artifact_mcids)?;
        }
    }

    let title_override = cli_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or(answers_title);
    if let Some(ref title_text) = title_override {
        file = apply_document_title_and_xmp(&file, Some(title_text), None);
    }

    if target_level == PdfUaLevel::Ua2 {
        file = upgrade_tags_to_pdf2(&file);
    }

    let missing_alt = collect_missing_alt_figures(&editor);
    let current_title = read_document_title(&file);
    let current_lang = read_document_lang(&file);
    let human_items_complete =
        missing_alt.is_empty() && current_title.is_some() && current_lang.is_some();

    // Test candidate with pdfuaid XMP marker and commit it ONLY when zero human items and zero
    // built-in PDF/UA conformance violations remain (Audit Sec 9.3 Step 7).
    let (marked_pdfua, conformance) = if human_items_complete {
        let candidate =
            apply_document_title_and_xmp(&file, current_title.as_deref(), Some(target_level));
        let report = check_conformance(&candidate, Conformance::pdf_ua(target_level));
        if report.is_conformant() {
            file = candidate;
            (true, report)
        } else {
            (
                false,
                check_conformance(&file, Conformance::pdf_ua(target_level)),
            )
        }
    } else {
        (
            false,
            check_conformance(&file, Conformance::pdf_ua(target_level)),
        )
    };

    if let Some(rep_path) = report_path {
        let todo_json = build_pdfua_todo_report(
            input_path,
            Some(target_level),
            current_title.as_deref(),
            current_lang.as_deref(),
            &missing_alt,
            Some(&conformance),
        );
        let mut bytes = serde_json::to_vec_pretty(&todo_json)?;
        bytes.push(b'\n');
        write_output_bytes(io, Some(rep_path), &bytes)?;
    }

    if let Some(dest) = output_path {
        save_pdf_atomic(&file, dest, &WriteOptions::default())?;
    }

    let exit_code = if marked_pdfua {
        EXIT_OK
    } else {
        EXIT_CHECK_FAILED
    };

    if json_mode {
        let violations: Vec<Value> = conformance
            .violations
            .iter()
            .map(|v| {
                json!({
                    "standard": v.standard,
                    "clause": v.clause,
                    "message": v.message,
                    "object": v.object.map(|id| id.number),
                })
            })
            .collect();
        let auto_json = auto_report.as_ref().map(|r| {
            json!({
                "pages_tagged": r.pages_tagged,
                "headings": r.headings,
                "paragraphs": r.paragraphs,
                "lists": r.lists,
                "list_items": r.list_items,
                "figures": r.figures,
                "total_mcids": r.total_mcids,
                "skipped_already_tagged": r.skipped_already_tagged,
            })
        });
        io.write_json(&json!({
            "command": "pdfua",
            "input": input_path,
            "output": output_path,
            "report": report_path,
            "target": target_level.label(),
            "marked_pdfua": marked_pdfua,
            "title": current_title,
            "language": current_lang,
            "figures_missing_alt_count": missing_alt.len(),
            "figures_missing_alt": missing_alt_json_list(&missing_alt),
            "remaining_violations": violations.len(),
            "violations": violations,
            "answers_applied": answers_applied.as_ref().map(answers_applied_json),
            "auto_tag": auto_json,
        }))?;
        return Ok(exit_code);
    }

    if let Some(ref applied) = answers_applied {
        writeln!(
            io.stdout,
            "Applied --answers: {} alt(s), {} artifact(s), {} role override(s)",
            applied.applied_alts, applied.applied_artifacts, applied.applied_roles
        )?;
    }

    writeln!(
        io.stdout,
        "PDF/UA Workflow ({}): {}",
        target_level.label(),
        if marked_pdfua {
            "READY (pdfuaid marker written; verify externally with veraPDF)"
        } else {
            "INCOMPLETE (pdfuaid marker withheld until open items are resolved)"
        }
    )?;
    if current_title.is_none() {
        writeln!(
            io.stdout,
            "  - Missing document title (set --title <text> or document.title in --answers)"
        )?;
    }
    if current_lang.is_none() {
        writeln!(
            io.stdout,
            "  - Missing document language (set --lang <bcp47> or document.language in --answers)"
        )?;
    }
    write_missing_alt_summary(io, &missing_alt)?;
    if !conformance.violations.is_empty() {
        writeln!(
            io.stdout,
            "Built-in {} violations remaining ({}):",
            target_level.label(),
            conformance.violations.len()
        )?;
        for violation in conformance.violations.iter().take(20) {
            writeln!(io.stdout, "  - {violation}")?;
        }
        if conformance.violations.len() > 20 {
            writeln!(
                io.stdout,
                "  ... and {} more",
                conformance.violations.len() - 20
            )?;
        }
    }
    if let Some(rep_path) = report_path {
        writeln!(io.stdout, "Wrote PDF/UA todo report -> {rep_path}")?;
    }
    if let Some(dest) = output_path {
        writeln!(io.stdout, "Saved PDF -> {dest}")?;
    }
    Ok(exit_code)
}

fn parse_node_assignment<'a>(spec: &'a str, flag: &str) -> CliResult<(TagNodeId, &'a str)> {
    let Some((id_str, val)) = spec.split_once('=') else {
        return Err(CliError::usage(format!(
            "invalid {flag} {spec:?}; expected <node_id=value>"
        )));
    };
    let id: usize = id_str
        .trim()
        .parse()
        .map_err(|_| CliError::usage(format!("invalid node id in {flag} {spec:?}")))?;
    Ok((TagNodeId(id), val))
}

// =========================================================================
// draw --separations helper (E-65)
// =========================================================================

/// Metadata for one exported grayscale separation plate `PNG` produced by [`export_separations`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SeparationExport {
    /// Zero-based page index.
    pub(crate) page: usize,
    /// Plate ink name (e.g. `"Cyan"`, `"Magenta"`, `"Yellow"`, `"Black"`, or a spot color name).
    pub(crate) plate: String,
    /// Destination `PNG` path written to disk.
    pub(crate) path: PathBuf,
    /// Rendered plate width in pixels.
    pub(crate) width: u32,
    /// Rendered plate height in pixels.
    pub(crate) height: u32,
    /// Mean ink coverage on this plate (`0.0..=100.0`).
    pub(crate) mean_coverage_pct: f32,
}

/// Renders each page in `pages` to `CMYK` plus all discovered spot color channels and writes one
/// grayscale plate `PNG` per ink into `out_dir` (`draw --separations`, `E-65`).
///
/// # Errors
///
/// Returns [`CliError`] if page interpretation, rendering, `PNG` encoding, or filesystem I/O fails.
pub(crate) fn export_separations<F>(
    pdf: &PdfDocument,
    pages: &[usize],
    dpi: (f32, f32),
    out_dir: &Path,
    cancel: &CancelToken,
    mut prepare_page: F,
) -> CliResult<Vec<SeparationExport>>
where
    F: FnMut(usize) -> CliResult<(Arc<DisplayList>, Matrix)>,
{
    if !dpi.0.is_finite() || dpi.0 <= 0.0 || !dpi.1.is_finite() || dpi.1 <= 0.0 {
        return Err(CliError::usage(
            "separation DPI must be finite and positive",
        ));
    }
    fs::create_dir_all(out_dir)?;

    let mut exported = Vec::new();
    for &page_index in pages {
        cancel.check()?;
        let usage = page_usage(pdf.loader(), page_index, cancel)?;
        let mut seps = Separations::new();
        let cmyk = ColorSpace::device_cmyk();
        for ink in &usage.inks {
            if !PROCESS_PLATES.iter().any(|p| p.eq_ignore_ascii_case(ink)) {
                seps.add(
                    ink.clone(),
                    SeparationBehavior::Spot,
                    &cmyk,
                    &[0.0, 0.0, 0.0, 1.0],
                );
            }
        }

        let (display_list, transform) = prepare_page(page_index)?;
        let mut render_opts = RenderOptions::default();
        render_opts.transform = transform;
        render_opts.resolution = dpi;
        render_opts.space = cmyk;
        render_opts.alpha = AlphaChannel::None;
        render_opts.background = Background::Paper;
        render_opts.depth = Depth::Eight;
        render_opts.separations = seps;
        render_opts.cancel = cancel.clone();

        let renderer = Renderer::new(render_opts);
        let pixmap = renderer.render(&display_list)?;

        let width = pixmap.width();
        let height = pixmap.height();
        let channels = pixmap.channels();
        let area = pixmap.area();
        let mut plate_names: Vec<String> = PROCESS_PLATES.iter().map(|s| (*s).to_owned()).collect();
        for spot in pixmap.format().spots.iter() {
            plate_names.push(spot.clone());
        }

        let Samples::Eight(_) = pixmap.samples() else {
            return Err(CliError::runtime(
                "unexpected 16-bit pixmap in separation export",
            ));
        };

        for (plate_idx, plate_name) in plate_names.iter().enumerate() {
            if plate_idx >= channels {
                break;
            }
            let pixel_count = (width as usize).saturating_mul(height as usize);
            let mut gray_bytes = Vec::with_capacity(pixel_count);
            let mut ink_sum = 0u64;
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_8(y) {
                    for x in 0..width as usize {
                        let ink = row[x * channels + plate_idx];
                        ink_sum += u64::from(ink);
                        // Prepress plate convention: 0% ink = white (255), 100% ink = black (0).
                        gray_bytes.push(255 - ink);
                    }
                }
            }

            let mean_coverage_pct = if pixel_count > 0 {
                (ink_sum as f64 / (pixel_count as f64 * 255.0) * 100.0) as f32
            } else {
                0.0
            };

            let image = ImageData {
                width,
                height,
                bits_per_component: 8,
                model: SampleModel::Gray,
                alpha: AlphaMode::None,
                stride: width as usize,
                data: gray_bytes,
                icc: None,
                dpi: Some(dpi),
                orientation: 1,
            };
            let png_bytes = png(&image)?;
            let file_path =
                out_dir.join(separation_plate_filename(page_index, plate_idx, plate_name));
            fs::write(&file_path, png_bytes)?;

            exported.push(SeparationExport {
                page: page_index,
                plate: plate_name.clone(),
                path: file_path,
                width,
                height,
                mean_coverage_pct,
            });
        }
    }

    Ok(exported)
}

/// Formats a unique separation plate filename with a 2-digit 1-based plate index prefix so
/// distinct spot inks whose names sanitize identically never overwrite each other.
pub(crate) fn separation_plate_filename(
    page_index: usize,
    plate_index: usize,
    plate_name: &str,
) -> String {
    let safe_name = sanitize_plate_filename(plate_name);
    format!(
        "page-{}-{:02}_{safe_name}.png",
        page_index + 1,
        plate_index + 1
    )
}

fn sanitize_plate_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "spot".to_owned()
    } else {
        trimmed.to_owned()
    }
}

// =========================================================================
// info --ink helper (E-66)
// =========================================================================

/// Pixel-measured per-page `CMYK` ink coverage summary for `info --ink`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PageInkCoverage {
    /// Zero-based page index measured.
    pub(crate) page: usize,
    /// Mean cyan channel coverage across the page (`0.0..=100.0`).
    pub(crate) cyan_pct: f32,
    /// Mean magenta channel coverage across the page (`0.0..=100.0`).
    pub(crate) magenta_pct: f32,
    /// Mean yellow channel coverage across the page (`0.0..=100.0`).
    pub(crate) yellow_pct: f32,
    /// Mean black (key) channel coverage across the page (`0.0..=100.0`).
    pub(crate) black_pct: f32,
    /// Mean total ink coverage (`C + M + Y + K`, `0.0..=400.0`).
    pub(crate) total_ink_pct: f32,
    /// Peak single-pixel Total Area Coverage (`max(C + M + Y + K)`, `0.0..=400.0`).
    pub(crate) max_pixel_tac_pct: f32,
}

/// Computes pixel-accurate per-page `CMYK` ink coverage statistics for `info --ink` (`E-66`) by
/// rasterizing each selected page into `DeviceCMYK` at `dpi`.
///
/// # Errors
///
/// Returns [`CliError`] if any page index is out of range, `dpi` is invalid, or rasterization
/// fails.
pub(crate) fn compute_ink_report(
    pdf: &PdfDocument,
    pages: &[usize],
    dpi: f32,
    cancel: &CancelToken,
) -> CliResult<Vec<PageInkCoverage>> {
    if !dpi.is_finite() || dpi <= 0.0 {
        return Err(CliError::usage(
            "ink coverage DPI must be finite and positive",
        ));
    }

    let mut report = Vec::with_capacity(pages.len());
    for &page_index in pages {
        cancel.check()?;
        let mut page_opts = PageOptions::default();
        page_opts.cancel = cancel.clone();
        let display_list = pdf.display_list(page_index, &page_opts).map_err(|err| {
            CliError::runtime(format!(
                "page {} display list failed: {err}",
                page_index + 1
            ))
        })?;

        let mut render_opts = RenderOptions::for_resolution(dpi);
        render_opts.space = ColorSpace::device_cmyk();
        render_opts.alpha = AlphaChannel::None;
        render_opts.background = Background::Paper;
        render_opts.depth = Depth::Eight;
        render_opts.cancel = cancel.clone();

        let pixmap = Renderer::new(render_opts).render(&display_list)?;
        let width = pixmap.width() as usize;
        let height = pixmap.height() as usize;
        let pixel_count = width.saturating_mul(height);
        let area = pixmap.area();

        let Samples::Eight(_) = pixmap.samples() else {
            return Err(CliError::runtime(
                "unexpected 16-bit pixmap in CMYK ink coverage calculation",
            ));
        };
        if pixmap.channels() != 4 {
            return Err(CliError::runtime(format!(
                "expected 4 CMYK channels for ink coverage, got {}",
                pixmap.channels()
            )));
        }

        let mut c_sum = 0_u64;
        let mut m_sum = 0_u64;
        let mut y_sum = 0_u64;
        let mut k_sum = 0_u64;
        let mut max_tac = 0_u32;

        for y in area.y0..area.y1 {
            if let Some(row) = pixmap.row_8(y) {
                for &[c, m, y_ink, k] in row.as_chunks::<4>().0 {
                    c_sum += u64::from(c);
                    m_sum += u64::from(m);
                    y_sum += u64::from(y_ink);
                    k_sum += u64::from(k);
                    let tac = u32::from(c) + u32::from(m) + u32::from(y_ink) + u32::from(k);
                    if tac > max_tac {
                        max_tac = tac;
                    }
                }
            }
        }

        let (cyan_pct, magenta_pct, yellow_pct, black_pct, total_ink_pct) = if pixel_count > 0 {
            let denom = pixel_count as f64 * 255.0;
            let c = (c_sum as f64 / denom * 100.0) as f32;
            let m = (m_sum as f64 / denom * 100.0) as f32;
            let y_val = (y_sum as f64 / denom * 100.0) as f32;
            let k = (k_sum as f64 / denom * 100.0) as f32;
            let total = ((c_sum + m_sum + y_sum + k_sum) as f64 / denom * 100.0) as f32;
            (c, m, y_val, k, total)
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0)
        };
        let max_pixel_tac_pct = (f64::from(max_tac) / 255.0 * 100.0) as f32;

        report.push(PageInkCoverage {
            page: page_index,
            cyan_pct,
            magenta_pct,
            yellow_pct,
            black_pct,
            total_ink_pct,
            max_pixel_tac_pct,
        });
    }
    Ok(report)
}

/// Formats `coverages` as `JSON` or a concise plain-text table for `info --ink`.
///
/// # Errors
///
/// Returns [`CliError::Io`] or [`CliError::Json`] if writing to `io.stdout` fails.
pub(crate) fn write_ink_report(
    io: &mut RunIo<'_>,
    coverages: &[PageInkCoverage],
    json_mode: bool,
) -> CliResult<()> {
    if json_mode {
        let items: Vec<Value> = coverages
            .iter()
            .map(|c| {
                json!({
                    "page": c.page + 1,
                    "cyan_pct": c.cyan_pct,
                    "magenta_pct": c.magenta_pct,
                    "yellow_pct": c.yellow_pct,
                    "black_pct": c.black_pct,
                    "total_ink_pct": c.total_ink_pct,
                    "max_pixel_tac_pct": c.max_pixel_tac_pct,
                })
            })
            .collect();
        io.write_json(&json!({ "ink_coverage": items }))?;
        return Ok(());
    }

    writeln!(io.stdout, "CMYK Ink Coverage:")?;
    for c in coverages {
        writeln!(
            io.stdout,
            "  page {:>4}: C {:5.1}%  M {:5.1}%  Y {:5.1}%  K {:5.1}%  | avg TAC {:5.1}%  max TAC {:5.1}%",
            c.page + 1,
            c.cyan_pct,
            c.magenta_pct,
            c.yellow_pct,
            c.black_pct,
            c.total_ink_pct,
            c.max_pixel_tac_pct
        )?;
    }
    Ok(())
}

// =========================================================================
// recolor --profile <icc> helper (E-68)
// =========================================================================

/// Recolors `file` to the `ICC` output profile at `profile_path` and embeds it in
/// `/OutputIntents` (`recolor --profile <icc>`, `E-68`).
///
/// # Errors
///
/// Returns [`CliError`] if `profile_path` cannot be read, the `ICC` profile is invalid, or
/// recoloring fails.
pub(crate) fn run_recolor_profile(
    file: &File,
    loader: &Loader,
    profile_path: &Path,
    pages: Option<Vec<usize>>,
    output_condition_identifier: Option<&str>,
    cancel: &CancelToken,
) -> CliResult<File> {
    let icc_bytes = fs::read(profile_path).map_err(|err| {
        CliError::runtime(format!(
            "cannot read ICC profile {:?}: {err}",
            profile_path.display()
        ))
    })?;
    let mut options = IccRecolorOptions::default();
    options.pages = pages;
    if let Some(id) = output_condition_identifier {
        options.output_condition_identifier = id.to_owned();
    } else if let Some(stem) = profile_path.file_stem().and_then(|s| s.to_str()) {
        options.output_condition_identifier = stem.to_owned();
    }
    Ok(recolor_to_icc_profile(
        file, loader, &icc_bytes, &options, cancel,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rect_arg_accepts_valid_and_rejects_zero_page() {
        let area = parse_rect_arg("2:10,20,100,80").expect("parses rect");
        assert_eq!(area.page, 1);
        assert_eq!(area.quads.len(), 1);
        assert!(parse_rect_arg("0:0,0,10,10").is_err());
        assert!(parse_rect_arg("1:0,0,10").is_err());
    }

    #[test]
    fn sanitize_plate_filename_cleans_spot_names() {
        assert_eq!(sanitize_plate_filename("PANTONE 485 C"), "pantone_485_c");
        assert_eq!(sanitize_plate_filename("Cyan"), "cyan");
        assert_eq!(sanitize_plate_filename("///"), "spot");
    }

    #[test]
    fn typographic_redact_query_normalizes_quotes_apostrophes_and_dashes() {
        assert!(matches!(
            build_redact_text_query("CONFIDENTIAL"),
            RedactionQuery::Literal(_)
        ));
        let RedactionQuery::Regex(pat) = build_redact_text_query("O'Neil") else {
            panic!("expected regex for apostrophe literal");
        };
        assert!(pat.starts_with("(?i)O["));
        assert!(pat.contains('\u{2019}'));
        assert!(pat.contains('\u{2018}'));

        let RedactionQuery::Regex(dash_pat) = build_redact_text_query("alpha-beta") else {
            panic!("expected regex for dash literal");
        };
        assert!(dash_pat.contains('\u{2013}'));
        assert!(dash_pat.contains('\u{2014}'));
        assert!(dash_pat.contains('\u{2010}'));

        let RedactionQuery::Regex(quote_pat) = build_redact_text_query("\"secret\" (v1.0)") else {
            panic!("expected regex for quoted literal");
        };
        assert!(quote_pat.contains('\u{201C}'));
        assert!(quote_pat.contains('\u{201D}'));
        assert!(quote_pat.contains(r"\(v1\.0\)"));
    }

    #[test]
    fn beta5_tag_missing_alt_and_answers_workflow_handles_alt_artifact_and_roles() {
        assert_eq!(parse_pdfua_level("1").expect("ua1"), PdfUaLevel::Ua1);
        assert_eq!(parse_pdfua_level("pdf/ua-2").expect("ua2"), PdfUaLevel::Ua2);
        assert!(parse_pdfua_level("3").is_err());

        let mut editor = TagEditor::new_empty();
        let root = editor.root();
        let fig_missing = editor
            .add_child(root, "Figure")
            .expect("add missing-alt figure");
        let fig_decorative = editor
            .add_child(root, "Figure")
            .expect("add decorative figure");
        let fig_described = editor
            .add_child(root, "Figure")
            .expect("add described figure");
        editor
            .set_alt_text(
                fig_described,
                Some("Quarterly revenue bar chart".to_owned()),
            )
            .expect("set alt");
        let heading = editor.add_child(root, "P").expect("add heading candidate");

        let before = collect_missing_alt_figures(&editor);
        assert_eq!(before.len(), 2);
        assert_eq!(before[0].id, fig_missing.0);
        assert_eq!(before[1].id, fig_decorative.0);

        let answers = json!({
            "document": {
                "title": "Accessible Annual Report",
                "language": "en-US"
            },
            "figures_missing_alt": [
                {
                    "id": fig_missing.0,
                    "role": "Figure",
                    "alt": "System architecture diagram",
                    "mark_artifact": false
                },
                {
                    "id": fig_decorative.0,
                    "role": "Figure",
                    "alt": "",
                    "mark_artifact": true
                }
            ],
            "role_overrides": [
                { "id": heading.0, "role": "H1" }
            ]
        });
        let applied = apply_tag_answers_value(&mut editor, &answers).expect("apply answers");
        assert_eq!(applied.applied_alts, 1);
        assert_eq!(applied.applied_artifacts, 1);
        assert_eq!(applied.applied_roles, 1);
        assert_eq!(applied.language.as_deref(), Some("en-US"));
        assert_eq!(applied.title.as_deref(), Some("Accessible Annual Report"));
        assert!(applied.editor_modified);

        assert!(
            collect_missing_alt_figures(&editor).is_empty(),
            "all figures must now have /Alt or be marked Artifact"
        );
        assert_eq!(
            editor.node(fig_missing).expect("fig").alt.as_deref(),
            Some("System architecture diagram")
        );
        assert!(
            editor.node(fig_decorative).is_none(),
            "mark_artifact must remove decorative Figure from StructTreeRoot (no invalid /S /Artifact)"
        );
        assert_eq!(editor.node(heading).expect("heading").role, "H1");

        // Verify `convert_mcids_to_artifacts` rewrites matching `/Figure << /MCID 0 >> BDC`
        // into `/Artifact BMC` while leaving untouched MCIDs intact.
        let mut edit = Edit::new(&File::empty());
        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"/Figure << /MCID 0 >> BDC 0 0 10 10 re f EMC /P << /MCID 1 >> BDC EMC".to_vec(),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(100),
            ],
        );
        page.set("Contents", Object::Reference(content_ref));
        edit.insert_page(0, page).expect("insert page");
        let rewritten =
            convert_mcids_to_artifacts(&edit.commit(), &[(0, 0)]).expect("rewrite artifacts");
        let page0 = rewritten.page(0).expect("page 0");
        let Object::Stream(stream) = rewritten.get(page0.dict(), "Contents") else {
            panic!("expected single rewritten content stream");
        };
        let bytes = rewritten.stream_bytes(&stream).data;
        let ops: Vec<Operation> = OperationParser::new(&bytes, 64).collect();
        assert!(
            ops.iter().any(|op| {
                matches!(
                    op,
                    Operation::BeginMarked {
                        tag,
                        properties: None
                    } if *tag == "Artifact"
                )
            }),
            "removed Figure MCID 0 must be rewritten to /Artifact BMC: {ops:?}"
        );
        assert!(
            ops.iter().any(|op| {
                matches!(
                    op,
                    Operation::BeginMarked {
                        tag,
                        properties: Some(Properties::Inline(d))
                    } if *tag == "P" && rewritten.get(d, "MCID").as_int() == Some(1)
                )
            }),
            "untouched /P MCID 1 must stay intact: {ops:?}"
        );
    }
}
