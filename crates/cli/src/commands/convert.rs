//! `rupdf convert` -- batch multi-format document conversion with task presets.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rupdf::{ConversionPreset, Document, Sink, convert_document};
use rupdf_core::options::Options;
use rupdf_display::MetadataKey;
use rupdf_ocr::{
    LanguageSpec, OcrDocumentResult, OcrEngineKind, OcrOptions, OcrScope, OcrWriteOptions,
    ocr_display_list, ocr_document, write_ocr_output,
};
use rupdf_output::{
    ChunkOptions, OutputFormat, PageExtras, WriterOptions, extract_rag_chunks, write_chunks_json,
};
use rupdf_pdf::protect::{ExtendedPdfAProfile, PdfAConvertOptions, convert_to_pdfa};
use rupdf_pdf::syntax::write::{WriteOptions as PdfSyntaxWriteOptions, write as write_pdf_bytes};
use rupdf_pdf::syntax::{File as PdfFile, OpenOptions as PdfOpenOptions};
use rupdf_pdf::writer::{Conformance, check_conformance};
use rupdf_stext::{StextOptions, TextPage};
use serde_json::json;

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::commands::draw::{
    CliOcrEngineRequest, build_ocr_engine, load_optional_ocr_font, resolve_ocr_model_dirs,
};
use crate::commands::phase19_20_cmds::parse_pdfua_level;
use crate::error::{CliError, CliResult};
use crate::output_fmt::{
    AtomicOutputPath, OpenOptionFlags, RunIo, TargetFormat, build_open_options,
    extract_pdf_text_page_direct, is_avif_file, is_null_output, is_single_file_output_format,
    is_stext_backed_format, merged_resource_dirs, page_options_for_stext_format,
    page_options_for_text, page_options_with_form_limit, parse_reading_order_arg,
    resolve_max_form_expansions, write_output_bytes,
};
use crate::pages::parse_page_ranges;

const CONVERT_SHORT: &str = "o:F:O:W:H:S:U:XLp:l:d:";
const CONVERT_LONG: &[LongFlag] = &[
    LongFlag::value("models"),
    LongFlag::value("model-dir"),
    LongFlag::value("scope"),
    LongFlag::value("engine"),
    LongFlag::switch("template-ocr"),
    LongFlag::value("font"),
    LongFlag::value("pdfa"),
    LongFlag::value("pdfua"),
    LongFlag::value("title"),
    LongFlag::value("lang"),
    LongFlag::value("preset"),
    LongFlag::value("order"),
    LongFlag::switch("keep-hyphens"),
    LongFlag::value("max-form-expansions"),
    LongFlag::switch("strict-warnings"),
    LongFlag::value("font-dir"),
    LongFlag::value("cmap-dir"),
    LongFlag::value("notes"),
    LongFlag::value("tracked-changes"),
    LongFlag::switch("include-comments"),
    LongFlag::switch("include-hidden"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RagChunkFormat {
    Jsonl,
    Json,
}

fn parse_convert_preset(raw: &str) -> CliResult<ConversionPreset> {
    ConversionPreset::from_name(raw).map_err(|err| CliError::usage(err.to_string()))
}

fn parse_extended_pdfa_for_convert(raw: &str) -> Option<ExtendedPdfAProfile> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1a" | "a-1a" | "pdfa-1a" | "pdf/a-1a" => Some(ExtendedPdfAProfile::A1a),
        "2a" | "a-2a" | "pdfa-2a" | "pdf/a-2a" => Some(ExtendedPdfAProfile::A2a),
        "3u" | "a-3u" | "pdfa-3u" | "pdf/a-3u" => Some(ExtendedPdfAProfile::A3u),
        "3a" | "a-3a" | "pdfa-3a" | "pdf/a-3a" => Some(ExtendedPdfAProfile::A3a),
        "4e" | "a-4e" | "pdfa-4e" | "pdf/a-4e" => Some(ExtendedPdfAProfile::A4e),
        _ => None,
    }
}

