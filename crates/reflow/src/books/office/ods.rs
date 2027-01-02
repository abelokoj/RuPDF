//! `OpenDocument` Spreadsheet (`ODS`, OASIS ODF 1.2 / 1.3).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use rupdf_core::DocumentFormat;
use rupdf_core::archive::normalize_name;
use rupdf_core::xml::{Node, NodeKind, escape_attribute};
use rupdf_display::{MetadataKey, PagedDocument};

use super::super::markup::{self, Css, Pt, address, identifier, length, push_text, squeeze};
use super::super::package::Package;
use super::charts;
use super::odt::{
    OdfStyles, StylePart, TextPos, currency_symbol, format_decimal, parse_odf_duration,
    render_odf_vector_svg,
};
use super::sheet_layout::{
    SheetOrientation, SheetPrintSetup, column_range_label, estimate_col_width_pt, plan_sheet_layout,
};
use super::{
    MAX_CELLS, MAX_CHAPTER_HTML_BYTES, MAX_COLS, MAX_DEPTH, MAX_REPEATS, MAX_ROWS, MAX_SHEETS,
    attr_local, check_manifest_encryption, odf_alt_attribute, odf_metadata,
};
use crate::html::{Book, Chapter, HtmlSource, PageSizing, TocEntry};
use crate::{OpenOptions, ReflowError};

/// Most whitespace characters expanded by a single `<text:s text:c="..."/>`.
const MAX_SPACES: usize = 256;
/// Maximum repeat count for an empty cell carrying a visible border or background to count as used.
const MAX_DECORATED_EMPTY_REPEAT: usize = 64;

/// Base style sheet for `ODS` spreadsheet chapters.
const BASE_CSS: &str = "body { font-family: sans-serif; font-size: 9.5pt; margin: 0; }
h2.sheet-title { font-size: 12pt; margin: 0 0 6pt 0; break-after: avoid; }
table.sheet { border-collapse: collapse; table-layout: fixed; }
table.sheet td { border: 0.5pt solid #d0d0d0; padding: 2pt 4pt; vertical-align: bottom; overflow-wrap: break-word; word-break: break-word; }
table.sheet td img, div.sheet-shapes img { max-width: 100%; display: block; }
div.sheet-shapes { margin: 6pt 0; }
div.ods-shape { position: relative; box-sizing: border-box; margin: 2pt 0; }";

/// Opens an `OpenDocument` spreadsheet (`.ods`) file.
///
/// Repeated trailing empty rows and columns (such as `LibreOffice`'s 1,048,576-row padding) are
/// trimmed, and all remaining repeat counts are strictly bounded.
///
/// # Errors
///
/// Returns [`ReflowError::Encrypted`] if `META-INF/manifest.xml` marks the package as encrypted,
/// or [`ReflowError::Corrupt`] if `content.xml` or its `office:spreadsheet` body is missing.
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let package = Package::open(data, options)?;
    check_manifest_encryption(&package)?;

    let content_doc = package
        .xml("content.xml")
        .ok_or(ReflowError::Corrupt("missing content.xml"))?;
    let content_root = content_doc
        .root()
        .ok_or(ReflowError::Corrupt("empty content.xml"))?;
    let styles_doc = package.xml("styles.xml");

    let mut styles = OdfStyles::default();
    let styles_root = styles_doc.as_ref().and_then(|d| d.root());
    if let Some(sroot) = styles_root {
        styles.load_root(sroot);
    }
    styles.load_root(content_root);
    let print_layouts = read_ods_print_layouts(styles_root, content_root);

    let spreadsheet = content_root
        .child("body")
        .and_then(|b| b.child("spreadsheet"))
        .ok_or(ReflowError::Corrupt(
            "missing office:spreadsheet in content.xml",
        ))?;

    let metadata = odf_metadata(&package);
    let doc_title = metadata
        .iter()
        .find(|(k, _)| *k == MetadataKey::Title)
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let language = metadata
        .iter()
        .find(|(k, _)| *k == MetadataKey::Language)
        .map(|(_, v)| v.as_str());

    let include_hidden = options.office.include_hidden;
    let mut chapters = Vec::new();
    let mut toc = Vec::new();

    for (idx, table) in spreadsheet
        .elements()
        .filter(|n| n.matches("table"))
        .take(MAX_SHEETS)
        .enumerate()
    {
        if !include_hidden && is_sheet_hidden(table, &styles) {
            continue;
        }
        let name = attr_local(table, "name").unwrap_or("Sheet");
        let chapter_path = format!("sheets/sheet{idx}.xhtml");
        let setup = resolve_ods_sheet_print_setup(table, &print_layouts);
        let (body_html, page_css, _col_count) =
            render_ods_sheet_planned(table, name, &package, &styles, include_hidden, &setup);
        let mut source = HtmlSource::xhtml(
            markup::document(
                if doc_title.is_empty() {
                    name
                } else {
                    doc_title
                },
                language,
                "",
                &body_html,
            ),
            chapter_path.clone(),
        );
        source.css.push(BASE_CSS.to_owned());
        source.css.push(page_css);
        source.page = PageSizing::Document;
        chapters.push(Chapter::new(source));
        toc.push(TocEntry::new(name, format!("/{chapter_path}")));
    }

    if chapters.is_empty() {
        return Err(ReflowError::Corrupt(
            "the spreadsheet has no readable sheets",
        ));
    }

    let mut builder = Book::builder(DocumentFormat::Ods)
        .chapters(chapters)
        .resources(Arc::clone(&package.archive))
        .toc(toc);
    for (key, value) in metadata {
        builder = builder.metadata(key, value);
    }
    Ok(Arc::new(builder.build(options)))
}

fn is_sheet_hidden(table: Node<'_>, styles: &OdfStyles) -> bool {
    attr_local(table, "display") == Some("false")
        || matches!(attr_local(table, "visibility"), Some("collapse" | "filter"))
        || styles.is_table_hidden(attr_local(table, "style-name"))
}

#[derive(Default)]
struct OdsPrintLayouts {
    table_to_master: HashMap<String, String>,
    master_to_layout: HashMap<String, String>,
    layouts: HashMap<String, SheetPrintSetup>,
    default_layout: Option<SheetPrintSetup>,
}

