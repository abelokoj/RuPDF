//! `rupdf draw` -- multi-format renderer, text extractor, and OCR runner.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::{self, File as FsFile};
use std::io::{BufWriter, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use rayon::prelude::*;
use rupdf::Document;
use rupdf_codec::crypto::md5;
use rupdf_codec::image::encode::{
    BandEncoder, BandFormat, Jpeg2000Quality, band_encoder, jpeg, jpeg2000, tiff,
};
use rupdf_codec::image::{AlphaMode, ImageData, SampleModel};
use rupdf_color::{ColorSpace, ColorSpaceKind, IccProfile, SeparationBehavior, Separations};
use rupdf_core::options::Options;
use rupdf_core::{CancelToken, ColorRgba8, IntRect, Limits, Matrix, Point, Quad, Rect};
use rupdf_display::{
    Device, DeviceError, DisplayList, Event, Group, Link, PageError, PagedDocument, Paint,
    ReplayOptions, Tile,
};
use rupdf_font::Font;
use rupdf_ocr::{
    DEFAULT_LATIN_CHARSET, DeskewMode, LanguageSpec, ModelStore, NeuralOcrEngine,
    OcrDocumentResult, OcrEngine, OcrEngineKind, OcrError, OcrOptions, OcrResult, OcrScope,
    OcrWriteOptions, OcrsEngine, TemplateOcrEngine, ocr_display_list, write_ocr_output,
};
use rupdf_output::{OutputFormat, PageExtras, PagePattern, Sink, WriterOptions, create_writer};
use rupdf_pdf::content::{LayerState, LayerVisibility};
use rupdf_pdf::syntax::Object;
use rupdf_pdf::{ObjRef, PdfDocument};
use rupdf_render::{
    AlphaChannel, AntiAliasing, Background, Depth, Dithering, Halftone, OverprintMode, PixelFormat,
    Pixmap, RasterDevice, RenderOptions, RenderScratch, Renderer, Samples, Screen, Splitting,
    autowarp, deskew,
};
use rupdf_stext::{
    ImageOutput, OutputFormat as StextFormat, OutputOptions as StextOutputOptions, ReadingOrder,
    StextOptions, TextPage, TextWriter,
};
use serde_json::{Value, json};

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::error::{CliError, CliResult};
use crate::output_fmt::{
    AtomicOutputPath, OpenOptionFlags, ParsedColorSpace, RunIo, TargetFormat, build_open_options,
    extract_pdf_text_page_direct, format_page_error_with_hint, hex_lower, is_avif_file,
    is_null_output, is_pixmap_blank, is_single_file_output_format, is_stext_backed_format,
    merged_resource_dirs, page_options_for_stext_format, page_options_with_form_limit,
    parse_byte_size, parse_colorspace, parse_hex_rgb, parse_reading_order_arg, pixmap_image_header,
    pixmap_into_image_data, resolve_max_form_expansions,
};
use crate::pages::parse_page_ranges;

/// Environment variable supplying an external neural OCR model directory when `--model-dir` is omitted.
pub(crate) const OCR_ENV_MODEL_DIR: &str = "RUPDF_OCR_MODEL_DIR";

/// Fail-fast error emitted when OCR runs without `--model-dir` / `RUPDF_OCR_MODEL_DIR` or explicit template mode.
pub(crate) const OCR_MODEL_DIR_REQUIRED_ERROR: &str = "OCR model directory required: pass --model-dir <dir> (or set RUPDF_OCR_MODEL_DIR) containing text-detection.rten and text-recognition.rten (download from https://github.com/robertknight/ocrs)";

const DRAW_SHORT: &str = "qp:o:F:R:r:w:h:fB:c:e:G:Is:A:DiW:H:S:T:t:d:U:XLvPl:y:Yz:Z:M:NO:am:Kb:k:";

const DRAW_LONG: &[LongFlag] = &[
    LongFlag::value("models"),
    LongFlag::value("model-dir"),
    LongFlag::value("scope"),
    LongFlag::value("engine"),
    LongFlag::switch("template-ocr"),
    LongFlag::value("font"),
    LongFlag::value("tint"),
    LongFlag::switch("alpha"),
    LongFlag::value("font-dir"),
    LongFlag::value("cmap-dir"),
    LongFlag::value("notes"),
    LongFlag::value("tracked-changes"),
    LongFlag::switch("include-comments"),
    LongFlag::switch("include-hidden"),
    LongFlag::value("separations"),
    LongFlag::value("clip"),
    LongFlag::value("order"),
    LongFlag::switch("keep-hyphens"),
    LongFlag::value("max-form-expansions"),
    LongFlag::switch("strict-warnings"),
];

/// Returns `true` when `raw_path` contains a printf-style `%d` / `%0Nd` page placeholder.
pub(crate) fn path_has_page_pattern(pattern: &PagePattern, raw_path: &str) -> bool {
    pattern.page(1) != Path::new(raw_path)
}

/// Resolves the output path for a rendered page (`F-09`).
///
/// When `raw_path` contains a `%d` / `%0Nd` placeholder, formats the actual 1-based document page
/// number (`page_idx + 1`), matching `MuPDF` (`38-39` writes `38` and `39`). When no placeholder is
/// present and only one page is rendered, writes directly to `raw_path`.
pub(crate) fn resolve_draw_page_path(
    pattern: &PagePattern,
    raw_path: &str,
    seq_idx: usize,
    page_idx: usize,
    total_selected: usize,
) -> PathBuf {
    if path_has_page_pattern(pattern, raw_path) {
        pattern.page(page_idx + 1)
    } else if total_selected <= 1 {
        PathBuf::from(raw_path)
    } else {
        pattern.page(seq_idx + 1)
    }
}

fn record_draw_warning(
    io: &mut RunIo<'_>,
    warnings: &mut Vec<String>,
    quiet: bool,
    msg: impl Into<String>,
) -> CliResult<()> {
    let msg = msg.into();
    if !warnings.iter().any(|existing| existing == &msg) {
        warnings.push(msg.clone());
        io.record_warning(msg.clone());
        if !quiet {
            writeln!(io.stderr, "warning: {msg}")?;
        }
    }
    Ok(())
}

/// Runs the `draw` command.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, document errors, rendering failures, or I/O errors.
pub(crate) fn run(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: DRAW_SHORT,
        long: DRAW_LONG,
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

    let quiet = parsed.has('q');
    let verbose = parsed.has('v');
    let ignore_errors = parsed.has('i');
    let low_memory = parsed.has('L');
    let disable_icc = parsed.has('N');
    let save_alpha = parsed.has('a') || parsed.has_long("alpha");
    let no_display_list = parsed.has('D');
    let parallel_interpret = parsed.has('P');
    let reading_order = parsed
        .long_value("order")
        .map(parse_reading_order_arg)
        .transpose()?;
    let keep_hyphens = parsed.has_long("keep-hyphens");

    let memory_limit = parsed.value('m').map(parse_byte_size).transpose()?;
    let max_form_expansions = resolve_max_form_expansions(io, &parsed)?;
    let font_dirs = merged_resource_dirs(&io.font_dirs, parsed.long_values("font-dir"));
    let cmap_dirs = merged_resource_dirs(&io.cmap_dirs, parsed.long_values("cmap-dir"));
    let open_opts = build_open_options(&OpenOptionFlags {
        password: parsed.value('p'),
        width: parsed.parse_f32('W')?,
        height: parsed.parse_f32('H')?,
        font_size: parsed.parse_f32('S')?,
        user_css_path: parsed.value('U'),
        disable_doc_css: parsed.has('X'),
        low_memory,
        memory_limit,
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
    let is_avif_input =
        doc.format() == rupdf_core::DocumentFormat::Image && is_avif_file(input_path);
    if is_avif_input {
        record_draw_warning(
            io,
            &mut warnings,
            quiet,
            "AVIF still-picture pixel decoding is not supported in the pure-Rust build; rendered page(s) will be blank",
        )?;
    }
    for w in doc.take_warnings() {
        record_draw_warning(io, &mut warnings, quiet, w)?;
    }

    // Configure PDF optional content layers (-y, -Y, -z, -Z).
    let custom_pdf = configure_pdf_layers(&doc, &parsed, io, quiet)?;

    let page_count = doc.try_page_count(doc.cancel_token())?;
    if page_count == 0 {
        record_draw_warning(io, &mut warnings, quiet, "document contains 0 pages")?;
    }
    let selected_pages = parse_page_ranges(page_specs, page_count)?;

    let output_path = parsed.value('o');
    let target = TargetFormat::resolve(parsed.value('F'), output_path, OutputFormat::Png)?;
    if reading_order.is_some()
        && !matches!(target, TargetFormat::Standard(fmt) if is_stext_backed_format(fmt))
    {
        return Err(CliError::usage(format!(
            "--order is only supported for text and office output formats, not {}",
            target.name()
        )));
    }
    if keep_hyphens && !matches!(target, TargetFormat::Standard(fmt) if is_stext_backed_format(fmt))
    {
        return Err(CliError::usage(format!(
            "--keep-hyphens is only supported for text and office output formats, not {}",
            target.name()
        )));
    }

    let (dpi_x, dpi_y) = parse_resolution(parsed.value('r'))?;
    let rotation = parsed.parse_f32('R')?.unwrap_or(0.0);
    let fit_width = parsed.parse_u32('w')?;
    let fit_height = parsed.parse_u32('h')?;
    let fit_exact = parsed.has('f');
    let explicit_band = parsed.parse_u32('B')?;
    if explicit_band == Some(0) {
        return Err(CliError::usage("band height -B must be at least 1"));
    }
    let band_height = explicit_band.or(if low_memory { Some(256) } else { None });
    let gamma = parsed.parse_f32('G')?;
    let invert = parsed.has('I');
    let tint = parse_tint_arg(parsed.long_value("tint"))?;

    let show_flags = parsed.values('s').join("");
    let show_timing = show_flags.contains('t');
    let show_memory = show_flags.contains('m');
    let show_features = show_flags.contains('f');
    let show_md5 = show_flags.contains('5');

    let (aa_graphics, aa_text) = parse_aa(parsed.value('A'))?;
    let threads = parsed.parse_u32('T')?.map(|n| n as usize);
    let mut spot_rendering = false;
    let mut overprint_mode = match parsed.value('M') {
        Some("0") => OverprintMode::Ignore,
        Some("2") => {
            spot_rendering = true;
            OverprintMode::Follow
        }
        Some("1") | None => OverprintMode::Follow,
        Some(other) => {
            return Err(CliError::usage(format!(
                "invalid overprint mode {other:?} for '-M'; expected 0, 1, or 2"
            )));
        }
    };

    let mut clip_rect = parsed
        .long_value("clip")
        .map(crate::commands::automation::parse_clip_rect)
        .transpose()?;

    let mut filtered_extra_opts: Vec<&str> = Vec::new();
    for group in parsed.values('O') {
        let tokens: Vec<&str> = group
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut idx = 0_usize;
        while idx < tokens.len() {
            let tok = tokens[idx];
            if let Some(first) = tok.strip_prefix("clip=") {
                if first.contains(':') {
                    let normalized = first.replace(':', ",");
                    clip_rect = Some(crate::commands::automation::parse_clip_rect(&normalized)?);
                    idx += 1;
                } else if idx + 3 < tokens.len() {
                    let joined = format!(
                        "{first},{},{},{}",
                        tokens[idx + 1],
                        tokens[idx + 2],
                        tokens[idx + 3]
                    );
                    clip_rect = Some(crate::commands::automation::parse_clip_rect(&joined)?);
                    idx += 4;
                } else {
                    clip_rect = Some(crate::commands::automation::parse_clip_rect(first)?);
                    idx += 1;
                }
                continue;
            }
            match tok {
                "0" => {
                    spot_rendering = false;
                    overprint_mode = OverprintMode::Ignore;
                }
                "1" => {
                    spot_rendering = false;
                    overprint_mode = OverprintMode::Follow;
                }
                "2" => {
                    spot_rendering = true;
                    overprint_mode = OverprintMode::Follow;
                }
                other => filtered_extra_opts.push(other),
            }
            idx += 1;
        }
    }
    let extra_writer_opts = filtered_extra_opts.join(",");

    let clip_filter = match parsed.count('K') {
        0 => ClipFilter::None,
        1 => ClipFilter::DropTextClips,
        _ => ClipFilter::DropAllClips,
    };

    let page_box_name = parsed.value('b');
    let load_cfg = PageLoadConfig {
        page_box_name,
        clip_rect,
        clip_filter,
        disable_icc,
        max_form_expansions,
        skip_system_fonts: false,
        skip_images_and_clips: false,
    };

    if let Some(sep_dir) = parsed.long_value("separations") {
        let Some(pdf) = custom_pdf.as_ref().or_else(|| doc.as_pdf()) else {
            return Err(CliError::usage("--separations requires a PDF document"));
        };
        let exported = crate::commands::phase19_20_cmds::export_separations(
            pdf,
            &selected_pages,
            (dpi_x, dpi_y),
            Path::new(sep_dir),
            doc.cancel_token(),
            |page_idx| {
                let list = load_page_list(&doc, custom_pdf.as_ref(), page_idx, load_cfg)?;
                let transform = compute_transform(
                    list.bounds(),
                    dpi_x,
                    dpi_y,
                    rotation,
                    fit_width,
                    fit_height,
                    fit_exact,
                )
                .unwrap_or_else(|| Matrix::scale(dpi_x / 72.0, dpi_y / 72.0));
                Ok((list, transform))
            },
        )?;
        if json_mode {
            let plates: Vec<Value> = exported
                .iter()
                .map(|p| {
                    json!({
                        "page": p.page + 1,
                        "plate": p.plate,
                        "path": p.path.display().to_string(),
                        "width": p.width,
                        "height": p.height,
                        "mean_coverage_pct": p.mean_coverage_pct,
                    })
                })
                .collect();
            io.write_json(&json!({
                "command": "draw-separations",
                "input": input_path,
                "output_dir": sep_dir,
                "plates": plates,
            }))?;
        } else if !quiet {
            writeln!(
                io.stdout,
                "Exported {} separation plate(s) to {sep_dir}",
                exported.len()
            )?;
        }
        if output_path.is_none() {
            return Ok(());
        }
    }

    if output_path.is_none() && show_flags.is_empty() && !parsed.has('Y') && !quiet && !json_mode {
        writeln!(
            io.stderr,
            "warning: neither -o nor -s specified; writing output to stdout"
        )?;
    }

    let mut colorspace = match parsed.value('c') {
        Some(cs_name) => parse_colorspace(cs_name)?,
        None => ParsedColorSpace {
            space: ColorSpace::device_rgb(),
            alpha: AlphaChannel::None,
            mono: false,
        },
    };
    if disable_icc && colorspace.space.kind() == ColorSpaceKind::Icc {
        colorspace.space = device_fallback_space(&colorspace.space);
    }
    if save_alpha && !colorspace.mono {
        colorspace.alpha = AlphaChannel::Premultiplied;
    }

    let proof_space = if let Some(proof_path) = parsed.value('e')
        && !disable_icc
    {
        let bytes = fs::read(proof_path).map_err(|err| {
            CliError::runtime(format!("cannot read proof ICC {proof_path:?}: {err}"))
        })?;
        let profile = IccProfile::parse(&bytes)?;
        Some(ColorSpace::from_icc(&bytes, profile.components())?)
    } else {
        None
    };

    if let TargetFormat::Standard(fmt) = target
        && !is_direct_raster_format(fmt)
    {
        validate_non_raster_flags(
            fmt,
            tint.is_some(),
            invert,
            gamma.is_some(),
            parsed.value('e').is_some(),
            parsed.value('c').is_some(),
            explicit_band.is_some(),
            save_alpha,
        )?;
    }

    let has_photo_post_opts = matches!(target, TargetFormat::Standard(fmt) if is_direct_raster_format(fmt))
        && has_direct_only_raster_opts(&extra_writer_opts);

    let started_total = Instant::now();
    let mut page_reports: Vec<Value> = Vec::with_capacity(selected_pages.len());
    let use_streaming_raster_writer = matches!(
        target,
        TargetFormat::Standard(fmt)
            if is_direct_raster_format(fmt)
                && (band_height.is_some()
                    || !extra_writer_opts.is_empty()
                    || colorspace.mono
                    || matches!(fmt, OutputFormat::Pbm | OutputFormat::Pgm | OutputFormat::Pkm))
                && !has_photo_post_opts
                && (!spot_rendering || can_stream_spots(fmt, &colorspace))
    ) && !no_display_list
        && gamma.is_none()
        && !invert
        && tint.is_none()
        && proof_space.is_none()
        && !(fit_exact && fit_width.is_some() && fit_height.is_some())
        && !show_md5
        && !show_memory
        && !show_features
        && overprint_mode != OverprintMode::Ignore
        && parsed.value('c').is_none_or(is_writer_supported_cs);

    match target {
        TargetFormat::Ocr(ocr_fmt) => {
            let mut ocr_opts = if !extra_writer_opts.is_empty() {
                let (opts, opt_warnings) = OcrOptions::parse(&extra_writer_opts)?;
                for w in opt_warnings {
                    record_draw_warning(io, &mut warnings, quiet, w)?;
                }
                opts
            } else {
                OcrOptions::default()
            };
            if let Some(ocr_lang) = parsed.value('t').or_else(|| parsed.value('l')) {
                ocr_opts.language = LanguageSpec::parse(ocr_lang)?;
            }
            if parsed.value('r').is_some() || extra_writer_opts.is_empty() {
                ocr_opts.dpi = dpi_x;
            }
            ocr_opts.limits = doc.limits();
            ocr_opts.cancel = doc.cancel_token().clone();
            if let Some(skew) = parsed.value('k') {
                ocr_opts.deskew = match skew.to_ascii_lowercase().as_str() {
                    "0" | "off" | "none" | "false" => DeskewMode::Off,
                    _ => DeskewMode::Auto,
                };
            }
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

            let ocr_pages = run_with_threads(threads, || {
                selected_pages
                    .par_iter()
                    .map(|&page_idx| {
                        let list = load_page_list(&doc, custom_pdf.as_ref(), page_idx, load_cfg)?;
                        ocr_display_list(
                            page_idx,
                            list,
                            engine.as_ref(),
                            &ocr_opts,
                            custom_font.as_ref(),
                        )
                        .map_err(CliError::from)
                    })
                    .collect::<CliResult<Vec<_>>>()
            })?;

            let mut ocr_warnings = ocr_opts.diagnostics.take();
            for page in &ocr_pages {
                if let Some(ref res) = page.result {
                    ocr_warnings.extend(res.warnings.iter().cloned());
                }
                page_reports.push(json!({
                    "page": page.page_index + 1,
                    "ocr_applied": page.result.is_some(),
                    "confidence": page.result.as_ref().map_or(0.0_f32, OcrResult::mean_confidence),
                    "text_length": page.result.as_ref().map_or(0_usize, |r| r.plain_text().len()),
                }));
            }
            for w in &ocr_warnings {
                record_draw_warning(io, &mut warnings, quiet, w.clone())?;
            }
            for w in doc.take_warnings() {
                record_draw_warning(io, &mut warnings, quiet, w)?;
            }
            let doc_result = OcrDocumentResult {
                pages: ocr_pages,
                warnings: ocr_warnings,
            };
            let mut write_opts = OcrWriteOptions::default();
            write_opts.layer_font = custom_font;
            let buf = write_ocr_output(&doc_result, ocr_fmt, Vec::new(), &write_opts)?;
            write_final_bytes(io, output_path, &buf, json_mode)?;
        }
        TargetFormat::Standard(fmt)
            if is_direct_raster_format(fmt) && !use_streaming_raster_writer =>
        {
            let (direct_opts, direct_warnings) =
                DirectRasterExtraOpts::parse(&extra_writer_opts, fmt, colorspace.mono)?;
            for warning in direct_warnings {
                record_draw_warning(io, &mut warnings, quiet, warning)?;
            }
            let effective_cs = if let Some(ref override_cs) = direct_opts.colorspace {
                override_cs.clone()
            } else if parsed.value('c').is_none() {
                match fmt {
                    OutputFormat::Pgm => ParsedColorSpace {
                        space: ColorSpace::device_gray(),
                        alpha: AlphaChannel::None,
                        mono: false,
                    },
                    OutputFormat::Pbm => ParsedColorSpace {
                        space: ColorSpace::device_gray(),
                        alpha: AlphaChannel::None,
                        mono: true,
                    },
                    OutputFormat::Pkm => ParsedColorSpace {
                        space: ColorSpace::device_cmyk(),
                        alpha: AlphaChannel::None,
                        mono: false,
                    },
                    _ => colorspace.clone(),
                }
            } else {
                colorspace.clone()
            };
            let eff_dpi_x = direct_opts.dpi_x.unwrap_or(dpi_x);
            let eff_dpi_y = direct_opts.dpi_y.unwrap_or(dpi_y);
            let eff_rotation = direct_opts.rotation.unwrap_or(rotation);
            let eff_width = direct_opts.width.or(fit_width);
            let eff_height = direct_opts.height.or(fit_height);
            let eff_band = direct_opts.band_height.or(band_height);
            let eff_spots = spot_rendering || direct_opts.spots;
            let eff_alpha = if direct_opts.alpha == Some(true) && !effective_cs.mono {
                AlphaChannel::Premultiplied
            } else {
                effective_cs.alpha
            };

            let pattern = output_path
                .filter(|p| *p != "-" && !is_null_output(p))
                .map(|p| (p, PagePattern::new(p)));
            let discard_output = output_path.is_some_and(is_null_output)
                || (output_path.is_none() && (show_md5 || show_timing || json_mode));

            let total_selected = selected_pages.len();
            let mut indexed_pages: Vec<(usize, usize)> = Vec::with_capacity(total_selected);
            indexed_pages.extend(selected_pages.iter().copied().enumerate());
            let worker_count = effective_worker_threads(threads);
            let pdf_direct = custom_pdf.as_ref().or_else(|| doc.as_pdf());
            let page_weights: Vec<usize> = indexed_pages
                .iter()
                .map(|&(_, page_idx)| {
                    pdf_direct.map_or(0, |pdf| estimate_pdf_page_weight(pdf, page_idx))
                })
                .collect();
            let allow_band_split = eff_band.is_none() && !no_display_list && worker_count > 1;
            let use_parallel = !parallel_interpret
                && worker_count > 1
                && (indexed_pages.len() > 1
                    || (allow_band_split
                        && page_weights
                            .first()
                            .is_some_and(|&w| w >= BAND_SPLIT_MIN_WEIGHT)));
            let force_whole = low_memory || threads == Some(1) || use_parallel;

            let mut base_render_opts = RenderOptions::default();
            base_render_opts.space = effective_cs.space.clone();
            base_render_opts.proof_space = proof_space.clone();
            base_render_opts.overprint = overprint_mode;
            base_render_opts.alpha = eff_alpha;
            base_render_opts.depth = direct_opts.depth;
            base_render_opts.dithering = direct_opts.dithering;
            base_render_opts.background = if eff_alpha == AlphaChannel::Premultiplied {
                Background::Transparent
            } else {
                Background::Paper
            };
            base_render_opts.anti_aliasing = direct_opts.aa_graphics.unwrap_or(aa_graphics);
            base_render_opts.text_anti_aliasing = direct_opts.aa_text.unwrap_or(aa_text);
            if force_whole {
                base_render_opts.splitting = Splitting::Whole;
            }
            base_render_opts.resolution = (eff_dpi_x, eff_dpi_y);
            base_render_opts.limits = doc.limits();
            base_render_opts.cancel = doc.cancel_token().clone();
            let render_diagnostics = base_render_opts.diagnostics.clone();

            let base_renderer = Renderer::new(base_render_opts.clone());

            let get_renderer = |transform: Matrix,
                                separations: Option<Separations>,
                                spot_names: Vec<String>,
                                local_cache: &mut HashMap<RendererCacheKey, Renderer>|
             -> Renderer {
                let cache_key = (
                    [
                        transform.a,
                        transform.b,
                        transform.c,
                        transform.d,
                        transform.e,
                        transform.f,
                    ]
                    .map(f32::to_bits),
                    spot_names,
                );
                if let Some(existing) = local_cache.get(&cache_key) {
                    existing.clone()
                } else {
                    if local_cache.len() >= 16 {
                        local_cache.clear();
                    }
                    let mut render_opts = base_render_opts.clone();
                    render_opts.transform = transform;
                    if let Some(seps) = separations {
                        render_opts.separations = seps;
                    }
                    let created = base_renderer.with_options_sharing_cache(render_opts);
                    local_cache.insert(cache_key, created.clone());
                    created
                }
            };

            let finalize_pixmap = |(seq, page_idx): (usize, usize),
                                   mut pixmap: Pixmap,
                                   renderer: &Renderer,
                                   t0: Instant,
                                   reuse_pixmap: &mut Option<Pixmap>|
             -> CliResult<(usize, PageRenderOutcome)> {
                if eff_spots
                    && !pixmap.format().spots.is_empty()
                    && !can_stream_spots(fmt, &effective_cs)
                {
                    pixmap = pixmap.flatten_spots(&renderer.options().separations)?;
                }
                if direct_opts.deskew {
                    pixmap = deskew(&pixmap)?;
                }
                if direct_opts.autowarp
                    && let Some(warped) = autowarp(&pixmap)?
                {
                    pixmap = warped;
                }
                if let Some(g) = gamma {
                    pixmap.gamma(g);
                }
                if invert {
                    pixmap.invert();
                }
                if let Some((black, white)) = tint {
                    pixmap.tint(black, white)?;
                }

                let is_color = !matches!(
                    pixmap.color_space().kind(),
                    ColorSpaceKind::Gray | ColorSpaceKind::CalGray
                );
                let is_blank = is_pixmap_blank(&pixmap);
                let width = pixmap.width();
                let height = pixmap.height();
                let channels = pixmap.channels();
                let bytes_len = (width as usize)
                    .saturating_mul(height as usize)
                    .saturating_mul(channels)
                    .saturating_mul(pixmap.format().depth.bytes());
                let digest = if show_md5 || json_mode {
                    Some(hex_lower(&pixmap_md5(&pixmap)))
                } else {
                    None
                };

                let mut written_path: Option<String> = None;
                let mut stdout_bytes: Vec<u8> = Vec::new();
                if discard_output {
                    *reuse_pixmap = Some(pixmap);
                } else if let Some((raw_out, ref pat)) = pattern {
                    let dest = resolve_draw_page_path(pat, raw_out, seq, page_idx, total_selected);
                    if let Some(parent) = dest.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        fs::create_dir_all(parent)?;
                    }
                    let mut file_out = BufWriter::new(FsFile::create(&dest)?);
                    if let Some(reusable) = write_pixmap_format(
                        pixmap,
                        fmt,
                        effective_cs.mono,
                        &direct_opts,
                        eff_dpi_x,
                        &mut file_out,
                    )? {
                        *reuse_pixmap = Some(reusable);
                    }
                    file_out.flush()?;
                    written_path = Some(dest.display().to_string());
                } else if output_path == Some("-") || output_path.is_none() {
                    let reserve_hint = if matches!(
                        fmt,
                        OutputFormat::Pnm
                            | OutputFormat::Pgm
                            | OutputFormat::Ppm
                            | OutputFormat::Pam
                    ) {
                        bytes_len.saturating_add(64)
                    } else {
                        (bytes_len / 4).max(4_096)
                    };
                    stdout_bytes.reserve(reserve_hint);
                    if let Some(reusable) = write_pixmap_format(
                        pixmap,
                        fmt,
                        effective_cs.mono,
                        &direct_opts,
                        eff_dpi_x,
                        &mut stdout_bytes,
                    )? {
                        *reuse_pixmap = Some(reusable);
                    }
                } else {
                    *reuse_pixmap = Some(pixmap);
                }

                let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                Ok((
                    page_idx,
                    PageRenderOutcome {
                        width,
                        height,
                        channels,
                        bytes_len,
                        is_color,
                        is_blank,
                        md5: digest,
                        elapsed_ms,
                        written_path,
                        stdout_bytes,
                    },
                ))
            };

            let build_list_renderer = |list: &DisplayList,
                                       local_cache: &mut HashMap<RendererCacheKey, Renderer>|
             -> Renderer {
                let transform = compute_transform(
                    list.bounds(),
                    eff_dpi_x,
                    eff_dpi_y,
                    eff_rotation,
                    eff_width,
                    eff_height,
                    fit_exact,
                )
                .unwrap_or_else(|| {
                    let s = eff_dpi_x / 72.0;
                    Matrix::scale(s, s)
                });

                let (separations, spot_names) = if eff_spots {
                    let seps = collect_spot_separations(list);
                    let names: Vec<String> = seps.spots().map(|s| s.name().to_owned()).collect();
                    (Some(seps), names)
                } else {
                    (None, Vec::new())
                };

                get_renderer(transform, separations, spot_names, local_cache)
            };

            let render_with_list = |(seq, page_idx): (usize, usize),
                                    list: Arc<DisplayList>,
                                    t0: Instant,
                                    bufs: &mut WorkerBufs|
             -> CliResult<(usize, PageRenderOutcome)> {
                let renderer = build_list_renderer(&list, &mut bufs.renderers);

                // Stream bands directly into band encoders when -B is requested without MD5 or
                // full-page photo/spot post-processing.
                if let Some(bh) = eff_band
                    && !show_md5
                    && !json_mode
                    && !direct_opts.autowarp
                    && !direct_opts.deskew
                    && !eff_spots
                    && !effective_cs.mono
                    && !matches!(fmt, OutputFormat::Pbm | OutputFormat::Pkm)
                    && let Some(band_fmt) = band_format_for(fmt, effective_cs.mono)
                {
                    let mut written_path: Option<String> = None;
                    let mut stdout_bytes: Vec<u8> = Vec::new();
                    let (width, height, channels, bytes_len, is_color) = if discard_output {
                        stream_bands_to_writer(
                            &renderer,
                            &list,
                            bh,
                            band_fmt,
                            gamma,
                            invert,
                            tint,
                            std::io::sink(),
                        )?
                    } else if let Some((raw_out, ref pat)) = pattern {
                        let dest =
                            resolve_draw_page_path(pat, raw_out, seq, page_idx, total_selected);
                        if let Some(parent) = dest.parent()
                            && !parent.as_os_str().is_empty()
                        {
                            fs::create_dir_all(parent)?;
                        }
                        let file_out = BufWriter::new(FsFile::create(&dest)?);
                        let meta = stream_bands_to_writer(
                            &renderer, &list, bh, band_fmt, gamma, invert, tint, file_out,
                        )?;
                        written_path = Some(dest.display().to_string());
                        meta
                    } else {
                        stream_bands_to_writer(
                            &renderer,
                            &list,
                            bh,
                            band_fmt,
                            gamma,
                            invert,
                            tint,
                            &mut stdout_bytes,
                        )?
                    };
                    let list_empty = list.is_empty();
                    drop(list);

                    return Ok((
                        page_idx,
                        PageRenderOutcome {
                            width,
                            height,
                            channels,
                            bytes_len,
                            is_color,
                            is_blank: list_empty,
                            md5: None,
                            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
                            written_path,
                            stdout_bytes,
                        },
                    ));
                }

                let pixmap = if no_display_list {
                    render_direct_to_device(renderer.options(), &list)?
                } else if let Some(bh) = eff_band {
                    render_banded_into_pixmap(&renderer, &list, bh)?
                } else {
                    renderer.render_reusing_with_scratch(
                        &list,
                        &mut bufs.scratch,
                        &mut bufs.pixmap,
                    )?
                };
                drop(list);
                finalize_pixmap((seq, page_idx), pixmap, &renderer, t0, &mut bufs.pixmap)
            };

            let can_stream_pdf = pdf_direct.is_some()
                && page_box_name.is_none()
                && clip_rect.is_none()
                && clip_filter == ClipFilter::None
                && !disable_icc
                && eff_band.is_none()
                && !eff_spots;

            let render_fn = |(seq, page_idx): (usize, usize),
                             bufs: &mut WorkerBufs|
             -> CliResult<(usize, PageRenderOutcome)> {
                let t0 = Instant::now();
                if can_stream_pdf && let Some(pdf) = pdf_direct {
                    let file = pdf.file();
                    let page = file.page(page_idx)?;
                    let bounds = page.geometry(file).bounds();
                    let transform = compute_transform(
                        bounds,
                        eff_dpi_x,
                        eff_dpi_y,
                        eff_rotation,
                        eff_width,
                        eff_height,
                        fit_exact,
                    )
                    .unwrap_or_else(|| {
                        let s = eff_dpi_x / 72.0;
                        Matrix::scale(s, s)
                    });
                    let renderer = get_renderer(transform, None, Vec::new(), &mut bufs.renderers);
                    if no_display_list || renderer.is_single_tile(bounds) {
                        let page_opts = page_options_with_form_limit(
                            doc.cancel_token().clone(),
                            max_form_expansions,
                        );

                        let pixmap = renderer.render_into_reusing(
                            bounds,
                            &mut bufs.scratch,
                            &mut bufs.pixmap,
                            |device| {
                                pdf.interpret_into(page_idx, &page_opts, device)
                                    .map_err(|err| match err {
                                        PageError::Cancelled => DeviceError::Cancelled,
                                        PageError::LimitExceeded(what) => {
                                            DeviceError::LimitExceeded(what)
                                        }
                                        other => DeviceError::Other(Box::new(other)),
                                    })
                            },
                        )?;
                        return finalize_pixmap(
                            (seq, page_idx),
                            pixmap,
                            &renderer,
                            t0,
                            &mut bufs.pixmap,
                        );
                    }
                }
                let list = load_page_list(&doc, custom_pdf.as_ref(), page_idx, load_cfg)?;
                render_with_list((seq, page_idx), list, t0, bufs)
            };

            let mut blank_pages: Vec<usize> = Vec::new();
            let streaming_stdout = !json_mode
                && !discard_output
                && (output_path == Some("-") || output_path.is_none());
            let mut handle_outcome =
                |page_idx: usize, res: Result<PageRenderOutcome, CliError>| -> CliResult<()> {
                    let outcome = match res {
                        Ok(o) => o,
                        Err(err) if ignore_errors => {
                            record_draw_warning(
                                io,
                                &mut warnings,
                                quiet,
                                format_page_error_with_hint(page_idx, &err),
                            )?;
                            return Ok(());
                        }
                        Err(err) => return Err(err),
                    };

                    if outcome.is_blank {
                        blank_pages.push(page_idx);
                    }

                    if !outcome.stdout_bytes.is_empty() && !json_mode {
                        io.stdout.write_all(&outcome.stdout_bytes)?;
                        if streaming_stdout {
                            io.stdout.flush()?;
                        }
                    }

                    if !json_mode && !quiet {
                        if show_md5 && let Some(ref hash) = outcome.md5 {
                            writeln!(io.stderr, "page {} {hash}", page_idx + 1)?;
                        }
                        if show_timing {
                            writeln!(
                                io.stderr,
                                "page {} {:.2}ms",
                                page_idx + 1,
                                outcome.elapsed_ms
                            )?;
                        }
                        if show_memory {
                            writeln!(
                                io.stderr,
                                "page {} {}x{} ({} bytes)",
                                page_idx + 1,
                                outcome.width,
                                outcome.height,
                                outcome.bytes_len
                            )?;
                        }
                        if show_features {
                            writeln!(
                                io.stderr,
                                "page {} {}",
                                page_idx + 1,
                                if outcome.is_color { "color" } else { "gray" }
                            )?;
                        }
                        if verbose {
                            writeln!(
                                io.stderr,
                                "rendered page {} ({}x{})",
                                page_idx + 1,
                                outcome.width,
                                outcome.height
                            )?;
                        }
                    }

                    page_reports.push(json!({
                        "page": page_idx + 1,
                        "width": outcome.width,
                        "height": outcome.height,
                        "channels": outcome.channels,
                        "bytes": outcome.bytes_len,
                        "md5": outcome.md5,
                        "elapsed_ms": outcome.elapsed_ms,
                        "output": outcome.written_path,
                    }));
                    Ok(())
                };

            if use_parallel {
                let median_weight = compute_median_weight(&page_weights);
                let scheduled = if streaming_stdout {
                    indexed_pages
                        .iter()
                        .zip(page_weights.iter())
                        .map(|(&(seq, page_idx), &weight)| (seq, page_idx, weight))
                        .collect()
                } else {
                    schedule_pages_heavy_first(&indexed_pages, &page_weights)
                };
                let spawn_count = if allow_band_split {
                    worker_count
                } else {
                    worker_count.min(indexed_pages.len())
                };

                let queue = Arc::new((
                    Mutex::new(DrawQueueState {
                        pages: VecDeque::from(scheduled),
                        bands: VecDeque::new(),
                        pending_splits: 0,
                        aborted: false,
                    }),
                    Condvar::new(),
                ));

                std::thread::scope(|scope| -> CliResult<()> {
                    let (tx, rx) = channel::<IndexedRenderOutcome>();
                    let render_fn_ref = &render_fn;
                    let render_with_list_ref = &render_with_list;
                    let build_list_renderer_ref = &build_list_renderer;
                    let finalize_pixmap_ref = &finalize_pixmap;
                    let doc_ref = &doc;
                    let custom_pdf_ref = custom_pdf.as_ref();

                    for _ in 0..spawn_count {
                        let queue_ref = Arc::clone(&queue);
                        let worker_tx = tx.clone();
                        scope.spawn(move || {
                            let mut bufs = WorkerBufs::default();
                            let run_band = |task: BandTask,
                                            bufs: &mut WorkerBufs,
                                            tx_out: &Sender<IndexedRenderOutcome>| {
                                let BandTask {
                                    job,
                                    band_idx,
                                    band_rect,
                                } = task;
                                let part_res = render_band_slice(
                                    &job.renderer,
                                    &job.list,
                                    band_rect,
                                    &mut bufs.scratch,
                                );
                                let finished = {
                                    let mut accum =
                                        job.completed.lock().expect("band job lock poisoned");
                                    match part_res {
                                        Ok(pm) => {
                                            if let Some(slot) = accum.bands.get_mut(band_idx) {
                                                *slot = Some(pm);
                                            }
                                        }
                                        Err(err) => {
                                            if accum.failed.is_none() {
                                                accum.failed = Some(err);
                                            }
                                        }
                                    }
                                    accum.remaining = accum.remaining.saturating_sub(1);
                                    if accum.remaining == 0 {
                                        let bands = std::mem::take(&mut accum.bands);
                                        let failed = accum.failed.take();
                                        Some((bands, failed))
                                    } else {
                                        None
                                    }
                                };
                                if let Some((bands, failed)) = finished {
                                    let seq = job.seq;
                                    let page_idx = job.page_idx;
                                    let full_area = job.full_area;
                                    let started = job.started;
                                    let renderer = job.renderer.clone();
                                    // Drop `Arc<BandPageJob>` (and its `DisplayList`) before
                                    // assembling the full pixmap and encoding PNG/PPM output.
                                    drop(job);
                                    let outcome_res = match failed {
                                        Some(err) => Err(err),
                                        None => assemble_band_pixmaps(
                                            full_area,
                                            bands,
                                            renderer.options().limits.max_bitmap,
                                            &mut bufs.pixmap,
                                        )
                                        .and_then(|whole| {
                                            finalize_pixmap_ref(
                                                (seq, page_idx),
                                                whole,
                                                &renderer,
                                                started,
                                                &mut bufs.pixmap,
                                            )
                                            .map(|(_, out)| out)
                                        }),
                                    };
                                    let _ = tx_out.send((seq, page_idx, outcome_res));
                                }
                            };

                            loop {
                                let claimed = {
                                    let (lock, cvar) = &*queue_ref;
                                    let mut st = lock.lock().expect("draw queue lock poisoned");
                                    loop {
                                        if st.aborted {
                                            break DrawClaim::Done;
                                        }
                                        if let Some(band) = st.bands.pop_front() {
                                            break DrawClaim::Band(band);
                                        }
                                        if let Some((seq, page_idx, weight)) = st.pages.pop_front()
                                        {
                                            let remaining_pages = st.pages.len();
                                            let is_outlier = allow_band_split
                                                && is_heavy_outlier_page(weight, median_weight);
                                            let want_split = allow_band_split
                                                && (is_outlier
                                                    || (remaining_pages + 1 < spawn_count
                                                        && (weight >= BAND_SPLIT_MIN_WEIGHT
                                                            || remaining_pages == 0)));
                                            if want_split {
                                                st.pending_splits += 1;
                                            }
                                            break DrawClaim::Page {
                                                seq,
                                                page_idx,
                                                remaining_pages,
                                                is_outlier,
                                                want_split,
                                            };
                                        }
                                        if st.pending_splits > 0 {
                                            st = cvar.wait(st).expect("draw queue lock poisoned");
                                            continue;
                                        }
                                        break DrawClaim::Done;
                                    }
                                };

                                match claimed {
                                    DrawClaim::Done => break,
                                    DrawClaim::Band(task) => run_band(task, &mut bufs, &worker_tx),
                                    DrawClaim::Page {
                                        seq,
                                        page_idx,
                                        remaining_pages: _,
                                        is_outlier: _,
                                        want_split: false,
                                    } => {
                                        let res = render_fn_ref((seq, page_idx), &mut bufs)
                                            .map(|(_, out)| out);
                                        if worker_tx.send((seq, page_idx, res)).is_err() {
                                            break;
                                        }
                                    }
                                    DrawClaim::Page {
                                        seq,
                                        page_idx,
                                        remaining_pages,
                                        is_outlier,
                                        want_split: true,
                                    } => {
                                        let t0 = Instant::now();
                                        let guard = PendingSplitGuard::new(&queue_ref);
                                        let list = match load_page_list(
                                            doc_ref,
                                            custom_pdf_ref,
                                            page_idx,
                                            load_cfg,
                                        ) {
                                            Ok(l) => l,
                                            Err(err) => {
                                                drop(guard);
                                                let _ = worker_tx.send((seq, page_idx, Err(err)));
                                                continue;
                                            }
                                        };
                                        let renderer =
                                            build_list_renderer_ref(&list, &mut bufs.renderers);
                                        let full_area = renderer.area(&list);
                                        let num_bands = if !full_area.is_empty()
                                            && full_area.height() >= BAND_SPLIT_MIN_HEIGHT
                                            && list.len() >= BAND_SPLIT_MIN_EVENTS
                                        {
                                            let desired_bands = if is_outlier {
                                                spawn_count.clamp(2, MAX_BANDS_PER_PAGE)
                                            } else {
                                                spawn_count
                                                    .saturating_sub(remaining_pages)
                                                    .clamp(2, MAX_BANDS_PER_PAGE)
                                            };
                                            let max_by_height = (full_area.height()
                                                / BAND_SPLIT_MIN_STRIP_HEIGHT)
                                                as usize;
                                            desired_bands.clamp(1, max_by_height.max(1))
                                        } else {
                                            1
                                        };

                                        if num_bands > 1 {
                                            let band_rects =
                                                compute_horizontal_bands(full_area, num_bands);
                                            let actual_bands = band_rects.len();
                                            let job = Arc::new(BandPageJob {
                                                seq,
                                                page_idx,
                                                list,
                                                renderer,
                                                full_area,
                                                started: t0,
                                                completed: Mutex::new(BandJobAccum {
                                                    bands: vec![None; actual_bands],
                                                    remaining: actual_bands,
                                                    failed: None,
                                                }),
                                            });
                                            let mut extra_tasks =
                                                Vec::with_capacity(actual_bands.saturating_sub(1));
                                            for (band_idx, &band_rect) in
                                                band_rects.iter().enumerate().skip(1)
                                            {
                                                extra_tasks.push(BandTask {
                                                    job: Arc::clone(&job),
                                                    band_idx,
                                                    band_rect,
                                                });
                                            }
                                            guard.release_with_bands(extra_tasks);
                                            run_band(
                                                BandTask {
                                                    job,
                                                    band_idx: 0,
                                                    band_rect: band_rects[0],
                                                },
                                                &mut bufs,
                                                &worker_tx,
                                            );
                                        } else {
                                            drop(guard);
                                            let res = render_with_list_ref(
                                                (seq, page_idx),
                                                list,
                                                t0,
                                                &mut bufs,
                                            )
                                            .map(|(_, out)| out);
                                            if worker_tx.send((seq, page_idx, res)).is_err() {
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                        });
                    }
                    drop(tx);

                    let mut pending: PendingOutcomeMap = BTreeMap::new();
                    let mut next_seq = 0_usize;
                    let mut fatal_err: Option<CliError> = None;

                    for (seq, page_idx, res) in rx {
                        if fatal_err.is_some() {
                            continue;
                        }
                        pending.insert(seq, (page_idx, res));
                        while let Some((p_idx, p_res)) = pending.remove(&next_seq) {
                            next_seq += 1;
                            if let Err(err) = handle_outcome(p_idx, p_res) {
                                let (lock, cvar) = &*queue;
                                let mut st = lock.lock().expect("draw queue lock poisoned");
                                st.aborted = true;
                                cvar.notify_all();
                                fatal_err = Some(err);
                                break;
                            }
                        }
                    }

                    if let Some(err) = fatal_err {
                        return Err(err);
                    }
                    Ok(())
                })?;
            } else if parallel_interpret && indexed_pages.len() > 1 {
                std::thread::scope(|scope| -> CliResult<()> {
                    let (tx, rx) = sync_channel::<((usize, usize), CliResult<Arc<DisplayList>>)>(1);
                    let doc_ref = &doc;
                    let custom_pdf_ref = custom_pdf.as_ref();
                    let idx_slice = indexed_pages.as_slice();
                    scope.spawn(move || {
                        for &(seq, idx) in idx_slice {
                            let res = load_page_list(doc_ref, custom_pdf_ref, idx, load_cfg);
                            if tx.send(((seq, idx), res)).is_err() {
                                break;
                            }
                        }
                    });
                    let mut bufs = WorkerBufs::default();
                    for ((seq, idx), list_res) in rx {
                        let t0 = Instant::now();
                        let res = list_res
                            .and_then(|list| render_with_list((seq, idx), list, t0, &mut bufs))
                            .map(|(_, out)| out);
                        handle_outcome(idx, res)?;
                    }
                    Ok(())
                })?;
            } else {
                let mut bufs = WorkerBufs::default();
                for &(seq, idx) in &indexed_pages {
                    let res = render_fn((seq, idx), &mut bufs).map(|(_, out)| out);
                    handle_outcome(idx, res)?;
                }
            }
            for w in render_diagnostics.take() {
                record_draw_warning(io, &mut warnings, quiet, w)?;
            }
            for w in doc.take_warnings() {
                record_draw_warning(io, &mut warnings, quiet, w)?;
            }
            if doc_repaired || is_avif_input || !warnings.is_empty() {
                for page_idx in blank_pages {
                    record_draw_warning(
                        io,
                        &mut warnings,
                        quiet,
                        format!(
                            "page {} rendered blank (unsupported decoder or damaged/empty page content)",
                            page_idx + 1
                        ),
                    )?;
                }
            }
        }
        TargetFormat::Standard(fmt) => {
            // Streaming DocumentWriter path: banded/-O raster formats plus PDF, SVG, EPS, PCL,
            // PCLm, PWG, URF, PS, CBZ, Text, HTML, XHTML, StextXml, StextJson, Markdown, CSV,
            // Trace, DOCX, ODT, XLSX, ODS, PPTX, EPUB.
            let mut opt_parts: Vec<String> = Vec::new();
            if is_printer_or_cbz_format(fmt) || is_direct_raster_format(fmt) {
                if parsed.value('r').is_some() {
                    opt_parts.push(format!("x-resolution={dpi_x},y-resolution={dpi_y}"));
                }
                if let Some(bh) = band_height {
                    opt_parts.push(format!("band-height={bh}"));
                }
                if let Some(w) = fit_width {
                    opt_parts.push(format!("width={w}"));
                }
                if let Some(h) = fit_height {
                    opt_parts.push(format!("height={h}"));
                }
                if let Some(cs) = parsed.value('c') {
                    opt_parts.push(format!("colorspace={}", normalize_writer_cs(cs)));
                }
                if is_direct_raster_format(fmt) && colorspace.alpha == AlphaChannel::Premultiplied {
                    opt_parts.push("alpha=yes".to_owned());
                }
                if spot_rendering && can_stream_spots(fmt, &colorspace) {
                    opt_parts.push("spots=yes".to_owned());
                }
                if parsed.value('A').is_some() {
                    let g_tok = aa_writer_token(aa_graphics);
                    let t_tok = aa_writer_token(aa_text);
                    opt_parts.push(format!("graphics={g_tok}"));
                    if t_tok != g_tok {
                        opt_parts.push(format!("text={t_tok}"));
                    }
                }
                if rotation != 0.0 {
                    opt_parts.push(format!("rotate={rotation}"));
                }
            } else if fmt == OutputFormat::Svg && parsed.value('r').is_some() {
                opt_parts.push(format!("resolution={dpi_x}"));
            }
            let has_extra_writer_opts = !extra_writer_opts.is_empty();
            if has_extra_writer_opts {
                opt_parts.push(extra_writer_opts);
            }
            if let Some((order_tok, _)) = reading_order {
                opt_parts.push(format!("reading-order={order_tok}"));
            }
            if keep_hyphens {
                opt_parts.push("dehyphenate=no".to_owned());
            }
            let merged_opts = opt_parts.join(",");
            let mut writer_opts = if merged_opts.is_empty() {
                WriterOptions::default()
            } else {
                WriterOptions::from(Options::parse(&merged_opts)?)
            };
            writer_opts.limits = doc.limits();
            writer_opts.cancel = doc.cancel_token().clone();
            let writer_diagnostics = writer_opts.diagnostics.clone();

            let apply_vector_page_transform =
                matches!(
                    fmt,
                    OutputFormat::Svg
                        | OutputFormat::Eps
                        | OutputFormat::Pdf
                        | OutputFormat::Docx
                        | OutputFormat::Odt
                        | OutputFormat::Xlsx
                        | OutputFormat::Ods
                        | OutputFormat::Pptx
                        | OutputFormat::Epub
                ) && (fit_width.is_some() || fit_height.is_some() || rotation != 0.0);

            let discard_raster = is_direct_raster_format(fmt)
                && output_path.is_none()
                && (show_timing || show_memory || show_features || json_mode);
            let file_pattern = output_path
                .filter(|p| {
                    (is_direct_raster_format(fmt)
                        || matches!(fmt, OutputFormat::Svg | OutputFormat::Eps))
                        && *p != "-"
                        && !is_null_output(p)
                })
                .map(|p| (p, PagePattern::new(p)));
            let per_page_pattern = file_pattern
                .as_ref()
                .filter(|(raw, pat)| path_has_page_pattern(pat, raw))
                .cloned();
            let total_selected = selected_pages.len();

            let stext_page_opts = page_options_for_stext_format(
                fmt,
                &merged_opts,
                doc.cancel_token().clone(),
                max_form_expansions,
            );
            let stream_load_cfg = PageLoadConfig {
                skip_system_fonts: stext_page_opts.skip_system_fonts,
                skip_images_and_clips: stext_page_opts.skip_images_and_clips,
                ..load_cfg
            };

            if !has_extra_writer_opts
                && per_page_pattern.is_none()
                && let Some((stext_fmt, stext_opts)) =
                    direct_text_format_config(fmt, reading_order, keep_hyphens, doc.limits())
            {
                let mut staged_text_output: Option<AtomicOutputPath> = None;
                let sink = match output_path {
                    Some(p) if is_null_output(p) => TextOutputSink::Discard,
                    Some("-") | None => TextOutputSink::Memory(Vec::new()),
                    Some(path) => {
                        let staging = AtomicOutputPath::new(path)?;
                        let file = FsFile::create(staging.temp_path())?;
                        staged_text_output = Some(staging);
                        TextOutputSink::File(BufWriter::with_capacity(64 * 1024, file))
                    }
                };
                let output_opts = StextOutputOptions {
                    images: ImageOutput::default(),
                    image_limit: doc.limits().max_bitmap,
                    scale: 1.0,
                    tuning: stext_opts.tuning,
                };
                let mut text_writer = TextWriter::new(sink, stext_fmt, output_opts)?;
                let pdf_direct = custom_pdf.as_ref().or_else(|| doc.as_pdf());
                let can_stream_text_pdf = pdf_direct.is_some()
                    && page_box_name.is_none()
                    && clip_rect.is_none()
                    && clip_filter == ClipFilter::None
                    && !disable_icc;
                let cancel = doc.cancel_token();

                let extract_one = |page_idx: usize| -> CliResult<(TextPage, usize)> {
                    if can_stream_text_pdf && let Some(pdf) = pdf_direct {
                        extract_pdf_text_page_direct(
                            pdf,
                            page_idx,
                            &stext_page_opts,
                            &stext_opts,
                            cancel,
                        )
                    } else {
                        let list =
                            load_page_list(&doc, custom_pdf.as_ref(), page_idx, stream_load_cfg)?;
                        let events = list.len();
                        let tp = TextPage::from_display_list(&list, &stext_opts, cancel)?;
                        drop(list);
                        Ok((tp, events))
                    }
                };

                let mut written_seq = 0_usize;
                let mut empty_pages: Vec<usize> = Vec::new();
                let mut consume_text_page = |page_idx: usize,
                                             res: CliResult<(TextPage, usize)>,
                                             elapsed_ms: f64|
                 -> CliResult<()> {
                    let (text_page, events) = match res {
                        Ok(pair) => pair,
                        Err(err) if ignore_errors => {
                            record_draw_warning(
                                io,
                                &mut warnings,
                                quiet,
                                format_page_error_with_hint(page_idx, &err),
                            )?;
                            return Ok(());
                        }
                        Err(err) => return Err(err),
                    };
                    if events == 0 {
                        empty_pages.push(page_idx);
                    }
                    for w in text_page.warnings() {
                        record_draw_warning(io, &mut warnings, quiet, w.clone())?;
                    }
                    written_seq += 1;
                    text_writer.write_page(&text_page, written_seq)?;
                    drop(text_page);

                    if !json_mode && !quiet {
                        if show_timing {
                            writeln!(io.stderr, "page {} {:.2}ms", page_idx + 1, elapsed_ms)?;
                        }
                        if show_memory {
                            writeln!(io.stderr, "page {} {events} events", page_idx + 1)?;
                        }
                        if show_features {
                            writeln!(io.stderr, "page {} vector", page_idx + 1)?;
                        }
                        if verbose {
                            writeln!(io.stderr, "rendered page {}", page_idx + 1)?;
                        }
                    }
                    page_reports.push(json!({
                        "page": page_idx + 1,
                        "events": events,
                        "elapsed_ms": elapsed_ms,
                        "output": Option::<String>::None,
                    }));
                    Ok(())
                };

                let text_workers = effective_worker_threads(threads);
                if text_workers > 1 && selected_pages.len() > 1 && !parallel_interpret {
                    let spawn_count = text_workers.min(selected_pages.len());
                    let next_idx = AtomicUsize::new(0);
                    let aborted = AtomicBool::new(false);
                    std::thread::scope(|scope| -> CliResult<()> {
                        let (tx, rx) =
                            sync_channel::<DirectTextOutcome>(spawn_count.saturating_mul(2).max(2));
                        let pages_slice = selected_pages.as_slice();
                        let next_ref = &next_idx;
                        let abort_ref = &aborted;
                        let extract_ref = &extract_one;
                        for _ in 0..spawn_count {
                            let worker_tx = tx.clone();
                            scope.spawn(move || {
                                loop {
                                    if abort_ref.load(Ordering::Relaxed) {
                                        break;
                                    }
                                    let seq = next_ref.fetch_add(1, Ordering::Relaxed);
                                    if seq >= pages_slice.len() {
                                        break;
                                    }
                                    let page_idx = pages_slice[seq];
                                    let t0 = Instant::now();
                                    let res = extract_ref(page_idx);
                                    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                                    if worker_tx
                                        .send(DirectTextOutcome {
                                            seq,
                                            page_idx,
                                            res,
                                            elapsed_ms,
                                        })
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            });
                        }
                        drop(tx);

                        let mut pending: BTreeMap<usize, DirectTextOutcome> = BTreeMap::new();
                        let mut next_seq = 0_usize;
                        let mut fatal_err: Option<CliError> = None;
                        for outcome in rx {
                            if fatal_err.is_some() {
                                continue;
                            }
                            pending.insert(outcome.seq, outcome);
                            while let Some(item) = pending.remove(&next_seq) {
                                next_seq += 1;
                                if let Err(err) =
                                    consume_text_page(item.page_idx, item.res, item.elapsed_ms)
                                {
                                    aborted.store(true, Ordering::Relaxed);
                                    fatal_err = Some(err);
                                    break;
                                }
                            }
                        }
                        if let Some(err) = fatal_err {
                            return Err(err);
                        }
                        Ok(())
                    })?;
                } else {
                    for &page_idx in &selected_pages {
                        let t0 = Instant::now();
                        let res = extract_one(page_idx);
                        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        consume_text_page(page_idx, res, elapsed_ms)?;
                    }
                }

                let finished_sink = text_writer.finish()?;
                for warning in doc.take_warnings() {
                    record_draw_warning(io, &mut warnings, quiet, warning)?;
                }
                if doc_repaired || is_avif_input || !warnings.is_empty() {
                    for page_idx in empty_pages {
                        record_draw_warning(
                            io,
                            &mut warnings,
                            quiet,
                            format!(
                                "page {} is blank/empty (unsupported decoder or damaged/empty page content)",
                                page_idx + 1
                            ),
                        )?;
                    }
                }
                match finished_sink {
                    TextOutputSink::File(mut file) => {
                        file.flush()?;
                        drop(file);
                        if let Some(staging) = staged_text_output {
                            staging.commit()?;
                        }
                    }
                    TextOutputSink::Memory(data) if !json_mode => {
                        io.stdout.write_all(&data)?;
                        io.stdout.flush()?;
                    }
                    TextOutputSink::Memory(_) | TextOutputSink::Discard => {}
                }
            } else {
                enum CollectedBuf {
                    Facade(rupdf::SharedBuffer),
                    Output(rupdf_output::SharedBuffer),
                }

                // Declare staging guard before `shared_writer` so any early error drops the writer
                // and closes its file handle before `AtomicOutputPath::drop` unlinks the temp file.
                let mut staged_output: Option<AtomicOutputPath> = None;
                let (mut shared_writer, mem_buf) = if per_page_pattern.is_some() {
                    (None, None)
                } else if fmt == OutputFormat::Pdf {
                    let (sink, buf) = match output_path {
                        Some(p) if is_null_output(p) => {
                            (rupdf::Sink::stream(std::io::sink()), None)
                        }
                        Some("-") | None => {
                            let (s, b) = rupdf::Sink::memory();
                            (s, Some(CollectedBuf::Facade(b)))
                        }
                        Some(path) => {
                            let staging = AtomicOutputPath::new(path)?;
                            let sink = rupdf::Sink::path(staging.temp_path().to_path_buf());
                            staged_output = Some(staging);
                            (sink, None)
                        }
                    };
                    (
                        Some(rupdf::create_writer(fmt, writer_opts.clone(), sink)?),
                        buf,
                    )
                } else {
                    let (sink, buf) = match output_path {
                        Some(p) if is_null_output(p) => (Sink::discard(), None),
                        None if discard_raster => (Sink::discard(), None),
                        Some("-") | None => {
                            let (s, b) = Sink::memory();
                            (s, Some(CollectedBuf::Output(b)))
                        }
                        Some(path) if is_single_file_output_format(fmt) => {
                            let staging = AtomicOutputPath::new(path)?;
                            let sink = Sink::path(staging.temp_path().to_path_buf());
                            staged_output = Some(staging);
                            (sink, None)
                        }
                        Some(path) => (Sink::path(PathBuf::from(path)), None),
                    };
                    (Some(create_writer(fmt, writer_opts.clone(), sink)?), buf)
                };
                let mut written_seq = 0_usize;
                let mut empty_pages: Vec<usize> = Vec::new();
                let mut consume_stream_page = |page_idx: usize,
                                               list_res: CliResult<Arc<DisplayList>>,
                                               t0: Instant|
                 -> CliResult<()> {
                    let raw_list = match list_res {
                        Ok(list) => list,
                        Err(err) if ignore_errors => {
                            record_draw_warning(
                                io,
                                &mut warnings,
                                quiet,
                                format_page_error_with_hint(page_idx, &err),
                            )?;
                            return Ok(());
                        }
                        Err(err) => return Err(err),
                    };
                    if raw_list.is_empty() {
                        empty_pages.push(page_idx);
                    }
                    let mut extras = PageExtras::default();
                    if format_uses_links(fmt) {
                        extras.links = doc
                            .page(page_idx)
                            .and_then(|p| p.links())
                            .unwrap_or_default();
                    }
                    let list = if apply_vector_page_transform {
                        transform_vector_page(
                            &raw_list,
                            &mut extras.links,
                            fit_width,
                            fit_height,
                            fit_exact,
                            rotation,
                        )
                    } else {
                        raw_list
                    };
                    let written_path = if let Some((raw_out, ref pat)) = per_page_pattern {
                        let dest = resolve_draw_page_path(
                            pat,
                            raw_out,
                            written_seq,
                            page_idx,
                            total_selected,
                        );
                        if let Some(parent) = dest.parent()
                            && !parent.as_os_str().is_empty()
                        {
                            fs::create_dir_all(parent)?;
                        }
                        let mut single_writer =
                            create_writer(fmt, writer_opts.clone(), Sink::path(dest.clone()))?;
                        if let Err(err) = single_writer.add_page_with(&list, &extras) {
                            if ignore_errors {
                                record_draw_warning(
                                    io,
                                    &mut warnings,
                                    quiet,
                                    format!("page {}: {err}", page_idx + 1),
                                )?;
                                return Ok(());
                            }
                            return Err(err.into());
                        }
                        single_writer.finish()?;
                        written_seq += 1;
                        Some(dest.display().to_string())
                    } else {
                        let Some(writer) = shared_writer.as_mut() else {
                            return Err(CliError::runtime("missing output document writer"));
                        };
                        if let Err(err) = writer.add_page_with(&list, &extras) {
                            if ignore_errors {
                                record_draw_warning(
                                    io,
                                    &mut warnings,
                                    quiet,
                                    format!("page {}: {err}", page_idx + 1),
                                )?;
                                return Ok(());
                            }
                            return Err(err.into());
                        }
                        written_seq += 1;
                        file_pattern.as_ref().map(|(raw_out, pat)| {
                            resolve_draw_page_path(
                                pat,
                                raw_out,
                                written_seq - 1,
                                page_idx,
                                total_selected,
                            )
                            .display()
                            .to_string()
                        })
                    };
                    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    if !json_mode && !quiet {
                        if show_timing {
                            writeln!(io.stderr, "page {} {:.2}ms", page_idx + 1, elapsed_ms)?;
                        }
                        if show_memory {
                            writeln!(io.stderr, "page {} {} events", page_idx + 1, list.len())?;
                        }
                        if show_features {
                            writeln!(
                                io.stderr,
                                "page {} {}",
                                page_idx + 1,
                                if is_direct_raster_format(fmt) {
                                    if matches!(
                                        colorspace.space.kind(),
                                        ColorSpaceKind::Gray | ColorSpaceKind::CalGray
                                    ) {
                                        "gray"
                                    } else {
                                        "color"
                                    }
                                } else {
                                    "vector"
                                }
                            )?;
                        }
                        if verbose {
                            writeln!(io.stderr, "rendered page {}", page_idx + 1)?;
                        }
                    }
                    page_reports.push(json!({
                        "page": page_idx + 1,
                        "events": list.len(),
                        "elapsed_ms": elapsed_ms,
                        "output": written_path,
                    }));
                    Ok(())
                };

                if parallel_interpret && selected_pages.len() > 1 {
                    std::thread::scope(|scope| -> CliResult<()> {
                        let (tx, rx) = sync_channel::<(usize, CliResult<Arc<DisplayList>>)>(1);
                        let doc_ref = &doc;
                        let custom_pdf_ref = custom_pdf.as_ref();
                        let pages_slice = selected_pages.as_slice();
                        scope.spawn(move || {
                            for &page_idx in pages_slice {
                                let res = load_page_list(
                                    doc_ref,
                                    custom_pdf_ref,
                                    page_idx,
                                    stream_load_cfg,
                                );
                                if tx.send((page_idx, res)).is_err() {
                                    break;
                                }
                            }
                        });
                        for (page_idx, list_res) in rx {
                            consume_stream_page(page_idx, list_res, Instant::now())?;
                        }
                        Ok(())
                    })?;
                } else {
                    for &page_idx in &selected_pages {
                        let t0 = Instant::now();
                        let res =
                            load_page_list(&doc, custom_pdf.as_ref(), page_idx, stream_load_cfg);
                        consume_stream_page(page_idx, res, t0)?;
                    }
                }
                if let Some(writer) = shared_writer {
                    writer.finish()?;
                }
                if let Some(staging) = staged_output {
                    staging.commit()?;
                }
                for warning in writer_diagnostics.take() {
                    record_draw_warning(io, &mut warnings, quiet, warning)?;
                }
                for warning in doc.take_warnings() {
                    record_draw_warning(io, &mut warnings, quiet, warning)?;
                }
                if doc_repaired || is_avif_input || !warnings.is_empty() {
                    for page_idx in empty_pages {
                        record_draw_warning(
                            io,
                            &mut warnings,
                            quiet,
                            format!(
                                "page {} is blank/empty (unsupported decoder or damaged/empty page content)",
                                page_idx + 1
                            ),
                        )?;
                    }
                }

                if let Some(buf) = mem_buf {
                    let data = match buf {
                        CollectedBuf::Facade(b) => b.take(),
                        CollectedBuf::Output(b) => b.take(),
                    };
                    if !json_mode {
                        io.stdout.write_all(&data)?;
                        io.stdout.flush()?;
                    }
                }
            }
        }
    }

    if json_mode {
        io.write_json(&json!({
            "command": "draw",
            "input": input_path,
            "format": target.name(),
            "output": output_path,
            "total_pages": page_count,
            "rendered_pages": page_reports.len(),
            "elapsed_ms": started_total.elapsed().as_secs_f64() * 1000.0,
            "warnings": warnings,
            "pages": page_reports,
        }))?;
    } else if show_timing && !quiet {
        writeln!(
            io.stderr,
            "total {:.2}ms",
            started_total.elapsed().as_secs_f64() * 1000.0
        )?;
    }

    Ok(())
}

/// Minimum rendered pixel height before splitting a tail page into parallel horizontal bands.
const BAND_SPLIT_MIN_HEIGHT: u32 = 256;

/// Minimum height of each parallel band strip in pixels so scheduling overhead stays negligible.
const BAND_SPLIT_MIN_STRIP_HEIGHT: u32 = 64;

/// Minimum display-list event count before splitting a tail page across idle worker threads.
const BAND_SPLIT_MIN_EVENTS: usize = 64;

/// Minimum estimated `PDF` page content byte weight to treat a page as heavy for band splitting.
const BAND_SPLIT_MIN_WEIGHT: usize = 4_096;

/// Minimum estimated `PDF` page byte weight before an outlier page splits immediately into
/// horizontal bands even when other pages remain in the queue.
const BAND_SPLIT_OUTLIER_MIN_WEIGHT: usize = 32_768;

/// Upper bound on parallel bands created for a single page.
const MAX_BANDS_PER_PAGE: usize = 16;

type RendererCacheKey = ([u32; 6], Vec<String>);

/// Per-worker reusable [`Pixmap`], [`RenderScratch`], and lock-free local [`Renderer`] cache
/// (`P-5`), avoiding lock contention and per-page allocations across threads.
#[derive(Default)]
struct WorkerBufs {
    pixmap: Option<Pixmap>,
    scratch: RenderScratch,
    renderers: HashMap<RendererCacheKey, Renderer>,
}

struct DirectTextOutcome {
    seq: usize,
    page_idx: usize,
    res: CliResult<(TextPage, usize)>,
    elapsed_ms: f64,
}

enum TextOutputSink {
    File(BufWriter<FsFile>),
    Memory(Vec<u8>),
    Discard,
}

impl Write for TextOutputSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::File(file) => file.write(buf),
            Self::Memory(vec) => {
                vec.extend_from_slice(buf);
                Ok(buf.len())
            }
            Self::Discard => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::File(file) => file.flush(),
            Self::Memory(_) | Self::Discard => Ok(()),
        }
    }
}

fn direct_text_format_config(
    fmt: OutputFormat,
    reading_order: Option<(&str, ReadingOrder)>,
    keep_hyphens: bool,
    limits: Limits,
) -> Option<(StextFormat, StextOptions)> {
    let (stext_fmt, mut stext_opts) = match fmt {
        OutputFormat::Text => (StextFormat::Text, StextOptions::default()),
        OutputFormat::FlatText => (StextFormat::FlatText, StextOptions::default()),
        OutputFormat::StextXml => (StextFormat::Xml, StextOptions::default()),
        OutputFormat::StextJson => (StextFormat::Json, StextOptions::default()),
        OutputFormat::Markdown => (StextFormat::Markdown, StextOptions::semantic()),
        OutputFormat::Xhtml => (StextFormat::Xhtml, StextOptions::semantic()),
        OutputFormat::Html => (
            StextFormat::Html,
            StextOptions {
                preserve_images: true,
                collect_styles: true,
                clip: true,
                ..StextOptions::default()
            },
        ),
        OutputFormat::Csv => (
            StextFormat::Csv,
            StextOptions {
                table_hunt: true,
                dehyphenate: true,
                clip: true,
                ..StextOptions::default()
            },
        ),
        _ => return None,
    };
    if let Some((_, order)) = reading_order {
        stext_opts.reading_order = order;
    }
    if keep_hyphens {
        stext_opts.dehyphenate = false;
    }
    stext_opts.limits = limits;
    Some((stext_fmt, stext_opts))
}

type IndexedRenderOutcome = (usize, usize, Result<PageRenderOutcome, CliError>);
type PendingOutcomeMap = BTreeMap<usize, (usize, Result<PageRenderOutcome, CliError>)>;

struct BandPageJob {
    seq: usize,
    page_idx: usize,
    list: Arc<DisplayList>,
    renderer: Renderer,
    full_area: IntRect,
    started: Instant,
    completed: Mutex<BandJobAccum>,
}

struct BandJobAccum {
    bands: Vec<Option<Pixmap>>,
    remaining: usize,
    failed: Option<CliError>,
}

struct BandTask {
    job: Arc<BandPageJob>,
    band_idx: usize,
    band_rect: IntRect,
}

struct DrawQueueState {
    pages: VecDeque<(usize, usize, usize)>,
    bands: VecDeque<BandTask>,
    pending_splits: usize,
    aborted: bool,
}

enum DrawClaim {
    Band(BandTask),
    Page {
        seq: usize,
        page_idx: usize,
        remaining_pages: usize,
        is_outlier: bool,
        want_split: bool,
    },
    Done,
}

/// Panic-safe guard decrementing `pending_splits` and waking sleeping workers if a split attempt
/// exits early or encounters an error.
struct PendingSplitGuard<'a> {
    queue: &'a (Mutex<DrawQueueState>, Condvar),
    armed: bool,
}

impl<'a> PendingSplitGuard<'a> {
    const fn new(queue: &'a (Mutex<DrawQueueState>, Condvar)) -> Self {
        Self { queue, armed: true }
    }

    fn release_with_bands(mut self, extra_bands: Vec<BandTask>) {
        let (lock, cvar) = self.queue;
        let mut st = lock.lock().expect("draw queue lock poisoned");
        st.bands.extend(extra_bands);
        st.pending_splits = st.pending_splits.saturating_sub(1);
        self.armed = false;
        cvar.notify_all();
    }
}

impl Drop for PendingSplitGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let (lock, cvar) = self.queue;
            let mut st = lock.lock().expect("draw queue lock poisoned");
            st.pending_splits = st.pending_splits.saturating_sub(1);
            cvar.notify_all();
        }
    }
}

fn effective_worker_threads(threads: Option<usize>) -> usize {
    match threads {
        Some(n) => n.max(1),
        None => std::thread::available_parallelism().map_or(1, NonZeroUsize::get),
    }
}

/// Estimates relative page render cost from `PDF` `/Contents` stream byte sizes and `/XObject`
/// count so heavier pages start first and do not tail-stall multi-threaded rendering.
fn estimate_pdf_page_weight(pdf: &PdfDocument, page_idx: usize) -> usize {
    let file = pdf.file();
    let Ok(page) = file.page(page_idx) else {
        return 0;
    };
    let mut weight = match file.get(page.dict(), "Contents") {
        Object::Stream(stream) => stream.data.len(),
        Object::Array(items) => items
            .iter()
            .filter_map(|item| match file.resolve(item) {
                Object::Stream(stream) => Some(stream.data.len()),
                _ => None,
            })
            .fold(0_usize, usize::saturating_add),
        _ => 0,
    };
    if let Object::Dict(resources) = file.get(page.dict(), "Resources")
        && let Object::Dict(xobjects) = file.get(&resources, "XObject")
    {
        weight = weight.saturating_add(xobjects.len().saturating_mul(4_096));
        for (_, val) in xobjects.iter().take(32) {
            if let Object::Stream(stream) = file.resolve(val) {
                weight = weight.saturating_add(stream.data.len());
            }
        }
    }
    weight
}

fn compute_median_weight(weights: &[usize]) -> usize {
    if weights.is_empty() {
        return 0;
    }
    let mut sorted = weights.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2]
}

