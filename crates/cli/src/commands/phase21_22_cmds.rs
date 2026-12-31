//! Phase 21 & 22 CLI subcommands:
//!
//! - `edit`: page object inspection/editing, find-and-replace text, text/HTML/image insertion,
//!   auto-detected web links, optional content layers (`OCG`), and missing-font embedding/replacement.
//! - `template`: `HTML` and `DOCX` Mustache-style template rendering from `JSON` data.
//! - `pdfx`: `PDF/X-1a`, `PDF/X-3`, and `PDF/X-4` prepress preparation.
//! - `intel`: document intelligence (layout classification, chart-to-table extraction, key-value
//!   extraction, and `MathML` formula extraction).
//! - `xfa`: `XFA` form field listing, datasets `XML` export, and `HTML`/`PDF` rendering.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rupdf::{
    Document, InsertTextOptions, OpenOptions, add_detected_web_links, insert_htmlbox, insert_image,
    insert_text,
};
use rupdf_core::{Matrix, Point, Rect};
use rupdf_display::{Destination, DestinationView};
use rupdf_font::{Font, FontLibrary};
use rupdf_ocr::{LayoutClassifier, extract_charts_from_display_list, extract_key_value_pairs};
use rupdf_pdf::content::{
    CaseSensitivity, Layers, PageEditor, PageObjectColor, PageObjectId, TextReflowMode,
    TextReplaceOptions,
};
use rupdf_pdf::interactive::Form;
use rupdf_pdf::protect::{
    DeleteLayerMode, LayerDefaultVisibility, LayerLockPolicy, LayerSpec,
    assign_page_content_to_layer, create_layer, delete_layer, embed_missing_fonts,
    named_destinations, page_labels, remove_named_destination, rename_layer, replace_font,
    set_layer_default_visibility, set_named_destination, set_page_labels,
};
use rupdf_pdf::syntax::write::{WriteOptions, save, write as write_pdf_bytes};
use rupdf_pdf::syntax::{File, LabelRange, LabelStyle, ObjRef, OpenOptions as PdfOpenOptions};
use rupdf_pdf::writer::{
    PdfBuilder, PdfWriteOptions, PdfXLevel, PdfXOptions, StandardFont, Trapped, convert_document,
    prepare_pdfx,
};
use rupdf_reflow::{
    OpenOptions as ReflowOpenOptions, TemplateValue, XfaDocument, render_docx_template_value,
    render_html_template_value,
};
use rupdf_stext::{StextOptions, TextPage, extract_mathml_from_page};
use serde_json::{Value, json};

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::commands::assemble_cmds::extract_subaction;
use crate::error::{CliError, CliResult};
use crate::output_fmt::{
    RunIo, apply_parsed_resource_dirs, build_font_library, merged_resource_dirs,
    page_options_for_text, page_options_with_form_limit, resolve_max_form_expansions,
    write_output_bytes,
};
use crate::pages::parse_page_ranges;

// =========================================================================
// edit
// =========================================================================

/// Runs `rupdf edit <subcommand> [options] <input.pdf>`.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, unreadable input, or PDF editing failures.
pub(crate) fn run_edit(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let (action_opt, forwarded) = extract_subaction(args);
    let Some(subcmd) = action_opt else {
        write_edit_help(io)?;
        return Ok(());
    };
    if matches!(subcmd.as_str(), "-h" | "--help" | "help") {
        write_edit_help(io)?;
        return Ok(());
    }

    match subcmd.as_str() {
        "objects" => run_edit_objects(&forwarded, io),
        "replace-text" => run_edit_replace_text(&forwarded, io),
        "insert-text" => run_edit_insert_text(&forwarded, io),
        "insert-html" => run_edit_insert_html(&forwarded, io),
        "insert-image" => run_edit_insert_image(&forwarded, io),
        "autolink" => run_edit_autolink(&forwarded, io),
        "layers" => run_edit_layers(&forwarded, io),
        "embed-fonts" => run_edit_embed_fonts(&forwarded, io),
        "page-labels" => run_edit_page_labels(&forwarded, io),
        "named-dest" => run_edit_named_dest(&forwarded, io),
        other => Err(CliError::usage(format!(
            "unknown edit subcommand {other:?}; expected objects, replace-text, insert-text, insert-html, insert-image, autolink, layers, embed-fonts, page-labels, or named-dest"
        ))),
    }
}

fn open_pdf_file(path: &str, password: Option<&str>) -> CliResult<File> {
    let raw: Arc<[u8]> = fs::read(path)?.into();
    let file = File::open(
        raw,
        &PdfOpenOptions {
            password: password.map(str::to_owned),
            ..PdfOpenOptions::default()
        },
    )?;
    Ok(file)
}

fn parse_one_based_page(raw: Option<&str>, page_count: usize) -> CliResult<usize> {
    let p = match raw {
        None => 1_usize,
        Some(s) => s
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&n| n >= 1)
            .ok_or_else(|| {
                CliError::usage(format!("invalid --page {s:?}; expected 1-based page"))
            })?,
    };
    if p > page_count {
        return Err(CliError::usage(format!(
            "page {p} is out of range (document has {page_count} pages)"
        )));
    }
    Ok(p - 1)
}

fn parse_rect_arg(raw: &str, flag: &str) -> CliResult<Rect> {
    let parts: Vec<f32> = raw
        .split(',')
        .map(|s| {
            s.trim()
                .parse::<f32>()
                .map_err(|_| CliError::usage(format!("invalid float in {flag} {raw:?}")))
        })
        .collect::<CliResult<Vec<_>>>()?;
    if parts.len() != 4 {
        return Err(CliError::usage(format!(
            "invalid {flag} {raw:?}; expected x0,y0,x1,y1"
        )));
    }
    Ok(Rect::new(parts[0], parts[1], parts[2], parts[3]))
}

fn parse_hex_rgb_f32(raw: &str) -> CliResult<[f32; 3]> {
    let s = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CliError::usage(format!(
            "invalid hex color {raw:?}; expected #RRGGBB"
        )));
    }
    let r = u8::from_str_radix(&s[0..2], 16)
        .map_err(|_| CliError::usage(format!("invalid hex color {raw:?}")))?;
    let g = u8::from_str_radix(&s[2..4], 16)
        .map_err(|_| CliError::usage(format!("invalid hex color {raw:?}")))?;
    let b = u8::from_str_radix(&s[4..6], 16)
        .map_err(|_| CliError::usage(format!("invalid hex color {raw:?}")))?;
    Ok([
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    ])
}