fn detect_rag_chunk_format(
    preset: Option<ConversionPreset>,
    explicit_fmt: Option<&str>,
    output_path: Option<&str>,
) -> Option<RagChunkFormat> {
    if let Some(fmt) = explicit_fmt {
        return match fmt.trim().to_ascii_lowercase().as_str() {
            "jsonl" => Some(RagChunkFormat::Jsonl),
            "rag" => Some(RagChunkFormat::Json),
            _ => None,
        };
    }
    if preset == Some(ConversionPreset::Rag)
        && let Some(path) = output_path
    {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".jsonl") {
            return Some(RagChunkFormat::Jsonl);
        }
        if lower.ends_with(".json") && !lower.ends_with(".stext.json") {
            return Some(RagChunkFormat::Json);
        }
    }
    None
}

fn record_convert_warning(
    io: &mut RunIo<'_>,
    warnings: &mut Vec<String>,
    msg: impl Into<String>,
) -> CliResult<()> {
    let msg = msg.into();
    if !warnings.iter().any(|existing| existing == &msg) {
        warnings.push(msg.clone());
        io.emit_warning(msg)?;
    }
    Ok(())
}

/// Runs the `convert` command.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, unreadable input, or conversion failure.
pub(crate) fn run(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: CONVERT_SHORT,
        long: CONVERT_LONG,
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.has_long("strict-warnings") {
        io.strict_warnings = true;
    }

    if parsed.help || parsed.positionals().is_empty() {
        write_help(io)?;
        return Ok(());
    }

    let input_path = &parsed.positionals()[0];
    let page_specs = &parsed.positionals()[1..];
    let output_path = parsed.value('o');
    let preset = parsed
        .long_value("preset")
        .map(parse_convert_preset)
        .transpose()?;
    let reading_order = parsed
        .long_value("order")
        .map(parse_reading_order_arg)
        .transpose()?;
    let keep_hyphens = parsed.has_long("keep-hyphens");
    let max_form_expansions = resolve_max_form_expansions(io, &parsed)?;

    let rag_chunk_fmt = detect_rag_chunk_format(preset, parsed.value('F'), output_path);
    let default_fmt = preset.map_or(OutputFormat::Pdf, ConversionPreset::default_format);
    let target = if rag_chunk_fmt.is_some() {
        None
    } else {
        Some(TargetFormat::resolve(
            parsed.value('F'),
            output_path,
            default_fmt,
        )?)
    };

    if reading_order.is_some()
        && rag_chunk_fmt.is_none()
        && !matches!(target, Some(TargetFormat::Standard(fmt)) if is_stext_backed_format(fmt))
    {
        let fmt_name = target.map_or("unknown", TargetFormat::name);
        return Err(CliError::usage(format!(
            "--order is only supported for text, office, or RAG chunk outputs, not {fmt_name}"
        )));
    }
    if keep_hyphens
        && rag_chunk_fmt.is_none()
        && !matches!(target, Some(TargetFormat::Standard(fmt)) if is_stext_backed_format(fmt))
    {
        let fmt_name = target.map_or("unknown", TargetFormat::name);
        return Err(CliError::usage(format!(
            "--keep-hyphens is only supported for text, office, or RAG chunk outputs, not {fmt_name}"
        )));
    }

    let font_dirs = merged_resource_dirs(&io.font_dirs, parsed.long_values("font-dir"));
    let cmap_dirs = merged_resource_dirs(&io.cmap_dirs, parsed.long_values("cmap-dir"));
    let open_opts = build_open_options(&OpenOptionFlags {
        password: parsed.value('p'),
        width: parsed.parse_f32('W')?,
        height: parsed.parse_f32('H')?,
        font_size: parsed.parse_f32('S')?,
        user_css_path: parsed.value('U'),
        disable_doc_css: parsed.has('X'),
        low_memory: parsed.has('L'),
        memory_limit: None,
        font_dirs: &font_dirs,
        cmap_dirs: &cmap_dirs,
        notes: parsed.long_value("notes"),
        tracked_changes: parsed.long_value("tracked-changes"),
        include_comments: parsed.has_long("include-comments"),
        include_hidden: parsed.has_long("include-hidden"),
        cancel: Some(io.cancel_token()),
    })?;

    let doc = Document::open_with(input_path, &open_opts)?;
    if doc.needs_password() {
        return Err(CliError::runtime(
            "document is encrypted; provide password with -p <password>",
        ));
    }

    let mut warnings: Vec<String> = Vec::new();
    let doc_repaired = doc.as_pdf().is_some_and(|pdf| pdf.file().was_repaired());
    if doc.format() == rupdf_core::DocumentFormat::Image && is_avif_file(input_path) {
        record_convert_warning(
            io,
            &mut warnings,
            "AVIF still-picture pixel decoding is not supported in the pure-Rust build; converted page(s) will be blank",
        )?;
    }
    for w in doc.take_warnings() {
        record_convert_warning(io, &mut warnings, w)?;
    }

    let total_pages = doc.try_page_count(doc.cancel_token())?;
    if total_pages == 0 {
        record_convert_warning(io, &mut warnings, "document contains 0 pages")?;
    }
    let selected = parse_page_ranges(page_specs, total_pages)?;

    let format_label: &str = if let Some(chunk_fmt) = rag_chunk_fmt {
        let mut stext_opts = StextOptions::semantic();
        if let Some((_, order)) = reading_order {
            stext_opts.reading_order = order;
        }
        if keep_hyphens {
            stext_opts.dehyphenate = false;
        }
        let cancel = doc.cancel_token().clone();
        let page_opts = page_options_for_text(cancel.clone(), max_form_expansions);
        let mut text_pages = Vec::with_capacity(selected.len());
        for &page_idx in &selected {
            let tp = if let Some(pdf) = doc.as_pdf() {
                extract_pdf_text_page_direct(pdf, page_idx, &page_opts, &stext_opts, &cancel)?.0
            } else {
                let list = doc.page(page_idx)?.display_list_with(&page_opts)?;
                TextPage::from_display_list(&list, &stext_opts, &cancel)?
            };
            text_pages.push(tp);
        }
        let chunks = extract_rag_chunks(&text_pages, &ChunkOptions::default());
        let mut out_bytes = Vec::new();
        match chunk_fmt {
            RagChunkFormat::Jsonl => {
                for chunk in &chunks {
                    let bboxes: Vec<serde_json::Value> = chunk
                        .bboxes
                        .iter()
                        .map(|b| {
                            json!({
                                "page": b.page,
                                "bbox": [b.bbox.x0, b.bbox.y0, b.bbox.x1, b.bbox.y1],
                            })
                        })
                        .collect();
                    let line = serde_json::to_string(&json!({
                        "id": chunk.id,
                        "page_start": chunk.page_start,
                        "page_end": chunk.page_end,
                        "heading_path": chunk.heading_path,
                        "text": chunk.text,
                        "token_estimate": chunk.token_estimate,
                        "bboxes": bboxes,
                    }))?;
                    out_bytes.extend_from_slice(line.as_bytes());
                    out_bytes.push(b'\n');
                }
            }
            RagChunkFormat::Json => {
                write_chunks_json(&chunks, &mut out_bytes)?;
            }
        }
        if !output_path.is_some_and(is_null_output) && (output_path.is_some() || !json_mode) {
            write_output_bytes(io, output_path, &out_bytes)?;
        }
        match chunk_fmt {
            RagChunkFormat::Jsonl => "jsonl",
            RagChunkFormat::Json => "rag-json",
        }
    } else {
        let target = target.ok_or_else(|| CliError::runtime("missing target output format"))?;
        match target {
            TargetFormat::Ocr(ocr_fmt) => {
                let opt_str = parsed.values('O').join(",");
                let mut ocr_opts = if !opt_str.is_empty() {
                    let (opts, opt_warnings) = OcrOptions::parse(&opt_str)?;
                    for w in opt_warnings {
                        record_convert_warning(io, &mut warnings, w)?;
                    }
                    opts
                } else {
                    OcrOptions::default()
                };
                if let Some(lang) = parsed.value('l') {
                    ocr_opts.language = LanguageSpec::parse(lang)?;
                }
                ocr_opts.limits = doc.limits();
                ocr_opts.cancel = doc.cancel_token().clone();
                if let Some(scope_name) = parsed.long_value("scope") {
                    ocr_opts.selective.scope = OcrScope::parse(scope_name)?;
                }
                if let Some(eng_name) = parsed.long_value("engine") {
                    ocr_opts.engine = OcrEngineKind::parse(eng_name)
                        .map_err(|err| CliError::usage(err.to_string()))?;
                }
                let explicit_template = parsed.has_long("template-ocr");
                if explicit_template {
                    ocr_opts.engine = OcrEngineKind::Template;
                }
                let custom_font = load_optional_ocr_font(parsed.long_value("font"))?;
                let model_dirs = resolve_ocr_model_dirs(&parsed);
                let (engine, _engine_kind) = build_ocr_engine(&CliOcrEngineRequest {
                    model_dirs: &model_dirs,
                    language: &ocr_opts.language,
                    engine_kind: ocr_opts.engine,
                    explicit_template,
                    custom_font: custom_font.as_ref(),
                    limits: &ocr_opts.limits,
                })?;
                let result = if max_form_expansions.is_some() {
                    let page_opts = page_options_with_form_limit(
                        doc.cancel_token().clone(),
                        max_form_expansions,
                    );
                    let mut pages = Vec::with_capacity(selected.len());
                    for &page_idx in &selected {
                        let list = doc.page(page_idx)?.display_list_with(&page_opts)?;
                        pages.push(ocr_display_list(
                            page_idx,
                            list,
                            engine.as_ref(),
                            &ocr_opts,
                            custom_font.as_ref(),
                        )?);
                    }
                    let mut ocr_warnings = ocr_opts.diagnostics.take();
                    for page in &pages {
                        if let Some(ref res) = page.result {
                            ocr_warnings.extend(res.warnings.iter().cloned());
                        }
                    }
                    OcrDocumentResult {
                        pages,
                        warnings: ocr_warnings,
                    }
                } else {
                    ocr_document(
                        &doc,
                        Some(&selected),
                        engine.as_ref(),
                        &ocr_opts,
                        custom_font.as_ref(),
                    )?
                };
                for w in &result.warnings {
                    record_convert_warning(io, &mut warnings, w.clone())?;
                }
                let mut write_opts = OcrWriteOptions::default();
                write_opts.layer_font = custom_font;
                let bytes = write_ocr_output(&result, ocr_fmt, Vec::new(), &write_opts)?;
                match output_path {
                    Some(p) if is_null_output(p) => {}
                    Some("-") | None => {
                        if !json_mode {
                            io.stdout.write_all(&bytes)?;
                            io.stdout.flush()?;
                        }
                    }
                    Some(path) => {
                        write_output_bytes(io, Some(path), &bytes)?;
                    }
                }
            }
            TargetFormat::Standard(fmt) => {
                let mut opt_parts: Vec<String> = Vec::new();
                if let Some(spec) = preset
                    .map(|p| p.writer_option_string(fmt))
                    .filter(|s| !s.is_empty())
                {
                    opt_parts.push(spec.to_owned());
                }
                opt_parts.extend(parsed.values('O').iter().cloned());
                let extended_pdfa = parsed
                    .long_value("pdfa")
                    .and_then(parse_extended_pdfa_for_convert);
                if let Some(pdfa) = parsed.long_value("pdfa")
                    && (extended_pdfa.is_none() || fmt != OutputFormat::Pdf)
                {
                    opt_parts.push(format!("pdfa={pdfa}"));
                }
                if let Some(pdfua) = parsed.long_value("pdfua") {
                    opt_parts.push(format!("pdfua={pdfua}"));
                }
                if let Some((order_tok, _)) = reading_order {
                    opt_parts.push(format!("reading-order={order_tok}"));
                }
                if keep_hyphens {
                    opt_parts.push("dehyphenate=no".to_owned());
                }
                let joined = opt_parts.join(",");
                let mut writer_opts = if joined.is_empty() {
                    WriterOptions::default()
                } else {
                    WriterOptions::from(Options::parse(&joined)?)
                };
                let cli_title = parsed
                    .long_value("title")
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let cli_lang = parsed
                    .long_value("lang")
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let mut pdf_ua = None;
                if fmt == OutputFormat::Pdf {
                    if let Some(title) = cli_title {
                        writer_opts.options.set("title", title);
                    }
                    if let Some(lang) = cli_lang {
                        writer_opts.options.set("language", lang);
                    }
                    pdf_ua = writer_opts
                        .options
                        .get("pdfua")
                        .map(parse_pdfua_level)
                        .transpose()?;
                }
                let has_doc_title = doc
                    .metadata(MetadataKey::Title)
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty());
                if pdf_ua.is_some()
                    && writer_opts.options.get("title").is_none()
                    && !has_doc_title
                    && let Some(stem) = Path::new(input_path).file_stem()
                {
                    let stem = stem.to_string_lossy();
                    record_convert_warning(
                        io,
                        &mut warnings,
                        format!("the document has no title; used {stem:?} (--title sets another)"),
                    )?;
                    writer_opts.options.set("title", stem);
                }
                writer_opts.limits = doc.limits();
                writer_opts.cancel = doc.cancel_token().clone();
                let writer_diagnostics = writer_opts.diagnostics.clone();

                let linearize_web_pdf =
                    preset == Some(ConversionPreset::Web) && fmt == OutputFormat::Pdf;
                let postprocess_pdf = fmt == OutputFormat::Pdf
                    && (linearize_web_pdf || extended_pdfa.is_some() || pdf_ua.is_some());
                if postprocess_pdf {
                    let (sink, mem_buf) = Sink::memory();
                    convert_document_with_form_limit(
                        &doc,
                        fmt,
                        writer_opts,
                        sink,
                        &ConvertOverrides {
                            joined_opts: &joined,
                            selected: &selected,
                            max_form_expansions,
                            title: cli_title,
                            lang: cli_lang,
                        },
                    )?;
                    let raw_pdf: Arc<[u8]> = mem_buf.take().into();
                    let mut pdf_file = PdfFile::open(
                        raw_pdf,
                        &PdfOpenOptions {
                            cancel: doc.cancel_token().clone(),
                            ..PdfOpenOptions::default()
                        },
                    )?;
                    if let Some(ext_profile) = extended_pdfa {
                        let (converted, report) =
                            convert_to_pdfa(&pdf_file, &PdfAConvertOptions::new(ext_profile))?;
                        for blocker in &report.blockers {
                            record_convert_warning(
                                io,
                                &mut warnings,
                                format!(
                                    "{} conversion blocker [{}]: {}",
                                    ext_profile.label(),
                                    blocker.clause,
                                    blocker.reason
                                ),
                            )?;
                        }
                        pdf_file = converted;
                    }
                    // The writer checks only some of the rules, so check the finished file too.
                    if let Some(level) = pdf_ua {
                        let report = check_conformance(&pdf_file, Conformance::pdf_ua(level));
                        if !report.is_conformant() {
                            return Err(CliError::check_failed(format!(
                                "no file written, because it would not be valid {report}"
                            )));
                        }
                    }
                    let write_opts = if linearize_web_pdf {
                        PdfSyntaxWriteOptions {
                            linearize: true,
                            object_streams: false,
                            ..PdfSyntaxWriteOptions::default()
                        }
                    } else {
                        PdfSyntaxWriteOptions::default()
                    };
                    let final_pdf = write_pdf_bytes(&pdf_file, &write_opts)?;
                    if !output_path.is_some_and(is_null_output)
                        && (output_path.is_some() || !json_mode)
                    {
                        write_output_bytes(io, output_path, &final_pdf)?;
                    }
                } else {
                    let staged_output = match output_path {
                        Some(path)
                            if is_single_file_output_format(fmt)
                                && !is_null_output(path)
                                && path != "-" =>
                        {
                            Some(AtomicOutputPath::new(path)?)
                        }
                        _ => None,
                    };
                    let (sink, mem_buf) = match (&staged_output, output_path) {
                        (Some(staging), _) => (Sink::path(staging.temp_path().to_path_buf()), None),
                        (None, Some(p)) if is_null_output(p) => {
                            (Sink::stream(std::io::sink()), None)
                        }
                        (None, Some("-") | None) => {
                            let (s, b) = Sink::memory();
                            (s, Some(b))
                        }
                        (None, Some(path)) => (Sink::path(PathBuf::from(path)), None),
                    };
                    convert_document_with_form_limit(
                        &doc,
                        fmt,
                        writer_opts,
                        sink,
                        &ConvertOverrides {
                            joined_opts: &joined,
                            selected: &selected,
                            max_form_expansions,
                            title: cli_title,
                            lang: cli_lang,
                        },
                    )?;
                    if let Some(staging) = staged_output {
                        staging.commit()?;
                    }
                    if let Some(buf) = mem_buf
                        && !json_mode
                    {
                        io.stdout.write_all(&buf.take())?;
                        io.stdout.flush()?;
                    }
                }

                for warning in writer_diagnostics.take() {
                    record_convert_warning(io, &mut warnings, warning)?;
                }
            }
        }
        target.name()
    };

    for w in doc.take_warnings() {
        record_convert_warning(io, &mut warnings, w)?;
    }
    if doc_repaired {
        let mut page_opts =
            page_options_with_form_limit(doc.cancel_token().clone(), max_form_expansions);
        page_opts.skip_system_fonts = true;
        for &page_idx in &selected {
            if let Ok(page) = doc.page(page_idx)
                && let Ok(list) = page.display_list_with(&page_opts)
                && list.is_empty()
            {
                record_convert_warning(
                    io,
                    &mut warnings,
                    format!(
                        "page {} is blank/empty in repaired document (content stream may be missing or unreadable)",
                        page_idx + 1
                    ),
                )?;
            }
        }
    }

    if json_mode {
        io.write_json(&json!({
            "command": "convert",
            "input": input_path,
            "output": output_path,
            "format": format_label,
            "preset": preset.map(ConversionPreset::name),
            "order": reading_order.map(|(tok, _)| tok),
            "total_pages": total_pages,
            "converted_pages": selected.len(),
            "warnings": warnings,
        }))?;
    }

    Ok(())
}