fn read_ods_print_layouts(
    styles_root: Option<Node<'_>>,
    content_root: Node<'_>,
) -> OdsPrintLayouts {
    let mut out = OdsPrintLayouts::default();
    for root in [styles_root, Some(content_root)].into_iter().flatten() {
        for container in ["styles", "automatic-styles"] {
            let Some(c) = root.child(container) else {
                continue;
            };
            for node in c.elements() {
                match node.local_name() {
                    "style" => {
                        if let (Some(name), Some(mp)) = (
                            attr_local(node, "name"),
                            attr_local(node, "master-page-name"),
                        ) {
                            out.table_to_master.insert(name.to_owned(), mp.to_owned());
                        }
                    }
                    "page-layout" => {
                        if let Some(name) = attr_local(node, "name") {
                            let parsed = parse_ods_page_layout_setup(node);
                            if out.default_layout.is_none() {
                                out.default_layout = Some(parsed.clone());
                            }
                            out.layouts.insert(name.to_owned(), parsed);
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(ms) = root.child("master-styles") {
            for mp in ms.elements().filter(|n| n.matches("master-page")) {
                if let (Some(name), Some(pl)) =
                    (attr_local(mp, "name"), attr_local(mp, "page-layout-name"))
                {
                    out.master_to_layout.insert(name.to_owned(), pl.to_owned());
                }
            }
        }
    }
    out
}

fn parse_ods_page_layout_setup(node: Node<'_>) -> SheetPrintSetup {
    let mut setup = SheetPrintSetup::default();
    let Some(pr) = node.child("page-layout-properties") else {
        return setup;
    };
    let page_w = attr_local(pr, "page-width").and_then(length);
    let page_h = attr_local(pr, "page-height").and_then(length);
    if let (Some(w), Some(h)) = (page_w, page_h) {
        setup.paper_pt = Some((w.min(h), w.max(h)));
        if w > h + 1.0 {
            setup.orientation = Some(SheetOrientation::Landscape);
        }
    }
    match attr_local(pr, "print-orientation") {
        Some("landscape") => setup.orientation = Some(SheetOrientation::Landscape),
        Some("portrait") => setup.orientation = Some(SheetOrientation::Portrait),
        _ => {}
    }
    let m_left = attr_local(pr, "margin-left")
        .or_else(|| attr_local(pr, "margin"))
        .and_then(length);
    let m_right = attr_local(pr, "margin-right")
        .or_else(|| attr_local(pr, "margin"))
        .and_then(length);
    if let (Some(l), Some(r)) = (m_left, m_right) {
        setup.margin_pt = Some(((l + r) * 0.5).clamp(12.0, 72.0));
    } else if let Some(m) = m_left.or(m_right) {
        setup.margin_pt = Some(m.clamp(12.0, 72.0));
    }
    if let Some(raw_scale) = attr_local(pr, "scale-to")
        && let Ok(pct) = raw_scale.trim().trim_end_matches('%').trim().parse::<u32>()
        && pct > 0
    {
        setup.scale_pct = Some(pct);
    }
    if let Some(sx) = attr_local(pr, "scale-to-X").and_then(|v| v.parse::<u32>().ok()) {
        setup.fit_to_page = true;
        setup.fit_to_width = Some(sx);
    }
    if let Some(sy) = attr_local(pr, "scale-to-Y").and_then(|v| v.parse::<u32>().ok()) {
        setup.fit_to_page = true;
        setup.fit_to_height = Some(sy);
    }
    if !setup.fit_to_page
        && let Some(pages) = attr_local(pr, "scale-to-pages").and_then(|v| v.parse::<u32>().ok())
        && pages > 0
    {
        setup.fit_to_page = true;
        setup.fit_to_width = Some(pages);
    }
    setup
}

fn resolve_ods_sheet_print_setup(table: Node<'_>, layouts: &OdsPrintLayouts) -> SheetPrintSetup {
    let mut setup = attr_local(table, "style-name")
        .and_then(|sn| layouts.table_to_master.get(sn))
        .and_then(|mp| layouts.master_to_layout.get(mp))
        .and_then(|pl| layouts.layouts.get(pl))
        .or(layouts.default_layout.as_ref())
        .cloned()
        .unwrap_or_default();

    if let Some(ranges) = attr_local(table, "print-ranges") {
        setup.print_area = parse_ods_print_ranges(ranges);
    }
    setup
}

fn parse_ods_print_ranges(raw: &str) -> Option<(usize, usize, usize, usize)> {
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for part in raw.split([' ', ',']) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (start_s, end_s) = trimmed.split_once(':').unwrap_or((trimmed, trimmed));
        let (Some((r0, c0)), Some((r1, c1))) =
            (parse_ods_cell_addr(start_s), parse_ods_cell_addr(end_s))
        else {
            continue;
        };
        let rect = (r0.min(r1), c0.min(c1), r0.max(r1), c0.max(c1));
        bounds = Some(match bounds {
            None => rect,
            Some((br0, bc0, br1, bc1)) => (
                br0.min(rect.0),
                bc0.min(rect.1),
                br1.max(rect.2),
                bc1.max(rect.3),
            ),
        });
    }
    bounds
}

fn parse_ods_cell_addr(raw: &str) -> Option<(usize, usize)> {
    let addr = raw
        .rsplit('.')
        .next()
        .unwrap_or(raw)
        .trim()
        .replace('$', "");
    let bytes = addr.as_bytes();
    let split = bytes.iter().position(u8::is_ascii_digit)?;
    if split == 0 {
        return None;
    }
    let mut col = 0_usize;
    for &b in &bytes[..split] {
        let d = match b {
            b'A'..=b'Z' => usize::from(b - b'A') + 1,
            b'a'..=b'z' => usize::from(b - b'a') + 1,
            _ => return None,
        };
        col = col.checked_mul(26)?.checked_add(d)?;
    }
    let row: usize = std::str::from_utf8(&bytes[split..]).ok()?.parse().ok()?;
    Some((row.checked_sub(1)?, col.checked_sub(1)?))
}

#[derive(Clone)]
struct RenderedCell {
    covered: bool,
    html: String,
    plain_len: usize,
    style_attr: String,
    colspan: usize,
    rowspan: usize,
}

impl RenderedCell {
    fn blank() -> Self {
        Self {
            covered: false,
            html: String::new(),
            plain_len: 0,
            style_attr: String::new(),
            colspan: 1,
            rowspan: 1,
        }
    }
}

struct RenderedRow {
    height: Option<f32>,
    is_header: bool,
    raw_row: usize,
    cells: Vec<RenderedCell>,
}

fn collect_sheet_columns(
    parent: Node<'_>,
    styles: &OdfStyles,
    include_hidden: bool,
    in_header: bool,
    col_widths: &mut Vec<Option<f32>>,
    col_hidden: &mut Vec<bool>,
    header_raw_cols: &mut Vec<usize>,
) {
    for child in parent.elements() {
        if col_widths.len() >= MAX_COLS {
            break;
        }
        if child.matches("table-column") {
            let repeat = attr_local(child, "number-columns-repeated")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .min(MAX_COLS.saturating_sub(col_widths.len()));
            let hidden = !include_hidden
                && matches!(attr_local(child, "visibility"), Some("collapse" | "filter"));
            let width = attr_local(child, "style-name").and_then(|s| styles.column_width(s));
            for _ in 0..repeat {
                let idx = col_widths.len();
                if in_header && !hidden {
                    header_raw_cols.push(idx);
                }
                col_widths.push(width);
                col_hidden.push(hidden);
            }
        } else if child.matches("table-column-group") {
            collect_sheet_columns(
                child,
                styles,
                include_hidden,
                in_header,
                col_widths,
                col_hidden,
                header_raw_cols,
            );
        } else if child.matches("table-header-columns") {
            collect_sheet_columns(
                child,
                styles,
                include_hidden,
                true,
                col_widths,
                col_hidden,
                header_raw_cols,
            );
        }
    }
}

/// Returns whether a CSS border declaration represents a visible (non-none, non-zero) border.
fn is_visible_border(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("hidden")
    {
        return false;
    }
    for token in trimmed.split_ascii_whitespace() {
        if token.eq_ignore_ascii_case("none") || token.eq_ignore_ascii_case("hidden") {
            return false;
        }
        if let Some(w) = length(token)
            && w <= 0.0
        {
            return false;
        }
    }
    true
}

/// Returns `true` only when `style_name` (ignoring `Default` and `<style:default-style>`)
/// gives a cell a visible border or a non-transparent background color.
fn style_has_visible_cell_decoration(styles: &OdfStyles, style_name: Option<&str>) -> bool {
    let Some(start) = style_name else {
        return false;
    };
    if start.is_empty() || start.eq_ignore_ascii_case("default") {
        return false;
    }

    let mut chain = Vec::new();
    let mut cursor = Some(start);
    for _ in 0..32 {
        let Some(name) = cursor else {
            break;
        };
        if name.eq_ignore_ascii_case("default") || chain.contains(&name) {
            break;
        }
        let Some(st) = styles.by_name.get(name) else {
            break;
        };
        chain.push(name);
        cursor = st.parent.as_deref();
    }
    chain.reverse();

    let mut bg: Option<&str> = None;
    let mut border: Option<&str> = None;
    let mut border_top: Option<&str> = None;
    let mut border_bottom: Option<&str> = None;
    let mut border_left: Option<&str> = None;
    let mut border_right: Option<&str> = None;

    for name in chain {
        if let Some(st) = styles.by_name.get(name) {
            for (k, v) in &st.cell_css {
                match k.as_str() {
                    "background-color" => bg = Some(v.as_str()),
                    "border" => border = Some(v.as_str()),
                    "border-top" => border_top = Some(v.as_str()),
                    "border-bottom" => border_bottom = Some(v.as_str()),
                    "border-left" => border_left = Some(v.as_str()),
                    "border-right" => border_right = Some(v.as_str()),
                    _ => {}
                }
            }
        }
    }

    if let Some(bg_val) = bg {
        let t = bg_val.trim();
        if !t.is_empty()
            && !t.eq_ignore_ascii_case("transparent")
            && !t.eq_ignore_ascii_case("none")
        {
            return true;
        }
    }
    [border, border_top, border_bottom, border_left, border_right]
        .into_iter()
        .flatten()
        .any(is_visible_border)
}

fn cached_cell_has_decoration<'a>(
    styles: &OdfStyles,
    style_name: Option<&'a str>,
    cache: &mut HashMap<&'a str, bool>,
) -> bool {
    let Some(name) = style_name else {
        return false;
    };
    if let Some(&cached) = cache.get(name) {
        return cached;
    }
    let val = style_has_visible_cell_decoration(styles, Some(name));
    cache.insert(name, val);
    val
}

/// Counts visible columns in raw range `[raw_start, raw_start + count)` in `O(min(count, col_hidden.len()))`.
fn count_visible_cols_in_range(raw_start: usize, count: usize, col_hidden: &[bool]) -> usize {
    if count == 0 {
        return 0;
    }
    if raw_start >= col_hidden.len() {
        return count;
    }
    let end = raw_start.saturating_add(count);
    let known_end = end.min(col_hidden.len());
    let visible_known = col_hidden[raw_start..known_end]
        .iter()
        .filter(|&&h| !h)
        .count();
    let tail = end.saturating_sub(col_hidden.len());
    visible_known.saturating_add(tail)
}

/// Fast zero-allocation check for whether an `ODS` `<table:table-cell>` carries any text, typed
/// value attribute, or embedded drawing/media.
fn ods_cell_has_value(cell: Node<'_>) -> bool {
    for attr in [
        "value",
        "date-value",
        "time-value",
        "boolean-value",
        "string-value",
    ] {
        if attr_local(cell, attr).is_some_and(|v| !v.trim().is_empty()) {
            return true;
        }
    }
    for child in cell.elements() {
        match child.local_name() {
            "p" | "h" => {
                if !child.text().trim().is_empty()
                    || child
                        .elements()
                        .any(|e| matches!(e.local_name(), "frame" | "s" | "tab" | "a"))
                {
                    return true;
                }
            }
            "frame" | "g" | "custom-shape" | "rect" | "ellipse" | "circle" | "path" | "polygon"
            | "polyline" | "connector" | "regular-polygon" => return true,
            _ => {}
        }
    }
    false
}

/// Pre-scans all XML rows in `table` in `O(XML nodes)` without expanding repeats to determine
/// the last non-empty visible XML row ordinal and the true `max_used_col` across the whole sheet.
fn prescan_ods_used_bounds<'a>(
    table: Node<'a>,
    styles: &OdfStyles,
    col_hidden: &[bool],
    include_hidden: bool,
    deco_cache: &mut HashMap<&'a str, bool>,
) -> (Option<usize>, usize) {
    let mut xml_row_ordinal = 0_usize;
    let mut last_used_xml_row: Option<usize> = None;
    let mut max_used_col = 0_usize;
    let mut active_vmerge_rows = 0_usize;

    let mut scan_row = |row: Node<'a>, _is_header: bool| {
        if !include_hidden && matches!(attr_local(row, "visibility"), Some("collapse" | "filter")) {
            return;
        }
        let ord = xml_row_ordinal;
        xml_row_ordinal += 1;

        let row_repeat = attr_local(row, "number-rows-repeated")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1);

        let mut raw_col = 0_usize;
        let mut vis_col = 0_usize;
        let mut row_last_used_col = 0_usize;
        let mut row_max_rowspan = 1_usize;
        let mut hspan_remaining = 0_usize;

        for node in row.elements() {
            let is_covered = node.matches("covered-table-cell");
            if !is_covered && !node.matches("table-cell") {
                continue;
            }
            if vis_col >= MAX_COLS && !(is_covered && hspan_remaining > 0) {
                break;
            }
            let repeat = attr_local(node, "number-columns-repeated")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1);

            if is_covered {
                let vis_adv = count_visible_cols_in_range(raw_col, repeat, col_hidden);
                raw_col = raw_col.saturating_add(repeat);
                let consume_hspan = repeat.min(hspan_remaining);
                hspan_remaining -= consume_hspan;
                vis_col = vis_col.saturating_add(vis_adv);
                if active_vmerge_rows > 0 && repeat <= MAX_DECORATED_EMPTY_REPEAT {
                    row_last_used_col = row_last_used_col.max(vis_col.min(MAX_COLS));
                }
                continue;
            }

            hspan_remaining = 0;
            let colspan = attr_local(node, "number-columns-spanned")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, MAX_COLS);
            let rowspan = attr_local(node, "number-rows-spanned")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, MAX_ROWS);
            let has_value = ods_cell_has_value(node);
            let has_span = colspan > 1 || rowspan > 1;
            let has_deco = !has_value
                && !has_span
                && repeat <= MAX_DECORATED_EMPTY_REPEAT
                && row_repeat <= MAX_DECORATED_EMPTY_REPEAT
                && cached_cell_has_decoration(styles, attr_local(node, "style-name"), deco_cache);

            let vis_adv = count_visible_cols_in_range(raw_col, repeat, col_hidden);
            if has_value || has_span || has_deco {
                let end_vis = vis_col.saturating_add(vis_adv).min(MAX_COLS);
                row_last_used_col = row_last_used_col.max(end_vis);
                if colspan > 1 {
                    let span_start = raw_col.saturating_add(repeat);
                    let span_vis = count_visible_cols_in_range(span_start, colspan - 1, col_hidden);
                    row_last_used_col =
                        row_last_used_col.max(end_vis.saturating_add(span_vis).min(MAX_COLS));
                    hspan_remaining = colspan - 1;
                }
                if rowspan > 1 {
                    row_max_rowspan = row_max_rowspan.max(rowspan);
                }
            }
            raw_col = raw_col.saturating_add(repeat);
            vis_col = vis_col.saturating_add(vis_adv);
            if vis_col >= MAX_COLS {
                break;
            }
        }

        if row_last_used_col > 0 || active_vmerge_rows > 0 {
            last_used_xml_row = Some(ord);
            max_used_col = max_used_col.max(row_last_used_col.min(MAX_COLS));
        }
        active_vmerge_rows = active_vmerge_rows
            .saturating_sub(row_repeat)
            .max(row_max_rowspan.saturating_sub(1));
    };

    visit_row_containers(table, false, &mut scan_row, 0);
    (last_used_xml_row, max_used_col)
}