fn parse_standard_font(name: &str) -> CliResult<StandardFont> {
    match name.trim().to_ascii_lowercase().as_str() {
        "helvetica" | "helv" => Ok(StandardFont::Helvetica),
        "helvetica-bold" | "helv-bold" => Ok(StandardFont::HelveticaBold),
        "helvetica-oblique" | "helvetica-italic" => Ok(StandardFont::HelveticaOblique),
        "helvetica-boldoblique" | "helvetica-bold-italic" => Ok(StandardFont::HelveticaBoldOblique),
        "times" | "times-roman" => Ok(StandardFont::TimesRoman),
        "times-bold" => Ok(StandardFont::TimesBold),
        "times-italic" => Ok(StandardFont::TimesItalic),
        "times-bolditalic" | "times-bold-italic" => Ok(StandardFont::TimesBoldItalic),
        "courier" | "cour" => Ok(StandardFont::Courier),
        "courier-bold" => Ok(StandardFont::CourierBold),
        "courier-oblique" | "courier-italic" => Ok(StandardFont::CourierOblique),
        "courier-boldoblique" | "courier-bold-italic" => Ok(StandardFont::CourierBoldOblique),
        "symbol" => Ok(StandardFont::Symbol),
        "zapfdingbats" | "dingbats" => Ok(StandardFont::ZapfDingbats),
        other => Err(CliError::usage(format!(
            "unknown Standard 14 font {other:?}"
        ))),
    }
}

fn load_inline_or_file(raw: &str) -> CliResult<String> {
    if let Some(path) = raw.strip_prefix('@') {
        fs::read_to_string(path)
            .map_err(|err| CliError::runtime(format!("cannot read file {path:?}: {err}")))
    } else {
        Ok(raw.to_owned())
    }
}

fn run_edit_objects(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("page"),
            LongFlag::value("delete"),
            LongFlag::value("translate"),
            LongFlag::value("recolor"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit objects [options] <input.pdf>\n\
             \n\
             Inspect or transform painted content objects on a page.\n\
             \n\
             Options:\n\
               --page <N>                1-based page number (default 1)\n\
               --delete <id>             Delete object ID (repeatable)\n\
               --translate <id:dx,dy>    Translate object ID by (dx, dy) pt (repeatable)\n\
               --recolor <id:#RRGGBB>    Recolor object ID to RGB hex (repeatable)\n\
               -o, --output <out.pdf>    Output PDF path when modifying\n\
               -p, --password <pw>       Password for encrypted PDF\n\
               --json                    Emit JSON object list",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let pw = parsed.value('p').or_else(|| parsed.long_value("password"));
    let file = open_pdf_file(input, pw)?;
    let page_idx = parse_one_based_page(parsed.long_value("page"), file.page_count())?;
    let mut editor = PageEditor::open(&file, page_idx)?;

    let mut modified = false;
    for raw_t in parsed.long_values("translate") {
        let Some((id_s, xy_s)) = raw_t.split_once(':') else {
            return Err(CliError::usage(format!(
                "invalid --translate {raw_t:?}; expected <id:dx,dy>"
            )));
        };
        let id: u32 = id_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid object id {id_s:?}")))?;
        let Some((dx_s, dy_s)) = xy_s.split_once(',') else {
            return Err(CliError::usage(format!(
                "invalid --translate {raw_t:?}; expected <id:dx,dy>"
            )));
        };
        let dx: f32 = dx_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid dx {dx_s:?}")))?;
        let dy: f32 = dy_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid dy {dy_s:?}")))?;
        editor.transform_object(PageObjectId(id), Matrix::translate(dx, dy))?;
        modified = true;
    }

    for raw_c in parsed.long_values("recolor") {
        let Some((id_s, hex_s)) = raw_c.split_once(':') else {
            return Err(CliError::usage(format!(
                "invalid --recolor {raw_c:?}; expected <id:#RRGGBB>"
            )));
        };
        let id: u32 = id_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid object id {id_s:?}")))?;
        let [r, g, b] = parse_hex_rgb_f32(hex_s)?;
        editor.recolor_object(PageObjectId(id), PageObjectColor::Rgb(r, g, b))?;
        modified = true;
    }

    for raw_d in parsed.long_values("delete") {
        let id: u32 = raw_d
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid --delete object id {raw_d:?}")))?;
        editor.delete_object(PageObjectId(id))?;
        modified = true;
    }

    let output_path = if modified {
        let dest = parsed
            .value('o')
            .or_else(|| parsed.long_value("output"))
            .unwrap_or("edited.pdf");
        let updated = editor.commit()?;
        save(&updated, dest, &WriteOptions::default())?;
        Some(dest.to_owned())
    } else {
        None
    };

    let objs: Vec<Value> = editor
        .objects()
        .iter()
        .map(|o| {
            json!({
                "id": o.id.0,
                "kind": format!("{:?}", o.kind),
                "bounds": [o.bounds.x0, o.bounds.y0, o.bounds.x1, o.bounds.y1],
                "text": o.text,
                "resource": o.resource_name,
            })
        })
        .collect();

    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "objects",
            "input": input,
            "page": page_idx + 1,
            "modified": modified,
            "output": output_path,
            "objects": objs,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Page {} objects ({}):",
            page_idx + 1,
            editor.objects().len()
        )?;
        for o in editor.objects() {
            writeln!(
                io.stdout,
                "  #{:<4} {:8?} [{:.1},{:.1},{:.1},{:.1}] {}",
                o.id.0,
                o.kind,
                o.bounds.x0,
                o.bounds.y0,
                o.bounds.x1,
                o.bounds.y1,
                o.text
                    .as_deref()
                    .unwrap_or(o.resource_name.as_deref().unwrap_or(""))
            )?;
        }
        if let Some(dest) = output_path {
            writeln!(io.stdout, "Saved -> {dest}")?;
        }
    }
    Ok(())
}

fn run_edit_replace_text(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("find"),
            LongFlag::value("replace"),
            LongFlag::value("pages"),
            LongFlag::switch("ignore-case"),
            LongFlag::switch("single-line"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit replace-text --find <old> --replace <new> [--pages <range>] [-o <out.pdf>] <input.pdf>\n\
             \n\
             Find and replace text across PDF pages with optional line reflow.\n\
             \n\
             Options:\n\
               --find <text>          Text to search for (required)\n\
               --replace <text>       Replacement text (required)\n\
               --pages <range>        1-based page range to edit (e.g. 1, 2-5,10; default: all pages)\n\
               --ignore-case          Match --find text case-insensitively\n\
               --single-line          Replace on a single line without multi-line paragraph reflow\n\
               -o, --output <out.pdf> Output PDF path (default: edited.pdf)\n\
               -p, --password <pw>    Password for encrypted PDFs\n\
               --json                 Emit machine-readable JSON summary",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let find = parsed
        .long_value("find")
        .ok_or_else(|| CliError::usage("edit replace-text requires --find <text>"))?;
    let replacement = parsed
        .long_value("replace")
        .ok_or_else(|| CliError::usage("edit replace-text requires --replace <text>"))?;
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("edited.pdf");

    let mut file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let pages = match parsed.long_value("pages") {
        Some(ps) => parse_page_ranges(&[ps.to_owned()], file.page_count())?,
        None => (0..file.page_count()).collect(),
    };

    let mut opts = TextReplaceOptions::default();
    if parsed.has_long("ignore-case") {
        opts.case = CaseSensitivity::Insensitive;
    }
    if parsed.has_long("single-line") {
        opts.reflow = TextReflowMode::SingleLine;
    }

    let mut total_occurrences = 0_usize;
    let mut total_objects = 0_usize;
    let mut total_reflowed = 0_usize;
    for page_idx in pages {
        let mut editor = PageEditor::open(&file, page_idx)?;
        let report = editor.find_and_replace_text(find, replacement, &opts)?;
        if report.occurrences_replaced > 0 {
            total_occurrences += report.occurrences_replaced;
            total_objects += report.objects_modified;
            total_reflowed += report.lines_reflowed;
            file = editor.commit()?;
        }
    }

    save(&file, output_path, &WriteOptions::default())?;
    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "replace-text",
            "input": input,
            "output": output_path,
            "occurrences_replaced": total_occurrences,
            "objects_modified": total_objects,
            "lines_reflowed": total_reflowed,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Replaced {total_occurrences} occurrence(s) across {total_objects} object(s) -> {output_path}"
        )?;
    }
    Ok(())
}