const fn is_heavy_outlier_page(weight: usize, median_weight: usize) -> bool {
    weight >= BAND_SPLIT_OUTLIER_MIN_WEIGHT
        && (median_weight == 0 || weight >= median_weight.saturating_mul(4))
}

/// Orders `(seq, page_idx)` entries heaviest-first by `weights`, breaking ties by ascending `seq`
/// so uniform-weight documents stream out in document order.
pub(crate) fn schedule_pages_heavy_first(
    indexed_pages: &[(usize, usize)],
    weights: &[usize],
) -> Vec<(usize, usize, usize)> {
    let mut scheduled: Vec<(usize, usize, usize)> = Vec::with_capacity(indexed_pages.len());
    for (&(seq, page_idx), &weight) in indexed_pages.iter().zip(weights.iter()) {
        scheduled.push((seq, page_idx, weight));
    }
    scheduled.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    scheduled
}

/// Partitions `area` vertically into `num_bands` contiguous, non-empty horizontal strips.
pub(crate) fn compute_horizontal_bands(area: IntRect, num_bands: usize) -> Vec<IntRect> {
    if area.is_empty() {
        return Vec::new();
    }
    if num_bands <= 1 {
        return vec![area];
    }
    let total_h = area.height();
    let count = u32::try_from(num_bands)
        .unwrap_or(u32::MAX)
        .clamp(1, total_h.max(1));
    let base = total_h / count;
    let rem = total_h % count;
    let mut bands = Vec::with_capacity(count as usize);
    let mut y = area.y0;
    for i in 0..count {
        let h = base + u32::from(i < rem);
        let y1 = y.saturating_add_unsigned(h).min(area.y1);
        bands.push(IntRect { y0: y, y1, ..area });
        y = y1;
    }
    bands
}