#[cfg(test)]
fn render_ods_sheet(
    table: Node<'_>,
    name: &str,
    package: &Package,
    styles: &OdfStyles,
    include_hidden: bool,
) -> (String, usize) {
    let (html, _css, cols) = render_ods_sheet_planned(
        table,
        name,
        package,
        styles,
        include_hidden,
        &SheetPrintSetup::default(),
    );
    (html, cols)
}

fn render_ods_sheet_planned<'a>(
    table: Node<'a>,
    name: &str,
    package: &Package,
    styles: &OdfStyles,
    include_hidden: bool,
    setup: &SheetPrintSetup,
) -> (String, String, usize) {
    let mut col_widths: Vec<Option<f32>> = Vec::new();
    let mut col_hidden: Vec<bool> = Vec::new();
    let mut header_raw_cols: Vec<usize> = Vec::new();
    collect_sheet_columns(
        table,
        styles,
        include_hidden,
        false,
        &mut col_widths,
        &mut col_hidden,
        &mut header_raw_cols,
    );

    let mut shapes_html = String::new();
    if let Some(shapes_node) = table.child("shapes") {
        for child in shapes_node.elements() {
            render_ods_draw_node(child, package, styles, &mut shapes_html, 0);
        }
    }

    // Pre-scan true `(last_used_xml_row, max_used_col)` in `O(XML nodes)` before materializing cells.
    let mut deco_cache: HashMap<&'a str, bool> = HashMap::new();
    let (last_used_xml_row, prescan_max_cols) =
        prescan_ods_used_bounds(table, styles, &col_hidden, include_hidden, &mut deco_cache);

    // Collect rows up to `last_used_xml_row`, dropping all trailing repeated empty rows and columns.
    let mut rows: Vec<RenderedRow> = Vec::new();
    let mut pending_empty_rows: usize = 0;
    let mut total_cells: usize = 0;
    let mut estimated_bytes: usize = 0;
    let mut max_cols: usize = 0;
    let mut truncated_rows: usize = 0;
    let mut truncated_cols = false;
    let mut truncated_budget = false;
    let mut xml_row_ordinal = 0_usize;
    let mut raw_row_cursor = 0_usize;

    if let Some(last_xml_row) = last_used_xml_row
        && prescan_max_cols > 0
    {
        let mut visit_row = |row: Node<'a>, is_header: bool| {
            let repeat = attr_local(row, "number-rows-repeated")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1);
            if !include_hidden
                && matches!(attr_local(row, "visibility"), Some("collapse" | "filter"))
            {
                raw_row_cursor = raw_row_cursor.saturating_add(repeat);
                return;
            }
            let ord = xml_row_ordinal;
            xml_row_ordinal += 1;
            if ord > last_xml_row {
                return;
            }
            let row_start_raw = raw_row_cursor;
            raw_row_cursor = raw_row_cursor.saturating_add(repeat);

            if rows.len() >= MAX_ROWS {
                truncated_rows = truncated_rows.saturating_add(repeat);
                return;
            }
            if total_cells >= MAX_CELLS || estimated_bytes >= MAX_CHAPTER_HTML_BYTES {
                truncated_budget = true;
                return;
            }
            let row_height = attr_local(row, "style-name").and_then(|s| styles.row_height(s));

            let (parsed, row_cols_truncated) = parse_ods_row(
                row,
                package,
                styles,
                &col_hidden,
                prescan_max_cols,
                repeat,
                &mut deco_cache,
            );
            truncated_cols |= row_cols_truncated;
            if parsed.is_empty() {
                pending_empty_rows = pending_empty_rows
                    .saturating_add(repeat.min(MAX_REPEATS))
                    .min(MAX_REPEATS);
                return;
            }

            let gap = pending_empty_rows
                .min(64)
                .min(MAX_ROWS.saturating_sub(rows.len()));
            for g in 0..gap {
                rows.push(RenderedRow {
                    height: None,
                    is_header: false,
                    raw_row: row_start_raw.saturating_sub(gap - g),
                    cells: Vec::new(),
                });
            }
            pending_empty_rows = 0;

            let avail_rows = MAX_ROWS.saturating_sub(rows.len());
            if repeat > avail_rows {
                truncated_rows = truncated_rows.saturating_add(repeat - avail_rows);
            }
            let effective_repeat = repeat.min(MAX_REPEATS).min(avail_rows);
            let row_cols: usize = parsed
                .iter()
                .map(|c| if c.covered { 1 } else { c.colspan })
                .sum();
            max_cols = max_cols.max(row_cols);

            let per_row = row_cols.max(1);
            let row_html_bytes: usize = parsed
                .iter()
                .map(|c| c.html.len() + c.style_attr.len() + 12)
                .sum::<usize>()
                .max(16);
            let cell_budget = MAX_CELLS.saturating_sub(total_cells) / per_row;
            let byte_budget =
                MAX_CHAPTER_HTML_BYTES.saturating_sub(estimated_bytes) / row_html_bytes;
            let count = effective_repeat.min(cell_budget).min(byte_budget);
            if count < effective_repeat {
                truncated_budget = true;
            }
            if count == 0 {
                return;
            }
            total_cells = total_cells.saturating_add(count.saturating_mul(per_row));
            estimated_bytes = estimated_bytes.saturating_add(count.saturating_mul(row_html_bytes));
            for rep_idx in 0..count.saturating_sub(1) {
                rows.push(RenderedRow {
                    height: row_height,
                    is_header,
                    raw_row: row_start_raw.saturating_add(rep_idx),
                    cells: parsed.clone(),
                });
            }
            rows.push(RenderedRow {
                height: row_height,
                is_header,
                raw_row: row_start_raw.saturating_add(count - 1),
                cells: parsed,
            });
        };

        visit_row_containers(table, false, &mut visit_row, 0);
    }

    if truncated_rows > 0 {
        package.diagnostics.warn(format!(
            "ods sheet '{name}': truncated {truncated_rows} row(s) exceeding limit {MAX_ROWS}"
        ));
    }
    if truncated_cols {
        package.diagnostics.warn(format!(
            "ods sheet '{name}': truncated column(s) exceeding limit {MAX_COLS}"
        ));
    }
    if truncated_budget {
        package.diagnostics.warn(format!(
            "ods sheet '{name}': truncated cells or HTML byte budget at safety limit"
        ));
    }

    let mut html = String::new();
    html.push_str("<h2 class=\"sheet-title\">");
    push_text(&mut html, name);
    html.push_str("</h2>");

    if rows.is_empty() || max_cols == 0 {
        if shapes_html.is_empty() {
            html.push_str("<p>(empty sheet)</p>");
        } else {
            let _ = write!(html, "<div class=\"sheet-shapes\">{shapes_html}</div>");
        }
        let empty_plan = plan_sheet_layout(&[], &[], setup, 9.5, name, &package.diagnostics);
        return (html, empty_plan.page_css(), 0);
    }

    // Build visible-column mapping (`vis_idx -> raw_col`) and explicit widths.
    let mut vis_raw_cols: Vec<usize> = Vec::with_capacity(max_cols);
    let mut vis_explicit_widths: Vec<Option<f32>> = Vec::with_capacity(max_cols);
    let mut raw_i = 0_usize;
    while vis_raw_cols.len() < max_cols {
        let hidden = col_hidden.get(raw_i).copied().unwrap_or(false);
        if !hidden {
            vis_raw_cols.push(raw_i);
            vis_explicit_widths.push(col_widths.get(raw_i).copied().flatten());
        }
        raw_i += 1;
    }

    // Apply `table:print-ranges` when it intersects populated cells.
    let (active_rows, active_vis_start, active_vis_end) =
        if let Some((pr0, pc0, pr1, pc1)) = setup.print_area {
            let col_start = vis_raw_cols.partition_point(|&rc| rc < pc0);
            let col_end = vis_raw_cols.partition_point(|&rc| rc <= pc1);
            let has_intersect = col_start < col_end
                && rows
                    .iter()
                    .any(|r| r.raw_row >= pr0 && r.raw_row <= pr1 && !r.cells.is_empty());
            if has_intersect {
                let filtered: Vec<usize> = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.raw_row >= pr0 && r.raw_row <= pr1)
                    .map(|(idx, _)| idx)
                    .collect();
                (filtered, col_start, col_end)
            } else {
                ((0..rows.len()).collect(), 0, max_cols)
            }
        } else {
            ((0..rows.len()).collect(), 0, max_cols)
        };

    let active_col_count = active_vis_end.saturating_sub(active_vis_start);
    let mut col_max_chars = vec![0_usize; active_col_count];
    for &r_idx in &active_rows {
        let mut vis_c = 0_usize;
        for cell in &rows[r_idx].cells {
            if cell.covered {
                vis_c += 1;
                continue;
            }
            if cell.colspan == 1 && vis_c >= active_vis_start && vis_c < active_vis_end {
                let local_c = vis_c - active_vis_start;
                col_max_chars[local_c] = col_max_chars[local_c].max(cell.plain_len);
            }
            vis_c += cell.colspan;
        }
    }

    let natural_widths: Vec<f32> = (0..active_col_count)
        .map(|local_c| {
            let global_c = active_vis_start + local_c;
            estimate_col_width_pt(vis_explicit_widths[global_c], col_max_chars[local_c])
        })
        .collect();

    let repeat_vis_cols: Vec<usize> = header_raw_cols
        .iter()
        .filter_map(|&rc| {
            let pos = vis_raw_cols[active_vis_start..active_vis_end]
                .binary_search(&rc)
                .ok()?;
            Some(pos)
        })
        .collect();

    let plan = plan_sheet_layout(
        &natural_widths,
        &repeat_vis_cols,
        setup,
        9.5,
        name,
        &package.diagnostics,
    );
    let page_css = plan.page_css();

    for (band_idx, band) in plan.bands.iter().enumerate() {
        if html.len() >= MAX_CHAPTER_HTML_BYTES {
            break;
        }
        if band_idx > 0 {
            let first_raw = vis_raw_cols[active_vis_start + band.first_own_vis];
            let last_raw = vis_raw_cols[active_vis_start + band.last_own_vis];
            let range_lbl = column_range_label(first_raw, last_raw);
            html.push_str("<div class=\"sheet-band-cont\"><h3 class=\"sheet-band-title\">");
            push_text(&mut html, &format!("{name} ({range_lbl})"));
            html.push_str("</h3>");
        }

        let _ = write!(
            html,
            "<table class=\"sheet\" style=\"width:{};\"><colgroup>",
            Pt(band.table_width_pt())
        );
        for &w in &band.widths_pt {
            let _ = write!(html, "<col style=\"width:{};\"/>", Pt(w));
        }
        html.push_str("</colgroup>");

        let leading_headers = active_rows
            .iter()
            .take_while(|&&r_idx| rows[r_idx].is_header)
            .count();
        let mut in_thead = false;
        let mut in_tbody = false;

        for (pos, &r_idx) in active_rows.iter().enumerate() {
            if html.len() >= MAX_CHAPTER_HTML_BYTES {
                break;
            }
            if pos == 0 && leading_headers > 0 {
                html.push_str("<thead>");
                in_thead = true;
            }
            if pos == leading_headers {
                if in_thead {
                    html.push_str("</thead>");
                    in_thead = false;
                }
                html.push_str("<tbody>");
                in_tbody = true;
            }
            let row = &rows[r_idx];
            if let Some(h) = row.height {
                let _ = write!(html, "<tr style=\"height:{};\">", Pt(h));
            } else {
                html.push_str("<tr>");
            }
            render_ods_row_for_band(
                row,
                active_vis_start,
                &band.vis_indices,
                plan.scale,
                &mut html,
            );
            html.push_str("</tr>");
        }
        if in_thead {
            html.push_str("</thead>");
        }
        if in_tbody {
            html.push_str("</tbody>");
        }
        html.push_str("</table>");
        if band_idx > 0 {
            html.push_str("</div>");
        }
    }

    if !shapes_html.is_empty() {
        let _ = write!(html, "<div class=\"sheet-shapes\">{shapes_html}</div>");
    }

    (html, page_css, active_col_count)
}