fn run_edit_insert_text(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("page"),
            LongFlag::value("text"),
            LongFlag::value("x"),
            LongFlag::value("y"),
            LongFlag::value("size"),
            LongFlag::value("font"),
            LongFlag::value("color"),
            LongFlag::value("max-width"),
            LongFlag::value("line-height"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit insert-text --text <str> --x <pt> --y <pt> [--size <pt>] [--page <N>] [-o <out.pdf>] <input.pdf>",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let text = parsed
        .long_value("text")
        .ok_or_else(|| CliError::usage("edit insert-text requires --text <str>"))?;
    let x: f32 = parsed
        .long_value("x")
        .unwrap_or("72")
        .parse()
        .map_err(|_| CliError::usage("invalid --x coordinate"))?;
    let y: f32 = parsed
        .long_value("y")
        .unwrap_or("72")
        .parse()
        .map_err(|_| CliError::usage("invalid --y coordinate"))?;
    let size: f32 = parsed
        .long_value("size")
        .unwrap_or("12")
        .parse()
        .map_err(|_| CliError::usage("invalid --size font size"))?;
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("edited.pdf");

    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let page_idx = parse_one_based_page(parsed.long_value("page"), file.page_count())?;

    let mut opts = InsertTextOptions::new(text, Point::new(x, y), size);
    if let Some(font_name) = parsed.long_value("font") {
        opts = opts.with_standard_font(parse_standard_font(font_name)?);
    }
    if let Some(hex) = parsed.long_value("color") {
        let [r, g, b] = parse_hex_rgb_f32(hex)?;
        opts = opts.with_color(r, g, b);
    }
    if let Some(mw) = parsed.long_value("max-width") {
        let w: f32 = mw
            .parse()
            .map_err(|_| CliError::usage(format!("invalid --max-width {mw:?}")))?;
        opts = opts.with_max_width(w);
    }
    if let Some(lh) = parsed.long_value("line-height") {
        let h: f32 = lh
            .parse()
            .map_err(|_| CliError::usage(format!("invalid --line-height {lh:?}")))?;
        opts = opts.with_line_height(h);
    }

    let updated = insert_text(&file, page_idx, &opts)?;
    save(&updated, output_path, &WriteOptions::default())?;
    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "insert-text",
            "input": input,
            "output": output_path,
            "page": page_idx + 1,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Inserted text on page {} -> {output_path}",
            page_idx + 1
        )?;
    }
    Ok(())
}

fn run_edit_insert_html(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("page"),
            LongFlag::value("html"),
            LongFlag::value("css"),
            LongFlag::value("rect"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit insert-html --html <html|@file> --rect <x0,y0,x1,y1> [--css <css|@file>] [--page <N>] [-o <out.pdf>] <input.pdf>",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let html_raw = parsed
        .long_value("html")
        .ok_or_else(|| CliError::usage("edit insert-html requires --html <html|@file>"))?;
    let html = load_inline_or_file(html_raw)?;
    let css = parsed
        .long_value("css")
        .map(load_inline_or_file)
        .transpose()?;
    let rect_raw = parsed
        .long_value("rect")
        .ok_or_else(|| CliError::usage("edit insert-html requires --rect <x0,y0,x1,y1>"))?;
    let rect = parse_rect_arg(rect_raw, "--rect")?;
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("edited.pdf");

    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let page_idx = parse_one_based_page(parsed.long_value("page"), file.page_count())?;
    let updated = insert_htmlbox(&file, page_idx, rect, &html, css.as_deref())?;
    save(&updated, output_path, &WriteOptions::default())?;

    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "insert-html",
            "input": input,
            "output": output_path,
            "page": page_idx + 1,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Inserted HTML box on page {} -> {output_path}",
            page_idx + 1
        )?;
    }
    Ok(())
}

fn run_edit_insert_image(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("page"),
            LongFlag::value("image"),
            LongFlag::value("rect"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit insert-image --image <path> --rect <x0,y0,x1,y1> [--page <N>] [-o <out.pdf>] <input.pdf>",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let image_path = parsed
        .long_value("image")
        .ok_or_else(|| CliError::usage("edit insert-image requires --image <path>"))?;
    let rect_raw = parsed
        .long_value("rect")
        .ok_or_else(|| CliError::usage("edit insert-image requires --rect <x0,y0,x1,y1>"))?;
    let rect = parse_rect_arg(rect_raw, "--rect")?;
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("edited.pdf");

    let img_bytes = fs::read(image_path)
        .map_err(|err| CliError::runtime(format!("cannot read image {image_path:?}: {err}")))?;
    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let page_idx = parse_one_based_page(parsed.long_value("page"), file.page_count())?;
    let updated = insert_image(&file, page_idx, rect, &img_bytes)?;
    save(&updated, output_path, &WriteOptions::default())?;

    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "insert-image",
            "input": input,
            "output": output_path,
            "page": page_idx + 1,
            "image": image_path,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Inserted image {image_path} on page {} -> {output_path}",
            page_idx + 1
        )?;
    }
    Ok(())
}

fn run_edit_autolink(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[LongFlag::value("password"), LongFlag::value("output")],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit autolink [-o <out.pdf>] <input.pdf>",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("autolinked.pdf");
    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let (updated, added) = add_detected_web_links(&file)?;
    save(&updated, output_path, &WriteOptions::default())?;

    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "autolink",
            "input": input,
            "output": output_path,
            "links_added": added,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Added {added} detected web link(s) -> {output_path}"
        )?;
    }
    Ok(())
}