fn render_band_slice(
    renderer: &Renderer,
    list: &DisplayList,
    band_rect: IntRect,
    scratch: &mut RenderScratch,
) -> CliResult<Pixmap> {
    let mut band_opts = renderer.options().clone();
    band_opts.area = Some(band_rect);
    band_opts.splitting = Splitting::Whole;
    let band_renderer = renderer.with_options_sharing_cache(band_opts);
    let mut band_reuse = None;
    Ok(band_renderer.render_reusing_with_scratch(list, scratch, &mut band_reuse)?)
}

fn assemble_band_pixmaps(
    full_area: IntRect,
    bands: Vec<Option<Pixmap>>,
    max_bitmap: usize,
    reuse: &mut Option<Pixmap>,
) -> CliResult<Pixmap> {
    let mut iter = bands.into_iter();
    let first = iter
        .next()
        .flatten()
        .ok_or_else(|| CliError::runtime("banded parallel render produced no pixels"))?;
    let mut whole = if let Some(mut existing) = reuse.take()
        && existing.reset_cleared(full_area, first.format(), Background::Paper)
    {
        existing
    } else {
        Pixmap::new(full_area, first.format().clone(), max_bitmap)?
    };
    whole.set_resolution(first.resolution());
    whole.copy_from(&first)?;
    for part in iter {
        let band =
            part.ok_or_else(|| CliError::runtime("missing band slice in parallel render"))?;
        whole.copy_from(&band)?;
    }
    Ok(whole)
}