/// Emits the `<td>` cells of one `ODS` row for a single column band, clipping any `colspan`
/// that crosses a band boundary so every row stays aligned with the band's `<colgroup>`.
fn render_ods_row_for_band(
    row: &RenderedRow,
    active_vis_start: usize,
    band_vis_indices: &[usize],
    scale: f32,
    html: &mut String,
) {
    // Expand row cells into per-visible-column slots referencing the cell index and whether it is
    // the horizontal anchor of its span.
    let mut slot_cell: Vec<Option<(usize, bool)>> = Vec::new();
    for (cell_idx, cell) in row.cells.iter().enumerate() {
        if cell.covered {
            slot_cell.push(Some((cell_idx, false)));
        } else {
            slot_cell.push(Some((cell_idx, true)));
            for _ in 1..cell.colspan {
                slot_cell.push(Some((cell_idx, false)));
            }
        }
    }

    let mut bi = 0_usize;
    while bi < band_vis_indices.len() {
        let global_c = active_vis_start + band_vis_indices[bi];
        let Some(Some((cell_idx, is_anchor))) = slot_cell.get(global_c).copied() else {
            html.push_str("<td></td>");
            bi += 1;
            continue;
        };
        let cell = &row.cells[cell_idx];
        if cell.covered {
            // Covered by a vertical merge from an earlier row.
            bi += 1;
            continue;
        }
        if !is_anchor {
            // Covered by a horizontal `colspan` originating before this band; emit empty spacer.
            html.push_str("<td></td>");
            bi += 1;
            continue;
        }
        // Compute contiguous span within this band.
        let mut span = 1_usize;
        while bi + span < band_vis_indices.len()
            && band_vis_indices[bi + span] == band_vis_indices[bi + span - 1] + 1
        {
            let next_global = active_vis_start + band_vis_indices[bi + span];
            if slot_cell.get(next_global).copied().flatten() == Some((cell_idx, false)) {
                span += 1;
            } else {
                break;
            }
        }
        html.push_str("<td");
        if span > 1 {
            let _ = write!(html, " colspan=\"{span}\"");
        }
        if cell.rowspan > 1 {
            let _ = write!(html, " rowspan=\"{}\"", cell.rowspan);
        }
        if scale < 0.99 && cell.style_attr.contains("font-size:") {
            html.push_str(&scale_inline_font_size(&cell.style_attr, scale));
        } else {
            html.push_str(&cell.style_attr);
        }
        html.push('>');
        html.push_str(&cell.html);
        html.push_str("</td>");
        bi += span;
    }
}