fn run_edit_layers(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("create"),
            LongFlag::switch("hidden"),
            LongFlag::switch("locked"),
            LongFlag::value("rename"),
            LongFlag::value("show"),
            LongFlag::value("hide"),
            LongFlag::value("assign"),
            LongFlag::value("delete"),
            LongFlag::switch("remove-content"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit layers [options] <input.pdf>\n\
             \n\
             Inspect or edit Optional Content Group (OCG) layers.\n\
             \n\
             Options:\n\
               --create <name>                 Create a new OCG layer\n\
               --hidden                        Start newly created layer hidden\n\
               --locked                        Lock newly created layer\n\
               --rename <obj_num=new_name>     Rename existing layer\n\
               --show <obj_num>                Set layer default visibility ON\n\
               --hide <obj_num>                Set layer default visibility OFF\n\
               --assign <page:obj_num:oc_name> Wrap page content in layer\n\
               --delete <obj_num>              Delete layer (--remove-content drops content)\n\
               -o, --output <out.pdf>          Output PDF path when modifying",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let mut file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let mut modified = false;
    let mut created_id: Option<u32> = None;

    if let Some(name) = parsed.long_value("create") {
        let mut spec = LayerSpec::new(name);
        if parsed.has_long("hidden") {
            spec = spec.with_visibility(LayerDefaultVisibility::Off);
        }
        if parsed.has_long("locked") {
            spec = spec.with_lock(LayerLockPolicy::Locked);
        }
        let (updated, id) = create_layer(&file, &spec)?;
        file = updated;
        created_id = Some(id.number);
        modified = true;
    }

    if let Some(ren) = parsed.long_value("rename") {
        let Some((id_s, new_name)) = ren.split_once('=') else {
            return Err(CliError::usage(format!(
                "invalid --rename {ren:?}; expected <obj_num=new_name>"
            )));
        };
        let num: u32 = id_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid layer object number {id_s:?}")))?;
        file = rename_layer(&file, ObjRef::new(num, 0), new_name)?;
        modified = true;
    }

    if let Some(id_s) = parsed.long_value("show") {
        let num: u32 = id_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid --show object number {id_s:?}")))?;
        file =
            set_layer_default_visibility(&file, ObjRef::new(num, 0), LayerDefaultVisibility::On)?;
        modified = true;
    }

    if let Some(id_s) = parsed.long_value("hide") {
        let num: u32 = id_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid --hide object number {id_s:?}")))?;
        file =
            set_layer_default_visibility(&file, ObjRef::new(num, 0), LayerDefaultVisibility::Off)?;
        modified = true;
    }

    if let Some(assign) = parsed.long_value("assign") {
        let parts: Vec<&str> = assign.split(':').collect();
        if parts.len() != 3 {
            return Err(CliError::usage(format!(
                "invalid --assign {assign:?}; expected <page:obj_num:oc_name>"
            )));
        }
        let page_idx = parse_one_based_page(Some(parts[0]), file.page_count())?;
        let num: u32 = parts[1]
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid layer object number {:?}", parts[1])))?;
        file = assign_page_content_to_layer(&file, page_idx, ObjRef::new(num, 0), parts[2])?;
        modified = true;
    }

    if let Some(id_s) = parsed.long_value("delete") {
        let num: u32 = id_s
            .trim()
            .parse()
            .map_err(|_| CliError::usage(format!("invalid --delete object number {id_s:?}")))?;
        let mode = if parsed.has_long("remove-content") {
            DeleteLayerMode::RemoveContent
        } else {
            DeleteLayerMode::KeepContent
        };
        file = delete_layer(&file, ObjRef::new(num, 0), mode)?;
        modified = true;
    }

    let output_path = if modified {
        let dest = parsed
            .value('o')
            .or_else(|| parsed.long_value("output"))
            .unwrap_or("layers.pdf");
        save(&file, dest, &WriteOptions::default())?;
        Some(dest.to_owned())
    } else {
        None
    };

    let layers = Layers::read(&file);
    let layer_items: Vec<Value> = layers
        .layers()
        .iter()
        .map(|l| {
            json!({
                "object": l.id.number,
                "name": l.name,
            })
        })
        .collect();

    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "layers",
            "input": input,
            "modified": modified,
            "created_object": created_id,
            "output": output_path,
            "layers": layer_items,
        }))?;
    } else {
        writeln!(io.stdout, "Layers ({}):", layers.layers().len())?;
        for l in layers.layers() {
            writeln!(io.stdout, "  obj {}: {}", l.id.number, l.name)?;
        }
        if let Some(dest) = output_path {
            writeln!(io.stdout, "Saved -> {dest}")?;
        }
    }
    Ok(())
}

fn run_edit_embed_fonts(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("replace"),
            LongFlag::value("font-dir"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit embed-fonts [--replace <FontName=path.ttf>] [--font-dir <dir>] [-o <out.pdf>] <input.pdf>",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("embedded.pdf");
    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;

    let (updated, report) = if let Some(rep_spec) = parsed.long_value("replace") {
        let Some((font_name, font_path)) = rep_spec.split_once('=') else {
            return Err(CliError::usage(format!(
                "invalid --replace {rep_spec:?}; expected <FontName=path.ttf>"
            )));
        };
        let raw_font: Arc<[u8]> = fs::read(font_path)?.into();
        let font = Font::from_bytes(raw_font, 0)?;
        replace_font(&file, font_name, &font)?
    } else {
        let font_dirs: Vec<PathBuf> =
            merged_resource_dirs(&io.font_dirs, parsed.long_values("font-dir"))
                .into_iter()
                .map(PathBuf::from)
                .collect();
        let fonts = if font_dirs.is_empty() {
            Arc::new(FontLibrary::bundled().with_system_fonts())
        } else {
            build_font_library(&font_dirs)?
        };
        embed_missing_fonts(&file, &fonts)?
    };

    save(&updated, output_path, &WriteOptions::default())?;
    if json_mode {
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "embed-fonts",
            "input": input,
            "output": output_path,
            "fonts_inspected": report.fonts_inspected,
            "fonts_embedded": report.fonts_embedded,
            "fonts_replaced": report.fonts_replaced,
            "embedded_names": report.embedded_names,
            "missing_names": report.missing_names,
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Fonts inspected={}, embedded={}, replaced={} -> {output_path}",
            report.fonts_inspected, report.fonts_embedded, report.fonts_replaced
        )?;
    }
    Ok(())
}

fn run_edit_page_labels(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::switch("list"),
            LongFlag::switch("clear"),
            LongFlag::value("range"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit page-labels [--list] [--clear] [--range <page:style[:prefix[:start]]>] [-o <out.pdf>] <input.pdf>\n\
             \n\
             Styles: decimal (D), upper-roman (R), lower-roman (r), upper-alpha (A), lower-alpha (a), none",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let raw_ranges = parsed.long_values("range");
    let do_clear = parsed.has_long("clear");

    if do_clear && !raw_ranges.is_empty() {
        return Err(CliError::usage(
            "cannot combine --clear with --range in edit page-labels",
        ));
    }

    let mut modified = false;
    let updated = if do_clear {
        modified = true;
        set_page_labels(&file, &[])
    } else if !raw_ranges.is_empty() {
        let mut ranges = Vec::with_capacity(raw_ranges.len());
        for spec_str in raw_ranges {
            ranges.push(parse_label_range_spec(spec_str)?);
        }
        modified = true;
        set_page_labels(&file, &ranges)
    } else {
        file
    };

    let output_path = if modified {
        let dest = parsed
            .value('o')
            .or_else(|| parsed.long_value("output"))
            .unwrap_or("edited.pdf");
        save(&updated, dest, &WriteOptions::default())?;
        Some(dest.to_owned())
    } else {
        None
    };

    let labels = page_labels(&updated);
    if json_mode {
        let items: Vec<Value> = labels
            .iter()
            .map(|r| {
                json!({
                    "first_page": r.first_page + 1,
                    "style": r.style.map(|s| format!("{s:?}")),
                    "prefix": r.prefix,
                    "start": r.start,
                })
            })
            .collect();
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "page-labels",
            "input": input,
            "modified": modified,
            "output": output_path,
            "ranges": items,
        }))?;
    } else {
        writeln!(io.stdout, "Page label ranges ({}):", labels.len())?;
        for r in &labels {
            writeln!(
                io.stdout,
                "  page {}: style={:?} prefix={:?} start={}",
                r.first_page + 1,
                r.style,
                r.prefix,
                r.start
            )?;
        }
        if let Some(dest) = output_path {
            writeln!(io.stdout, "Saved -> {dest}")?;
        }
    }
    Ok(())
}