/// Clip/mask filtering triggered by `-K` (drop text clips) and `-KK` (drop all clips and soft masks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClipFilter {
    None,
    DropTextClips,
    DropAllClips,
}

struct PageRenderOutcome {
    width: u32,
    height: u32,
    channels: usize,
    bytes_len: usize,
    is_color: bool,
    is_blank: bool,
    md5: Option<String>,
    elapsed_ms: f64,
    written_path: Option<String>,
    stdout_bytes: Vec<u8>,
}

fn configure_pdf_layers(
    doc: &Document,
    parsed: &ParsedArgs,
    io: &mut RunIo<'_>,
    quiet: bool,
) -> CliResult<Option<PdfDocument>> {
    let Some(pdf) = doc.as_pdf() else {
        return Ok(None);
    };
    let mut state: LayerState = pdf.layers().clone();
    let mut modified = false;

    if parsed.has('Y') && !quiet {
        let layers = state.layers();
        for (i, cfg) in layers.configurations().iter().enumerate() {
            writeln!(
                io.stderr,
                "config {}: {}",
                i,
                cfg.name.as_deref().unwrap_or("(default)")
            )?;
        }
        for (i, layer) in layers.layers().iter().enumerate() {
            let vis = state.visibility(layer.id);
            writeln!(
                io.stderr,
                "layer {} (obj {}): {} [{:?}]",
                i, layer.id.number, layer.name, vis
            )?;
        }
    }

    if let Some(cfg_sel) = parsed.value('y') {
        let layers = state.layers();
        let index = if let Ok(idx) = cfg_sel.parse::<usize>() {
            Some(idx)
        } else {
            layers
                .configurations()
                .iter()
                .position(|c| c.name.as_deref() == Some(cfg_sel))
        };
        let Some(idx) = index else {
            return Err(CliError::usage(format!(
                "layer configuration {cfg_sel:?} not found"
            )));
        };
        if !state.select_configuration(idx) {
            return Err(CliError::usage(format!(
                "layer configuration index {idx} out of range"
            )));
        }
        modified = true;
    }

    for hide in parsed.values('z') {
        apply_layer_toggle(&mut state, hide, LayerVisibility::Hidden)?;
        modified = true;
    }
    for show in parsed.values('Z') {
        apply_layer_toggle(&mut state, show, LayerVisibility::Shown)?;
        modified = true;
    }

    Ok(modified.then(|| pdf.with_layers(state)))
}