struct ConvertOverrides<'a> {
    joined_opts: &'a str,
    selected: &'a [usize],
    max_form_expansions: Option<usize>,
    title: Option<&'a str>,
    lang: Option<&'a str>,
}

fn convert_document_with_form_limit(
    doc: &Document,
    fmt: OutputFormat,
    writer_opts: WriterOptions,
    sink: Sink,
    ov: &ConvertOverrides<'_>,
) -> CliResult<()> {
    if ov.max_form_expansions.is_none()
        && !is_stext_backed_format(fmt)
        && ov.title.is_none()
        && ov.lang.is_none()
    {
        convert_document(doc, fmt, writer_opts, sink, Some(ov.selected))?;
        return Ok(());
    }
    let page_opts = page_options_for_stext_format(
        fmt,
        ov.joined_opts,
        doc.cancel_token().clone(),
        ov.max_form_expansions,
    );
    let mut info = rupdf::document_info(doc);
    if let Some(title) = ov
        .title
        .or_else(|| writer_opts.options.get("title"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        info.title = Some(title.to_owned());
    }
    if let Some(lang) = ov
        .lang
        .or_else(|| writer_opts.options.get("language"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        info.language = Some(lang.to_owned());
    }
    let mut writer = rupdf::create_writer(fmt, writer_opts, sink)?;
    writer.set_info(&info);
    for &page_idx in ov.selected {
        let page = doc.page(page_idx)?;
        let list = page.display_list_with(&page_opts)?;
        let mut extras = PageExtras::default();
        extras.links = page.links().unwrap_or_default();
        writer.add_page_with(&list, &extras)?;
    }
    writer.finish()?;
    Ok(())
}

fn write_help(io: &mut RunIo<'_>) -> CliResult<()> {
    writeln!(
        io.stdout,
        "Usage: {} convert [options] <file> [pages...]\n\
         \n\
         Convert documents between PDF (including PDF/A and PDF/UA), raster, print, vector\n\
         (SVG/EPS), text, office (DOCX/ODT/XLSX/ODS/PPTX/EPUB), and OCR formats.\n\
         \n\
         Options:\n\
           -o <path>      Output file path (supports %d patterns or '-' for stdout)\n\
           -F <format>    Explicit output format (inferred from -o extension if omitted)\n\
           --preset <p>   Conversion preset: archive (PDF/A-2b), print (lossless PDF / 300 DPI CMYK),\n\
                          web (linearized compressed PDF / HTML), rag (Markdown / JSONL chunks),\n\
                          editable (DOCX / XLSX / PPTX / ODT / ODS)\n\
           --order <mode> Text reading order for text/office/RAG outputs: auto, stream, layout, visual, tags\n\
           --keep-hyphens Preserve trailing line-break hyphens without dehyphenating\n\
           -O <options>   Format options (comma, ?query, or JSON; overrides preset defaults)\n\
           -p <password>  Password for encrypted PDFs\n\
           -W <pt>        Reflowable page width in points\n\
           -H <pt>        Reflowable page height in points\n\
           -S <pt>        Reflowable font size in points\n\
           -U <css>       User CSS stylesheet\n\
           -X             Disable document CSS styles\n\
           -L             Low-memory mode\n\
           -l <lang>      OCR language(s) when converting to an ocr.* format\n\
           -d <dir>       Local OCR model directory (aliases: --model-dir, --models)\n\
           --template-ocr Explicitly run synthetic offline template OCR without .rten models\n\
           --pdfa <lvl>   PDF/A conformance level (1b, 1a, 2b, 2u, 2a, 3b, 3u, 3a, 4, 4e, 4f)\n\
           --pdfua <lvl>  PDF/UA conformance level (1, 2)\n\
           --title <text> Document title for converted output\n\
           --lang <tag>   Document language for converted output, such as en-US\n\
           --notes <m>    Office slide notes placement: after, slide, or omit\n\
           --tracked-changes <m>  Office tracked changes: accept, reject, or markup\n\
           --include-comments     Include Office document comments\n\
           --include-hidden       Include hidden Office slides/sheets/text\n\
           --max-form-expansions <N>  Override per-page Form XObject expansion limit (default: 1000000)\n\
           --strict-warnings      Exit non-zero (3) when any warning is emitted\n\
           --json         Emit JSON summary",
        io.program
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_parsing_formats_and_defaults_are_well_defined() {
        assert_eq!(
            parse_convert_preset("archive").expect("archive"),
            ConversionPreset::Archive
        );
        assert_eq!(
            parse_convert_preset("PRINT").expect("print"),
            ConversionPreset::Print
        );
        assert_eq!(
            parse_convert_preset("web").expect("web"),
            ConversionPreset::Web
        );
        assert_eq!(
            parse_convert_preset("rag").expect("rag"),
            ConversionPreset::Rag
        );
        assert_eq!(
            parse_convert_preset("editable").expect("editable"),
            ConversionPreset::Editable
        );
        assert!(parse_convert_preset("bogus").is_err());

        assert_eq!(
            ConversionPreset::Archive.default_format(),
            OutputFormat::Pdf
        );
        assert!(
            ConversionPreset::Archive
                .writer_option_string(OutputFormat::Pdf)
                .contains("pdfa=2b")
        );
        assert!(
            ConversionPreset::Print
                .writer_option_string(OutputFormat::Tiff)
                .contains("colorspace=cmyk")
        );
        assert!(
            ConversionPreset::Print
                .writer_option_string(OutputFormat::Tiff)
                .contains("resolution=300")
        );
        assert_eq!(
            ConversionPreset::Rag.default_format(),
            OutputFormat::Markdown
        );
        assert_eq!(
            ConversionPreset::Editable.default_format(),
            OutputFormat::Docx
        );
        assert_eq!(
            detect_rag_chunk_format(Some(ConversionPreset::Rag), None, Some("chunks.jsonl")),
            Some(RagChunkFormat::Jsonl)
        );
        assert_eq!(
            detect_rag_chunk_format(Some(ConversionPreset::Rag), None, Some("out.md")),
            None
        );
    }
}