fn parse_label_range_spec(spec: &str) -> CliResult<LabelRange> {
    let parts: Vec<&str> = spec.splitn(4, ':').collect();
    if parts.len() < 2 {
        return Err(CliError::usage(format!(
            "invalid --range {spec:?}; expected <1-based-page:style[:prefix[:start]]>"
        )));
    }
    let page_1: usize = parts[0]
        .trim()
        .parse()
        .ok()
        .filter(|&p| p >= 1)
        .ok_or_else(|| CliError::usage(format!("invalid page in --range {spec:?}")))?;
    let style = match parts[1].trim() {
        "D" | "decimal" | "arabic" => Some(LabelStyle::Decimal),
        "R" | "upper-roman" | "roman-upper" => Some(LabelStyle::UpperRoman),
        "r" | "lower-roman" | "roman-lower" | "roman" => Some(LabelStyle::LowerRoman),
        "A" | "upper-alpha" | "upper-letters" => Some(LabelStyle::UpperLetters),
        "a" | "lower-alpha" | "lower-letters" | "alpha" => Some(LabelStyle::LowerLetters),
        "" | "none" => None,
        other => {
            return Err(CliError::usage(format!(
                "unknown page label style {other:?}; expected decimal, upper-roman, lower-roman, upper-alpha, lower-alpha, or none"
            )));
        }
    };
    let prefix = parts.get(2).copied().unwrap_or("").to_owned();
    let start: u32 =
        match parts.get(3).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            Some(raw) => raw.parse().ok().filter(|&n| n >= 1).ok_or_else(|| {
                CliError::usage(format!("invalid start number in --range {spec:?}"))
            })?,
            None => 1,
        };
    Ok(LabelRange {
        first_page: page_1 - 1,
        style,
        prefix,
        start,
    })
}

fn run_edit_named_dest(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::switch("list"),
            LongFlag::value("set"),
            LongFlag::value("remove"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} edit named-dest [--list] [--set <name=page[:y[:zoom]]>] [--remove <name>] [-o <out.pdf>] <input.pdf>",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let mut file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let mut modified = false;

    for rem in parsed.long_values("remove") {
        let (next, removed) = remove_named_destination(&file, rem);
        file = next;
        modified |= removed;
    }

    for set_spec in parsed.long_values("set") {
        let Some((name, target_spec)) = set_spec.split_once('=') else {
            return Err(CliError::usage(format!(
                "invalid --set {set_spec:?}; expected <name=1-based-page[:y[:zoom]]>"
            )));
        };
        let parts: Vec<&str> = target_spec.split(':').collect();
        let page_1: usize = parts[0]
            .trim()
            .parse()
            .ok()
            .filter(|&p| p >= 1)
            .ok_or_else(|| CliError::usage(format!("invalid page in --set {set_spec:?}")))?;
        let y = parts
            .get(1)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.parse::<f32>()
                    .map_err(|_| CliError::usage(format!("invalid y in --set {set_spec:?}")))
            })
            .transpose()?;
        let zoom = parts
            .get(2)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.parse::<f32>()
                    .map_err(|_| CliError::usage(format!("invalid zoom in --set {set_spec:?}")))
            })
            .transpose()?;
        let view = if y.is_some() || zoom.is_some() {
            DestinationView::Position { x: None, y, zoom }
        } else {
            DestinationView::Fit
        };
        let dest = Destination {
            page: page_1 - 1,
            view,
        };
        file = set_named_destination(&file, name.trim(), dest)?;
        modified = true;
    }

    let output_path = if modified {
        let dest = parsed
            .value('o')
            .or_else(|| parsed.long_value("output"))
            .unwrap_or("edited.pdf");
        save(&file, dest, &WriteOptions::default())?;
        Some(dest.to_owned())
    } else {
        None
    };

    let dests = named_destinations(&file);
    if json_mode {
        let items: Vec<Value> = dests
            .iter()
            .map(|(name, d)| {
                json!({
                    "name": name,
                    "page": d.page + 1,
                    "view": format!("{:?}", d.view),
                })
            })
            .collect();
        io.write_json(&json!({
            "command": "edit",
            "subcommand": "named-dest",
            "input": input,
            "modified": modified,
            "output": output_path,
            "destinations": items,
        }))?;
    } else {
        writeln!(io.stdout, "Named destinations ({}):", dests.len())?;
        for (name, d) in &dests {
            writeln!(io.stdout, "  {name} -> page {} ({:?})", d.page + 1, d.view)?;
        }
        if let Some(dest) = output_path {
            writeln!(io.stdout, "Saved -> {dest}")?;
        }
    }
    Ok(())
}

fn write_edit_help(io: &mut RunIo<'_>) -> CliResult<()> {
    writeln!(
        io.stdout,
        "Usage: {} edit <subcommand> [options] <input.pdf>\n\
         \n\
         Subcommands:\n\
           objects       Inspect, translate, recolor, or delete painted page objects\n\
           replace-text  Find and replace text with optional line reflow\n\
           insert-text   Insert text onto an existing PDF page\n\
           insert-html   Lay out an HTML/CSS box and graft it onto a PDF page\n\
           insert-image  Place an encoded raster image onto a PDF page\n\
           autolink      Detect URLs and email addresses and add /Link URI annotations\n\
           layers        List, create, rename, toggle, assign, or delete OCG layers\n\
           embed-fonts   Embed missing fonts or replace an existing font face\n\
           page-labels   List, clear, or set /PageLabels number tree ranges\n\
           named-dest    List, set, or remove /Names /Dests named destinations\n\
         \n\
         Run `{} edit <subcommand> --help` for subcommand options.",
        io.program, io.program
    )?;
    Ok(())
}

// =========================================================================
// template
// =========================================================================