fn apply_layer_toggle(
    state: &mut LayerState,
    selector: &str,
    visibility: LayerVisibility,
) -> CliResult<()> {
    let ids: Vec<ObjRef> = {
        let layers = state.layers().layers();
        selector
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|token| {
                let t = token.trim();
                if let Ok(num) = t.parse::<u32>()
                    && let Some(layer) = layers.iter().find(|l| l.id.number == num)
                {
                    return Ok(layer.id);
                }
                if let Ok(idx) = t.parse::<usize>()
                    && let Some(layer) = layers.get(idx)
                {
                    return Ok(layer.id);
                }
                layers
                    .iter()
                    .find(|l| l.name == t)
                    .map(|l| l.id)
                    .ok_or_else(|| CliError::usage(format!("unknown layer {t:?}")))
            })
            .collect::<CliResult<Vec<_>>>()?
    };
    for id in ids {
        state.set_visibility(id, visibility);
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct PageLoadConfig<'a> {
    page_box_name: Option<&'a str>,
    clip_rect: Option<Rect>,
    clip_filter: ClipFilter,
    disable_icc: bool,
    max_form_expansions: Option<usize>,
    skip_system_fonts: bool,
    skip_images_and_clips: bool,
}

fn load_page_list(
    doc: &Document,
    custom_pdf: Option<&PdfDocument>,
    page_idx: usize,
    cfg: PageLoadConfig<'_>,
) -> CliResult<Arc<DisplayList>> {
    let mut page_opts =
        page_options_with_form_limit(doc.cancel_token().clone(), cfg.max_form_expansions);
    page_opts.skip_system_fonts = cfg.skip_system_fonts;
    page_opts.skip_images_and_clips = cfg.skip_images_and_clips;

    let raw = match custom_pdf {
        Some(pdf) => pdf
            .display_list(page_idx, &page_opts)
            .map_err(|err| CliError::runtime(format!("page {} failed: {err}", page_idx + 1)))?,
        None => doc.page(page_idx)?.display_list_with(&page_opts)?,
    };

    let boxed = if let Some(box_name) = cfg.page_box_name
        && let Some(pdf) = doc.as_pdf()
    {
        apply_pdf_box_crop(pdf, page_idx, raw, box_name)?
    } else {
        raw
    };

    let cropped = if let Some(rect) = cfg.clip_rect {
        apply_rect_crop(boxed, rect)?
    } else {
        boxed
    };

    let icc_stripped = if cfg.disable_icc {
        strip_display_list_icc(&cropped)
    } else {
        cropped
    };

    if cfg.clip_filter == ClipFilter::None {
        return Ok(icc_stripped);
    }
    Ok(filter_display_list_clips(&icc_stripped, cfg.clip_filter))
}

fn device_fallback_space(space: &ColorSpace) -> ColorSpace {
    match space.components() {
        1 => ColorSpace::device_gray(),
        4 => ColorSpace::device_cmyk(),
        _ => ColorSpace::device_rgb(),
    }
}

fn strip_paint_icc(paint: &Paint) -> Paint {
    if paint.space.kind() == ColorSpaceKind::Icc {
        let mut out = paint.clone();
        out.space = device_fallback_space(&paint.space);
        out
    } else {
        paint.clone()
    }
}

/// Replaces ICC color spaces and drops `SetDefaultColorSpaces` events when `-N` is requested.
fn strip_display_list_icc(list: &DisplayList) -> Arc<DisplayList> {
    let mut builder = DisplayList::builder(list.bounds());
    for event in list.events() {
        match event {
            Event::SetDefaultColorSpaces(_) => {}
            Event::FillPath {
                path,
                rule,
                transform,
                paint,
            } => builder.push(Event::FillPath {
                path: Arc::clone(path),
                rule: *rule,
                transform: *transform,
                paint: strip_paint_icc(paint),
            }),
            Event::StrokePath {
                path,
                style,
                transform,
                paint,
            } => builder.push(Event::StrokePath {
                path: Arc::clone(path),
                style: Arc::clone(style),
                transform: *transform,
                paint: strip_paint_icc(paint),
            }),
            Event::FillText {
                text,
                transform,
                paint,
            } => builder.push(Event::FillText {
                text: Arc::clone(text),
                transform: *transform,
                paint: strip_paint_icc(paint),
            }),
            Event::StrokeText {
                text,
                style,
                transform,
                paint,
            } => builder.push(Event::StrokeText {
                text: Arc::clone(text),
                style: Arc::clone(style),
                transform: *transform,
                paint: strip_paint_icc(paint),
            }),
            Event::FillStencil {
                image,
                transform,
                paint,
            } => builder.push(Event::FillStencil {
                image: image.clone(),
                transform: *transform,
                paint: strip_paint_icc(paint),
            }),
            Event::BeginGroup(group)
                if group
                    .space
                    .as_ref()
                    .is_some_and(|s| s.kind() == ColorSpaceKind::Icc) =>
            {
                let mut g = (**group).clone();
                g.space = g.space.as_ref().map(device_fallback_space);
                builder.push(Event::BeginGroup(Arc::new(g)));
            }
            other => builder.push(other.clone()),
        }
    }
    Arc::new(builder.finish())
}

fn collect_spot_separations(list: &DisplayList) -> Separations {
    let mut spots = Separations::new();
    let mut add = |space: &ColorSpace| spots.add_space(space, SeparationBehavior::Spot);
    for event in list.events() {
        match event {
            Event::FillPath { paint, .. }
            | Event::StrokePath { paint, .. }
            | Event::FillText { paint, .. }
            | Event::StrokeText { paint, .. }
            | Event::FillStencil { paint, .. } => add(&paint.space),
            Event::FillShading { shading, .. } => add(&shading.space),
            Event::FillImage { image, .. } => {
                if let Some(space) = image.color_space() {
                    add(space);
                }
            }
            _ => {}
        }
    }
    spots
}

fn can_stream_spots(fmt: OutputFormat, colorspace: &ParsedColorSpace) -> bool {
    matches!(
        fmt,
        OutputFormat::Pam | OutputFormat::Psd | OutputFormat::Tiff
    ) && colorspace.space.kind() == ColorSpaceKind::Cmyk
        && !colorspace.mono
}

#[expect(
    clippy::too_many_arguments,
    reason = "format compatibility check across raster-only CLI flags"
)]
fn validate_non_raster_flags(
    fmt: OutputFormat,
    has_tint: bool,
    has_invert: bool,
    has_gamma: bool,
    has_proof: bool,
    has_colorspace: bool,
    has_band: bool,
    has_alpha: bool,
) -> CliResult<()> {
    let name = fmt.name();
    if has_tint {
        return Err(CliError::usage(format!(
            "--tint is not supported for {name} output"
        )));
    }
    if has_invert {
        return Err(CliError::usage(format!(
            "-I (invert) is not supported for {name} output"
        )));
    }
    if has_gamma {
        return Err(CliError::usage(format!(
            "-G (gamma) is not supported for {name} output"
        )));
    }
    if has_proof {
        return Err(CliError::usage(format!(
            "-e (proof ICC profile) is not supported for {name} output"
        )));
    }
    if !is_printer_or_cbz_format(fmt) {
        if has_colorspace {
            return Err(CliError::usage(format!(
                "-c (colorspace) is not supported for {name} output"
            )));
        }
        if has_band {
            return Err(CliError::usage(format!(
                "-B (band height) is not supported for {name} output"
            )));
        }
        if has_alpha {
            return Err(CliError::usage(format!(
                "-a/--alpha is not supported for {name} output"
            )));
        }
    }
    Ok(())
}

fn transform_vector_page(
    list: &Arc<DisplayList>,
    links: &mut [Link],
    fit_width: Option<u32>,
    fit_height: Option<u32>,
    fit_exact: bool,
    rotation: f32,
) -> Arc<DisplayList> {
    let bounds = list.bounds();
    if !bounds.is_valid() || bounds.is_infinite() || bounds.is_empty() {
        return Arc::clone(list);
    }
    let Some(matrix) = compute_transform(
        bounds, 72.0, 72.0, rotation, fit_width, fit_height, fit_exact,
    ) else {
        return Arc::clone(list);
    };
    let out_rect = matrix.transform_rect(bounds);
    let new_bounds = Rect::new(
        0.0,
        0.0,
        out_rect.width().max(1.0),
        out_rect.height().max(1.0),
    );
    for link in links {
        for quad in &mut link.areas {
            let map_pt = |p: Point| matrix.transform_point(p);
            *quad = Quad {
                ul: map_pt(quad.ul),
                ur: map_pt(quad.ur),
                ll: map_pt(quad.ll),
                lr: map_pt(quad.lr),
            };
        }
    }
    let mut builder = DisplayList::builder(new_bounds);
    let mut tile_depth = 0_usize;
    for event in list.events() {
        if tile_depth > 0 {
            match event {
                Event::BeginTile(_) => tile_depth += 1,
                Event::EndTile => tile_depth -= 1,
                _ => {}
            }
            builder.push(event.clone());
            continue;
        }
        let mapped = match event {
            Event::FillPath {
                path,
                rule,
                transform,
                paint,
            } => Event::FillPath {
                path: Arc::clone(path),
                rule: *rule,
                transform: transform.concat(matrix),
                paint: paint.clone(),
            },
            Event::StrokePath {
                path,
                style,
                transform,
                paint,
            } => Event::StrokePath {
                path: Arc::clone(path),
                style: Arc::clone(style),
                transform: transform.concat(matrix),
                paint: paint.clone(),
            },
            Event::ClipPath {
                path,
                rule,
                transform,
            } => Event::ClipPath {
                path: Arc::clone(path),
                rule: *rule,
                transform: transform.concat(matrix),
            },
            Event::ClipStrokePath {
                path,
                style,
                transform,
            } => Event::ClipStrokePath {
                path: Arc::clone(path),
                style: Arc::clone(style),
                transform: transform.concat(matrix),
            },
            Event::FillText {
                text,
                transform,
                paint,
            } => Event::FillText {
                text: Arc::clone(text),
                transform: transform.concat(matrix),
                paint: paint.clone(),
            },
            Event::StrokeText {
                text,
                style,
                transform,
                paint,
            } => Event::StrokeText {
                text: Arc::clone(text),
                style: Arc::clone(style),
                transform: transform.concat(matrix),
                paint: paint.clone(),
            },
            Event::ClipText { text, transform } => Event::ClipText {
                text: Arc::clone(text),
                transform: transform.concat(matrix),
            },
            Event::ClipStrokeText {
                text,
                style,
                transform,
            } => Event::ClipStrokeText {
                text: Arc::clone(text),
                style: Arc::clone(style),
                transform: transform.concat(matrix),
            },
            Event::IgnoreText { text, transform } => Event::IgnoreText {
                text: Arc::clone(text),
                transform: transform.concat(matrix),
            },
            Event::FillShading {
                shading,
                transform,
                alpha,
                params,
            } => Event::FillShading {
                shading: Arc::clone(shading),
                transform: transform.concat(matrix),
                alpha: *alpha,
                params: *params,
            },
            Event::FillImage {
                image,
                transform,
                alpha,
                params,
            } => Event::FillImage {
                image: image.clone(),
                transform: transform.concat(matrix),
                alpha: *alpha,
                params: *params,
            },
            Event::FillStencil {
                image,
                transform,
                paint,
            } => Event::FillStencil {
                image: image.clone(),
                transform: transform.concat(matrix),
                paint: paint.clone(),
            },
            Event::ClipStencil { image, transform } => Event::ClipStencil {
                image: image.clone(),
                transform: transform.concat(matrix),
            },
            Event::BeginMask(mask) => {
                let mut m = (**mask).clone();
                m.transform = m.transform.concat(matrix);
                Event::BeginMask(Arc::new(m))
            }
            Event::BeginGroup(group) => Event::BeginGroup(Arc::new(Group {
                area: group.area,
                transform: group.transform.concat(matrix),
                space: group.space.clone(),
                isolated: group.isolated,
                knockout: group.knockout,
                blend_mode: group.blend_mode,
                alpha: group.alpha,
            })),
            Event::BeginTile(tile) => {
                tile_depth = 1;
                Event::BeginTile(Arc::new(Tile {
                    area: tile.area,
                    cell: tile.cell,
                    x_step: tile.x_step,
                    y_step: tile.y_step,
                    transform: tile.transform.concat(matrix),
                    id: tile.id,
                }))
            }
            other => other.clone(),
        };
        builder.push(mapped);
    }
    Arc::new(builder.finish())
}