fn scale_inline_font_size(style_attr: &str, scale: f32) -> String {
    let factor = scale.clamp(0.45, 1.0);
    let mut out = String::with_capacity(style_attr.len());
    let mut rest = style_attr;
    while let Some(pos) = rest.find("font-size:") {
        out.push_str(&rest[..pos + "font-size:".len()]);
        let after = &rest[pos + "font-size:".len()..];
        if let Some(semi) = after.find(';') {
            let val = after[..semi].trim();
            if let Some(pt_str) = val.strip_suffix("pt")
                && let Ok(pt) = pt_str.trim().parse::<f32>()
            {
                let _ = write!(out, "{}", Pt((pt * factor).max(5.0)));
            } else {
                out.push_str(val);
            }
            out.push(';');
            rest = &after[semi + 1..];
        } else {
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn visit_row_containers<'a>(
    container: Node<'a>,
    in_header: bool,
    visit_row: &mut impl FnMut(Node<'a>, bool),
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in container.elements() {
        match child.local_name() {
            "table-row" => visit_row(child, in_header),
            "table-header-rows" => visit_row_containers(child, true, visit_row, depth + 1),
            "table-rows" | "table-row-group" => {
                visit_row_containers(child, in_header, visit_row, depth + 1);
            }
            _ => {}
        }
    }
}

/// Parses one `ODS` row up to `max_used_col`, dropping trailing empty cells without allocating
/// repeated `Default`-styled padding cells and skipping hidden columns.
fn parse_ods_row<'a>(
    row: Node<'a>,
    package: &Package,
    styles: &OdfStyles,
    col_hidden: &[bool],
    max_used_col: usize,
    row_repeat: usize,
    deco_cache: &mut HashMap<&'a str, bool>,
) -> (Vec<RenderedCell>, bool) {
    struct DeferredSpan {
        html: String,
        plain_len: usize,
        style_attr: String,
        rowspan: usize,
        is_meaningful: bool,
    }

    let col_cap = max_used_col.min(MAX_COLS);
    let mut cells: Vec<RenderedCell> = Vec::new();
    let mut pending_blanks = 0_usize;
    let mut visible_cols = 0_usize;
    let mut raw_col = 0_usize;
    let mut last_non_empty = 0_usize;
    let mut cols_truncated = false;
    // Remaining `table:covered-table-cell` elements belonging to the current row's active
    // horizontal `colspan` anchor, together with the emitted cell index (or deferred anchor data
    // when the anchor's own column was hidden).
    let mut hspan_remaining = 0_usize;
    let mut hspan_owner: Option<usize> = None;
    let mut hspan_deferred: Option<DeferredSpan> = None;

    let flush_blanks = |cells: &mut Vec<RenderedCell>, pending: &mut usize| {
        if *pending > 0 {
            cells.resize_with(cells.len() + *pending, RenderedCell::blank);
            *pending = 0;
        }
    };

    for node in row.elements() {
        let is_covered = node.matches("covered-table-cell");
        if !is_covered && !node.matches("table-cell") {
            continue;
        }
        if visible_cols >= col_cap && !(is_covered && hspan_remaining > 0) {
            if !is_covered && ods_cell_has_value(node) {
                cols_truncated = true;
            }
            break;
        }
        let repeat = attr_local(node, "number-columns-repeated")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1);

        if is_covered {
            let max_hidden_ahead = col_hidden.len().saturating_sub(raw_col);
            let cap = col_cap
                .saturating_sub(visible_cols)
                .saturating_add(hspan_remaining)
                .saturating_add(max_hidden_ahead);
            let capped = repeat.min(cap);
            for _ in 0..capped {
                let hidden = col_hidden.get(raw_col).copied().unwrap_or(false);
                raw_col += 1;
                if hspan_remaining > 0 {
                    hspan_remaining -= 1;
                    if !hidden && visible_cols < col_cap {
                        if let Some(owner_idx) = hspan_owner {
                            cells[owner_idx].colspan += 1;
                            visible_cols += 1;
                        } else if let Some(deferred) = hspan_deferred.take() {
                            flush_blanks(&mut cells, &mut pending_blanks);
                            let is_meaningful = deferred.is_meaningful;
                            cells.push(RenderedCell {
                                covered: false,
                                html: deferred.html,
                                plain_len: deferred.plain_len,
                                style_attr: deferred.style_attr,
                                colspan: 1,
                                rowspan: deferred.rowspan,
                            });
                            let owner_idx = cells.len() - 1;
                            hspan_owner = Some(owner_idx);
                            visible_cols += 1;
                            if is_meaningful {
                                last_non_empty = cells.len();
                            }
                        }
                    }
                    if hspan_remaining == 0 {
                        hspan_owner = None;
                        hspan_deferred = None;
                    }
                } else if !hidden {
                    if visible_cols >= col_cap {
                        break;
                    }
                    flush_blanks(&mut cells, &mut pending_blanks);
                    cells.push(RenderedCell {
                        covered: true,
                        html: String::new(),
                        plain_len: 0,
                        style_attr: String::new(),
                        colspan: 1,
                        rowspan: 1,
                    });
                    visible_cols += 1;
                    last_non_empty = cells.len();
                }
            }
            continue;
        }

        // Any new `table:table-cell` ends an unfinished horizontal span.
        hspan_remaining = 0;
        hspan_owner = None;
        hspan_deferred = None;

        let style_name = attr_local(node, "style-name");
        let colspan = attr_local(node, "number-columns-spanned")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, MAX_COLS);
        let rowspan = attr_local(node, "number-rows-spanned")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, MAX_ROWS);

        // Fast O(1) skip for empty cells lacking visible borders or non-transparent background
        // (including `table:style-name="Default"` or font/alignment-only styles).
        if !ods_cell_has_value(node) && colspan == 1 && rowspan == 1 {
            let has_visible_deco = repeat <= MAX_DECORATED_EMPTY_REPEAT
                && row_repeat <= MAX_DECORATED_EMPTY_REPEAT
                && cached_cell_has_decoration(styles, style_name, deco_cache);
            if !has_visible_deco {
                let vis_adv = count_visible_cols_in_range(raw_col, repeat, col_hidden);
                raw_col = raw_col.saturating_add(repeat);
                let step = vis_adv.min(col_cap.saturating_sub(visible_cols));
                visible_cols += step;
                pending_blanks += step;
                if visible_cols >= col_cap {
                    break;
                }
                continue;
            }
        }

        let (cell_html, plain_len, is_number) =
            render_ods_cell_content(node, package, styles, style_name);
        let is_empty = cell_html.is_empty() && colspan == 1 && rowspan == 1;
        let has_visible_deco = is_empty
            && repeat <= MAX_DECORATED_EMPTY_REPEAT
            && row_repeat <= MAX_DECORATED_EMPTY_REPEAT
            && cached_cell_has_decoration(styles, style_name, deco_cache);
        let is_meaningful = !is_empty || has_visible_deco;

        if !is_meaningful {
            let vis_adv = count_visible_cols_in_range(raw_col, repeat, col_hidden);
            raw_col = raw_col.saturating_add(repeat);
            let step = vis_adv.min(col_cap.saturating_sub(visible_cols));
            visible_cols += step;
            pending_blanks += step;
            if visible_cols >= col_cap {
                break;
            }
            continue;
        }

        let avail = col_cap.saturating_sub(visible_cols);
        if !is_empty && repeat > MAX_COLS.saturating_sub(visible_cols) {
            cols_truncated = true;
        }
        let max_hidden_ahead = col_hidden.len().saturating_sub(raw_col);
        let capped = repeat
            .min(MAX_REPEATS)
            .min(avail.saturating_add(max_hidden_ahead));

        let mut css = styles.resolve_css("table-cell", style_name, StylePart::Cell);
        if is_number && !css.as_str().contains("text-align:") {
            css.set("text-align", "right");
        }
        let style_attr = css.attribute();

        for rep_i in 0..capped {
            if visible_cols >= col_cap {
                break;
            }
            let hidden = col_hidden.get(raw_col).copied().unwrap_or(false);
            raw_col += 1;
            let is_last_rep = rep_i + 1 == capped;
            if hidden {
                if is_last_rep && colspan > 1 {
                    hspan_remaining = colspan - 1;
                    hspan_owner = None;
                    hspan_deferred = Some(DeferredSpan {
                        html: cell_html.clone(),
                        plain_len,
                        style_attr: style_attr.clone(),
                        rowspan,
                        is_meaningful,
                    });
                }
                continue;
            }
            flush_blanks(&mut cells, &mut pending_blanks);
            cells.push(RenderedCell {
                covered: false,
                html: cell_html.clone(),
                plain_len,
                style_attr: style_attr.clone(),
                colspan: 1,
                rowspan,
            });
            visible_cols += 1;
            last_non_empty = cells.len();
            if is_last_rep && colspan > 1 {
                hspan_remaining = colspan - 1;
                hspan_owner = Some(cells.len() - 1);
                hspan_deferred = None;
            }
        }
    }

    cells.truncate(last_non_empty);
    (cells, cols_truncated)
}