/// Runs `rupdf template (--html <file> | --docx <file>) --data <json> [-o <out>]`.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, malformed template/JSON, or I/O failure.
pub(crate) fn run_template(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "o:d:",
        long: &[
            LongFlag::value("html"),
            LongFlag::value("docx"),
            LongFlag::value("data"),
            LongFlag::value("data-json"),
            LongFlag::value("output"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || (parsed.long_value("html").is_none() && parsed.long_value("docx").is_none()) {
        writeln!(
            io.stdout,
            "Usage: {} template (--html <tpl.html> | --docx <tpl.docx>) --data <data.json> [-o <out>]\n\
             \n\
             Render Mustache-style HTML or DOCX templates from JSON data.\n\
             \n\
             Options:\n\
               --html <file>       HTML template file path\n\
               --docx <file>       DOCX template file path\n\
               -d, --data <file>   JSON data file path\n\
               --data-json <json>  Inline JSON data string\n\
               -o, --output <path> Output path (HTML, DOCX, or .pdf for rendered HTML)\n\
               --json              Emit JSON summary",
            io.program
        )?;
        return Ok(());
    }

    if parsed.long_value("html").is_some() && parsed.long_value("docx").is_some() {
        return Err(CliError::usage(
            "cannot specify both --html and --docx; choose one template format",
        ));
    }

    let data_json = if let Some(inline) = parsed.long_value("data-json") {
        inline.to_owned()
    } else if let Some(data_path) = parsed.value('d').or_else(|| parsed.long_value("data")) {
        fs::read_to_string(data_path).map_err(|err| {
            CliError::runtime(format!("cannot read template data {data_path:?}: {err}"))
        })?
    } else {
        "{}".to_owned()
    };
    let data = TemplateValue::parse_json(&data_json)
        .map_err(|err| CliError::usage(format!("invalid template JSON data: {err}")))?;
    let output_path = parsed.value('o').or_else(|| parsed.long_value("output"));

    if let Some(html_path) = parsed.long_value("html") {
        let src = fs::read_to_string(html_path).map_err(|err| {
            CliError::runtime(format!("cannot read HTML template {html_path:?}: {err}"))
        })?;
        let rendered = render_html_template_value(&src, &data)
            .map_err(|err| CliError::runtime(format!("HTML template render error: {err}")))?;
        let is_pdf_out = output_path.is_some_and(|p| {
            Path::new(p)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        });
        let out_bytes = if is_pdf_out {
            let doc = Document::from_bytes(
                Arc::from(rendered.as_bytes()),
                Some("template.html"),
                &OpenOptions::default(),
            )?;
            let mut builder = PdfBuilder::new();
            for idx in 0..doc.page_count() {
                let page = doc.page(idx)?;
                let list = page.display_list()?;
                builder.add_display_list_page(idx, &list, &[])?;
            }
            let pdf_file = builder.commit()?;
            write_pdf_bytes(&pdf_file, &WriteOptions::default())?
        } else {
            rendered.into_bytes()
        };

        if let Some(dest) = output_path {
            fs::write(dest, &out_bytes)?;
            if json_mode {
                io.write_json(&json!({
                    "command": "template",
                    "mode": "html",
                    "template": html_path,
                    "output": dest,
                    "bytes": out_bytes.len(),
                }))?;
            }
        } else if json_mode {
            io.write_json(&json!({
                "command": "template",
                "mode": "html",
                "template": html_path,
                "rendered": String::from_utf8_lossy(&out_bytes),
            }))?;
        } else {
            write_output_bytes(io, None, &out_bytes)?;
        }
        return Ok(());
    }

    if let Some(docx_path) = parsed.long_value("docx") {
        let src_bytes = fs::read(docx_path).map_err(|err| {
            CliError::runtime(format!("cannot read DOCX template {docx_path:?}: {err}"))
        })?;
        let rendered = render_docx_template_value(&src_bytes, &data)
            .map_err(|err| CliError::runtime(format!("DOCX template render error: {err}")))?;
        let dest = output_path.unwrap_or("out.docx");
        let is_pdf_out = Path::new(dest)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        let out_bytes = if is_pdf_out {
            let doc = Document::from_bytes(
                Arc::from(rendered.as_slice()),
                Some("template.docx"),
                &OpenOptions::default(),
            )?;
            let mut builder = PdfBuilder::new();
            for idx in 0..doc.page_count() {
                let page = doc.page(idx)?;
                let list = page.display_list()?;
                builder.add_display_list_page(idx, &list, &[])?;
            }
            let pdf_file = builder.commit()?;
            write_pdf_bytes(&pdf_file, &WriteOptions::default())?
        } else {
            rendered
        };
        fs::write(dest, &out_bytes)?;
        if json_mode {
            io.write_json(&json!({
                "command": "template",
                "mode": "docx",
                "template": docx_path,
                "output": dest,
                "format": if is_pdf_out { "pdf" } else { "docx" },
                "bytes": out_bytes.len(),
            }))?;
        } else {
            writeln!(
                io.stdout,
                "Rendered DOCX template ({} bytes) -> {dest}",
                out_bytes.len()
            )?;
        }
    }

    Ok(())
}

// =========================================================================
// pdfx
// =========================================================================

/// Runs `rupdf pdfx [options] <input.pdf> [-o <out.pdf>]`.
///
/// # Errors
///
/// Returns [`CliError`] if flags are invalid, the PDF cannot be opened, or `PDF/X` preparation fails.
pub(crate) fn run_pdfx(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:l:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("level"),
            LongFlag::value("icc"),
            LongFlag::value("condition"),
            LongFlag::value("registry"),
            LongFlag::value("trapped"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} pdfx [options] <input.pdf> [-o <out.pdf>]\n\
             \n\
             Prepare and validate a PDF for PDF/X-1a, PDF/X-3, or PDF/X-4 prepress output.\n\
             \n\
             Options:\n\
               -l, --level <1a|3|4>      Target PDF/X level (default 4)\n\
               --icc <profile.icc>       Custom CMYK/output ICC profile bytes\n\
               --condition <id>          OutputConditionIdentifier (default 'CGATS TR 001')\n\
               --registry <uri>          RegistryName URI (default 'http://www.color.org')\n\
               --trapped <true|false>    /Trapped flag (default false)\n\
               -o, --output <out.pdf>    Output PDF path (default pdfx.pdf)\n\
               -p, --password <pw>       Password for encrypted input PDF\n\
               --json                    Emit JSON summary",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let output_path = parsed
        .value('o')
        .or_else(|| parsed.long_value("output"))
        .unwrap_or("pdfx.pdf");
    let level = match parsed
        .value('l')
        .or_else(|| parsed.long_value("level"))
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("4" | "x4" | "x-4" | "pdfx-4" | "pdf/x-4") => PdfXLevel::X4,
        Some("1a" | "x1a" | "x-1a" | "pdfx-1a" | "pdf/x-1a") => PdfXLevel::X1a,
        Some("3" | "x3" | "x-3" | "pdfx-3" | "pdf/x-3") => PdfXLevel::X3,
        Some(other) => {
            return Err(CliError::usage(format!(
                "unknown PDF/X level {other:?}; expected 1a, 3, or 4"
            )));
        }
    };

    let mut opts = PdfXOptions::new(level);
    if let Some(cond) = parsed.long_value("condition") {
        opts.output_condition_identifier = cond.to_owned();
    }
    if let Some(reg) = parsed.long_value("registry") {
        opts.registry_name = reg.to_owned();
    }
    if let Some(icc_path) = parsed.long_value("icc") {
        opts.icc_profile = Some(fs::read(icc_path).map_err(|err| {
            CliError::runtime(format!("cannot read ICC profile {icc_path:?}: {err}"))
        })?);
    }
    if let Some(trapped_raw) = parsed.long_value("trapped") {
        opts.trapped = match trapped_raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Trapped::True,
            "false" | "0" | "no" => Trapped::False,
            other => {
                return Err(CliError::usage(format!(
                    "invalid --trapped {other:?}; expected true or false"
                )));
            }
        };
    }

    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let prepared = prepare_pdfx(&file, &opts)?;
    save(&prepared, output_path, &WriteOptions::default())?;

    if json_mode {
        io.write_json(&json!({
            "command": "pdfx",
            "input": input,
            "output": output_path,
            "level": level.label(),
            "output_condition_identifier": opts.output_condition_identifier,
            "pages": prepared.page_count(),
        }))?;
    } else {
        writeln!(
            io.stdout,
            "Prepared {} ({} page(s)) -> {output_path}",
            level.label(),
            prepared.page_count()
        )?;
    }
    Ok(())
}