/// Filters clips/masks from `list` while maintaining an exact clip/mask depth stack so only the
/// `PopClip` / `EndMask` matching a dropped opener is suppressed and outer kept clips are never
/// prematurely popped.
pub(crate) fn filter_display_list_clips(list: &DisplayList, mode: ClipFilter) -> Arc<DisplayList> {
    let mut builder = DisplayList::builder(list.bounds());
    // Each entry records whether the clip/mask scope awaiting a future `PopClip` was kept (`true`)
    // or dropped (`false`).
    let mut clip_stack: Vec<bool> = Vec::new();
    // Nesting depth inside a dropped `BeginMask .. EndMask` definition (`-KK`).
    let mut dropped_mask_depth = 0_usize;

    for event in list.events() {
        if dropped_mask_depth > 0 {
            match event {
                Event::BeginMask(_) => dropped_mask_depth += 1,
                Event::EndMask => {
                    dropped_mask_depth -= 1;
                    if dropped_mask_depth == 0 {
                        // The finished soft mask would now act as an active clip in the outer
                        // stream until its matching `PopClip`; mark that `PopClip` for dropping.
                        clip_stack.push(false);
                    }
                }
                _ => {}
            }
            continue;
        }

        match event {
            Event::ClipText { .. } | Event::ClipStrokeText { .. } => {
                clip_stack.push(false);
            }
            Event::ClipPath { .. } | Event::ClipStrokePath { .. } | Event::ClipStencil { .. } => {
                let keep = mode != ClipFilter::DropAllClips;
                clip_stack.push(keep);
                if keep {
                    builder.push(event.clone());
                }
            }
            Event::BeginMask(_) => {
                if mode == ClipFilter::DropAllClips {
                    dropped_mask_depth = 1;
                } else {
                    clip_stack.push(true);
                    builder.push(event.clone());
                }
            }
            Event::PopClip => {
                if clip_stack.pop().unwrap_or(true) {
                    builder.push(Event::PopClip);
                }
            }
            _ => builder.push(event.clone()),
        }
    }
    Arc::new(builder.finish())
}

fn render_direct_to_device(opts: &RenderOptions, list: &DisplayList) -> CliResult<Pixmap> {
    let area = opts.area.unwrap_or_else(|| {
        let transformed = opts.transform.transform_rect(list.bounds());
        transformed.round_out()
    });
    let mut format = PixelFormat::new(opts.space.clone())
        .with_depth(opts.depth)
        .with_alpha(opts.alpha);
    format.spots = opts
        .separations
        .spots()
        .map(|s| s.name().to_owned())
        .collect();
    let mut pixmap = Pixmap::new(area, format, opts.limits.max_bitmap)?;
    pixmap.set_resolution(opts.resolution);
    pixmap.clear(opts.background);
    let mut single_opts = opts.clone();
    single_opts.splitting = Splitting::Whole;
    let mut device = RasterDevice::new(pixmap, single_opts)?;
    let replay = ReplayOptions {
        cancel: opts.cancel.clone(),
        ..ReplayOptions::default()
    };
    list.replay(&mut device, &replay)
        .map_err(|e| CliError::runtime(format!("direct rasterization failed: {e}")))?;
    device
        .finish()
        .map_err(|e| CliError::runtime(format!("direct rasterization finish failed: {e}")))?;
    Ok(device.into_pixmap())
}

fn apply_pdf_box_crop(
    pdf: &PdfDocument,
    page_idx: usize,
    list: Arc<DisplayList>,
    box_name: &str,
) -> CliResult<Arc<DisplayList>> {
    let key = match box_name.trim().to_ascii_lowercase().as_str() {
        "media" | "mediabox" => "MediaBox",
        "crop" | "cropbox" => "CropBox",
        "bleed" | "bleedbox" => "BleedBox",
        "trim" | "trimbox" => "TrimBox",
        "art" | "artbox" => "ArtBox",
        other => {
            return Err(CliError::usage(format!(
                "unknown page box {other:?}; expected MediaBox, CropBox, BleedBox, TrimBox, or ArtBox"
            )));
        }
    };
    let file = pdf.file();
    let page = file.page(page_idx)?;
    let geom = page.geometry(file);
    let pdf_rect = page
        .attribute(key)
        .and_then(|obj| {
            let resolved = file.resolve(obj);
            let arr = resolved.as_array()?;
            if arr.len() < 4 {
                return None;
            }
            let x0 = file.resolve(&arr[0]).as_f64()? as f32;
            let y0 = file.resolve(&arr[1]).as_f64()? as f32;
            let x1 = file.resolve(&arr[2]).as_f64()? as f32;
            let y1 = file.resolve(&arr[3]).as_f64()? as f32;
            let r = Rect::new(x0, y0, x1, y1);
            (!r.is_empty()).then_some(r)
        })
        .unwrap_or_else(|| page.media_box(file));
    let page_rect = geom.to_page().transform_rect(pdf_rect);
    apply_rect_crop(list, page_rect)
}

fn apply_rect_crop(list: Arc<DisplayList>, rect: Rect) -> CliResult<Arc<DisplayList>> {
    if !rect.is_valid() || rect.is_empty() {
        return Ok(list);
    }
    let shift = Matrix::translate(-rect.x0, -rect.y0);
    let bounds = Rect::new(0.0, 0.0, rect.width(), rect.height());
    let mut builder = DisplayList::builder(bounds);
    let replay = ReplayOptions {
        transform: shift,
        area: Some(bounds),
        cancel: CancelToken::new(),
    };
    list.replay(&mut builder, &replay)
        .map_err(|err| CliError::runtime(format!("crop replay failed: {err}")))?;
    Ok(Arc::new(builder.finish()))
}

fn parse_resolution(raw: Option<&str>) -> CliResult<(f32, f32)> {
    let Some(spec) = raw else {
        return Ok((72.0, 72.0));
    };
    let parse_one = |s: &str| -> CliResult<f32> {
        let v: f32 = s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid DPI {spec:?}")))?;
        if !v.is_finite() || v <= 0.0 {
            return Err(CliError::usage(format!("DPI must be positive: {spec:?}")));
        }
        Ok(v)
    };
    if let Some((a, b)) = spec.split_once('x').or_else(|| spec.split_once(',')) {
        Ok((parse_one(a)?, parse_one(b)?))
    } else {
        let v = parse_one(spec)?;
        Ok((v, v))
    }
}

fn parse_aa(raw: Option<&str>) -> CliResult<(AntiAliasing, AntiAliasing)> {
    let Some(spec) = raw else {
        return Ok((AntiAliasing::Full, AntiAliasing::Full));
    };
    let to_aa = |s: &str| -> CliResult<AntiAliasing> {
        let token = s.trim().to_ascii_lowercase();
        match token.as_str() {
            "off" | "none" => return Ok(AntiAliasing::Off),
            "cop" => return Ok(AntiAliasing::CenterOfPixel),
            "app" => return Ok(AntiAliasing::AnyPartOfPixel),
            _ => {}
        }
        let digits = token.strip_prefix("aa").unwrap_or(token.as_str());
        let bits: u32 = digits
            .parse()
            .map_err(|_| CliError::usage(format!("invalid anti-aliasing level {spec:?}")))?;
        match bits {
            0 => Ok(AntiAliasing::Off),
            1..=7 => Ok(AntiAliasing::Bits(bits as u8)),
            8 => Ok(AntiAliasing::Full),
            9 => Ok(AntiAliasing::CenterOfPixel),
            10 => Ok(AntiAliasing::AnyPartOfPixel),
            _ => Err(CliError::usage(format!(
                "invalid anti-aliasing level {spec:?}; expected 0..=10, cop, or app"
            ))),
        }
    };
    if let Some((g, t)) = spec.split_once('/') {
        if t.contains('/') {
            return Err(CliError::usage(format!(
                "invalid anti-aliasing level {spec:?}"
            )));
        }
        Ok((to_aa(g)?, to_aa(t)?))
    } else {
        let aa = to_aa(spec)?;
        Ok((aa, aa))
    }
}

const fn aa_writer_token(aa: AntiAliasing) -> &'static str {
    match aa {
        AntiAliasing::Off => "aa0",
        AntiAliasing::Bits(1) => "aa1",
        AntiAliasing::Bits(2) => "aa2",
        AntiAliasing::Bits(3) => "aa3",
        AntiAliasing::Bits(4) => "aa4",
        AntiAliasing::Bits(5) => "aa5",
        AntiAliasing::Bits(6) => "aa6",
        AntiAliasing::Bits(_) => "aa7",
        AntiAliasing::Full => "aa8",
        AntiAliasing::CenterOfPixel => "cop",
        AntiAliasing::AnyPartOfPixel => "app",
    }
}

fn parse_tint_arg(raw: Option<&str>) -> CliResult<Option<(ColorRgba8, ColorRgba8)>> {
    let Some(spec) = raw else {
        return Ok(None);
    };
    let (black_s, white_s) = spec
        .split_once(',')
        .ok_or_else(|| CliError::usage("--tint expects 'BLACK_HEX,WHITE_HEX'"))?;
    Ok(Some((parse_hex_rgb(black_s)?, parse_hex_rgb(white_s)?)))
}

fn compute_transform(
    bounds: Rect,
    dpi_x: f32,
    dpi_y: f32,
    rotation: f32,
    width: Option<u32>,
    height: Option<u32>,
    fit_exact: bool,
) -> Option<Matrix> {
    if width.is_none() && height.is_none() && (dpi_x - dpi_y).abs() < 1e-4 && rotation == 0.0 {
        return None;
    }
    let rot_m = Matrix::rotate(rotation);
    let rot_bounds = rot_m.transform_rect(bounds);
    let rw = rot_bounds.width().max(1.0);
    let rh = rot_bounds.height().max(1.0);

    let (sx, sy) = match (width, height) {
        (Some(w), Some(h)) if fit_exact => (w as f32 / rw, h as f32 / rh),
        (Some(w), Some(h)) => {
            let s = (w as f32 / rw).min(h as f32 / rh);
            (s, s)
        }
        (Some(w), None) => {
            let s = w as f32 / rw;
            (s, s)
        }
        (None, Some(h)) => {
            let s = h as f32 / rh;
            (s, s)
        }
        (None, None) => (dpi_x / 72.0, dpi_y / 72.0),
    };
    let scaled = rot_m.concat(Matrix::scale(sx, sy));
    let out_rect = scaled.transform_rect(bounds);
    if out_rect.is_valid() && !out_rect.is_infinite() {
        Some(scaled.concat(Matrix::translate(-out_rect.x0, -out_rect.y0)))
    } else {
        Some(scaled)
    }
}

fn render_banded_into_pixmap(
    renderer: &Renderer,
    list: &DisplayList,
    band_height: u32,
) -> CliResult<Pixmap> {
    let area = renderer.area(list);
    let mut assembled: Option<Pixmap> = None;
    renderer.render_bands(list, band_height.max(1), |band| {
        if let Some(ref mut whole) = assembled {
            whole.copy_from(&band)?;
        } else {
            let mut whole = Pixmap::new(
                area,
                band.format().clone(),
                renderer.options().limits.max_bitmap,
            )?;
            whole.set_resolution(band.resolution());
            whole.copy_from(&band)?;
            assembled = Some(whole);
        }
        Ok(())
    })?;
    assembled.ok_or_else(|| CliError::runtime("banded render produced no pixels"))
}

/// Incremental RFC 1321 MD5 hasher for streaming pixmap rows without full-page allocation.
struct Md5Hasher {
    state: [u32; 4],
    buf: [u8; 64],
    buf_len: usize,
    total_bytes: u64,
}

impl Md5Hasher {
    const fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            buf: [0; 64],
            buf_len: 0,
            total_bytes: 0,
        }
    }

    fn update(&mut self, mut input: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(input.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(input.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
            self.buf_len += take;
            input = &input[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while input.len() >= 64 {
            let mut block = [0_u8; 64];
            block.copy_from_slice(&input[..64]);
            self.compress(&block);
            input = &input[64..];
        }
        if !input.is_empty() {
            self.buf[..input.len()].copy_from_slice(input);
            self.buf_len = input.len();
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_le_bytes());
        let block = self.buf;
        self.compress(&block);
        let mut out = [0_u8; 16];
        for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *chunk = word.to_le_bytes();
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
            5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76a_a478,
            0xe8c7_b756,
            0x2420_70db,
            0xc1bd_ceee,
            0xf57c_0faf,
            0x4787_c62a,
            0xa830_4613,
            0xfd46_9501,
            0x6980_98d8,
            0x8b44_f7af,
            0xffff_5bb1,
            0x895c_d7be,
            0x6b90_1122,
            0xfd98_7193,
            0xa679_438e,
            0x49b4_0821,
            0xf61e_2562,
            0xc040_b340,
            0x265e_5a51,
            0xe9b6_c7aa,
            0xd62f_105d,
            0x0244_1453,
            0xd8a1_e681,
            0xe7d3_fbc8,
            0x21e1_cde6,
            0xc337_07d6,
            0xf4d5_0d87,
            0x455a_14ed,
            0xa9e3_e905,
            0xfcef_a3f8,
            0x676f_02d9,
            0x8d2a_4c8a,
            0xfffa_3942,
            0x8771_f681,
            0x6d9d_6122,
            0xfde5_380c,
            0xa4be_ea44,
            0x4bde_cfa9,
            0xf6bb_4b60,
            0xbebf_bc70,
            0x289b_7ec6,
            0xeaa1_27fa,
            0xd4ef_3085,
            0x0488_1d05,
            0xd9d4_d039,
            0xe6db_99e5,
            0x1fa2_7cf8,
            0xc4ac_5665,
            0xf429_2244,
            0x432a_ff97,
            0xab94_23a7,
            0xfc93_a039,
            0x655b_59c3,
            0x8f0c_cc92,
            0xffef_f47d,
            0x8584_5dd1,
            0x6fa8_7e4f,
            0xfe2c_e6e0,
            0xa301_4314,
            0x4e08_11a1,
            0xf753_7e82,
            0xbd3a_f235,
            0x2ad7_d2bb,
            0xeb86_d391,
        ];
        let mut m = [0_u32; 16];
        for (dst, chunk) in m.iter_mut().zip(block.as_chunks::<4>().0.iter()) {
            *dst = u32::from_le_bytes(*chunk);
        }
        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
    }
}

fn pixmap_md5(pixmap: &Pixmap) -> [u8; 16] {
    let row_samples = (pixmap.width() as usize).saturating_mul(pixmap.channels());
    if let Samples::Eight(samples) = pixmap.samples()
        && pixmap.stride() == row_samples
    {
        let total = row_samples.saturating_mul(pixmap.height() as usize);
        if samples.len() >= total {
            return md5(&samples[..total]);
        }
    }
    let area = pixmap.area();
    let mut hasher = Md5Hasher::new();
    match pixmap.samples() {
        Samples::Eight(_) => {
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_8(y) {
                    hasher.update(row);
                }
            }
        }
        Samples::Sixteen(_) => {
            let mut chunk = [0_u8; 64];
            let mut pos = 0_usize;
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_16(y) {
                    for &v in row {
                        let be = v.to_be_bytes();
                        chunk[pos] = be[0];
                        chunk[pos + 1] = be[1];
                        pos += 2;
                        if pos == chunk.len() {
                            hasher.update(&chunk);
                            pos = 0;
                        }
                    }
                }
            }
            if pos > 0 {
                hasher.update(&chunk[..pos]);
            }
        }
    }
    hasher.finalize()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HalftoneMode {
    Ordered,
    Screen,
    Diffuse,
}

#[derive(Debug, Clone)]
struct DirectRasterExtraOpts {
    quality: Option<u8>,
    lossless: bool,
    depth: Depth,
    dithering: Dithering,
    halftone: HalftoneMode,
    spots: bool,
    autowarp: bool,
    deskew: bool,
    alpha: Option<bool>,
    colorspace: Option<ParsedColorSpace>,
    dpi_x: Option<f32>,
    dpi_y: Option<f32>,
    width: Option<u32>,
    height: Option<u32>,
    rotation: Option<f32>,
    band_height: Option<u32>,
    aa_graphics: Option<AntiAliasing>,
    aa_text: Option<AntiAliasing>,
}

impl Default for DirectRasterExtraOpts {
    fn default() -> Self {
        Self {
            quality: None,
            lossless: false,
            depth: Depth::Eight,
            dithering: Dithering::Off,
            halftone: HalftoneMode::Ordered,
            spots: false,
            autowarp: false,
            deskew: false,
            alpha: None,
            colorspace: None,
            dpi_x: None,
            dpi_y: None,
            width: None,
            height: None,
            rotation: None,
            band_height: None,
            aa_graphics: None,
            aa_text: None,
        }
    }
}

fn has_direct_only_raster_opts(extra: &str) -> bool {
    if extra.is_empty() {
        return false;
    }
    let Ok(opts) = Options::parse(extra) else {
        return false;
    };
    opts.get("autowarp").is_some() || opts.get("deskew").is_some()
}

