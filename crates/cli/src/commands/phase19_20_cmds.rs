//! Phase 19 & 20 CLI commands and pre-press helpers:
//!
//! - `redact`: search, regex, `PII`, and rectangle redaction with `--preview` (`E-62`).
//! - `pdfa-convert`: `PDF/A` (`1b`/`1a`/`2b`/`2u`/`2a`/`3b`/`3u`/`3a`/`4`/`4e`/`4f`) archival
//!   conversion (`E-46`).
//! - `tag`: structure tree inspection (`--dump`), heuristic auto-tagging (`--auto`), and tag
//!   attribute editing (`--set-alt`, `--set-role`) (`E-50`, `E-51`).
//! - [`export_separations`]: `CMYK` + spot-plate `PNG` separation export for `draw --separations`
//!   (`E-65`).
//! - [`compute_ink_report`]: per-page `CMYK` ink coverage report for `info --ink` (`E-66`).
//! - [`run_recolor_profile`]: `ICC` output-profile recoloring for `recolor --profile <icc>`
//!   (`E-68`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rupdf_codec::image::encode::png;
use rupdf_codec::image::{AlphaMode, ImageData, SampleModel};
use rupdf_color::{ColorSpace, SeparationBehavior, Separations};
use rupdf_core::{CancelToken, Matrix, Rect};
use rupdf_display::{DisplayList, PageOptions, PagedDocument};
use rupdf_pdf::PdfDocument;
use rupdf_pdf::content::page_usage;
use rupdf_pdf::interactive::{
    AutoTagOptions, TagEditor, TagNodeId, TagOverwritePolicy, auto_tag_pdf,
};
use rupdf_pdf::protect::{
    ActionPolicy, AttachmentCheck, ExtendedPdfAProfile, IccRecolorOptions, PdfAConvertOptions,
    PiiPattern, RedactOptions, RedactOverlay, RedactionArea, RedactionPreviewMatch, RedactionQuery,
    collect_all_attachment_names, convert_to_pdfa, preview_redaction_matches,
    recolor_to_icc_profile, redact, verify_redacted_bytes_with_options,
};
use rupdf_pdf::resource::Loader;
use rupdf_pdf::syntax::write::{WriteOptions, save};
use rupdf_pdf::syntax::{File, OpenOptions};
use rupdf_render::{AlphaChannel, Background, Depth, RenderOptions, Renderer, Samples};
use serde_json::{Value, json};

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::error::{CliError, CliResult, EXIT_CHECK_FAILED, EXIT_OK};
use crate::output_fmt::{RunIo, build_loader_options};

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
/// Returns [`EXIT_CHECK_FAILED`] (`3`) when `0` matches are found (unless `--allow-empty` is
/// passed) or when uninspected embedded attachments remain in the output PDF.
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
             Exits with code {EXIT_CHECK_FAILED} if 0 matches are found (without --allow-empty),\n\
             if uninspected attachments remain, or if post-save verification detects surviving\n\
             terms (including metadata, structure, attachments, or non-standard PDF names).\n\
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
    save(&redacted_file, output_path, &WriteOptions::default())?;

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

    // S-01: Mandatory post-save re-open verification over the serialized on-disk PDF bytes
    // (scanning pages, metadata, structure, `/AF`, `/EmbeddedFiles`, `/FileAttachment`, and raw
    // streams). If any redacted term survives anywhere, delete the unsafe output file immediately.
    let saved_bytes = fs::read(output_path)?;
    if let Err(verify_err) = verify_redacted_bytes_with_options(
        &saved_bytes,
        &verify_terms,
        AttachmentCheck::Include,
        password,
        &cancel,
    ) {
        let _ = fs::remove_file(output_path);
        let hint = if scrub_attachments {
            "output deleted because redacted text survived verification"
        } else {
            "output deleted because redacted text survived verification (pass --scrub-attachments to scrub embedded/associated files)"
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
        return Ok(EXIT_CHECK_FAILED);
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
    save(&converted, output_path, &WriteOptions::default())?;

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

/// Runs the `tag` subcommand for heuristic auto-tagging, structure tree editing, and dumping.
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
            LongFlag::value("set-alt"),
            LongFlag::value("set-role"),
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
             Auto-tag untagged PDFs, edit logical structure attributes, or dump the tag tree.\n\
             \n\
             Options:\n\
               --auto                 Heuristically auto-tag an untagged PDF\n\
               --force                Replace existing tags when used with --auto\n\
               --lang <bcp47>         Set document language tag (/Catalog /Lang)\n\
               --set-alt <id=text>    Set /Alt text on structure node <id> (repeatable)\n\
               --set-role <id=role>   Set structure role /S on node <id> (repeatable)\n\
               --dump                 Print the document logical structure tree\n\
               -o, --output <out.pdf> Save modified PDF (required when modifying)\n\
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
    if !set_alts.is_empty() || !set_roles.is_empty() || (lang.is_some() && !do_auto) {
        if let Some(language) = lang {
            editor.set_document_lang(Some(language.to_owned()));
        }
        for spec_str in set_roles {
            let (id, role) = parse_node_assignment(spec_str, "--set-role")?;
            editor.set_role(id, role)?;
        }
        for spec_str in set_alts {
            let (id, alt) = parse_node_assignment(spec_str, "--set-alt")?;
            editor.set_alt_text(id, Some(alt.to_owned()))?;
        }
        file = editor.commit(&file)?;
        modified = true;
    }

    let saved_output = if modified {
        let dest = output_path.ok_or_else(|| {
            CliError::usage("tag requires -o / --output <out.pdf> when modifying a PDF")
        })?;
        save(&file, dest, &WriteOptions::default())?;
        Some(dest)
    } else {
        None
    };

    let show_dump = do_dump || !modified;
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
            "node_count": nodes.len(),
            "auto_tag": auto_json,
            "nodes": if show_dump { Value::Array(nodes) } else { Value::Null },
        }))?;
        return Ok(());
    }

    if let Some(report) = auto_report {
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
    if let Some(dest) = saved_output {
        writeln!(io.stdout, "Saved tagged PDF -> {dest}")?;
    }
    if show_dump {
        write!(io.stdout, "{}", editor.dump_tree())?;
    }
    Ok(())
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
}