// =========================================================================
// intel
// =========================================================================

/// Runs `rupdf intel [options] <file> [pages...]` for layout classification, chart-to-table
/// extraction, key-value extraction, and `MathML` formula extraction.
///
/// # Errors
///
/// Returns [`CliError`] on invalid flags, unreadable document, or extraction failure.
pub(crate) fn run_intel(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::switch("layout"),
            LongFlag::switch("charts"),
            LongFlag::switch("kv"),
            LongFlag::switch("mathml"),
            LongFlag::value("max-form-expansions"),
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
            "Usage: {} intel [options] <file> [pages...]\n\
             \n\
             Run document intelligence: semantic layout classification, chart-to-table,\n\
             key-value pair extraction, and MathML formula extraction.\n\
             \n\
             Options:\n\
               --layout                   Classify semantic layout blocks\n\
               --charts                   Extract vector bar/line/pie charts to tables\n\
               --kv                       Extract form/invoice key-value pairs\n\
               --mathml                   Extract tagged mathematical formulas as MathML\n\
               --max-form-expansions <N>  Override per-page Form XObject expansion limit (default: 1000000)\n\
               -p, --password <pw>        Password for encrypted PDFs\n\
               -o, --output <file>        Write output to file instead of stdout\n\
               --json                     Emit structured JSON report",
            io.program
        )?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let page_specs = &parsed.positionals()[1..];
    let max_form_expansions = resolve_max_form_expansions(io, &parsed)?;
    let explicit = parsed.has_long("layout")
        || parsed.has_long("charts")
        || parsed.has_long("kv")
        || parsed.has_long("mathml");
    let do_layout = !explicit || parsed.has_long("layout");
    let do_charts = !explicit || parsed.has_long("charts");
    let do_kv = !explicit || parsed.has_long("kv");
    let do_mathml = !explicit || parsed.has_long("mathml");

    let mut open_opts = OpenOptions::default().with_cancel(io.cancel_token());
    if let Some(pw) = parsed.value('p').or_else(|| parsed.long_value("password")) {
        open_opts = open_opts.with_password(pw);
    }
    open_opts = apply_parsed_resource_dirs(open_opts, io, &parsed)?;
    let doc = Document::open_with(input, &open_opts)?;
    if doc.needs_password() {
        return Err(CliError::runtime(format!(
            "document {input:?} requires a password (pass -p)"
        )));
    }
    let pages = parse_page_ranges(page_specs, doc.page_count())?;
    let cancel = io.cancel_token();
    let page_opts = if do_charts {
        let mut opts = page_options_with_form_limit(cancel.clone(), max_form_expansions);
        opts.skip_system_fonts = true;
        opts
    } else {
        page_options_for_text(cancel.clone(), max_form_expansions)
    };
    let classifier = LayoutClassifier::new();
    let stext_opts = StextOptions {
        structured: true,
        ..StextOptions::default()
    };

    let mut pages_json = Vec::with_capacity(pages.len());
    let mut text_out = String::new();

    for &page_idx in &pages {
        let page = doc.page(page_idx)?;
        let list = page.display_list_with(&page_opts)?;
        let tp = TextPage::from_display_list(&list, &stext_opts, &cancel)?;

        let layout_blocks = if do_layout {
            classifier.classify_page(&tp)
        } else {
            Vec::new()
        };
        let charts = if do_charts {
            extract_charts_from_display_list(&list, &tp)
        } else {
            Vec::new()
        };
        let kv_pairs = if do_kv {
            extract_key_value_pairs(&tp)
        } else {
            Vec::new()
        };
        let formulas = if do_mathml {
            extract_mathml_from_page(&tp, page_idx)
        } else {
            Vec::new()
        };

        if json_mode {
            let layout_j: Vec<Value> = layout_blocks
                .iter()
                .map(|b| {
                    json!({
                        "kind": format!("{:?}", b.kind),
                        "bbox": [b.bbox.x0, b.bbox.y0, b.bbox.x1, b.bbox.y1],
                        "confidence": b.confidence,
                        "text": b.text,
                    })
                })
                .collect();
            let charts_j: Vec<Value> = charts
                .iter()
                .map(|c| {
                    json!({
                        "kind": format!("{:?}", c.kind),
                        "title": c.title,
                        "bbox": [c.bbox.x0, c.bbox.y0, c.bbox.x1, c.bbox.y1],
                        "headers": c.headers,
                        "rows": c.rows,
                        "confidence": c.confidence,
                    })
                })
                .collect();
            let kv_j: Vec<Value> = kv_pairs
                .iter()
                .map(|kv| {
                    json!({
                        "key": kv.key,
                        "value": kv.value,
                        "key_bbox": [kv.key_bbox.x0, kv.key_bbox.y0, kv.key_bbox.x1, kv.key_bbox.y1],
                        "value_bbox": [kv.value_bbox.x0, kv.value_bbox.y0, kv.value_bbox.x1, kv.value_bbox.y1],
                        "confidence": kv.confidence,
                    })
                })
                .collect();
            let math_j: Vec<Value> = formulas
                .iter()
                .map(|f| {
                    json!({
                        "page": f.page + 1,
                        "bbox": [f.bbox.x0, f.bbox.y0, f.bbox.x1, f.bbox.y1],
                        "mathml": f.mathml,
                        "latex_fallback": f.latex_fallback,
                    })
                })
                .collect();
            pages_json.push(json!({
                "page": page_idx + 1,
                "layout": layout_j,
                "charts": charts_j,
                "key_values": kv_j,
                "formulas": math_j,
            }));
        } else {
            let _ = writeln!(text_out, "=== Page {} ===", page_idx + 1);
            if do_layout {
                let _ = writeln!(text_out, "Layout blocks ({}):", layout_blocks.len());
                for b in &layout_blocks {
                    let preview = b.text.replace('\n', " ");
                    let _ = writeln!(
                        text_out,
                        "  {:?} ({:.2}): {}",
                        b.kind,
                        b.confidence,
                        preview.chars().take(80).collect::<String>()
                    );
                }
            }
            if do_charts && !charts.is_empty() {
                let _ = writeln!(text_out, "Charts ({}):", charts.len());
                for c in &charts {
                    let _ = writeln!(
                        text_out,
                        "  {:?} {:?}: {} row(s)",
                        c.kind,
                        c.title.as_deref().unwrap_or(""),
                        c.rows.len()
                    );
                }
            }
            if do_kv && !kv_pairs.is_empty() {
                let _ = writeln!(text_out, "Key-Value pairs ({}):", kv_pairs.len());
                for kv in &kv_pairs {
                    let _ = writeln!(text_out, "  {} = {}", kv.key, kv.value);
                }
            }
            if do_mathml && !formulas.is_empty() {
                let _ = writeln!(text_out, "MathML formulas ({}):", formulas.len());
                for f in &formulas {
                    let _ = writeln!(
                        text_out,
                        "  {}",
                        f.mathml
                            .as_deref()
                            .or(f.latex_fallback.as_deref())
                            .unwrap_or("")
                    );
                }
            }
        }
    }

    let output_path = parsed.value('o').or_else(|| parsed.long_value("output"));
    if json_mode {
        let payload = json!({
            "command": "intel",
            "input": input,
            "pages": pages_json,
        });
        if let Some(dest) = output_path {
            let mut s = serde_json::to_string_pretty(&payload)?;
            s.push('\n');
            write_output_bytes(io, Some(dest), s.as_bytes())?;
        } else {
            io.write_json(&payload)?;
        }
    } else {
        write_output_bytes(io, output_path, text_out.as_bytes())?;
    }
    Ok(())
}