impl DirectRasterExtraOpts {
    fn parse(extra: &str, fmt: OutputFormat, mono: bool) -> CliResult<(Self, Vec<String>)> {
        if extra.is_empty() {
            return Ok((Self::default(), Vec::new()));
        }
        let mut options = Options::parse(extra)?;
        let mut out = Self::default();
        if matches!(fmt, OutputFormat::Jpeg | OutputFormat::Jpeg2000)
            && let Some(q) = options.take_number("quality")?
        {
            let rounded = q.round();
            if !(1.0..=100.0).contains(&rounded) {
                return Err(CliError::usage(format!(
                    "invalid quality {q}; expected 1..=100"
                )));
            }
            out.quality = Some(rounded as u8);
        }
        if fmt == OutputFormat::Jpeg2000
            && let Some(l) = options.take_bool("lossless")?
        {
            out.lossless = l;
        }
        if let Some(d_str) = options.take_string("depth") {
            out.depth = match d_str.trim() {
                "8" => Depth::Eight,
                "16" if fmt != OutputFormat::Jpeg && !mono && fmt != OutputFormat::Pbm => {
                    Depth::Sixteen
                }
                _ => {
                    return Err(CliError::usage(format!(
                        "invalid depth {d_str:?} for {} output",
                        fmt.name()
                    )));
                }
            };
        }
        if options.take_bool("dither")? == Some(true) {
            out.dithering = Dithering::On;
        }
        if let Some(ht) = options.take_string("halftone") {
            out.halftone = match ht.trim().to_ascii_lowercase().as_str() {
                "ordered" => HalftoneMode::Ordered,
                "screen" => HalftoneMode::Screen,
                "diffuse" => HalftoneMode::Diffuse,
                _ => {
                    return Err(CliError::usage(format!(
                        "invalid halftone {ht:?}; expected ordered, screen, or diffuse"
                    )));
                }
            };
        }
        out.spots = options.take_bool("spots")?.unwrap_or(false);
        out.autowarp = options.take_bool("autowarp")?.unwrap_or(false);
        out.deskew = options.take_bool("deskew")?.unwrap_or(false);
        out.alpha = options.take_bool("alpha")?;
        if let Some(cs_str) = options.take_string("colorspace") {
            out.colorspace = Some(parse_colorspace(&cs_str)?);
        }
        let both_res = options.take_number("resolution")?.map(|v| v as f32);
        out.dpi_x = options
            .take_number("x-resolution")?
            .map(|v| v as f32)
            .or(both_res);
        out.dpi_y = options
            .take_number("y-resolution")?
            .map(|v| v as f32)
            .or(both_res);
        if let Some(w) = options.take_number("width")? {
            if !(1.0..=16_777_216.0).contains(&w) {
                return Err(CliError::usage(format!("invalid width {w}")));
            }
            out.width = Some(w as u32);
        }
        if let Some(h) = options.take_number("height")? {
            if !(1.0..=16_777_216.0).contains(&h) {
                return Err(CliError::usage(format!("invalid height {h}")));
            }
            out.height = Some(h as u32);
        }
        if let Some(rot) = options.take_number("rotate")? {
            out.rotation = Some(rot.rem_euclid(360.0) as f32);
        }
        if let Some(bh) = options.take_number("band-height")? {
            if bh < 1.0 {
                return Err(CliError::usage(format!("invalid band-height {bh}")));
            }
            out.band_height = Some(bh as u32);
        }
        if let Some(g_str) = options.take_string("graphics") {
            let (g_aa, _) = parse_aa(Some(&g_str))?;
            out.aa_graphics = Some(g_aa);
            out.aa_text = Some(g_aa);
        }
        if let Some(t_str) = options.take_string("text") {
            let (t_aa, _) = parse_aa(Some(&t_str))?;
            out.aa_text = Some(t_aa);
        }
        Ok((out, options.finish()))
    }
}

fn halftone_bitmap(
    pixmap: &Pixmap,
    mode: HalftoneMode,
    dpi: f32,
    cmyk_inks: bool,
) -> CliResult<rupdf_render::Bitmap> {
    match mode {
        HalftoneMode::Diffuse => Ok(pixmap.to_diffused_bitmap()?),
        HalftoneMode::Ordered => Ok(pixmap.to_bitmap(&Halftone::ordered())?),
        HalftoneMode::Screen => {
            let lpi = (dpi / 6.0).clamp(20.0, 150.0);
            let screens: Vec<Screen> = if cmyk_inks {
                [15.0, 75.0, 0.0, 45.0]
                    .into_iter()
                    .map(|angle| Screen {
                        lines_per_inch: lpi,
                        angle,
                    })
                    .collect()
            } else {
                vec![Screen {
                    lines_per_inch: lpi,
                    angle: 45.0,
                }]
            };
            Ok(pixmap.to_bitmap(&Halftone::screens(dpi, &screens))?)
        }
    }
}

fn write_pixmap_format<W: Write>(
    pixmap: Pixmap,
    fmt: OutputFormat,
    mono: bool,
    opts: &DirectRasterExtraOpts,
    dpi: f32,
    out: &mut W,
) -> CliResult<Option<Pixmap>> {
    if fmt == OutputFormat::Pkm {
        let mut cmyk_pm = if pixmap.has_alpha() {
            pixmap.to_opaque()?
        } else {
            pixmap
        };
        if cmyk_pm.color_space().kind() != ColorSpaceKind::Cmyk {
            cmyk_pm = cmyk_pm.convert(
                &ColorSpace::device_cmyk(),
                rupdf_color::ColorParams::default(),
            )?;
        }
        let bitmap = halftone_bitmap(&cmyk_pm, opts.halftone, dpi, true)?;
        let samples = bitmap.width() as usize * bitmap.colorants();
        let mut data = Vec::with_capacity(samples * bitmap.height() as usize);
        for row in bitmap.data().chunks_exact(bitmap.stride()) {
            let bits = row
                .iter()
                .flat_map(|byte| (0..8_u32).map(move |i| byte << i));
            data.extend(
                bits.take(samples)
                    .map(|bit| if bit >= 0x80 { 255 } else { 0 }),
            );
        }
        let mut header = ImageData {
            width: bitmap.width(),
            height: bitmap.height(),
            bits_per_component: 8,
            model: SampleModel::Cmyk,
            alpha: AlphaMode::None,
            stride: 0,
            data,
            icc: None,
            dpi: Some(cmyk_pm.resolution()),
            orientation: 1,
        };
        header.stride = header.row_bytes();
        write_image_to_band_encoder(&header, BandFormat::Pkm, out)?;
        return Ok(None);
    }

    if mono || fmt == OutputFormat::Pbm {
        let mut gray_pm = if pixmap.has_alpha() {
            pixmap.to_opaque()?
        } else {
            pixmap
        };
        if !matches!(
            gray_pm.color_space().kind(),
            ColorSpaceKind::Gray | ColorSpaceKind::CalGray
        ) {
            gray_pm = gray_pm.convert(
                &ColorSpace::device_gray(),
                rupdf_color::ColorParams::default(),
            )?;
        }
        let bitmap = halftone_bitmap(&gray_pm, opts.halftone, dpi, false)?;
        let mut img = ImageData {
            width: bitmap.width(),
            height: bitmap.height(),
            bits_per_component: 1,
            model: SampleModel::Gray,
            alpha: AlphaMode::None,
            stride: bitmap.stride(),
            data: bitmap.data().to_vec(),
            icc: None,
            dpi: Some(gray_pm.resolution()),
            orientation: 1,
        };
        img.stride = img.row_bytes();
        match fmt {
            OutputFormat::Png => write_image_to_band_encoder(&img, BandFormat::Png, out)?,
            OutputFormat::Tiff => {
                out.write_all(&tiff(&img)?)?;
            }
            OutputFormat::Pbm | OutputFormat::Pnm | OutputFormat::Pgm | OutputFormat::Ppm => {
                write_image_to_band_encoder(&img, BandFormat::Pnm, out)?;
            }
            _ => {
                return Err(CliError::usage(format!(
                    "monochrome (-c mono) is not supported for {} output",
                    fmt.name()
                )));
            }
        }
        return Ok(None);
    }

    let src_pm = if fmt == OutputFormat::Pgm
        && !matches!(
            pixmap.color_space().kind(),
            ColorSpaceKind::Gray | ColorSpaceKind::CalGray
        ) {
        pixmap.convert(
            &ColorSpace::device_gray(),
            rupdf_color::ColorParams::default(),
        )?
    } else {
        pixmap
    };

    // Fast path for opaque 8-bit PPM (P6) and PGM (P5): zero extra copies or buffers.
    if matches!(
        fmt,
        OutputFormat::Pnm | OutputFormat::Pgm | OutputFormat::Ppm
    ) && !src_pm.has_alpha()
        && src_pm.format().depth == Depth::Eight
    {
        let magic = match (src_pm.color_space().kind(), src_pm.channels()) {
            (ColorSpaceKind::Rgb | ColorSpaceKind::CalRgb, 3) => Some("P6"),
            (ColorSpaceKind::Gray | ColorSpaceKind::CalGray, 1) => Some("P5"),
            _ => None,
        };
        if let Some(magic) = magic {
            write!(
                out,
                "{magic}\n{} {}\n255\n",
                src_pm.width(),
                src_pm.height()
            )?;
            let row_bytes = (src_pm.width() as usize).saturating_mul(src_pm.channels());
            let total = row_bytes.saturating_mul(src_pm.height() as usize);
            if let Samples::Eight(samples) = src_pm.samples()
                && src_pm.stride() == row_bytes
                && samples.len() >= total
            {
                out.write_all(&samples[..total])?;
            } else {
                let area = src_pm.area();
                for y in area.y0..area.y1 {
                    if let Some(row) = src_pm.row_8(y) {
                        out.write_all(row)?;
                    }
                }
            }
            return Ok(Some(src_pm));
        }
    }

    let band_fmt = match fmt {
        OutputFormat::Png => Some(BandFormat::Png),
        OutputFormat::Pnm | OutputFormat::Pgm | OutputFormat::Ppm => Some(BandFormat::Pnm),
        OutputFormat::Pam => Some(BandFormat::Pam),
        OutputFormat::Psd => Some(BandFormat::Psd),
        _ => None,
    };
    if let Some(bf) = band_fmt {
        let header = pixmap_image_header(&src_pm);
        let mut encoder = band_encoder(out, bf, &header)?;
        let mut scratch = Vec::new();
        write_pixmap_rows_to_band_encoder(&src_pm, encoder.as_mut(), &mut scratch)?;
        encoder.finish()?;
        return Ok(Some(src_pm));
    }

    let img = pixmap_into_image_data(src_pm)?;
    let quality = opts.quality.unwrap_or(90);
    let encoded = match fmt {
        OutputFormat::Jpeg => jpeg(&img, quality)?,
        OutputFormat::Jpeg2000 => jpeg2000(
            &img,
            if opts.lossless {
                Jpeg2000Quality::Lossless
            } else {
                Jpeg2000Quality::Lossy(quality)
            },
        )?,
        OutputFormat::Tiff => tiff(&img)?,
        _ => {
            return Err(CliError::runtime(format!(
                "format {} is not a direct raster format",
                fmt.name()
            )));
        }
    };
    out.write_all(&encoded)?;
    Ok(None)
}

fn write_image_to_band_encoder<W: Write>(
    img: &ImageData,
    fmt: BandFormat,
    out: &mut W,
) -> CliResult<()> {
    let mut encoder = band_encoder(out, fmt, img)?;
    let total = img.stride.saturating_mul(img.height as usize);
    if img.stride == img.row_bytes() && img.data.len() == total {
        encoder.write_rows(&img.data)?;
    } else {
        for y in 0..img.height {
            if let Some(row) = img.row(y) {
                encoder.write_rows(row)?;
            }
        }
    }
    encoder.finish()?;
    Ok(())
}

fn write_pixmap_rows_to_band_encoder<E: BandEncoder + ?Sized>(
    pixmap: &Pixmap,
    encoder: &mut E,
    scratch: &mut Vec<u8>,
) -> CliResult<usize> {
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    let channels = pixmap.channels();
    let area = pixmap.area();
    match pixmap.samples() {
        Samples::Eight(samples) => {
            let row_bytes = width.saturating_mul(channels);
            let total = row_bytes.saturating_mul(height);
            if pixmap.stride() == row_bytes && samples.len() >= total {
                encoder.write_rows(&samples[..total])?;
            } else {
                for y in area.y0..area.y1 {
                    if let Some(row) = pixmap.row_8(y) {
                        encoder.write_rows(row)?;
                    }
                }
            }
            Ok(total)
        }
        Samples::Sixteen(_) => {
            let row_bytes = width.saturating_mul(channels).saturating_mul(2);
            let total = row_bytes.saturating_mul(height);
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_16(y) {
                    scratch.clear();
                    scratch.reserve(row_bytes);
                    for &sample in row {
                        scratch.extend_from_slice(&sample.to_be_bytes());
                    }
                    encoder.write_rows(scratch)?;
                }
            }
            Ok(total)
        }
    }
}

const fn format_uses_links(fmt: OutputFormat) -> bool {
    matches!(
        fmt,
        OutputFormat::Pdf
            | OutputFormat::Svg
            | OutputFormat::Html
            | OutputFormat::Xhtml
            | OutputFormat::Docx
            | OutputFormat::Odt
            | OutputFormat::Epub
            | OutputFormat::Pptx
    )
}

const fn is_direct_raster_format(fmt: OutputFormat) -> bool {
    matches!(
        fmt,
        OutputFormat::Png
            | OutputFormat::Jpeg
            | OutputFormat::Jpeg2000
            | OutputFormat::Tiff
            | OutputFormat::Pnm
            | OutputFormat::Pgm
            | OutputFormat::Ppm
            | OutputFormat::Pam
            | OutputFormat::Pbm
            | OutputFormat::Pkm
            | OutputFormat::Psd
    )
}

const fn is_printer_or_cbz_format(fmt: OutputFormat) -> bool {
    matches!(
        fmt,
        OutputFormat::Pcl
            | OutputFormat::Pclm
            | OutputFormat::Pwg
            | OutputFormat::Urf
            | OutputFormat::PostScript
            | OutputFormat::Cbz
    )
}

const fn band_format_for(fmt: OutputFormat, mono: bool) -> Option<BandFormat> {
    match fmt {
        OutputFormat::Png if !mono => Some(BandFormat::Png),
        OutputFormat::Pnm | OutputFormat::Pgm | OutputFormat::Ppm => Some(if mono {
            BandFormat::Pbm
        } else {
            BandFormat::Pnm
        }),
        OutputFormat::Pam => Some(BandFormat::Pam),
        OutputFormat::Pbm => Some(BandFormat::Pbm),
        OutputFormat::Pkm => Some(BandFormat::Pkm),
        OutputFormat::Psd if !mono => Some(BandFormat::Psd),
        _ => None,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "banded post-processing parameters"
)]
fn stream_bands_to_writer<W: Write>(
    renderer: &Renderer,
    list: &DisplayList,
    band_height: u32,
    band_fmt: BandFormat,
    gamma: Option<f32>,
    invert: bool,
    tint: Option<(ColorRgba8, ColorRgba8)>,
    mut sink: W,
) -> CliResult<(u32, u32, usize, usize, bool)> {
    let area = renderer.area(list);
    let total_w = area.width();
    let total_h = area.height();
    let opts = renderer.options();
    let model = match opts.space.kind() {
        ColorSpaceKind::Gray | ColorSpaceKind::CalGray => SampleModel::Gray,
        ColorSpaceKind::Rgb | ColorSpaceKind::CalRgb => SampleModel::Rgb,
        ColorSpaceKind::Cmyk => SampleModel::Cmyk,
        ColorSpaceKind::Lab => SampleModel::Lab,
        _ => SampleModel::Other(opts.space.components().min(255) as u8),
    };
    let alpha = match opts.alpha {
        AlphaChannel::None => AlphaMode::None,
        AlphaChannel::Premultiplied => AlphaMode::Premultiplied,
    };
    let bits_per_component = match opts.depth {
        Depth::Eight => 8,
        Depth::Sixteen => 16,
    };
    let channels = opts.space.components() + usize::from(opts.alpha != AlphaChannel::None);
    let is_color = !matches!(
        opts.space.kind(),
        ColorSpaceKind::Gray | ColorSpaceKind::CalGray
    );
    let mut header = ImageData {
        width: total_w,
        height: total_h,
        bits_per_component,
        model,
        alpha,
        stride: 0,
        data: Vec::new(),
        icc: None,
        dpi: Some(opts.resolution),
        orientation: 1,
    };
    header.stride = header.row_bytes();

    let mut total_bytes = 0_usize;
    let mut enc_err: Option<CliError> = None;
    let mut scratch_row: Vec<u8> = Vec::new();
    {
        let mut encoder = band_encoder(&mut sink, band_fmt, &header)?;
        renderer.render_bands(list, band_height.max(1), |mut band| {
            if let Some(g) = gamma {
                band.gamma(g);
            }
            if invert {
                band.invert();
            }
            if let Some((black, white)) = tint
                && let Err(err) = band.tint(black, white)
            {
                enc_err = Some(err.into());
                return Err(rupdf_render::RenderError::Cancelled);
            }
            match write_pixmap_rows_to_band_encoder(&band, encoder.as_mut(), &mut scratch_row) {
                Ok(n) => {
                    total_bytes = total_bytes.saturating_add(n);
                    Ok(())
                }
                Err(err) => {
                    enc_err = Some(err);
                    Err(rupdf_render::RenderError::Cancelled)
                }
            }
        })?;
        if let Some(err) = enc_err {
            return Err(err);
        }
        encoder.finish()?;
    }
    sink.flush()?;
    Ok((total_w, total_h, channels, total_bytes, is_color))
}

fn is_writer_supported_cs(cs: &str) -> bool {
    matches!(
        cs.trim().to_ascii_lowercase().as_str(),
        "m" | "mono"
            | "g"
            | "gray"
            | "grey"
            | "ga"
            | "grayalpha"
            | "greyalpha"
            | "rgb"
            | "rgba"
            | "rgbalpha"
            | "cmyk"
            | "cmyka"
            | "cmykalpha"
    )
}

fn normalize_writer_cs(cs: &str) -> &str {
    match cs.trim().to_ascii_lowercase().as_str() {
        "m" | "mono" => "mono",
        "g" | "gray" | "grey" | "ga" | "grayalpha" | "greyalpha" => "gray",
        "cmyk" | "cmyka" | "cmykalpha" => "cmyk",
        _ => "rgb",
    }
}

/// Resolves OCR model directories from `-d`, `--models`, `--model-dir`, or `RUPDF_OCR_MODEL_DIR`.
pub(crate) fn resolve_ocr_model_dirs(parsed: &ParsedArgs) -> Vec<PathBuf> {
    resolve_ocr_model_dirs_with_env(parsed, std::env::var_os(OCR_ENV_MODEL_DIR).as_deref())
}