fn render_ods_cell_content(
    cell: Node<'_>,
    package: &Package,
    styles: &OdfStyles,
    style_name: Option<&str>,
) -> (String, usize, bool) {
    let val_type = attr_local(cell, "value-type").unwrap_or("string");
    let is_number = matches!(val_type, "float" | "currency" | "percentage");

    let mut media_html = String::new();
    let mut para_parts: Vec<String> = Vec::new();
    let mut plain_parts: Vec<String> = Vec::new();
    let mut has_rich_markup = false;

    for child in cell.elements() {
        match child.local_name() {
            "p" | "h" => {
                let mut p_html = String::new();
                render_ods_inlines(child, package, styles, &mut p_html, &mut has_rich_markup, 0);
                if !p_html.is_empty() {
                    para_parts.push(p_html);
                    plain_parts.push(squeeze(&child.text()));
                }
            }
            "frame" | "g" | "custom-shape" | "rect" | "ellipse" | "circle" | "path" | "polygon"
            | "polyline" | "connector" | "regular-polygon" => {
                render_ods_draw_node(child, package, styles, &mut media_html, 0);
            }
            "annotation" | "tracked-changes" => {}
            _ => {}
        }
    }

    let (text_html, plain_len) = if !para_parts.is_empty() {
        let joined_plain = plain_parts.join("\n");
        let max_line = plain_parts
            .iter()
            .map(|p| p.chars().count())
            .max()
            .unwrap_or(0);
        let raw_attr = match val_type {
            "float" | "currency" | "percentage" => attr_local(cell, "value"),
            "date" => attr_local(cell, "date-value"),
            "time" => attr_local(cell, "time-value"),
            _ => None,
        };
        if !has_rich_markup
            && raw_attr.is_some_and(|raw| raw.trim() == joined_plain.trim())
            && let Some(formatted) = styles.format_data_value(style_name, val_type, cell)
        {
            let len = formatted.chars().count();
            let mut esc = String::new();
            push_text(&mut esc, &formatted);
            (esc, len)
        } else {
            (para_parts.join("<br/>"), max_line)
        }
    } else {
        let formatted = styles
            .format_data_value(style_name, val_type, cell)
            .or_else(|| default_cell_value_string(val_type, cell));
        let mut esc = String::new();
        let mut len = 0_usize;
        if let Some(val) = formatted {
            len = val.chars().count();
            push_text(&mut esc, &val);
        }
        (esc, len)
    };

    let mut out = text_html;
    if !media_html.is_empty() {
        out.push_str(&media_html);
    }
    (out, plain_len, is_number)
}

fn default_cell_value_string(val_type: &str, cell: Node<'_>) -> Option<String> {
    match val_type {
        "float" => attr_local(cell, "value").map(str::to_owned),
        "currency" => {
            let raw = attr_local(cell, "value")?;
            let cur = attr_local(cell, "currency");
            if let Ok(num) = raw.parse::<f64>() {
                let sign = if num < 0.0 { "-" } else { "" };
                let digits = format_decimal(num.abs(), 2, 1, true);
                match cur {
                    Some(code) => {
                        let sym = currency_symbol(code);
                        if sym.is_empty() {
                            Some(format!("{sign}{code} {digits}"))
                        } else {
                            Some(format!("{sign}{sym}{digits}"))
                        }
                    }
                    None => Some(format!("{sign}{digits}")),
                }
            } else {
                Some(match cur {
                    Some(code) => format!("{code} {raw}"),
                    None => raw.to_owned(),
                })
            }
        }
        "percentage" => attr_local(cell, "value")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| {
                let pct = v * 100.0;
                if (pct - pct.round()).abs() < 1e-6 {
                    format!("{:.0}%", pct.round())
                } else {
                    let formatted = format!("{pct:.2}");
                    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
                    format!("{trimmed}%")
                }
            }),
        "date" => attr_local(cell, "date-value").map(str::to_owned),
        "time" => {
            let raw = attr_local(cell, "time-value")?;
            if let Some((h, m, s)) = parse_odf_duration(raw) {
                Some(format!("{h:02}:{m:02}:{:02}", s.round() as u32))
            } else {
                Some(raw.to_owned())
            }
        }
        "boolean" => attr_local(cell, "boolean-value").map(|b| {
            if b.eq_ignore_ascii_case("true") {
                "TRUE".to_owned()
            } else {
                "FALSE".to_owned()
            }
        }),
        _ => attr_local(cell, "string-value").map(str::to_owned),
    }
}

fn render_ods_inlines(
    node: Node<'_>,
    package: &Package,
    styles: &OdfStyles,
    out: &mut String,
    has_rich_markup: &mut bool,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        push_text(out, &node.text());
        return;
    }
    for child in node.children() {
        match child.kind() {
            NodeKind::Text | NodeKind::CData => {
                push_text(out, child.value().unwrap_or_default());
            }
            NodeKind::Element => match child.local_name() {
                "a" => {
                    *has_rich_markup = true;
                    let raw_href = attr_local(child, "href").unwrap_or("");
                    let rewritten;
                    let href = if let Some(fragment) = raw_href.strip_prefix('#') {
                        rewritten = format!("#{}", identifier("bm-", fragment));
                        rewritten.as_str()
                    } else {
                        raw_href
                    };
                    let _ = write!(out, "<a href=\"{}\">", escape_attribute(href));
                    render_ods_inlines(child, package, styles, out, has_rich_markup, depth + 1);
                    out.push_str("</a>");
                }
                "span" => {
                    let (mut css, pos) = styles.resolve_text_span(attr_local(child, "style-name"));
                    match pos {
                        TextPos::Super(scale) => {
                            *has_rich_markup = true;
                            if (scale - 0.75).abs() > 0.01 || !css.as_str().contains("font-size:") {
                                css.set("font-size", format!("{scale:.2}em"));
                            }
                            let _ = write!(out, "<sup{}>", css.attribute());
                            render_ods_inlines(
                                child,
                                package,
                                styles,
                                out,
                                has_rich_markup,
                                depth + 1,
                            );
                            out.push_str("</sup>");
                        }
                        TextPos::Sub(scale) => {
                            *has_rich_markup = true;
                            if (scale - 0.75).abs() > 0.01 || !css.as_str().contains("font-size:") {
                                css.set("font-size", format!("{scale:.2}em"));
                            }
                            let _ = write!(out, "<sub{}>", css.attribute());
                            render_ods_inlines(
                                child,
                                package,
                                styles,
                                out,
                                has_rich_markup,
                                depth + 1,
                            );
                            out.push_str("</sub>");
                        }
                        TextPos::Normal => {
                            if css.is_empty() {
                                render_ods_inlines(
                                    child,
                                    package,
                                    styles,
                                    out,
                                    has_rich_markup,
                                    depth + 1,
                                );
                            } else {
                                *has_rich_markup = true;
                                let _ = write!(out, "<span{}>", css.attribute());
                                render_ods_inlines(
                                    child,
                                    package,
                                    styles,
                                    out,
                                    has_rich_markup,
                                    depth + 1,
                                );
                                out.push_str("</span>");
                            }
                        }
                    }
                }
                "bookmark" | "bookmark-start" => {
                    if let Some(name) = attr_local(child, "name") {
                        *has_rich_markup = true;
                        let id = identifier("bm-", name);
                        let _ = write!(out, "<a id=\"{}\"></a>", escape_attribute(&id));
                    }
                }
                "annotation" | "annotation-end" | "bookmark-end" | "tracked-changes" => {}
                "frame" => {
                    *has_rich_markup = true;
                    render_ods_draw_node(child, package, styles, out, depth + 1);
                }
                "line-break" => {
                    *has_rich_markup = true;
                    out.push_str("<br/>");
                }
                "tab" => out.push_str("&#160;&#160;&#160;&#160;"),
                "s" => {
                    let count = attr_local(child, "c")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(1)
                        .min(MAX_SPACES);
                    for _ in 0..count {
                        out.push_str("&#160;");
                    }
                }
                _ => render_ods_inlines(child, package, styles, out, has_rich_markup, depth + 1),
            },
            _ => {}
        }
    }
}