// =========================================================================
// xfa
// =========================================================================

/// Runs `rupdf xfa <list|export|render> [options] <input.pdf>`.
///
/// # Errors
///
/// Returns [`CliError`] if the PDF has no `XFA` packets, XML parsing fails, or I/O fails.
pub(crate) fn run_xfa(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let (action_opt, forwarded) = extract_subaction(args);
    let Some(subcmd) = action_opt else {
        write_xfa_help(io)?;
        return Ok(());
    };
    if matches!(subcmd.as_str(), "-h" | "--help" | "help") {
        write_xfa_help(io)?;
        return Ok(());
    }

    let spec = FlagSpec {
        short: "p:o:",
        long: &[
            LongFlag::value("password"),
            LongFlag::value("output"),
            LongFlag::value("set"),
        ],
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(&forwarded, &spec)?;
    let json_mode = parsed.json || io.global_json;
    if parsed.help || parsed.positionals().is_empty() {
        write_xfa_help(io)?;
        return Ok(());
    }

    let input = &parsed.positionals()[0];
    let file = open_pdf_file(
        input,
        parsed.value('p').or_else(|| parsed.long_value("password")),
    )?;
    let form = Form::new(&file);
    let packets = form.xfa_packets();
    if packets.is_empty() {
        return Err(CliError::runtime(format!(
            "document {input:?} does not contain an XFA form"
        )));
    }

    let template_xml = packets
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case("template"))
        .or_else(|| packets.iter().find(|p| p.name.eq_ignore_ascii_case("xdp")))
        .or_else(|| packets.first())
        .map(|p| p.xml.as_str())
        .ok_or_else(|| CliError::runtime("XFA form contains no template packet"))?;
    let datasets_xml = packets
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case("datasets"))
        .map(|p| p.xml.as_bytes());

    let mut xfa = XfaDocument::from_packets(template_xml.as_bytes(), datasets_xml)
        .map_err(|err| CliError::runtime(format!("failed to parse XFA packets: {err}")))?;

    for assignment in parsed.long_values("set") {
        let Some((path, val)) = assignment.split_once('=') else {
            return Err(CliError::usage(format!(
                "invalid --set {assignment:?}; expected <field_path=value>"
            )));
        };
        xfa.set_value(path.trim(), val)
            .map_err(|err| CliError::runtime(format!("failed to set XFA field {path:?}: {err}")))?;
    }

    let output_path = parsed.value('o').or_else(|| parsed.long_value("output"));
    match subcmd.as_str() {
        "list" => {
            let fields = xfa.all_fields();
            if json_mode {
                let items: Vec<Value> = fields
                    .iter()
                    .map(|f| {
                        json!({
                            "name": f.name,
                            "path": f.path,
                            "kind": format!("{:?}", f.kind),
                            "caption": f.caption,
                            "value": f.value,
                            "default_value": f.default_value,
                            "choices": f.choices,
                            "read_only": f.read_only,
                            "required": f.required,
                        })
                    })
                    .collect();
                io.write_json(&json!({
                    "command": "xfa",
                    "subcommand": "list",
                    "input": input,
                    "title": xfa.title(),
                    "field_count": fields.len(),
                    "fields": items,
                }))?;
            } else {
                writeln!(io.stdout, "XFA fields ({}):", fields.len())?;
                for f in fields {
                    writeln!(
                        io.stdout,
                        "  {} ({:?}) = {:?}",
                        f.path,
                        f.kind,
                        f.value.as_deref().unwrap_or("")
                    )?;
                }
            }
            Ok(())
        }
        "export" => {
            let xml = xfa.export_datasets_xml();
            if json_mode {
                if let Some(dest) = output_path {
                    write_output_bytes(io, Some(dest), xml.as_bytes())?;
                    io.write_json(&json!({
                        "command": "xfa",
                        "subcommand": "export",
                        "input": input,
                        "output": dest,
                        "bytes": xml.len(),
                    }))?;
                } else {
                    io.write_json(&json!({
                        "command": "xfa",
                        "subcommand": "export",
                        "input": input,
                        "bytes": xml.len(),
                        "xml": xml,
                    }))?;
                }
            } else {
                write_output_bytes(io, output_path, xml.as_bytes())?;
            }
            Ok(())
        }
        "render" => {
            let is_pdf = output_path.is_some_and(|p| {
                Path::new(p)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            });
            if is_pdf {
                let book = xfa.to_book(&ReflowOpenOptions::default());
                let pdf_bytes = convert_document(&book, Vec::new(), PdfWriteOptions::default())?;
                write_output_bytes(io, output_path, &pdf_bytes)?;
                if json_mode {
                    io.write_json(&json!({
                        "command": "xfa",
                        "subcommand": "render",
                        "format": "pdf",
                        "input": input,
                        "output": output_path,
                        "bytes": pdf_bytes.len(),
                    }))?;
                }
            } else {
                let html = xfa.to_html();
                if json_mode {
                    if let Some(dest) = output_path {
                        write_output_bytes(io, Some(dest), html.as_bytes())?;
                        io.write_json(&json!({
                            "command": "xfa",
                            "subcommand": "render",
                            "format": "html",
                            "input": input,
                            "output": dest,
                            "bytes": html.len(),
                        }))?;
                    } else {
                        io.write_json(&json!({
                            "command": "xfa",
                            "subcommand": "render",
                            "format": "html",
                            "input": input,
                            "bytes": html.len(),
                            "html": html,
                        }))?;
                    }
                } else {
                    write_output_bytes(io, output_path, html.as_bytes())?;
                }
            }
            Ok(())
        }
        other => Err(CliError::usage(format!(
            "unknown xfa subcommand {other:?}; expected list, export, or render"
        ))),
    }
}

fn write_xfa_help(io: &mut RunIo<'_>) -> CliResult<()> {
    writeln!(
        io.stdout,
        "Usage: {} xfa <list|export|render> [options] <input.pdf>\n\
         \n\
         Inspect, export datasets XML from, or render XFA forms to HTML or PDF.\n\
         \n\
         Subcommands:\n\
           list    List XFA fields, types, and bound values\n\
           export  Export XFA datasets XML (-o <out.xml> or stdout)\n\
           render  Render XFA form to HTML or PDF (-o <out.html|out.pdf>)\n\
         \n\
         Options:\n\
           --set <path=value>  Update an XFA field value before export/render (repeatable)\n\
           -p, --password <pw> Password for encrypted PDFs\n\
           -o, --output <path> Output file path\n\
           --json              Emit JSON output (for list)",
        io.program
    )?;
    Ok(())
}