/// Testable implementation of [`resolve_ocr_model_dirs`] accepting an explicit environment value.
pub(crate) fn resolve_ocr_model_dirs_with_env(
    parsed: &ParsedArgs,
    env_val: Option<&std::ffi::OsStr>,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = parsed
        .values('d')
        .iter()
        .chain(parsed.long_values("models").iter())
        .chain(parsed.long_values("model-dir").iter())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();

    if dirs.is_empty()
        && let Some(os_val) = env_val
        && !os_val.is_empty()
    {
        for path in std::env::split_paths(os_val) {
            if !path.as_os_str().is_empty() && !dirs.contains(&path) {
                dirs.push(path);
            }
        }
    }
    dirs
}

/// Loads an optional `TrueType`/`OpenType` font file for OCR template synthesis or invisible text output.
pub(crate) fn load_optional_ocr_font(font_path: Option<&str>) -> CliResult<Option<Font>> {
    let Some(path) = font_path else {
        return Ok(None);
    };
    let font_bytes = fs::read(path)
        .map_err(|err| CliError::runtime(format!("cannot read font {path:?}: {err}")))?;
    Ok(Some(Font::from_bytes(font_bytes.into(), 0)?))
}

/// Parameters controlling CLI OCR engine selection and loading.
pub(crate) struct CliOcrEngineRequest<'a> {
    pub model_dirs: &'a [PathBuf],
    pub language: &'a LanguageSpec,
    pub engine_kind: OcrEngineKind,
    pub explicit_template: bool,
    pub custom_font: Option<&'a Font>,
    pub limits: &'a Limits,
}

fn build_template_ocr_engine(font: Option<&Font>) -> CliResult<Box<dyn OcrEngine>> {
    if let Some(font) = font {
        Ok(Box::new(TemplateOcrEngine::from_font(
            font,
            DEFAULT_LATIN_CHARSET,
        )?))
    } else {
        Ok(Box::new(TemplateOcrEngine::builtin_latin()))
    }
}

/// Builds an OCR engine from configured local `.rten` or `Safetensors` model directories, or fails
/// fast unless the caller explicitly requested [`TemplateOcrEngine`].
pub(crate) fn build_ocr_engine(
    req: &CliOcrEngineRequest<'_>,
) -> CliResult<(Box<dyn OcrEngine>, &'static str)> {
    if req.engine_kind == OcrEngineKind::Template || req.explicit_template {
        return Ok((build_template_ocr_engine(req.custom_font)?, "template"));
    }

    if req.model_dirs.is_empty() {
        if req.engine_kind == OcrEngineKind::Auto && req.custom_font.is_some() {
            return Ok((build_template_ocr_engine(req.custom_font)?, "template"));
        }
        return Err(CliError::runtime(OCR_MODEL_DIR_REQUIRED_ERROR));
    }

    match req.engine_kind {
        OcrEngineKind::Template => unreachable!("handled above"),
        OcrEngineKind::Ocrs => load_ocrs_from_dirs(req.model_dirs, req.language),
        OcrEngineKind::Neural => load_neural_from_dirs(req.model_dirs, req.language, req.limits),
        OcrEngineKind::Auto => {
            let mut partial_rten_err: Option<OcrError> = None;
            for dir in req.model_dirs {
                if OcrsEngine::has_model_files(dir, req.language) {
                    match OcrsEngine::from_dir(dir, req.language) {
                        Ok(engine) => return Ok((Box::new(engine), "ocrs")),
                        Err(err @ OcrError::ModelNotFound { .. }) => {
                            if partial_rten_err.is_none() {
                                partial_rten_err = Some(err);
                            }
                        }
                        Err(err) => return Err(CliError::from(err)),
                    }
                }
            }

            let mut store = ModelStore::new();
            for dir in req.model_dirs {
                store.add_directory(dir);
            }
            match store.load_bundle(req.language, req.limits) {
                Ok(_) => Ok((Box::new(NeuralOcrEngine::new(store)), "neural")),
                Err(OcrError::ModelNotInstalled { .. }) => {
                    if let Some(err) = partial_rten_err {
                        return Err(CliError::runtime(err.to_string()));
                    }
                    load_ocrs_from_dirs(req.model_dirs, req.language)
                }
                Err(err) => Err(CliError::from(err)),
            }
        }
    }
}

fn load_ocrs_from_dirs(
    model_dirs: &[PathBuf],
    language: &LanguageSpec,
) -> CliResult<(Box<dyn OcrEngine>, &'static str)> {
    let mut last_missing: Option<OcrError> = None;
    for dir in model_dirs {
        match OcrsEngine::from_dir(dir, language) {
            Ok(engine) => return Ok((Box::new(engine), "ocrs")),
            Err(err @ OcrError::ModelNotFound { .. }) => {
                last_missing = Some(err);
            }
            Err(err) => return Err(CliError::from(err)),
        }
    }
    match last_missing {
        Some(err) => Err(CliError::runtime(err.to_string())),
        None => Err(CliError::runtime(OCR_MODEL_DIR_REQUIRED_ERROR)),
    }
}

fn load_neural_from_dirs(
    model_dirs: &[PathBuf],
    language: &LanguageSpec,
    limits: &Limits,
) -> CliResult<(Box<dyn OcrEngine>, &'static str)> {
    let mut store = ModelStore::new();
    for dir in model_dirs {
        store.add_directory(dir);
    }
    store.load_bundle(language, limits)?;
    Ok((Box::new(NeuralOcrEngine::new(store)), "neural"))
}

pub(crate) fn run_with_threads<R: Send>(
    threads: Option<usize>,
    work: impl FnOnce() -> R + Send,
) -> R {
    match threads {
        Some(n) if n > 0 => match rayon::ThreadPoolBuilder::new().num_threads(n).build() {
            Ok(pool) => pool.install(work),
            Err(_) => work(),
        },
        _ => work(),
    }
}

fn write_final_bytes(
    io: &mut RunIo<'_>,
    output_path: Option<&str>,
    bytes: &[u8],
    json_mode: bool,
) -> CliResult<()> {
    match output_path {
        Some(p) if is_null_output(p) => Ok(()),
        Some("-") | None => {
            if !json_mode {
                io.stdout.write_all(bytes)?;
                io.stdout.flush()?;
            }
            Ok(())
        }
        Some(path) => {
            let mut out = BufWriter::new(FsFile::create(path)?);
            out.write_all(bytes)?;
            out.flush()?;
            Ok(())
        }
    }
}

fn write_help(io: &mut RunIo<'_>) -> CliResult<()> {
    writeln!(
        io.stdout,
        "Usage: {} draw [options] <file> [pages...]\n\
         \n\
         Render pages to raster, print, vector, office, text, or OCR formats.\n\
         \n\
         Options:\n\
           -o <path>      Output file path (%d/%03d uses 1-based document page number, or '-' for stdout)\n\
           -F <format>    Output format (png, pnm, pgm, ppm, pam, pbm, pkm, psd, jpeg, jp2,\n\
                          tiff, pwg, urf, pcl, pclm, ps, eps, svg, pdf, cbz, txt, flat, html, xhtml,\n\
                          stext, stext.json, md, csv, trace, docx, odt, xlsx, ods, pptx, epub,\n\
                          ocr.txt, ocr.html, ocr.xhtml, ocr.stext, ocr.stext.json, ocr.trace, ocr.pdf)\n\
           -p <password>  Password for encrypted PDF documents\n\
           -r <dpi>       Resolution in DPI (default 72; supports XxY)\n\
           -R <degrees>   Clockwise rotation in degrees\n\
           -w <px>        Target width in pixels\n\
           -h <px>        Target height in pixels\n\
           -f             Fit exact -w and -h without preserving aspect ratio\n\
           -B <height>    Banded rendering strip height in pixels\n\
           -c <space>     Colorspace: mono, gray, grayalpha, rgb, rgbalpha, bgr, bgralpha,\n\
                          cmyk, cmykalpha, or icc:<profile>\n\
           -e <icc>       Proof ICC profile path\n\
           -G <gamma>     Apply gamma correction\n\
           -I             Invert output colors\n\
           -A <bits>      Anti-aliasing level (0=off, 1-8=on, or graphics/text e.g. 0/8)\n\
           -M <0|1|2>     Overprint mode (0=off, 1=simulate [default], 2=spot rendering)\n\
           -N             Disable ICC color management\n\
           -O <options>   Format/device option string (comma, ?query, or JSON)\n\
           -s <mft5>      Show extra stats: m=memory, f=features, t=timings, 5=MD5\n\
           -T <threads>   Number of worker threads for multi-page rendering\n\
           -L             Low-memory banded rendering mode\n\
           -m <bytes>     Memory limit (supports K/M/G suffix)\n\
           -a             Save alpha channel (alias: --alpha)\n\
           -D             Disable display-list tile splitting and render directly to device\n\
           -P             Overlap page display-list interpretation with rendering\n\
           -K             Disable text clipping (-KK disables all clipping and soft masks)\n\
           -b <box>       Page box: MediaBox, CropBox, BleedBox, TrimBox, ArtBox\n\
           -y <cfg>       Select optional content layer configuration\n\
           -Y             List optional content layers to stderr\n\
           -z <layer>     Hide optional content layer(s)\n\
           -Z <layer>     Show optional content layer(s)\n\
           -W <pt>        Reflowable page width in points\n\
           -H <pt>        Reflowable page height in points\n\
           -S <pt>        Reflowable base font size in points\n\
           -U <css>       User CSS file for reflowable documents\n\
           -X             Disable document CSS styles\n\
           --notes <m>    Office slide notes placement: after, slide, or omit\n\
           --tracked-changes <m>  Office tracked changes: accept, reject, or markup\n\
           --include-comments     Include Office document comments\n\
           --include-hidden       Include hidden Office slides/sheets/text\n\
           -t <lang>      OCR language(s), e.g. eng or eng+deu (alias: -l)\n\
           -d <dir>       Local OCR model directory (aliases: --model-dir, --models)\n\
           --template-ocr Explicitly run synthetic offline template OCR without .rten models\n\
           -k <mode>      OCR deskew mode (auto, 0=off)\n\
           --order <mode> Text reading order for text/office outputs: auto, stream, layout, visual, tags\n\
           --keep-hyphens Preserve trailing line-break hyphens without dehyphenating\n\
           --max-form-expansions <N> Override per-page Form XObject expansion limit (default: 1000000)\n\
           --strict-warnings Exit non-zero (3) when any warning is emitted\n\
           -i             Ignore per-page errors and continue\n\
           -q / -v        Quiet / verbose output\n\
           --json         Emit machine-readable JSON summary to stdout",
        io.program
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use rupdf_core::Path as CorePath;
    use rupdf_display::{FillRule, Mask, MaskKind, Paint, Text};

    use super::*;

    #[test]
    fn clip_filter_preserves_outer_kept_clips_and_drops_matching_pops() {
        let mut p = CorePath::new();
        p.rect(Rect::new(10.0, 10.0, 90.0, 90.0));
        let path = Arc::new(p);
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);

        let mut b = DisplayList::builder(bounds);
        // Outer path clip (kept under -K, dropped under -KK).
        b.push(Event::ClipPath {
            path: Arc::clone(&path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
        });
        // Inner text clip (dropped under both -K and -KK).
        b.push(Event::ClipText {
            text: Arc::new(Text::default()),
            transform: Matrix::IDENTITY,
        });
        b.push(Event::FillPath {
            path: Arc::clone(&path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::gray(0.2),
        });
        // Pops inner ClipText.
        b.push(Event::PopClip);
        b.push(Event::FillPath {
            path: Arc::clone(&path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::gray(0.5),
        });
        // Pops outer ClipPath.
        b.push(Event::PopClip);
        let list = b.finish();

        let filtered_k = filter_display_list_clips(&list, ClipFilter::DropTextClips);
        let events_k: Vec<&Event> = filtered_k.events().collect();
        // Expect: ClipPath, FillPath, FillPath, PopClip (exact 4 events, outer ClipPath stays open across both FillPaths!).
        assert_eq!(events_k.len(), 4);
        assert!(matches!(events_k[0], Event::ClipPath { .. }));
        assert!(matches!(events_k[1], Event::FillPath { .. }));
        assert!(matches!(events_k[2], Event::FillPath { .. }));
        assert!(matches!(events_k[3], Event::PopClip));

        // Now add a soft mask (BeginMask .. EndMask .. PopClip) and test -KK.
        let mut bm = DisplayList::builder(bounds);
        bm.push(Event::BeginMask(Arc::new(Mask {
            area: bounds,
            transform: Matrix::IDENTITY,
            kind: MaskKind::Alpha,
            transfer: None,
        })));
        bm.push(Event::ClipPath {
            path: Arc::clone(&path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
        });
        bm.push(Event::FillPath {
            path: Arc::clone(&path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::gray(1.0),
        });
        bm.push(Event::PopClip);
        bm.push(Event::EndMask);
        // Visible page fill beneath the soft mask:
        bm.push(Event::FillPath {
            path: Arc::clone(&path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::gray(0.0),
        });
        // Soft mask's matching PopClip:
        bm.push(Event::PopClip);
        let mask_list = bm.finish();

        let filtered_kk = filter_display_list_clips(&mask_list, ClipFilter::DropAllClips);
        let events_kk: Vec<&Event> = filtered_kk.events().collect();
        assert_eq!(events_kk.len(), 1);
        assert!(matches!(events_kk[0], Event::FillPath { .. }));
    }

    #[test]
    fn streaming_md5_matches_one_shot_across_block_boundaries() {
        for len in [0_usize, 1, 55, 56, 63, 64, 65, 128, 1029] {
            let data: Vec<u8> = (0..len)
                .map(|i| (i.wrapping_mul(37) ^ 0x5A) as u8)
                .collect();
            let mut hasher = Md5Hasher::new();
            for chunk in data.chunks(13) {
                hasher.update(chunk);
            }
            assert_eq!(hasher.finalize(), md5(&data), "mismatch at len={len}");
        }
    }

    #[test]
    fn resolve_draw_page_path_uses_actual_document_page_numbers_for_patterns() {
        let pat = PagePattern::new("out/page-%d.png");
        assert!(path_has_page_pattern(&pat, "out/page-%d.png"));
        assert_eq!(
            resolve_draw_page_path(&pat, "out/page-%d.png", 0, 37, 2),
            PathBuf::from("out/page-38.png")
        );
        assert_eq!(
            resolve_draw_page_path(&pat, "out/page-%d.png", 1, 38, 2),
            PathBuf::from("out/page-39.png")
        );

        let padded = PagePattern::new("band-%03d.png");
        assert_eq!(
            resolve_draw_page_path(&padded, "band-%03d.png", 0, 37, 1),
            PathBuf::from("band-038.png")
        );

        // Non-pattern path for a single selected page writes to the exact requested path.
        let literal = PagePattern::new("single.png");
        assert!(!path_has_page_pattern(&literal, "single.png"));
        assert_eq!(
            resolve_draw_page_path(&literal, "single.png", 0, 37, 1),
            PathBuf::from("single.png")
        );
    }

    #[test]
    fn heavy_first_scheduler_and_band_split_preserve_order_and_exact_pixels() {
        // 1. Heavier pages start first; equal-weight pages preserve ascending seq order.
        let indexed = [(0, 0), (1, 1), (2, 2), (3, 3)];
        let weights = [1_000, 1_000, 90_000, 15_000];
        let scheduled = schedule_pages_heavy_first(&indexed, &weights);
        assert_eq!(
            scheduled,
            vec![(2, 2, 90_000), (3, 3, 15_000), (0, 0, 1_000), (1, 1, 1_000)]
        );

        // 2. Horizontal band partitioning covers the full height without gaps or overlap.
        let full = IntRect::new(0, 0, 200, 303);
        let rects = compute_horizontal_bands(full, 4);
        assert_eq!(rects.len(), 4);
        assert_eq!(rects[0].y0, 0);
        assert_eq!(rects.last().expect("last band").y1, 303);
        for pair in rects.windows(2) {
            assert_eq!(pair[0].y1, pair[1].y0);
        }

        // 3. Band-split parallel slices assemble to pixel-for-pixel identical output vs whole render.
        let bounds = Rect::new(0.0, 0.0, 120.0, 180.0);
        let mut builder = DisplayList::builder(bounds);
        for i in 0..80 {
            let mut p = CorePath::new();
            let y = (i as f32) * 2.1;
            p.rect(Rect::new((i % 7) as f32 * 12.0, y, 105.0, y + 6.5));
            builder.push(Event::FillPath {
                path: Arc::new(p),
                rule: FillRule::NonZero,
                transform: Matrix::IDENTITY,
                paint: Paint::rgb(
                    ((i * 19) % 255) as f32 / 255.0,
                    ((i * 43) % 255) as f32 / 255.0,
                    ((i * 71) % 255) as f32 / 255.0,
                )
                .with_alpha(0.75),
            });
        }
        let list = Arc::new(builder.finish());
        let mut opts = RenderOptions::for_resolution(144.0);
        opts.splitting = Splitting::Whole;
        let renderer = Renderer::new(opts);
        let whole = renderer.render(&list).expect("whole render");

        let area = renderer.area(&list);
        let mut scratch = RenderScratch::default();
        let bands: Vec<Option<Pixmap>> = compute_horizontal_bands(area, 4)
            .into_iter()
            .map(|r| {
                Some(render_band_slice(&renderer, &list, r, &mut scratch).expect("band render"))
            })
            .collect();
        let mut reuse = None;
        let assembled = assemble_band_pixmaps(
            area,
            bands,
            renderer.options().limits.max_bitmap,
            &mut reuse,
        )
        .expect("assemble bands");
        assert_eq!(pixmap_md5(&assembled), pixmap_md5(&whole));
        assert!(assembled == whole);

        // 4. Heavy outlier detection triggers immediate band splitting for giant pages without
        //    splitting uniform-weight documents prematurely.
        assert_eq!(compute_median_weight(&[2_000, 3_000, 200_000]), 3_000);
        assert!(is_heavy_outlier_page(200_000, 3_000));
        assert!(!is_heavy_outlier_page(6_000, 3_000));
        assert!(!is_heavy_outlier_page(40_000, 30_000));
    }
}