fn render_ods_draw_node(
    node: Node<'_>,
    package: &Package,
    styles: &OdfStyles,
    out: &mut String,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    match node.local_name() {
        "frame" => {
            let w_pt = attr_local(node, "width").and_then(length);
            let h_pt = attr_local(node, "height").and_then(length);
            let mut size_css = Css::default();
            if let Some(w) = w_pt {
                size_css.set("width", Pt(w));
            }
            if let Some(h) = h_pt {
                size_css.set("height", Pt(h));
            }
            if let Some(obj) = node.child("object")
                && let Some(href) = attr_local(obj, "href")
            {
                let clean = href
                    .trim()
                    .trim_start_matches('/')
                    .trim_start_matches("./")
                    .trim_end_matches('/');
                let chart_path = normalize_name(&format!("{clean}/content.xml"));
                if let Some(chart_doc) = package.xml(&chart_path)
                    && let Some(root) = chart_doc.root()
                    && let Some(model) = charts::parse_odf_chart(root)
                {
                    let cw = w_pt.unwrap_or(320.0).clamp(160.0, 720.0);
                    let ch = h_pt.unwrap_or(200.0).clamp(100.0, 540.0);
                    let svg = charts::render_chart_svg(&model, cw, ch);
                    let _ = write!(
                        out,
                        "<div class=\"ods-shape\" style=\"width:{};height:{};\">{svg}</div>",
                        Pt(cw),
                        Pt(ch)
                    );
                    return;
                }
            }
            if let Some(img) = node.child("image")
                && let Some(href) = attr_local(img, "href")
            {
                let path = normalize_name(href);
                if package.archive.contains(&path) {
                    let alt = odf_alt_attribute(node);
                    let _ = write!(
                        out,
                        "<img src=\"{}\"{alt}{}/>",
                        escape_attribute(&address(&path)),
                        size_css.attribute()
                    );
                    return;
                }
            }
            if let Some(tb) = node.child("text-box") {
                let mut has_rich = false;
                for p in tb.elements().filter(|n| n.matches("p") || n.matches("h")) {
                    out.push_str("<div>");
                    render_ods_inlines(p, package, styles, out, &mut has_rich, depth + 1);
                    out.push_str("</div>");
                }
            }
        }
        "g" => {
            for child in node.elements() {
                render_ods_draw_node(child, package, styles, out, depth + 1);
            }
        }
        "custom-shape" | "rect" | "ellipse" | "circle" | "path" | "polygon" | "polyline"
        | "connector" | "regular-polygon" => {
            if let Some(svg) = render_odf_vector_svg(node, styles) {
                let mut css = Css::default();
                if let Some(w) = attr_local(node, "width").and_then(length) {
                    css.set("width", Pt(w));
                }
                if let Some(h) = attr_local(node, "height").and_then(length) {
                    css.set("height", Pt(h));
                }
                let _ = write!(
                    out,
                    "<div class=\"ods-shape\"{}>{svg}</div>",
                    css.attribute()
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use rupdf_display::{Event, LinkTarget, PageOptions};

    use super::super::super::package::testing::zip;
    use super::*;

    const TINY_PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, b'I', b'D', b'A', b'T', 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];

    fn test_options() -> OpenOptions {
        OpenOptions {
            fonts: Arc::new(rupdf_font::FontLibrary::bundled()),
            ..OpenOptions::default()
        }
    }

    #[test]
    fn ods_bounds_huge_repeats_and_skips_hidden_rows() {
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:body><office:spreadsheet>
              <table:table table:name="Budget">
                <table:table-column table:number-columns-repeated="16384"/>
                <table:table-row>
                  <table:table-cell office:value-type="string" table:number-columns-spanned="2"><text:p>Q1</text:p></table:table-cell>
                  <table:covered-table-cell/>
                  <table:table-cell table:number-columns-repeated="16382"/>
                </table:table-row>
                <table:table-row table:visibility="collapse">
                  <table:table-cell office:value-type="string"><text:p>Hidden</text:p></table:table-cell>
                </table:table-row>
                <table:table-row>
                  <table:table-cell office:value-type="string"><text:p>Rev</text:p></table:table-cell>
                  <table:table-cell office:value-type="currency" office:currency="USD" office:value="42.5"><text:p>$42.50</text:p></table:table-cell>
                </table:table-row>
                <table:table-row table:number-rows-repeated="1048576">
                  <table:table-cell table:number-columns-repeated="16384"/>
                </table:table-row>
              </table:table>
            </office:spreadsheet></office:body>
        </office:document-content>"#;
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet",
            ),
            ("content.xml", content),
        ]);
        let doc = open(file, &OpenOptions::default()).expect("opens ODS");
        assert_eq!(doc.format(), DocumentFormat::Ods);
        assert_eq!(doc.outline()[0].title, "Budget");
    }

    #[test]
    fn ods_preserves_hyperlinks_images_data_styles_and_hidden_sheet_filtering() {
        let styles = br#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0">
            <office:styles>
              <number:currency-style style:name="N101">
                <number:currency-symbol>EUR </number:currency-symbol>
                <number:number number:decimal-places="2" number:min-integer-digits="1" number:grouping="true"/>
              </number:currency-style>
              <number:percentage-style style:name="N102">
                <number:number number:decimal-places="1" number:min-integer-digits="1"/>
                <number:text>%</number:text>
              </number:percentage-style>
              <number:date-style style:name="N103">
                <number:year number:style="long"/>
                <number:text>/</number:text>
                <number:month number:style="long"/>
                <number:text>/</number:text>
                <number:day number:style="long"/>
              </number:date-style>
            </office:styles>
        </office:document-styles>"#;
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
            xmlns:xlink="http://www.w3.org/1999/xlink">
            <office:automatic-styles>
              <style:style style:name="ceCur" style:family="table-cell" style:data-style-name="N101"/>
              <style:style style:name="cePct" style:family="table-cell" style:data-style-name="N102"/>
              <style:style style:name="ceDate" style:family="table-cell" style:data-style-name="N103"/>
              <style:style style:name="taHidden" style:family="table">
                <style:table-properties table:display="false"/>
              </style:style>
            </office:automatic-styles>
            <office:body><office:spreadsheet>
              <table:table table:name="Summary">
                <table:shapes>
                  <draw:frame svg:width="24pt" svg:height="24pt">
                    <draw:image xlink:href="Pictures/sheet.png"/>
                  </draw:frame>
                </table:shapes>
                <table:table-row>
                  <table:table-cell office:value-type="string">
                    <text:p><text:a xlink:href="https://example.org/report">ReportLink</text:a></text:p>
                  </table:table-cell>
                  <table:table-cell table:style-name="ceCur" office:value-type="currency" office:currency="EUR" office:value="1234.5"/>
                  <table:table-cell table:style-name="cePct" office:value-type="percentage" office:value="0.125"/>
                  <table:table-cell table:style-name="ceDate" office:value-type="date" office:date-value="2026-04-09"/>
                  <table:table-cell>
                    <draw:frame svg:width="18pt" svg:height="18pt">
                      <draw:image xlink:href="Pictures/cell.png"/>
                    </draw:frame>
                  </table:table-cell>
                </table:table-row>
                <table:table-row table:visibility="collapse">
                  <table:table-cell office:value-type="string"><text:p>CollapsedRowText</text:p></table:table-cell>
                </table:table-row>
              </table:table>
              <table:table table:name="HiddenSheet" table:style-name="taHidden">
                <table:table-row>
                  <table:table-cell office:value-type="string"><text:p>SecretSheet</text:p></table:table-cell>
                </table:table-row>
              </table:table>
            </office:spreadsheet></office:body>
        </office:document-content>"#;
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet",
            ),
            ("styles.xml", styles),
            ("content.xml", content),
            ("Pictures/sheet.png", TINY_PNG),
            ("Pictures/cell.png", TINY_PNG),
        ]);

        let opts = test_options();
        let doc = open(Arc::clone(&file), &opts).expect("opens ODS");
        assert_eq!(doc.outline().len(), 1);
        assert_eq!(doc.outline()[0].title, "Summary");

        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("page 0 display list");
        let mut text = String::new();
        let mut image_count = 0_usize;
        for event in list.events() {
            match event {
                Event::FillText { text: run, .. } => {
                    for span in &run.spans {
                        text.push_str(span.text());
                        text.push(' ');
                    }
                }
                Event::FillImage { .. } => image_count += 1,
                _ => {}
            }
        }
        assert!(text.contains("EUR 1,234.50"), "currency format: {text}");
        assert!(text.contains("12.5%"), "pct format: {text}");
        assert!(text.contains("2026/04/09"), "date format: {text}");
        assert!(
            !text.contains("CollapsedRowText"),
            "hidden row leaked: {text}"
        );
        assert_eq!(
            image_count, 2,
            "expected both cell-anchored and table:shapes images"
        );

        let links = doc.links(0).expect("page 0 links");
        assert!(
            links.iter().any(
                |l| matches!(&l.target, LinkTarget::Uri(u) if u == "https://example.org/report")
            ),
            "expected cell hyperlink, got {links:?}"
        );

        let mut show_hidden = test_options();
        show_hidden.office.include_hidden = true;
        let doc_all = open(file, &show_hidden).expect("opens ODS with hidden items");
        assert_eq!(doc_all.outline().len(), 2);
        assert_eq!(doc_all.outline()[1].title, "HiddenSheet");
    }

    #[test]
    fn ods_applies_number_display_factor_scaling() {
        let styles = br#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0">
            <office:styles>
              <number:number-style style:name="NThousands">
                <number:number number:decimal-places="0" number:min-integer-digits="1" number:grouping="true" number:display-factor="1000"/>
                <number:text> k</number:text>
              </number:number-style>
              <style:style style:name="ceK" style:family="table-cell" style:data-style-name="NThousands"/>
            </office:styles>
        </office:document-styles>"#;
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:body><office:spreadsheet>
              <table:table table:name="Scaled">
                <table:table-row>
                  <table:table-cell table:style-name="ceK" office:value-type="float" office:value="1234000"/>
                  <table:table-cell table:style-name="ceK" office:value-type="float" office:value="1234567"><text:p>1234567</text:p></table:table-cell>
                </table:table-row>
              </table:table>
            </office:spreadsheet></office:body>
        </office:document-content>"#;
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet",
            ),
            ("styles.xml", styles),
            ("content.xml", content),
        ]);
        let doc = open(file, &test_options()).expect("opens ODS");
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("renders page 0");
        let mut text = String::new();
        for event in list.events() {
            if let Event::FillText { text: run, .. } = event {
                for span in &run.spans {
                    text.push_str(span.text());
                }
                text.push(' ');
            }
        }
        assert!(text.contains("1,234 k"), "scaled 1234000 failed: {text}");
        assert!(text.contains("1,235 k"), "scaled 1234567 failed: {text}");
    }

    #[test]
    fn ods_colspan_covered_cells_and_non_integer_percentage_format() {
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:body><office:spreadsheet>
              <table:table table:name="Spans">
                <table:table-column/>
                <table:table-column table:visibility="collapse"/>
                <table:table-column/>
                <table:table-column/>
                <table:table-row>
                  <table:table-cell office:value-type="string" table:number-columns-spanned="3"><text:p>Wide</text:p></table:table-cell>
                  <table:covered-table-cell table:number-columns-repeated="2"/>
                  <table:table-cell office:value-type="percentage" office:value="0.125"/>
                </table:table-row>
                <table:table-row>
                  <table:table-cell office:value-type="string"><text:p>A</text:p></table:table-cell>
                  <table:table-cell office:value-type="string"><text:p>HiddenCol</text:p></table:table-cell>
                  <table:table-cell office:value-type="string"><text:p>B</text:p></table:table-cell>
                  <table:table-cell office:value-type="string"><text:p>C</text:p></table:table-cell>
                </table:table-row>
              </table:table>
            </office:spreadsheet></office:body>
        </office:document-content>"#;
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet",
            ),
            ("content.xml", content),
        ]);
        let package = Package::open(file, &test_options()).expect("opens package");
        let doc_xml = package.xml("content.xml").expect("content.xml");
        let table = doc_xml
            .root()
            .and_then(|r| r.child("body"))
            .and_then(|b| b.child("spreadsheet"))
            .and_then(|s| s.child("table"))
            .expect("table");
        let styles = OdfStyles::default();
        let (html, col_count) = render_ods_sheet(table, "Spans", &package, &styles, false);
        assert_eq!(col_count, 3, "expected 3 visible columns, html={html}");
        assert!(
            html.contains("<td colspan=\"2\">Wide</td>"),
            "hidden middle col should shrink colspan 3->2: {html}"
        );
        assert!(html.contains(">12.5%</td>"), "single percent sign: {html}");
        assert!(!html.contains("%%"), "must not emit double percent: {html}");
        assert!(
            !html.contains("HiddenCol"),
            "hidden column must stay hidden: {html}"
        );
    }

    #[test]
    fn ods_libreoffice_million_row_default_styled_sheet_finishes_fast() {
        use std::time::Instant;

        use rupdf_core::CancelToken;

        let styles = br#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
            <office:styles>
              <style:default-style style:family="table-cell">
                <style:text-properties fo:font-family="Liberation Sans" fo:font-size="10pt"/>
              </style:default-style>
              <style:style style:name="Default" style:family="table-cell">
                <style:table-cell-properties fo:border="none" fo:background-color="transparent"/>
                <style:text-properties fo:font-family="Liberation Sans" fo:font-size="10pt"/>
              </style:style>
            </office:styles>
        </office:document-styles>"#;
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:automatic-styles>
              <style:style style:name="co1" style:family="table-column">
                <style:table-column-properties style:column-width="2.26cm"/>
              </style:style>
              <style:style style:name="ceFontOnly" style:family="table-cell" style:parent-style-name="Default">
                <style:table-cell-properties fo:border="none" style:vertical-align="bottom"/>
                <style:text-properties fo:font-size="11pt"/>
              </style:style>
            </office:automatic-styles>
            <office:body><office:spreadsheet>
              <table:table table:name="CalcExport">
                <table:table-column table:style-name="co1" table:number-columns-repeated="16384" table:default-cell-style-name="Default"/>
                <table:table-row>
                  <table:table-cell table:style-name="Default" office:value-type="string"><text:p>Item</text:p></table:table-cell>
                  <table:table-cell table:style-name="Default" office:value-type="string"><text:p>Amount</text:p></table:table-cell>
                  <table:table-cell table:style-name="Default" office:value-type="string"><text:p>Notes</text:p></table:table-cell>
                  <table:table-cell table:style-name="Default" table:number-columns-repeated="16381"/>
                </table:table-row>
                <table:table-row>
                  <table:table-cell table:style-name="ceFontOnly" office:value-type="string"><text:p>Alpha</text:p></table:table-cell>
                  <table:table-cell table:style-name="ceFontOnly" office:value-type="float" office:value="125"><text:p>125</text:p></table:table-cell>
                  <table:table-cell table:style-name="ceFontOnly" office:value-type="string"><text:p>OK</text:p></table:table-cell>
                  <table:table-cell table:style-name="ceFontOnly" table:number-columns-repeated="16370"/>
                </table:table-row>
                <table:table-row table:number-rows-repeated="1048575">
                  <table:table-cell table:style-name="Default" table:number-columns-repeated="16370"/>
                </table:table-row>
              </table:table>
            </office:spreadsheet></office:body>
        </office:document-content>"#;

        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet",
            ),
            ("styles.xml", styles),
            ("content.xml", content),
        ]);

        let started = Instant::now();
        let doc = open(file, &test_options()).expect("opens Calc ODS");
        let pages = doc.page_count(&CancelToken::new()).expect("page count");
        assert_eq!(pages, 1, "trailing million rows must not add blank pages");
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("page 0 renders");
        let elapsed = started.elapsed();
        assert!(
            elapsed.as_secs_f64() < 0.5,
            "Calc 1M-row ODS took {:.3}s, expected < 0.5s",
            elapsed.as_secs_f64()
        );

        let mut text = String::new();
        for event in list.events() {
            if let Event::FillText { text: run, .. } = event {
                for span in &run.spans {
                    text.push_str(span.text());
                }
                text.push(' ');
            }
        }
        assert!(text.contains("Item") && text.contains("Amount") && text.contains("Notes"));
        assert!(text.contains("Alpha") && text.contains("125") && text.contains("OK"));
    }

    #[test]
    fn ods_wide_15_column_sheet_paginates_all_columns_without_clipping() {
        use rupdf_core::CancelToken;

        let mut header_cells = String::new();
        let mut data_cells = String::new();
        for c in 1..=15 {
            let _ = write!(
                header_cells,
                "<table:table-cell office:value-type=\"string\"><text:p>ColHdr{c:02}</text:p></table:table-cell>"
            );
            let _ = write!(
                data_cells,
                "<table:table-cell office:value-type=\"string\"><text:p>ValCell{c:02}</text:p></table:table-cell>"
            );
        }
        let content = format!(
            "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
             xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
             xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
             xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\">\
             <office:automatic-styles>\
               <style:style style:name=\"coWide\" style:family=\"table-column\">\
                 <style:table-column-properties style:column-width=\"4cm\"/>\
               </style:style>\
             </office:automatic-styles>\
             <office:body><office:spreadsheet>\
               <table:table table:name=\"Wide15\">\
                 <table:table-column table:style-name=\"coWide\" table:number-columns-repeated=\"15\"/>\
                 <table:table-row>{header_cells}</table:table-row>\
                 <table:table-row>{data_cells}</table:table-row>\
               </table:table>\
             </office:spreadsheet></office:body></office:document-content>"
        );
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet",
            ),
            ("content.xml", content.as_bytes()),
        ]);

        let doc = open(file, &test_options()).expect("opens wide ODS");
        let page_count = doc.page_count(&CancelToken::new()).expect("page count");
        assert!(
            page_count >= 2,
            "15 x 4cm columns should split across >= 2 column-band pages, got {page_count}"
        );
        let mut all_text = String::new();
        for p in 0..page_count {
            let (pw, ph) = doc.page_size(p).expect("page size");
            assert!(pw > ph, "wide ODS page {p} should be landscape: {pw}x{ph}");
            let list = doc
                .display_list(p, &PageOptions::default())
                .expect("page display list");
            for event in list.events() {
                if let Event::FillText {
                    text: run,
                    transform,
                    ..
                } = event
                {
                    for span in &run.spans {
                        let tx = span.matrix.concat(*transform).e;
                        assert!(
                            tx <= pw + 2.0,
                            "text '{}' at x={tx} clipped past page width {pw}",
                            span.text()
                        );
                        all_text.push_str(span.text());
                    }
                    all_text.push(' ');
                }
            }
        }
        for c in 1..=15 {
            let hdr = format!("ColHdr{c:02}");
            let val = format!("ValCell{c:02}");
            assert!(all_text.contains(&hdr), "missing {hdr} in: {all_text}");
            assert!(all_text.contains(&val), "missing {val} in: {all_text}");
        }
    }
}
