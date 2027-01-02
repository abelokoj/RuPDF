//! Microsoft Excel (`XLSX`, `ECMA-376` `SpreadsheetML`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use rupdf_core::DocumentFormat;
use rupdf_core::xml::{Document, Node, escape_attribute};
use rupdf_display::{MetadataKey, PagedDocument};

use super::super::markup::{self, Css, Pt, address, font_family, push_text, squeeze};
use super::super::package::{Package, Relationships, related};
use super::charts;
use super::sheet_layout::{
    SheetOrientation, SheetPrintSetup, column_range_label, estimate_col_width_pt, paper_size_pt,
    plan_sheet_layout, push_run_over,
};
use super::{
    MAX_CELLS, MAX_CHAPTER_HTML_BYTES, MAX_COLS, MAX_DEPTH, MAX_MERGED_CELLS, MAX_ROWS, MAX_SHEETS,
    Theme, alpha_label, apply_shade, apply_tint, attr_local, attr_rel_id, emu_to_pt,
    excel_serial_to_datetime, format_rgb, ooxml_alt_attribute, ooxml_metadata, parse_hex_rgb,
};
use crate::html::{Book, Chapter, HtmlSource, PageSizing, TocEntry};
use crate::{OpenOptions, ReflowError};

/// Maximum empty spacer rows emitted across a single blank gap between populated rows.
const MAX_GAP_ROWS: usize = 32;
/// Default worksheet row height in points when `ht` is omitted.
const DEFAULT_ROW_HEIGHT_PT: f32 = 15.0;
/// Default worksheet column width in points when `<cols>` omits a column.
const DEFAULT_COL_WIDTH_PT: f32 = 54.0;

/// Standard 64-entry `BIFF8` / `OOXML` `indexedColors` RGB palette (`ECMA-376` §18.8.27).
const DEFAULT_INDEXED_COLORS: [[u8; 3]; 64] = [
    [0x00, 0x00, 0x00],
    [0xFF, 0xFF, 0xFF],
    [0xFF, 0x00, 0x00],
    [0x00, 0xFF, 0x00],
    [0x00, 0x00, 0xFF],
    [0xFF, 0xFF, 0x00],
    [0xFF, 0x00, 0xFF],
    [0x00, 0xFF, 0xFF],
    [0x00, 0x00, 0x00],
    [0xFF, 0xFF, 0xFF],
    [0xFF, 0x00, 0x00],
    [0x00, 0xFF, 0x00],
    [0x00, 0x00, 0xFF],
    [0xFF, 0xFF, 0x00],
    [0xFF, 0x00, 0xFF],
    [0x00, 0xFF, 0xFF],
    [0x80, 0x00, 0x00],
    [0x00, 0x80, 0x00],
    [0x00, 0x00, 0x80],
    [0x80, 0x80, 0x00],
    [0x80, 0x00, 0x80],
    [0x00, 0x80, 0x80],
    [0xC0, 0xC0, 0xC0],
    [0x80, 0x80, 0x80],
    [0x99, 0x99, 0xFF],
    [0x99, 0x33, 0x66],
    [0xFF, 0xFF, 0xCC],
    [0xCC, 0xFF, 0xFF],
    [0x66, 0x00, 0x66],
    [0xFF, 0x80, 0x80],
    [0x00, 0x66, 0xCC],
    [0xCC, 0xCC, 0xFF],
    [0x00, 0x00, 0x80],
    [0xFF, 0x00, 0xFF],
    [0xFF, 0xFF, 0x00],
    [0x00, 0xFF, 0xFF],
    [0x80, 0x00, 0x80],
    [0x80, 0x00, 0x00],
    [0x00, 0x80, 0x80],
    [0x00, 0x00, 0xFF],
    [0x00, 0xCC, 0xFF],
    [0xCC, 0xFF, 0xFF],
    [0xCC, 0xFF, 0xCC],
    [0xFF, 0xFF, 0x99],
    [0x99, 0xCC, 0xFF],
    [0xFF, 0x99, 0xCC],
    [0xCC, 0x99, 0xFF],
    [0xFF, 0xCC, 0x99],
    [0x33, 0x66, 0xFF],
    [0x33, 0xCC, 0xCC],
    [0x99, 0xCC, 0x00],
    [0xFF, 0xCC, 0x00],
    [0xFF, 0x99, 0x00],
    [0xFF, 0x66, 0x00],
    [0x66, 0x66, 0x99],
    [0x96, 0x96, 0x96],
    [0x00, 0x33, 0x66],
    [0x33, 0x99, 0x66],
    [0x00, 0x33, 0x00],
    [0x33, 0x33, 0x00],
    [0x99, 0x33, 0x00],
    [0x99, 0x33, 0x66],
    [0x33, 0x33, 0x99],
    [0x33, 0x33, 0x33],
];

/// Empty styled cells further than this from the data do not make a sheet wider or taller.
const MAX_STYLED_GAP_COLS: usize = 12;
const MAX_STYLED_GAP_ROWS: usize = 12;

/// Base style sheet for spreadsheet chapters.
const BASE_CSS: &str = "body { font-family: \"Calibri\", sans-serif; font-size: 9.5pt; margin: 0; }
h2.sheet-title { font-size: 12pt; margin: 0 0 6pt 0; break-after: avoid; }
table.sheet { border-collapse: collapse; table-layout: fixed; }
table.sheet.landscape { max-width: none; }
table.sheet td { border: 0.5pt solid #d9d9d9; padding: 2pt 4pt; vertical-align: bottom; overflow-wrap: break-word; word-break: break-word; }
table.sheet td.has-drawing { overflow: visible; vertical-align: top; }
div.drawing-shape { border: 0.5pt solid #888; background-color: #f8fafc; padding: 3pt 5pt; box-sizing: border-box; }
div.sheet-drawings { margin-top: 8pt; }
div.sheet-drawing-item { margin: 4pt 0; }";

/// Opens an `XLSX` workbook, turning each visible worksheet into a chapter.
///
/// # Errors
///
/// Returns [`ReflowError::Encrypted`] for password-protected workbooks,
/// [`ReflowError::Unsupported`] for legacy binary `.xls` files, or
/// [`ReflowError::Corrupt`] if `xl/workbook.xml` is missing or contains no sheets.
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let package = Package::open(data, options)?;
    let root_rels = package.relationships("");
    let wb_path = related(&root_rels, "officeDocument")
        .unwrap_or("xl/workbook.xml")
        .to_owned();
    let wb_doc = package
        .xml(&wb_path)
        .ok_or(ReflowError::Corrupt("missing xl/workbook.xml"))?;
    let wb_root = wb_doc
        .root()
        .ok_or(ReflowError::Corrupt("empty xl/workbook.xml"))?;

    let date_1904 = wb_root
        .child("workbookPr")
        .and_then(|p| attr_local(p, "date1904"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

    let wb_rels = package.relationships(&wb_path);
    let theme = Theme::read(
        &package,
        related(&wb_rels, "theme").unwrap_or("xl/theme/theme1.xml"),
    );
    let styles = WorkbookStyles::read(
        &package,
        related(&wb_rels, "styles").unwrap_or("xl/styles.xml"),
        &theme,
    );
    let shared_strings = read_shared_strings(
        &package,
        related(&wb_rels, "sharedStrings").unwrap_or("xl/sharedStrings.xml"),
        &theme,
        &styles.indexed_colors,
    );

    let metadata = ooxml_metadata(&package);
    let doc_title = metadata
        .iter()
        .find(|(k, _)| *k == MetadataKey::Title)
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let language = metadata
        .iter()
        .find(|(k, _)| *k == MetadataKey::Language)
        .map(|(_, v)| v.as_str());

    let sheet_nodes: Vec<Node<'_>> = wb_root
        .child("sheets")
        .into_iter()
        .flat_map(Node::elements)
        .filter(|n| n.matches("sheet"))
        .take(MAX_SHEETS)
        .collect();

    struct LoadedSheet {
        raw_sheet_idx: usize,
        sheet_idx: usize,
        name: String,
        target: String,
        doc: Document,
    }

    let mut loaded_sheets: Vec<LoadedSheet> = Vec::new();
    let mut name_to_idx: HashMap<String, usize> = HashMap::new();
    let mut raw_name_to_raw_idx: HashMap<String, usize> = HashMap::new();

    for (raw_sheet_idx, sheet_node) in sheet_nodes.into_iter().enumerate() {
        let name = attr_local(sheet_node, "name").unwrap_or("Sheet").to_owned();
        raw_name_to_raw_idx.insert(name.to_lowercase(), raw_sheet_idx);
        let state = attr_local(sheet_node, "state").unwrap_or("visible");
        if !options.office.include_hidden && (state == "hidden" || state == "veryHidden") {
            continue;
        }
        let Some(rid) = attr_rel_id(sheet_node) else {
            continue;
        };
        let Some(rel) = wb_rels.get(rid) else {
            continue;
        };
        let Some(sheet_doc) = package.xml(&rel.target) else {
            continue;
        };
        if sheet_doc.root().is_none() {
            continue;
        }
        let sheet_idx = loaded_sheets.len();
        name_to_idx.insert(name.to_lowercase(), sheet_idx);
        loaded_sheets.push(LoadedSheet {
            raw_sheet_idx,
            sheet_idx,
            name,
            target: rel.target.clone(),
            doc: sheet_doc,
        });
    }

    let print_defs_by_raw_sheet = read_workbook_print_defs(wb_root, &raw_name_to_raw_idx);

    // Pre-scan internal workbook hyperlink targets so targeted cells are guaranteed to exist and
    // carry `id="sheet-<idx>-<cell>"` anchors even when the target cell is empty.
    let mut anchored_targets: HashMap<usize, HashSet<(usize, usize)>> = HashMap::new();
    for ls in &loaded_sheets {
        let Some(sroot) = ls.doc.root() else {
            continue;
        };
        if let Some(hl_list) = sroot.child("hyperlinks") {
            for hl in hl_list.elements().filter(|n| n.matches("hyperlink")) {
                if let Some(loc) = attr_local(hl, "location")
                    && let Some((t_idx, Some(coord))) =
                        parse_workbook_location(loc, ls.sheet_idx, &name_to_idx)
                {
                    anchored_targets.entry(t_idx).or_default().insert(coord);
                }
            }
        }
    }

    let sheet_count = loaded_sheets.len();
    let mut has_content = false;
    let mut chapters = Vec::with_capacity(sheet_count);
    let mut toc = Vec::with_capacity(sheet_count);

    for ls in loaded_sheets {
        let Some(sheet_root) = ls.doc.root() else {
            continue;
        };
        let sheet_rels = package.relationships(&ls.target);
        let chapter_path = format!("sheets/sheet{}.xhtml", ls.sheet_idx);
        let empty_set = HashSet::new();
        let target_cells = anchored_targets.get(&ls.sheet_idx).unwrap_or(&empty_set);

        let (body_html, page_css) = render_sheet(
            sheet_root,
            &SheetRenderCtx {
                package: &package,
                sheet_idx: ls.sheet_idx,
                sheet_name: &ls.name,
                rels: &sheet_rels,
                theme: &theme,
                shared_strings: &shared_strings,
                styles: &styles,
                name_to_idx: &name_to_idx,
                target_cells,
                print_defs: print_defs_by_raw_sheet.get(&ls.raw_sheet_idx),
                date_1904,
                include_hidden: options.office.include_hidden,
            },
        );
        // Drop the parsed worksheet XML document immediately after generating its HTML.
        drop(ls.doc);
        // New workbooks often have unused sheets, which would only give blank pages.
        let is_unused = !["<td", "<img", "<svg"]
            .iter()
            .any(|tag| body_html.contains(tag));
        if is_unused && (has_content || ls.sheet_idx + 1 < sheet_count) {
            continue;
        }
        has_content = true;
        let mut source = HtmlSource::xhtml(
            markup::document(
                if doc_title.is_empty() {
                    &ls.name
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
        toc.push(TocEntry::new(
            ls.name.clone(),
            format!("/{chapter_path}#sheet-{}", ls.sheet_idx),
        ));
    }

    if chapters.is_empty() {
        return Err(ReflowError::Corrupt("the workbook has no readable sheets"));
    }

    let mut builder = Book::builder(DocumentFormat::Xlsx)
        .chapters(chapters)
        .resources(Arc::clone(&package.archive))
        .toc(toc);
    for (key, value) in metadata {
        builder = builder.metadata(key, value);
    }
    Ok(Arc::new(builder.build(options)))
}

// ---------------------------------------------------------------------------
// Shared Strings (with Rich Runs) & Workbook Styles (with 64-Color Palette)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct RichString {
    plain: String,
    html: Option<String>,
}

impl RichString {
    fn is_empty(&self) -> bool {
        self.plain.is_empty() && self.html.as_ref().is_none_or(String::is_empty)
    }

    fn write_into(&self, out: &mut String) {
        if let Some(rich) = &self.html {
            out.push_str(rich);
        } else {
            push_text(out, &self.plain);
        }
    }
}

fn read_shared_strings(
    package: &Package,
    path: &str,
    theme: &Theme,
    indexed_colors: &[[u8; 3]],
) -> Vec<RichString> {
    let Some(doc) = package.xml(path) else {
        return Vec::new();
    };
    let Some(root) = doc.root() else {
        return Vec::new();
    };
    root.elements()
        .filter(|n| n.matches("si"))
        .take(MAX_CELLS)
        .map(|si| parse_rich_si(si, theme, indexed_colors))
        .collect()
}

fn parse_rich_si(node: Node<'_>, theme: &Theme, indexed_colors: &[[u8; 3]]) -> RichString {
    if let Some(t) = node.child("t")
        && node.child("r").is_none()
    {
        return RichString {
            plain: t.text(),
            html: None,
        };
    }

    let mut plain = String::new();
    let mut html = String::new();
    let mut has_formatting = false;

    for child in node.elements() {
        if child.matches("t") {
            let txt = child.text();
            plain.push_str(&txt);
            push_text(&mut html, &txt);
        } else if child.matches("r") {
            let txt = child.child("t").map(Node::text).unwrap_or_default();
            if txt.is_empty() {
                continue;
            }
            plain.push_str(&txt);
            let Some(rpr) = child.child("rPr") else {
                push_text(&mut html, &txt);
                continue;
            };
            let mut css = Css::default();
            if let Some(face) = rpr
                .child("rFont")
                .or_else(|| rpr.child("name"))
                .and_then(|n| attr_local(n, "val"))
                .filter(|s| !s.is_empty())
            {
                css.set("font-family", font_family(face));
            }
            if let Some(sz) = rpr
                .child("sz")
                .and_then(|n| attr_local(n, "val"))
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|&v| v > 0.0)
            {
                css.set("font-size", Pt(sz));
            }
            if rpr.child("b").is_some_and(xl_on_off) {
                css.set("font-weight", "bold");
            }
            if rpr.child("i").is_some_and(xl_on_off) {
                css.set("font-style", "italic");
            }
            let u = rpr
                .child("u")
                .is_some_and(|n| attr_local(n, "val") != Some("none"));
            let s = rpr.child("strike").is_some_and(xl_on_off);
            match (u, s) {
                (true, true) => css.set("text-decoration-line", "underline line-through"),
                (true, false) => css.set("text-decoration-line", "underline"),
                (false, true) => css.set("text-decoration-line", "line-through"),
                (false, false) => {}
            }
            if let Some(c) = rpr
                .child("color")
                .and_then(|n| xl_color(n, theme, indexed_colors))
            {
                css.set("color", c);
            }
            let va_tag = rpr
                .child("vertAlign")
                .and_then(|n| attr_local(n, "val"))
                .and_then(|v| match v {
                    "superscript" => Some("sup"),
                    "subscript" => Some("sub"),
                    _ => None,
                });

            if css.is_empty() && va_tag.is_none() {
                push_text(&mut html, &txt);
            } else {
                has_formatting = true;
                if let Some(tag) = va_tag {
                    let _ = write!(html, "<{tag}>");
                }
                if css.is_empty() {
                    push_text(&mut html, &txt);
                } else {
                    let _ = write!(html, "<span{}>", css.attribute());
                    push_text(&mut html, &txt);
                    html.push_str("</span>");
                }
                if let Some(tag) = va_tag {
                    let _ = write!(html, "</{tag}>");
                }
            }
        }
    }

    RichString {
        plain,
        html: has_formatting.then_some(html),
    }
}

fn xl_on_off(node: Node<'_>) -> bool {
    !matches!(attr_local(node, "val"), Some("0" | "false" | "none"))
}

#[derive(Debug, Clone, Default)]
struct FontDef {
    name: Option<String>,
    size_pt: Option<f32>,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    color: Option<String>,
    vert_align: Option<&'static str>,
}

#[derive(Debug, Clone, Default)]
struct BorderDef {
    top: Option<String>,
    bottom: Option<String>,
    left: Option<String>,
    right: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct CellXf {
    num_fmt_id: u32,
    font_id: usize,
    fill_id: usize,
    border_id: usize,
    align_h: Option<&'static str>,
    align_v: Option<&'static str>,
    wrap_text: bool,
}

#[derive(Debug)]
struct WorkbookStyles {
    indexed_colors: Vec<[u8; 3]>,
    num_fmts: HashMap<u32, String>,
    fonts: Vec<FontDef>,
    fills: Vec<Option<String>>,
    borders: Vec<BorderDef>,
    xfs: Vec<CellXf>,
    /// Pre-formatted CSS rules (`table.sheet td.xf{i}{...}`) indexed by `xfs` index.
    xf_rules: Vec<String>,
}

impl Default for WorkbookStyles {
    fn default() -> Self {
        Self {
            indexed_colors: DEFAULT_INDEXED_COLORS.to_vec(),
            num_fmts: HashMap::new(),
            fonts: Vec::new(),
            fills: Vec::new(),
            borders: Vec::new(),
            xfs: Vec::new(),
            xf_rules: Vec::new(),
        }
    }
}

impl WorkbookStyles {
    fn read(package: &Package, path: &str, theme: &Theme) -> Self {
        let mut out = Self::default();
        let Some(doc) = package.xml(path) else {
            return out;
        };
        let Some(root) = doc.root() else {
            return out;
        };

        // Read custom `<colors><indexedColors><rgbColor rgb="..."/></indexedColors></colors>`
        // overrides before resolving fonts, fills, and borders.
        if let Some(indexed) = root.child("colors").and_then(|c| c.child("indexedColors")) {
            for (idx, node) in indexed
                .elements()
                .filter(|n| n.matches("rgbColor"))
                .enumerate()
            {
                if let Some(rgb) = attr_local(node, "rgb").and_then(parse_hex_rgb) {
                    if let Some(slot) = out.indexed_colors.get_mut(idx) {
                        *slot = rgb;
                    } else if out.indexed_colors.len() < 256 {
                        out.indexed_colors.push(rgb);
                    }
                }
            }
        }

        if let Some(fmts) = root.child("numFmts") {
            for node in fmts.elements().filter(|n| n.matches("numFmt")) {
                if let (Some(id), Some(code)) = (
                    attr_local(node, "numFmtId").and_then(|v| v.parse::<u32>().ok()),
                    attr_local(node, "formatCode"),
                ) {
                    out.num_fmts.insert(id, code.to_owned());
                }
            }
        }

        if let Some(fonts) = root.child("fonts") {
            for node in fonts.elements().filter(|n| n.matches("font")) {
                let name = node
                    .child("name")
                    .or_else(|| node.child("rFont"))
                    .and_then(|n| attr_local(n, "val"))
                    .map(str::to_owned);
                let size_pt = node
                    .child("sz")
                    .and_then(|n| attr_local(n, "val"))
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|&v| v > 0.0);
                let color = node
                    .child("color")
                    .and_then(|c| xl_color(c, theme, &out.indexed_colors));
                let vert_align = node
                    .child("vertAlign")
                    .and_then(|n| attr_local(n, "val"))
                    .and_then(|v| match v {
                        "superscript" => Some("super"),
                        "subscript" => Some("sub"),
                        _ => None,
                    });
                out.fonts.push(FontDef {
                    name,
                    size_pt,
                    bold: node.child("b").is_some_and(xl_on_off),
                    italic: node.child("i").is_some_and(xl_on_off),
                    underline: node
                        .child("u")
                        .is_some_and(|n| attr_local(n, "val") != Some("none")),
                    strike: node.child("strike").is_some_and(xl_on_off),
                    color,
                    vert_align,
                });
            }
        }

        if let Some(fills) = root.child("fills") {
            for node in fills.elements().filter(|n| n.matches("fill")) {
                let bg = node
                    .child("patternFill")
                    .filter(|p| attr_local(*p, "patternType") == Some("solid"))
                    .and_then(|p| p.child("fgColor"))
                    .and_then(|c| xl_color(c, theme, &out.indexed_colors));
                out.fills.push(bg);
            }
        }

        if let Some(borders) = root.child("borders") {
            for node in borders.elements().filter(|n| n.matches("border")) {
                out.borders.push(BorderDef {
                    top: node
                        .child("top")
                        .and_then(|s| xl_border_side(s, theme, &out.indexed_colors)),
                    bottom: node
                        .child("bottom")
                        .and_then(|s| xl_border_side(s, theme, &out.indexed_colors)),
                    left: node
                        .child("left")
                        .and_then(|s| xl_border_side(s, theme, &out.indexed_colors)),
                    right: node
                        .child("right")
                        .and_then(|s| xl_border_side(s, theme, &out.indexed_colors)),
                });
            }
        }

        if let Some(xfs) = root.child("cellXfs") {
            for node in xfs.elements().filter(|n| n.matches("xf")) {
                let num_fmt_id = attr_local(node, "numFmtId")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0);
                let font_id = attr_local(node, "fontId")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let fill_id = attr_local(node, "fillId")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let border_id = attr_local(node, "borderId")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let align = node.child("alignment");
                let align_h =
                    align
                        .and_then(|a| attr_local(a, "horizontal"))
                        .and_then(|h| match h {
                            "left" => Some("left"),
                            "center" | "centerContinuous" => Some("center"),
                            "right" => Some("right"),
                            "justify" => Some("justify"),
                            _ => None,
                        });
                let align_v = align
                    .and_then(|a| attr_local(a, "vertical"))
                    .and_then(|v| match v {
                        "top" => Some("top"),
                        "center" => Some("middle"),
                        "bottom" => Some("bottom"),
                        _ => None,
                    });
                let wrap_text = align
                    .and_then(|a| attr_local(a, "wrapText"))
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                out.xfs.push(CellXf {
                    num_fmt_id,
                    font_id,
                    fill_id,
                    border_id,
                    align_h,
                    align_v,
                    wrap_text,
                });
            }
        }
        out.xf_rules = (0..out.xfs.len())
            .map(|idx| {
                let css = out.cell_css(Some(idx), false);
                if css.is_empty() {
                    String::new()
                } else {
                    format!("\ntable.sheet td.xf{idx}{{{}}}", css.as_str())
                }
            })
            .collect();
        out
    }

    fn format_code(&self, num_fmt_id: u32) -> &str {
        if let Some(custom) = self.num_fmts.get(&num_fmt_id) {
            return custom;
        }
        builtin_num_fmt(num_fmt_id)
    }

    /// Returns whether an empty cell with this style shows anything: a colour or a border.
    fn is_visible(&self, style_idx: Option<usize>) -> bool {
        let Some(xf) = style_idx.and_then(|idx| self.xfs.get(idx)) else {
            return false;
        };
        matches!(self.fills.get(xf.fill_id), Some(Some(_)))
            || self.borders.get(xf.border_id).is_some_and(|border| {
                [&border.top, &border.bottom, &border.left, &border.right]
                    .into_iter()
                    .any(Option::is_some)
            })
    }

    fn cell_css(&self, style_idx: Option<usize>, is_number: bool) -> Css {
        self.cell_css_scaled(style_idx, is_number, 1.0)
    }

    fn cell_css_scaled(&self, style_idx: Option<usize>, is_number: bool, scale: f32) -> Css {
        let mut css = Css::default();
        let Some(xf) = style_idx.and_then(|idx| self.xfs.get(idx)) else {
            if is_number {
                css.set("text-align", "right");
                css.set("white-space", "nowrap");
            }
            return css;
        };
        let font_scale = scale.clamp(0.45, 1.25);
        if let Some(font) = self.fonts.get(xf.font_id) {
            if let Some(name) = &font.name {
                css.set("font-family", font_family(name));
            }
            if let Some(size) = font.size_pt {
                let scaled = if (font_scale - 1.0).abs() > 0.01 {
                    (size * font_scale).max(5.0)
                } else {
                    size
                };
                css.set("font-size", Pt(scaled));
            }
            if font.bold {
                css.set("font-weight", "bold");
            }
            if font.italic {
                css.set("font-style", "italic");
            }
            if font.underline && font.strike {
                css.set("text-decoration-line", "underline line-through");
            } else if font.underline {
                css.set("text-decoration-line", "underline");
            } else if font.strike {
                css.set("text-decoration-line", "line-through");
            }
            if let Some(color) = &font.color {
                css.set("color", color);
            }
            if let Some(va) = font.vert_align {
                css.set("vertical-align", va);
            }
        }
        if let Some(Some(bg)) = self.fills.get(xf.fill_id) {
            css.set("background-color", bg);
        }
        if let Some(border) = self.borders.get(xf.border_id) {
            if let Some(s) = &border.top {
                css.set("border-top", s);
            }
            if let Some(s) = &border.bottom {
                css.set("border-bottom", s);
            }
            if let Some(s) = &border.left {
                css.set("border-left", s);
            }
            if let Some(s) = &border.right {
                css.set("border-right", s);
            }
        }
        if let Some(h) = xf.align_h {
            css.set("text-align", h);
        } else if is_number {
            css.set("text-align", "right");
        }
        if let Some(v) = xf.align_v {
            css.set("vertical-align", v);
        }
        if xf.wrap_text {
            css.set("white-space", "pre-wrap");
        }
        css
    }
}

fn xl_color(node: Node<'_>, theme: &Theme, indexed_colors: &[[u8; 3]]) -> Option<String> {
    let mut rgb = if let Some(c) = attr_local(node, "rgb").and_then(parse_hex_rgb) {
        c
    } else if let Some(idx) = attr_local(node, "theme").and_then(|v| v.parse::<usize>().ok()) {
        const SLOTS: [&str; 12] = [
            "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        SLOTS.get(idx).and_then(|slot| theme.color(slot))?
    } else {
        let idx = attr_local(node, "indexed")?.parse::<usize>().ok()?;
        match idx {
            64 => [0x00, 0x00, 0x00],
            65 => [0xFF, 0xFF, 0xFF],
            _ => *indexed_colors.get(idx)?,
        }
    };

    if let Some(tint) = attr_local(node, "tint").and_then(|v| v.parse::<f32>().ok()) {
        if tint > 0.0 {
            rgb = apply_tint(rgb, 1.0 - tint);
        } else if tint < 0.0 {
            rgb = apply_shade(rgb, 1.0 + tint);
        }
    }
    Some(format_rgb(rgb))
}

fn xl_border_side(node: Node<'_>, theme: &Theme, indexed_colors: &[[u8; 3]]) -> Option<String> {
    let style = attr_local(node, "style")?;
    if style == "none" {
        return None;
    }
    let (width, line) = match style {
        "thin" | "hair" => (0.5, "solid"),
        "medium" => (1.25, "solid"),
        "thick" => (2.0, "solid"),
        "double" => (1.5, "double"),
        "dotted" => (0.75, "dotted"),
        "dashed" | "mediumDashed" | "dashDot" | "dashDotDot" => (0.75, "dashed"),
        _ => (0.75, "solid"),
    };
    let color = node
        .child("color")
        .and_then(|c| xl_color(c, theme, indexed_colors))
        .unwrap_or_else(|| "#000000".to_owned());
    Some(format!("{} {line} {color}", Pt(width)))
}

// ---------------------------------------------------------------------------
// Worksheet Drawings (`xl/drawings/drawing*.xml`) (`REF-07`)
// ---------------------------------------------------------------------------

struct AnchoredDrawing {
    cell: Option<(usize, usize)>,
    width_pt: f32,
    height_pt: f32,
    caption: String,
    html: String,
}

fn read_worksheet_drawings(
    sheet_root: Node<'_>,
    ctx: &SheetRenderCtx<'_>,
    col_widths: &HashMap<usize, f32>,
    row_heights: &HashMap<usize, f32>,
    default_row_ht: f32,
) -> Vec<AnchoredDrawing> {
    let mut out = Vec::new();
    for dr in sheet_root.elements().filter(|n| n.matches("drawing")) {
        let Some(rid) = attr_rel_id(dr) else {
            continue;
        };
        let Some(rel) = ctx.rels.get(rid) else {
            continue;
        };
        if rel.is_external {
            continue;
        }
        let Some(doc) = ctx.package.xml(&rel.target) else {
            continue;
        };
        let Some(root) = doc.root() else {
            continue;
        };
        let dr_rels = ctx.package.relationships(&rel.target);
        collect_drawing_anchors(
            root,
            ctx,
            &dr_rels,
            col_widths,
            row_heights,
            default_row_ht,
            &mut out,
            0,
        );
    }
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive worksheet drawing anchor traversal state"
)]
fn collect_drawing_anchors(
    parent: Node<'_>,
    ctx: &SheetRenderCtx<'_>,
    dr_rels: &Relationships,
    col_widths: &HashMap<usize, f32>,
    row_heights: &HashMap<usize, f32>,
    default_row_ht: f32,
    out: &mut Vec<AnchoredDrawing>,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for anchor in parent.elements() {
        match anchor.local_name() {
            "AlternateContent" => {
                let branch = anchor
                    .child("Choice")
                    .filter(|c| c.find("pic").is_some() || c.find("sp").is_some())
                    .or_else(|| anchor.child("Fallback"));
                if let Some(b) = branch {
                    collect_drawing_anchors(
                        b,
                        ctx,
                        dr_rels,
                        col_widths,
                        row_heights,
                        default_row_ht,
                        out,
                        depth + 1,
                    );
                }
            }
            "twoCellAnchor" => {
                let Some((r0, c0, c0_off, r0_off)) = parse_xdr_marker(anchor, "from") else {
                    continue;
                };
                let (w, h) = parse_xfrm_ext(anchor)
                    .or_else(|| {
                        let (r1, c1, c1_off, r1_off) = parse_xdr_marker(anchor, "to")?;
                        let mut span_w = -c0_off + c1_off;
                        for c in c0..c1.min(c0.saturating_add(128)) {
                            span_w += col_widths.get(&c).copied().unwrap_or(DEFAULT_COL_WIDTH_PT);
                        }
                        let mut span_h = -r0_off + r1_off;
                        for r in r0..r1.min(r0.saturating_add(256)) {
                            span_h += row_heights.get(&r).copied().unwrap_or(default_row_ht);
                        }
                        Some((span_w.max(12.0), span_h.max(12.0)))
                    })
                    .unwrap_or((96.0, 72.0));
                extract_anchor_objects(anchor, Some((r0, c0)), (w, h), ctx, dr_rels, out, 0);
            }
            "oneCellAnchor" => {
                let Some((r0, c0, _, _)) = parse_xdr_marker(anchor, "from") else {
                    continue;
                };
                let (w, h) = parse_anchor_ext(anchor)
                    .or_else(|| parse_xfrm_ext(anchor))
                    .unwrap_or((96.0, 72.0));
                extract_anchor_objects(anchor, Some((r0, c0)), (w, h), ctx, dr_rels, out, 0);
            }
            "absoluteAnchor" => {
                let (w, h) = parse_anchor_ext(anchor)
                    .or_else(|| parse_xfrm_ext(anchor))
                    .unwrap_or((120.0, 90.0));
                extract_anchor_objects(anchor, None, (w, h), ctx, dr_rels, out, 0);
            }
            _ => {}
        }
    }
}

fn parse_xdr_marker(anchor: Node<'_>, tag: &str) -> Option<(usize, usize, f32, f32)> {
    let m = anchor.child(tag)?;
    let col = m.child("col")?.text().trim().parse::<usize>().ok()?;
    let row = m.child("row")?.text().trim().parse::<usize>().ok()?;
    let col_off = m
        .child("colOff")
        .and_then(|n| n.text().trim().parse::<f32>().ok())
        .map_or(0.0, emu_to_pt);
    let row_off = m
        .child("rowOff")
        .and_then(|n| n.text().trim().parse::<f32>().ok())
        .map_or(0.0, emu_to_pt);
    Some((row, col, col_off, row_off))
}

fn parse_anchor_ext(anchor: Node<'_>) -> Option<(f32, f32)> {
    let ext = anchor.child("ext")?;
    let cx = attr_local(ext, "cx")?.parse::<f32>().ok()?;
    let cy = attr_local(ext, "cy")?.parse::<f32>().ok()?;
    (cx > 0.0 && cy > 0.0).then(|| (emu_to_pt(cx), emu_to_pt(cy)))
}

fn parse_xfrm_ext(node: Node<'_>) -> Option<(f32, f32)> {
    let ext = node
        .find("spPr")
        .and_then(|s| s.child("xfrm"))
        .and_then(|x| x.child("ext"))?;
    let cx = attr_local(ext, "cx")?.parse::<f32>().ok()?;
    let cy = attr_local(ext, "cy")?.parse::<f32>().ok()?;
    (cx > 0.0 && cy > 0.0).then(|| (emu_to_pt(cx), emu_to_pt(cy)))
}

fn extract_anchor_objects(
    container: Node<'_>,
    cell: Option<(usize, usize)>,
    (w, h): (f32, f32),
    ctx: &SheetRenderCtx<'_>,
    dr_rels: &Relationships,
    out: &mut Vec<AnchoredDrawing>,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in container.elements() {
        match child.local_name() {
            "grpSp" => {
                extract_anchor_objects(child, cell, (w, h), ctx, dr_rels, out, depth + 1);
            }
            "pic" => {
                let (pw, ph) = parse_xfrm_ext(child).unwrap_or((w, h));
                let c_nv = child.child("nvPicPr").and_then(|n| n.child("cNvPr"));
                let alt = ooxml_alt_attribute(c_nv);
                let caption = c_nv.and_then(|c| attr_local(c, "descr")).unwrap_or("");
                if let Some(blip) = child.child("blipFill").and_then(|b| b.child("blip"))
                    && let Some(rid) = attr_local(blip, "embed")
                    && let Some(rel) = dr_rels.get(rid)
                    && !rel.is_external
                    && ctx.package.archive.contains(&rel.target)
                {
                    let html = format!(
                        "<img src=\"{}\"{alt} style=\"width:{};height:{};max-width:none;display:block;\"/>",
                        escape_attribute(&address(&rel.target)),
                        Pt(pw.max(4.0)),
                        Pt(ph.max(4.0)),
                    );
                    out.push(AnchoredDrawing {
                        cell,
                        width_pt: pw.max(4.0),
                        height_pt: ph.max(4.0),
                        caption: caption.to_owned(),
                        html,
                    });
                }
            }
            "sp" => {
                let (sw, sh) = parse_xfrm_ext(child).unwrap_or((w, h));
                let text = child
                    .child("txBody")
                    .map(|tx| {
                        tx.elements()
                            .filter(|n| n.matches("p"))
                            .map(|p| squeeze(&p.text()))
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                if !text.is_empty() {
                    let mut css = Css::default();
                    css.set("width", Pt(sw.max(24.0)));
                    css.set("min-height", Pt(sh.max(14.0)));
                    let mut html = format!("<div class=\"drawing-shape\"{}>", css.attribute());
                    for (idx, line) in text.lines().enumerate() {
                        if idx > 0 {
                            html.push_str("<br/>");
                        }
                        push_text(&mut html, line);
                    }
                    html.push_str("</div>");
                    out.push(AnchoredDrawing {
                        cell,
                        width_pt: sw.max(24.0),
                        height_pt: sh.max(14.0),
                        caption: text,
                        html,
                    });
                }
            }
            "graphicFrame" => {
                if let Some(chart_ref) = child.find("chart")
                    && let Some(rid) = attr_rel_id(chart_ref)
                    && let Some(rel) = dr_rels.get(rid)
                    && !rel.is_external
                {
                    ctx.package.diagnostics.warn(format!(
                        "sheet '{}': rendered chart ({}) from cached chart data",
                        ctx.sheet_name, rel.target
                    ));
                    if let Some(cdoc) = ctx.package.xml(&rel.target)
                        && let Some(croot) = cdoc.root()
                    {
                        let cw = w.clamp(160.0, 640.0);
                        let ch = h.clamp(100.0, 420.0);
                        if let Some(model) = charts::parse_ooxml_chart(croot, &|fill| {
                            if let Some(rgb) = fill
                                .child("srgbClr")
                                .and_then(|c| attr_local(c, "val"))
                                .and_then(parse_hex_rgb)
                            {
                                return Some(format_rgb(rgb));
                            }
                            fill.child("schemeClr")
                                .and_then(|c| attr_local(c, "val"))
                                .and_then(|slot| ctx.theme.color(slot))
                                .map(format_rgb)
                        }) {
                            let svg = charts::render_chart_svg(&model, cw, ch);
                            let html = format!(
                                "<div class=\"drawing-shape\" style=\"width:{};height:{};padding:0;border:none;background:none;\">{svg}</div>",
                                Pt(cw),
                                Pt(ch)
                            );
                            let caption = model.title.unwrap_or_else(|| "Chart".to_owned());
                            out.push(AnchoredDrawing {
                                cell,
                                width_pt: cw,
                                height_pt: ch,
                                caption,
                                html,
                            });
                        } else {
                            let title = croot
                                .find("title")
                                .map(|t| squeeze(&t.text()))
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "Chart".to_owned());
                            let mut html = format!(
                                "<div class=\"drawing-shape\" style=\"width:{};min-height:{};\"><strong>",
                                Pt(w.max(48.0)),
                                Pt(h.max(24.0))
                            );
                            push_text(&mut html, &title);
                            html.push_str("</strong></div>");
                            out.push(AnchoredDrawing {
                                cell,
                                width_pt: w.max(48.0),
                                height_pt: h.max(24.0),
                                caption: title,
                                html,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Sheet Rendering, Empty Gap Rows, Visible-Only Merges & Workbook Links
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct SheetPrintDefs {
    print_area: Option<(usize, usize, usize, usize)>,
    repeat_cols: Option<(usize, usize)>,
    repeat_rows: Option<(usize, usize)>,
}

fn read_workbook_print_defs(
    wb_root: Node<'_>,
    raw_name_to_raw_idx: &HashMap<String, usize>,
) -> HashMap<usize, SheetPrintDefs> {
    let mut out: HashMap<usize, SheetPrintDefs> = HashMap::new();
    let Some(defs) = wb_root.child("definedNames") else {
        return out;
    };
    for dn in defs.elements().filter(|n| n.matches("definedName")) {
        let Some(name) = attr_local(dn, "name") else {
            continue;
        };
        let formula = dn.text();
        let trimmed = formula.trim();
        if trimmed.is_empty() {
            continue;
        }
        let local_id = attr_local(dn, "localSheetId").and_then(|v| v.parse::<usize>().ok());
        if name.eq_ignore_ascii_case("_xlnm.Print_Area") {
            for part in split_defined_name_ranges(trimmed) {
                let (sheet_idx, range) = split_sheet_prefix(part, local_id, raw_name_to_raw_idx);
                let Some(idx) = sheet_idx else {
                    continue;
                };
                if let Some(rect) = parse_cell_range_rect(range) {
                    let entry = out.entry(idx).or_default();
                    entry.print_area = Some(match entry.print_area {
                        None => rect,
                        Some((r0, c0, r1, c1)) => (
                            r0.min(rect.0),
                            c0.min(rect.1),
                            r1.max(rect.2),
                            c1.max(rect.3),
                        ),
                    });
                }
            }
        } else if name.eq_ignore_ascii_case("_xlnm.Print_Titles") {
            for part in split_defined_name_ranges(trimmed) {
                let (sheet_idx, range) = split_sheet_prefix(part, local_id, raw_name_to_raw_idx);
                let Some(idx) = sheet_idx else {
                    continue;
                };
                let entry = out.entry(idx).or_default();
                if let Some(cols) = parse_col_only_range(range) {
                    entry.repeat_cols = Some(cols);
                } else if let Some(rows) = parse_row_only_range(range) {
                    entry.repeat_rows = Some(rows);
                }
            }
        }
    }
    out
}

fn split_defined_name_ranges(formula: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0_usize;
    let mut in_quote = false;
    for (i, ch) in formula.char_indices() {
        match ch {
            '\'' => in_quote = !in_quote,
            ',' if !in_quote => {
                parts.push(formula[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(formula[start..].trim());
    parts
}

fn split_sheet_prefix<'a>(
    part: &'a str,
    local_id: Option<usize>,
    raw_name_to_raw_idx: &HashMap<String, usize>,
) -> (Option<usize>, &'a str) {
    if let Some((raw_sheet, range)) = part.rsplit_once('!') {
        let unquoted = raw_sheet
            .trim()
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .map_or_else(|| raw_sheet.trim().to_owned(), |s| s.replace("''", "'"));
        let idx = local_id.or_else(|| raw_name_to_raw_idx.get(&unquoted.to_lowercase()).copied());
        (idx, range.trim())
    } else {
        (local_id, part.trim())
    }
}

fn parse_cell_range_rect(range: &str) -> Option<(usize, usize, usize, usize)> {
    let (s0, s1) = range.split_once(':').unwrap_or((range, range));
    let (r0, c0) = parse_cell_ref(s0)?;
    let (r1, c1) = parse_cell_ref(s1)?;
    Some((r0.min(r1), c0.min(c1), r0.max(r1), c0.max(c1)))
}

fn parse_col_letters(raw: &str) -> Option<usize> {
    let clean = raw.trim().replace('$', "");
    if clean.is_empty() || !clean.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut col = 0_usize;
    for b in clean.bytes() {
        let d = usize::from(b.to_ascii_uppercase() - b'A') + 1;
        col = col.checked_mul(26)?.checked_add(d)?;
    }
    col.checked_sub(1)
}

fn parse_col_only_range(range: &str) -> Option<(usize, usize)> {
    let (s0, s1) = range.split_once(':')?;
    let c0 = parse_col_letters(s0)?;
    let c1 = parse_col_letters(s1)?;
    Some((c0.min(c1), c0.max(c1)))
}

fn parse_row_only_range(range: &str) -> Option<(usize, usize)> {
    let (s0, s1) = range.split_once(':')?;
    let r0 = s0
        .trim()
        .replace('$', "")
        .parse::<usize>()
        .ok()?
        .checked_sub(1)?;
    let r1 = s1
        .trim()
        .replace('$', "")
        .parse::<usize>()
        .ok()?
        .checked_sub(1)?;
    Some((r0.min(r1), r0.max(r1)))
}

struct SheetRenderCtx<'a> {
    package: &'a Package,
    sheet_idx: usize,
    sheet_name: &'a str,
    rels: &'a Relationships,
    theme: &'a Theme,
    shared_strings: &'a [RichString],
    styles: &'a WorkbookStyles,
    name_to_idx: &'a HashMap<String, usize>,
    target_cells: &'a HashSet<(usize, usize)>,
    print_defs: Option<&'a SheetPrintDefs>,
    date_1904: bool,
    include_hidden: bool,
}

#[derive(Clone, Default)]
struct CellData {
    content: RichString,
    style: Option<usize>,
    is_number: bool,
    hyperlink: Option<String>,
    drawings: Vec<String>,
}

impl CellData {
    fn is_meaningful(&self) -> bool {
        !self.content.is_empty()
            || self.style.is_some()
            || self.hyperlink.is_some()
            || !self.drawings.is_empty()
    }
}

fn parse_workbook_location(
    location: &str,
    current_sheet_idx: usize,
    name_to_idx: &HashMap<String, usize>,
) -> Option<(usize, Option<(usize, usize)>)> {
    let loc = location.trim().trim_start_matches('#');
    if loc.is_empty() {
        return None;
    }
    if let Some((raw_sheet, raw_ref)) = loc.rsplit_once('!') {
        let unquoted = raw_sheet
            .trim()
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .map_or_else(|| raw_sheet.trim().to_owned(), |s| s.replace("''", "'"));
        let sheet_idx = *name_to_idx.get(&unquoted.to_lowercase())?;
        let first_cell = raw_ref
            .split(':')
            .next()
            .unwrap_or(raw_ref)
            .replace('$', "");
        let coord = parse_cell_ref(&first_cell);
        return Some((sheet_idx, coord));
    }
    let first_cell = loc.split(':').next().unwrap_or(loc).replace('$', "");
    if let Some(coord) = parse_cell_ref(&first_cell) {
        return Some((current_sheet_idx, Some(coord)));
    }
    name_to_idx
        .get(&loc.to_lowercase())
        .copied()
        .map(|idx| (idx, None))
}

fn format_cell_ref(row: usize, col: usize) -> String {
    format!("{}{}", alpha_label(col + 1, true), row + 1)
}

fn render_sheet(root: Node<'_>, ctx: &SheetRenderCtx<'_>) -> (String, String) {
    let sheet_fmt = root.child("sheetFormatPr");
    let default_row_ht = sheet_fmt
        .and_then(|p| attr_local(p, "defaultRowHeight"))
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|&h| h > 0.0)
        .unwrap_or(DEFAULT_ROW_HEIGHT_PT);
    let default_zero_height = !ctx.include_hidden
        && sheet_fmt
            .and_then(|p| attr_local(p, "zeroHeight"))
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

    // Parse hyperlinks keyed by `(row, col)`.
    let mut hyperlinks: HashMap<(usize, usize), String> = HashMap::new();
    if let Some(hl_list) = root.child("hyperlinks") {
        for hl in hl_list.elements().filter(|n| n.matches("hyperlink")) {
            let Some(ref_attr) = attr_local(hl, "ref") else {
                continue;
            };
            let first_ref = ref_attr.split(':').next().unwrap_or(ref_attr);
            let Some(coord) = parse_cell_ref(first_ref) else {
                continue;
            };
            let ext_rel = attr_rel_id(hl)
                .filter(|id| *id != ref_attr)
                .and_then(|rid| ctx.rels.get(rid));
            let loc = attr_local(hl, "location");
            let resolved = if let Some(rel) = ext_rel {
                if let Some(frag) = loc.filter(|_| !rel.target.contains('#')) {
                    Some(format!("{}#{frag}", rel.target))
                } else {
                    Some(rel.target.clone())
                }
            } else if let Some(loc_str) = loc {
                if let Some((t_idx, opt_cell)) =
                    parse_workbook_location(loc_str, ctx.sheet_idx, ctx.name_to_idx)
                {
                    match opt_cell {
                        Some((tr, tc)) => Some(format!(
                            "/sheets/sheet{t_idx}.xhtml#sheet-{t_idx}-{}",
                            format_cell_ref(tr, tc)
                        )),
                        None => Some(format!("/sheets/sheet{t_idx}.xhtml#sheet-{t_idx}")),
                    }
                } else {
                    Some(format!("#{loc_str}"))
                }
            } else {
                None
            };
            if let Some(url) = resolved {
                hyperlinks.insert(coord, url);
            }
        }
    }

    // Parse column widths and hidden columns (1-based `min..=max` -> 0-based).
    let mut col_widths: HashMap<usize, f32> = HashMap::new();
    let mut hidden_cols: HashSet<usize> = HashSet::new();
    if let Some(cols) = root.child("cols") {
        for col in cols.elements().filter(|n| n.matches("col")) {
            let min_c = attr_local(col, "min")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .saturating_sub(1);
            let max_c = attr_local(col, "max")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(min_c + 1)
                .saturating_sub(1)
                .min(MAX_COLS - 1);
            let is_hidden = !ctx.include_hidden
                && attr_local(col, "hidden")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let width_pt = attr_local(col, "width")
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|&w| w > 0.0)
                .map(|chars| (chars * 5.25).clamp(12.0, 600.0));
            for c in min_c..=max_c {
                if is_hidden {
                    hidden_cols.insert(c);
                } else if let Some(w) = width_pt {
                    col_widths.insert(c, w);
                }
            }
        }
    }

    // Parse raw merged cell rectangles `(r0, c0, r1, c1)` before visible-only filtering.
    // Track only merge anchors `(r0, c0)` plus bounded cell coverage so a single giant merge like
    // `A1:XFD50000` cannot allocate 51M entries.
    let mut raw_merges: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut merge_anchors: HashSet<(usize, usize)> = HashSet::new();
    let mut merge_budget_used = 0_usize;
    let mut merges_truncated = false;
    if let Some(merges) = root.child("mergeCells") {
        for mc in merges.elements().filter(|n| n.matches("mergeCell")) {
            let Some(range) = attr_local(mc, "ref") else {
                continue;
            };
            let Some((start_s, end_s)) = range.split_once(':') else {
                continue;
            };
            let (Some((r0, c0)), Some((r1, c1))) = (parse_cell_ref(start_s), parse_cell_ref(end_s))
            else {
                continue;
            };
            if r1 < r0 || c1 < c0 || r0 >= MAX_ROWS || c0 >= MAX_COLS {
                continue;
            }
            let r1 = r1.min(MAX_ROWS - 1);
            let c1 = c1.min(MAX_COLS - 1);
            let span_cells = (r1 - r0 + 1).saturating_mul(c1 - c0 + 1);
            if span_cells > MAX_MERGED_CELLS
                || merge_budget_used.saturating_add(span_cells) > MAX_MERGED_CELLS
            {
                merges_truncated = true;
                continue;
            }
            merge_budget_used = merge_budget_used.saturating_add(span_cells);
            raw_merges.push((r0, c0, r1, c1));
            merge_anchors.insert((r0, c0));
        }
    }
    if merges_truncated {
        ctx.package.diagnostics.warn(format!(
            "xlsx sheet '{}': skipped oversized merged-cell range(s) exceeding {} cells",
            ctx.sheet_name, MAX_MERGED_CELLS
        ));
    }

    // Collect explicit rows, row heights, hidden rows, and cells from `<sheetData>`.
    let mut explicit_row_heights: HashMap<usize, f32> = HashMap::new();
    let mut hidden_rows: HashSet<usize> = HashSet::new();
    let mut explicit_visible_rows: HashSet<usize> = HashSet::new();
    let mut cell_grid: BTreeMap<usize, HashMap<usize, CellData>> = BTreeMap::new();
    let mut max_populated_row: Option<usize> = None;
    let mut styled_row: Option<usize> = None;
    let mut max_col = 0_usize;
    // Column after the last empty cell that only has a colour or a border.
    let mut styled_col = 0_usize;
    let mut total_cells = 0_usize;
    let mut truncated_rows = 0_usize;
    let mut truncated_cols = false;
    let mut truncated_cells = false;

    if let Some(data) = root.child("sheetData") {
        let mut next_row_idx = 0_usize;
        for row_node in data.elements().filter(|n| n.matches("row")) {
            let r_idx = attr_local(row_node, "r")
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|v| v.checked_sub(1))
                .unwrap_or(next_row_idx);
            next_row_idx = r_idx.saturating_add(1);
            if r_idx >= MAX_ROWS {
                truncated_rows = truncated_rows.saturating_add(1);
                continue;
            }
            if total_cells >= MAX_CELLS {
                truncated_cells = true;
                truncated_rows = truncated_rows.saturating_add(1);
                continue;
            }
            let is_hidden = !ctx.include_hidden
                && attr_local(row_node, "hidden").map_or(default_zero_height, |v| {
                    v == "1" || v.eq_ignore_ascii_case("true")
                });
            if is_hidden {
                hidden_rows.insert(r_idx);
            } else {
                explicit_visible_rows.insert(r_idx);
            }
            if let Some(ht) = attr_local(row_node, "ht")
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|&h| h > 0.0)
            {
                explicit_row_heights.insert(r_idx, ht);
            }

            // Still parse cells on hidden rows if they are merge anchors, so a visible sub-range
            // of a partially hidden merge does not lose its value/style!
            let mut row_cells: HashMap<usize, CellData> = HashMap::new();
            let mut next_col = 0_usize;
            for c_node in row_node.elements().filter(|n| n.matches("c")) {
                let c_idx = attr_local(c_node, "r")
                    .and_then(parse_cell_ref)
                    .map_or(next_col, |(_, col)| col);
                next_col = c_idx.saturating_add(1);
                if c_idx >= MAX_COLS {
                    truncated_cols = true;
                    continue;
                }
                let is_merge_anchor = merge_anchors.contains(&(r_idx, c_idx));
                if is_hidden && !is_merge_anchor {
                    continue;
                }
                if hidden_cols.contains(&c_idx) && !is_merge_anchor {
                    continue;
                }
                let style_idx = attr_local(c_node, "s").and_then(|v| v.parse::<usize>().ok());
                let (content, is_number) = read_cell_value(c_node, style_idx, ctx);
                let hyperlink = hyperlinks.remove(&(r_idx, c_idx));
                if content.is_empty()
                    && !ctx.styles.is_visible(style_idx)
                    && hyperlink.is_none()
                    && !is_merge_anchor
                {
                    continue;
                }
                if !is_hidden && !hidden_cols.contains(&c_idx) {
                    if content.is_empty() && hyperlink.is_none() && !is_merge_anchor {
                        styled_col = styled_col.max(c_idx + 1);
                        styled_row = Some(styled_row.map_or(r_idx, |m| m.max(r_idx)));
                    } else {
                        max_col = max_col.max(c_idx + 1);
                        max_populated_row = Some(max_populated_row.map_or(r_idx, |m| m.max(r_idx)));
                    }
                }
                total_cells += 1;
                if total_cells > MAX_CELLS {
                    truncated_cells = true;
                    break;
                }
                row_cells.insert(
                    c_idx,
                    CellData {
                        content,
                        style: style_idx,
                        is_number,
                        hyperlink,
                        drawings: Vec::new(),
                    },
                );
            }
            if !row_cells.is_empty() {
                cell_grid.insert(r_idx, row_cells);
            } else if !is_hidden && explicit_row_heights.contains_key(&r_idx) {
                // Keep custom-height spacer rows within the sheet's active region.
                cell_grid.entry(r_idx).or_default();
            }
        }
    }

    // Ensure hyperlinks on otherwise-empty cells and incoming workbook link targets exist.
    for ((hr, hc), url) in hyperlinks {
        if hr < MAX_ROWS
            && hc < MAX_COLS
            && !hidden_rows.contains(&hr)
            && !hidden_cols.contains(&hc)
        {
            cell_grid
                .entry(hr)
                .or_default()
                .entry(hc)
                .or_default()
                .hyperlink = Some(url);
            max_col = max_col.max(hc + 1);
            max_populated_row = Some(max_populated_row.map_or(hr, |m| m.max(hr)));
        }
    }
    for &(tr, tc) in ctx.target_cells {
        if tr < MAX_ROWS
            && tc < MAX_COLS
            && !hidden_rows.contains(&tr)
            && !hidden_cols.contains(&tc)
        {
            cell_grid.entry(tr).or_default().entry(tc).or_default();
            max_col = max_col.max(tc + 1);
            max_populated_row = Some(max_populated_row.map_or(tr, |m| m.max(tr)));
        }
    }

    // Some programs style whole rows or columns far past the data. Print such cells only near data.
    if styled_col <= max_col + MAX_STYLED_GAP_COLS {
        max_col = max_col.max(styled_col);
    }
    if let Some(sr) = styled_row {
        let base_row = max_populated_row.unwrap_or(0);
        if sr <= base_row.saturating_add(MAX_STYLED_GAP_ROWS) {
            max_populated_row = Some(max_populated_row.map_or(sr, |m| m.max(sr)));
        }
    }

    // Ensure merge bounds expand `max_col` and active rows when merge touches populated content.
    for &(r0, c0, r1, c1) in &raw_merges {
        let has_data = (r0..=r1).any(|r| {
            cell_grid.get(&r).is_some_and(|rc| {
                (c0..=c1).any(|c| rc.get(&c).is_some_and(CellData::is_meaningful))
            })
        });
        let within_active =
            max_populated_row.is_some_and(|mr| r0 <= mr.saturating_add(MAX_GAP_ROWS));
        if has_data || within_active {
            for c in c0..=c1 {
                if !hidden_cols.contains(&c) {
                    max_col = max_col.max(c + 1);
                }
            }
            for r in r0..=r1 {
                if !hidden_rows.contains(&r)
                    && (!default_zero_height || explicit_visible_rows.contains(&r))
                {
                    cell_grid.entry(r).or_default();
                    max_populated_row = Some(max_populated_row.map_or(r, |m| m.max(r)));
                }
            }
        }
    }

    // Parse worksheet drawings (`xl/drawings/drawing*.xml`) and attach them to cells or overflow.
    let drawings = read_worksheet_drawings(
        root,
        ctx,
        &col_widths,
        &explicit_row_heights,
        default_row_ht,
    );
    let mut overflow_drawings: Vec<AnchoredDrawing> = Vec::new();
    for dr in drawings {
        if let Some((dr_r, dr_c)) = dr.cell {
            let row_limit = max_populated_row
                .map_or(MAX_GAP_ROWS, |mr| mr.saturating_add(MAX_GAP_ROWS))
                .min(MAX_ROWS - 1);
            let col_limit = max_col.max(1).saturating_add(12).min(MAX_COLS - 1);
            if dr_r <= row_limit
                && dr_c <= col_limit
                && !hidden_rows.contains(&dr_r)
                && !hidden_cols.contains(&dr_c)
            {
                cell_grid
                    .entry(dr_r)
                    .or_default()
                    .entry(dr_c)
                    .or_default()
                    .drawings
                    .push(dr.html);
                max_col = max_col.max(dr_c + 1);
                max_populated_row = Some(max_populated_row.map_or(dr_r, |m| m.max(dr_r)));
                continue;
            }
        }
        overflow_drawings.push(dr);
    }

    // Build sorted `rendered_rows`, inserting up to `MAX_GAP_ROWS` empty spacer rows per gap!
    let mut rendered_rows: Vec<usize> = Vec::new();
    if max_populated_row.is_some() {
        let mut prev_row: Option<usize> = None;
        for &r_idx in cell_grid.keys() {
            if hidden_rows.contains(&r_idx) {
                continue;
            }
            if default_zero_height && !explicit_visible_rows.contains(&r_idx) {
                continue;
            }
            let gap_start = match prev_row {
                Some(prev) => prev + 1,
                None if r_idx <= MAX_GAP_ROWS => 0,
                None => r_idx,
            };
            let mut added_in_gap = 0_usize;
            for gap_r in gap_start..r_idx {
                if added_in_gap >= MAX_GAP_ROWS || rendered_rows.len() >= MAX_ROWS {
                    break;
                }
                if hidden_rows.contains(&gap_r) {
                    continue;
                }
                if default_zero_height && !explicit_visible_rows.contains(&gap_r) {
                    continue;
                }
                rendered_rows.push(gap_r);
                added_in_gap += 1;
            }
            if rendered_rows.len() >= MAX_ROWS {
                break;
            }
            rendered_rows.push(r_idx);
            prev_row = Some(r_idx);
        }
    }

    let mut visible_cols: Vec<usize> = (0..max_col).filter(|c| !hidden_cols.contains(c)).collect();

    let print_setup = parse_xlsx_print_setup(root, ctx.print_defs);

    // Apply `_xlnm.Print_Area` when it intersects populated rows and visible columns.
    if let Some((pr0, pc0, pr1, pc1)) = print_setup.print_area {
        let filtered_rows: Vec<usize> = rendered_rows
            .iter()
            .copied()
            .filter(|&r| r >= pr0 && r <= pr1)
            .collect();
        let filtered_cols: Vec<usize> = visible_cols
            .iter()
            .copied()
            .filter(|&c| c >= pc0 && c <= pc1)
            .collect();
        let has_data = filtered_rows.iter().any(|&r| {
            cell_grid.get(&r).is_some_and(|rc| {
                filtered_cols
                    .iter()
                    .any(|&c| rc.get(&c).is_some_and(CellData::is_meaningful))
            })
        });
        if has_data {
            rendered_rows = filtered_rows;
            visible_cols = filtered_cols;
        }
    }

    // Migrate content/drawings from hidden merge anchors onto visible origins before band rendering.
    let mut visible_merges: Vec<(usize, usize, usize, usize)> = Vec::new();
    for &(r0, c0, r1, c1) in &raw_merges {
        let r_start = rendered_rows.partition_point(|&r| r < r0);
        let r_end = rendered_rows.partition_point(|&r| r <= r1);
        let c_start = visible_cols.partition_point(|&c| c < c0);
        let c_end = visible_cols.partition_point(|&c| c <= c1);
        if r_start >= r_end || c_start >= c_end {
            continue;
        }
        let vis_rows = &rendered_rows[r_start..r_end];
        let vis_cols = &visible_cols[c_start..c_end];
        let origin = (vis_rows[0], vis_cols[0]);

        if origin != (r0, c0)
            && let Some(orig_cell) = cell_grid.get(&r0).and_then(|rc| rc.get(&c0)).cloned()
        {
            let dst = cell_grid
                .entry(origin.0)
                .or_default()
                .entry(origin.1)
                .or_default();
            if dst.content.is_empty() {
                dst.content = orig_cell.content;
                dst.is_number = orig_cell.is_number;
            }
            if dst.style.is_none() {
                dst.style = orig_cell.style;
            }
            if dst.hyperlink.is_none() {
                dst.hyperlink = orig_cell.hyperlink;
            }
            dst.drawings.extend(orig_cell.drawings);
        }
        for &vr in vis_rows {
            for &vc in vis_cols {
                if (vr, vc) != origin
                    && let Some(extra_drawings) = cell_grid
                        .get_mut(&vr)
                        .and_then(|rc| rc.get_mut(&vc))
                        .map(|cd| std::mem::take(&mut cd.drawings))
                        .filter(|d| !d.is_empty())
                {
                    cell_grid
                        .entry(origin.0)
                        .or_default()
                        .entry(origin.1)
                        .or_default()
                        .drawings
                        .extend(extra_drawings);
                }
            }
        }
        visible_merges.push((r_start, r_end, c_start, c_end));
    }

    // Measure per-column natural widths (explicit `<cols>` width or max single-cell text length).
    let mut col_max_chars = vec![0_usize; visible_cols.len()];
    let mut single_col_merged: HashSet<(usize, usize)> = HashSet::new();
    for &(r_start, r_end, c_start, c_end) in &visible_merges {
        if c_end - c_start > 1 {
            for &r in &rendered_rows[r_start..r_end] {
                for &c in &visible_cols[c_start..c_end] {
                    single_col_merged.insert((r, c));
                }
            }
        }
    }
    for &r in &rendered_rows {
        let Some(rc) = cell_grid.get(&r) else {
            continue;
        };
        for (vi, &c) in visible_cols.iter().enumerate() {
            if single_col_merged.contains(&(r, c)) {
                continue;
            }
            if let Some(cd) = rc.get(&c) {
                let max_line = cd
                    .content
                    .plain
                    .lines()
                    .map(|l| l.chars().count())
                    .max()
                    .unwrap_or(0);
                col_max_chars[vi] = col_max_chars[vi].max(max_line);
            }
        }
    }
    let natural_widths: Vec<f32> = visible_cols
        .iter()
        .enumerate()
        .map(|(vi, &raw_c)| {
            estimate_col_width_pt(col_widths.get(&raw_c).copied(), col_max_chars[vi])
        })
        .collect();

    let repeat_vis_cols: Vec<usize> = print_setup
        .repeat_cols
        .map(|(rc0, rc1)| {
            visible_cols
                .iter()
                .enumerate()
                .filter(|&(_, &raw_c)| raw_c >= rc0 && raw_c <= rc1)
                .map(|(vi, _)| vi)
                .collect()
        })
        .unwrap_or_default();

    let plan = plan_sheet_layout(
        &natural_widths,
        &repeat_vis_cols,
        &print_setup,
        9.5,
        ctx.sheet_name,
        &ctx.package.diagnostics,
    );
    let mut page_css = plan.page_css();
    let is_landscape = plan.is_landscape;
    let mut used_xfs = vec![false; ctx.styles.xf_rules.len()];
    let mut used_xn = false;

    let mut html = String::new();
    let _ = write!(
        html,
        "<h2 id=\"sheet-{}\" class=\"sheet-title\">",
        ctx.sheet_idx
    );
    push_text(&mut html, ctx.sheet_name);
    html.push_str("</h2>");

    if truncated_rows > 0 {
        ctx.package.diagnostics.warn(format!(
            "xlsx sheet '{}': truncated {} row(s) exceeding limit {}",
            ctx.sheet_name, truncated_rows, MAX_ROWS
        ));
    }
    if truncated_cols {
        ctx.package.diagnostics.warn(format!(
            "xlsx sheet '{}': truncated column(s) exceeding limit {}",
            ctx.sheet_name, MAX_COLS
        ));
    }
    if truncated_cells {
        ctx.package.diagnostics.warn(format!(
            "xlsx sheet '{}': truncated cells exceeding limit {}",
            ctx.sheet_name, MAX_CELLS
        ));
    }

    if (rendered_rows.is_empty() || visible_cols.is_empty()) && overflow_drawings.is_empty() {
        html.push_str("<p>(empty sheet)</p>");
    } else if !rendered_rows.is_empty() && !visible_cols.is_empty() {
        let tbl_class = if is_landscape {
            "sheet landscape"
        } else {
            "sheet"
        };
        let header_row_count = print_setup
            .repeat_rows
            .map(|(hr0, hr1)| {
                rendered_rows
                    .iter()
                    .take_while(|&&r| r >= hr0 && r <= hr1)
                    .count()
            })
            .unwrap_or(0);

        let mut emitted_cells = 0_usize;
        let mut emit_truncated = false;

        for (band_idx, band) in plan.bands.iter().enumerate() {
            if emitted_cells >= MAX_CELLS || html.len() >= MAX_CHAPTER_HTML_BYTES {
                emit_truncated = true;
                break;
            }
            if band_idx > 0 {
                let first_raw = visible_cols[band.first_own_vis];
                let last_raw = visible_cols[band.last_own_vis];
                let range_lbl = column_range_label(first_raw, last_raw);
                html.push_str("<div class=\"sheet-band-cont\"><h3 class=\"sheet-band-title\">");
                push_text(&mut html, &format!("{} ({range_lbl})", ctx.sheet_name));
                html.push_str("</h3>");
            }

            // Compute band-local merges clipped to contiguous visible columns within this band.
            let mut band_merge_origins: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
            let mut band_covered: HashSet<(usize, usize)> = HashSet::new();
            for &(r_start, r_end, c_start, c_end) in &visible_merges {
                let rowspan = r_end - r_start;
                let mut bi = 0_usize;
                while bi < band.vis_indices.len() {
                    let v = band.vis_indices[bi];
                    if v < c_start || v >= c_end {
                        bi += 1;
                        continue;
                    }
                    let mut span = 1_usize;
                    while bi + span < band.vis_indices.len()
                        && band.vis_indices[bi + span] == band.vis_indices[bi + span - 1] + 1
                        && band.vis_indices[bi + span] < c_end
                    {
                        span += 1;
                    }
                    if rowspan > 1 || span > 1 {
                        band_merge_origins.insert((r_start, bi), (rowspan, span));
                        for r_pos in r_start..r_end {
                            for b_pos in bi..(bi + span) {
                                if (r_pos, b_pos) != (r_start, bi)
                                    && band_covered.len() < MAX_MERGED_CELLS
                                {
                                    band_covered.insert((r_pos, b_pos));
                                }
                            }
                        }
                    }
                    bi += span;
                }
            }

            let _ = write!(
                html,
                "<table class=\"{tbl_class}\" style=\"width:{};\"><colgroup>",
                Pt(band.table_width_pt())
            );
            for &w in &band.widths_pt {
                let _ = write!(html, "<col style=\"width:{};\"/>", Pt(w));
            }
            html.push_str("</colgroup>");

            let mut in_thead = false;
            let mut in_tbody = false;

            for (r_pos, &r_idx) in rendered_rows.iter().enumerate() {
                if emitted_cells >= MAX_CELLS || html.len() >= MAX_CHAPTER_HTML_BYTES {
                    emit_truncated = true;
                    break;
                }
                if r_pos == 0 && header_row_count > 0 {
                    html.push_str("<thead>");
                    in_thead = true;
                }
                if r_pos == header_row_count {
                    if in_thead {
                        html.push_str("</thead>");
                        in_thead = false;
                    }
                    html.push_str("<tbody>");
                    in_tbody = true;
                }
                let row_cells = cell_grid.get(&r_idx);
                let is_spacer = row_cells.is_none_or(HashMap::is_empty);
                let height = explicit_row_heights
                    .get(&r_idx)
                    .copied()
                    .or_else(|| is_spacer.then_some(default_row_ht));
                if let Some(h) = height {
                    let _ = write!(html, "<tr style=\"height:{};\">", Pt(h));
                } else {
                    html.push_str("<tr>");
                }
                for (bi, &vi) in band.vis_indices.iter().enumerate() {
                    if band_covered.contains(&(r_pos, bi)) {
                        continue;
                    }
                    if emitted_cells >= MAX_CELLS || html.len() >= MAX_CHAPTER_HTML_BYTES {
                        emit_truncated = true;
                        break;
                    }
                    emitted_cells += 1;
                    let c = visible_cols[vi];
                    let cell = row_cells.and_then(|rc| rc.get(&c));
                    let has_drawing = cell.is_some_and(|cd| !cd.drawings.is_empty());
                    let xf_idx = cell.and_then(|cd| cd.style).filter(|&idx| {
                        ctx.styles
                            .xf_rules
                            .get(idx)
                            .is_some_and(|rule| !rule.is_empty())
                    });
                    let needs_num_right = cell.is_some_and(|cd| {
                        cd.is_number
                            && cd
                                .style
                                .and_then(|idx| ctx.styles.xfs.get(idx))
                                .is_none_or(|xf| xf.align_h.is_none())
                    });
                    if let Some(idx) = xf_idx {
                        used_xfs[idx] = true;
                    }
                    if needs_num_right {
                        used_xn = true;
                    }
                    html.push_str("<td");
                    let is_primary_occurrence = band_idx == 0 || bi >= band.repeat_count;
                    if is_primary_occurrence && ctx.target_cells.contains(&(r_idx, c)) {
                        let _ = write!(
                            html,
                            " id=\"sheet-{}-{}\"",
                            ctx.sheet_idx,
                            format_cell_ref(r_idx, c)
                        );
                    }
                    if has_drawing || xf_idx.is_some() || needs_num_right {
                        html.push_str(" class=\"");
                        let mut first_cls = true;
                        if has_drawing {
                            html.push_str("has-drawing");
                            first_cls = false;
                        }
                        if let Some(idx) = xf_idx {
                            if !first_cls {
                                html.push(' ');
                            }
                            let _ = write!(html, "xf{idx}");
                            first_cls = false;
                        }
                        if needs_num_right {
                            if !first_cls {
                                html.push(' ');
                            }
                            html.push_str("xn");
                        }
                        html.push('"');
                    }
                    let wraps = cell
                        .and_then(|cd| cd.style)
                        .and_then(|idx| ctx.styles.xfs.get(idx))
                        .is_some_and(|xf| xf.wrap_text);
                    let has_text = cell.is_some_and(|cd| !cd.content.is_empty());
                    let empty_after =
                        if wraps || !has_text || band_merge_origins.contains_key(&(r_pos, bi)) {
                            0
                        } else {
                            (bi + 1..band.vis_indices.len())
                                .take_while(|&next| {
                                    !band_covered.contains(&(r_pos, next))
                                        && row_cells
                                            .and_then(|rc| {
                                                rc.get(&visible_cols[band.vis_indices[next]])
                                            })
                                            .is_none_or(|cd| cd.content.is_empty())
                                })
                                .count()
                        };
                    if let Some(&(rowspan, colspan)) = band_merge_origins.get(&(r_pos, bi)) {
                        if colspan > 1 {
                            let _ = write!(html, " colspan=\"{colspan}\"");
                        }
                        if rowspan > 1 {
                            let _ = write!(html, " rowspan=\"{rowspan}\"");
                        }
                    }
                    html.push('>');
                    if let Some(cd) = cell {
                        if !cd.content.is_empty() {
                            let mut text = String::new();
                            if let Some(href) = &cd.hyperlink {
                                let _ = write!(text, "<a href=\"{}\">", escape_attribute(href));
                                cd.content.write_into(&mut text);
                                text.push_str("</a>");
                            } else {
                                cd.content.write_into(&mut text);
                            }
                            if empty_after > 0 {
                                let widths = &band.widths_pt[bi..=bi + empty_after];
                                push_run_over(&mut html, widths, &text);
                            } else {
                                html.push_str(&text);
                            }
                        }
                        if is_primary_occurrence {
                            for dr_html in &cd.drawings {
                                push_run_over(&mut html, &band.widths_pt[bi..=bi], dr_html);
                            }
                        }
                    }
                    html.push_str("</td>");
                }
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
        if emit_truncated {
            ctx.package.diagnostics.warn(format!(
                "xlsx sheet '{}': truncated rendered HTML/cells at safety limit",
                ctx.sheet_name
            ));
        }
    }

    if !overflow_drawings.is_empty() {
        html.push_str("<div class=\"sheet-drawings\">");
        for dr in overflow_drawings {
            let _ = write!(
                html,
                "<div class=\"sheet-drawing-item\" data-width=\"{}\" data-height=\"{}\">{}",
                Pt(dr.width_pt),
                Pt(dr.height_pt),
                dr.html
            );
            if !dr.caption.is_empty() && dr.html.starts_with("<img ") {
                html.push_str("<div style=\"font-size:8pt;color:#555;\">");
                push_text(&mut html, &dr.caption);
                html.push_str("</div>");
            }
            html.push_str("</div>");
        }
        html.push_str("</div>");
    }

    let scale_xfs = (plan.scale - 1.0).abs() > 0.01;
    for (idx, &used) in used_xfs.iter().enumerate() {
        if used {
            if scale_xfs {
                let css = ctx.styles.cell_css_scaled(Some(idx), false, plan.scale);
                if !css.is_empty() {
                    let _ = write!(page_css, "\ntable.sheet td.xf{idx}{{{}}}", css.as_str());
                }
            } else {
                page_css.push_str(&ctx.styles.xf_rules[idx]);
            }
        }
    }
    if used_xn {
        page_css.push_str("\ntable.sheet td.xn{text-align:right;}");
    }

    (html, page_css)
}

fn parse_xlsx_print_setup(root: Node<'_>, defs: Option<&SheetPrintDefs>) -> SheetPrintSetup {
    let mut setup = SheetPrintSetup::default();
    if let Some(d) = defs {
        setup.print_area = d.print_area;
        setup.repeat_cols = d.repeat_cols;
        setup.repeat_rows = d.repeat_rows;
    }

    if let Some(pr) = root.child("sheetPr").and_then(|s| s.child("pageSetUpPr"))
        && attr_local(pr, "fitToPage").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    {
        setup.fit_to_page = true;
    }

    if let Some(ps) = root.child("pageSetup") {
        if let Some(code) = attr_local(ps, "paperSize").and_then(|v| v.parse::<u32>().ok()) {
            setup.paper_pt = Some(paper_size_pt(code));
        }
        match attr_local(ps, "orientation") {
            Some("landscape") => setup.orientation = Some(SheetOrientation::Landscape),
            Some("portrait") => setup.orientation = Some(SheetOrientation::Portrait),
            _ => {}
        }
        if let Some(fw) = attr_local(ps, "fitToWidth").and_then(|v| v.parse::<u32>().ok()) {
            setup.fit_to_width = Some(fw);
        }
        if let Some(fh) = attr_local(ps, "fitToHeight").and_then(|v| v.parse::<u32>().ok()) {
            setup.fit_to_height = Some(fh);
        }
        if let Some(sc) = attr_local(ps, "scale").and_then(|v| v.parse::<u32>().ok())
            && sc > 0
        {
            setup.scale_pct = Some(sc);
        }
    }

    if let Some(pm) = root.child("pageMargins") {
        let left = attr_local(pm, "left")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|inch| inch * 72.0);
        let right = attr_local(pm, "right")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|inch| inch * 72.0);
        if let (Some(l), Some(r)) = (left, right) {
            setup.margin_pt = Some(((l + r) * 0.5).clamp(14.0, 72.0));
        } else if let Some(m) = left.or(right) {
            setup.margin_pt = Some(m.clamp(14.0, 72.0));
        }
    }

    setup
}

fn read_cell_value(
    cell: Node<'_>,
    style_idx: Option<usize>,
    ctx: &SheetRenderCtx<'_>,
) -> (RichString, bool) {
    let kind = attr_local(cell, "t").unwrap_or("n");
    let fmt_code = style_idx
        .and_then(|i| ctx.styles.xfs.get(i))
        .map_or("General", |xf| ctx.styles.format_code(xf.num_fmt_id));

    match kind {
        "s" => {
            let idx = cell
                .child("v")
                .and_then(|v| v.text().trim().parse::<usize>().ok());
            let mut rich = idx
                .and_then(|i| ctx.shared_strings.get(i))
                .cloned()
                .unwrap_or_default();
            if rich.html.is_none() && !rich.plain.is_empty() {
                rich.plain = format_excel_text(&rich.plain, fmt_code);
            }
            (rich, false)
        }
        "inlineStr" => {
            let mut rich = cell
                .child("is")
                .map(|is| parse_rich_si(is, ctx.theme, &ctx.styles.indexed_colors))
                .unwrap_or_default();
            if rich.html.is_none() && !rich.plain.is_empty() {
                rich.plain = format_excel_text(&rich.plain, fmt_code);
            }
            (rich, false)
        }
        "str" | "e" => {
            let raw = cell.child("v").map(Node::text).unwrap_or_default();
            let plain = if kind == "str" && !raw.is_empty() {
                format_excel_text(&raw, fmt_code)
            } else {
                raw
            };
            (RichString { plain, html: None }, false)
        }
        "b" => {
            let raw = cell.child("v").map(Node::text).unwrap_or_default();
            let text = if raw.trim() == "1" { "TRUE" } else { "FALSE" };
            (
                RichString {
                    plain: text.to_owned(),
                    html: None,
                },
                false,
            )
        }
        _ => {
            let raw = cell.child("v").map(Node::text).unwrap_or_default();
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return (RichString::default(), false);
            }
            let Ok(num) = trimmed.parse::<f64>() else {
                return (
                    RichString {
                        plain: trimmed.to_owned(),
                        html: None,
                    },
                    false,
                );
            };
            (
                RichString {
                    plain: format_excel_number(num, fmt_code, ctx.date_1904),
                    html: None,
                },
                true,
            )
        }
    }
}

/// Parses an Excel cell reference like `A1` or `AB42` into 0-based `(row, col)`.
fn parse_cell_ref(text: &str) -> Option<(usize, usize)> {
    let clean = text.trim().replace('$', "");
    let bytes = clean.as_bytes();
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

// ---------------------------------------------------------------------------
// Complete Excel Custom Number, Elapsed-Time, Date & Fraction Parser (`REF-08`)
// ---------------------------------------------------------------------------

fn builtin_num_fmt(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "$#,##0;($#,##0)",
        6 => "$#,##0;[Red]($#,##0)",
        7 => "$#,##0.00;($#,##0.00)",
        8 => "$#,##0.00;[Red]($#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "yyyy-mm-dd",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "yyyy-mm-dd h:mm",
        37 | 38 => "#,##0;(#,##0)",
        39 | 40 => "#,##0.00;(#,##0.00)",
        41 => "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
        42 => "_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
        44 => "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}

#[derive(Debug, Clone, Copy)]
enum SectionCond {
    Lt(f64),
    Le(f64),
    Gt(f64),
    Ge(f64),
    Eq(f64),
    Ne(f64),
}

impl SectionCond {
    fn matches(self, v: f64) -> bool {
        match self {
            Self::Lt(t) => v < t,
            Self::Le(t) => v <= t,
            Self::Gt(t) => v > t,
            Self::Ge(t) => v >= t,
            Self::Eq(t) => (v - t).abs() < 1e-12,
            Self::Ne(t) => (v - t).abs() >= 1e-12,
        }
    }
}

#[derive(Debug, Clone)]
enum FmtToken {
    Literal(String),
    General,
    TextAt,
    Digit(char),
    Dot,
    Comma,
    Percent,
    Slash,
    Sci { upper: bool, plus_sign: bool },
    ElapsedHours(usize),
    ElapsedMinutes(usize),
    ElapsedSeconds(usize),
    AmPm { upper: bool, short: bool },
    DateRun(char, usize),
}

/// Splits an Excel format string on top-level `;` outside quotes, escapes, and brackets.
fn split_format_sections(format: &str) -> Vec<&str> {
    let mut sections = Vec::new();
    let mut start = 0_usize;
    let mut in_quotes = false;
    let mut in_brackets = false;
    let mut escaped = false;

    for (idx, c) in format.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_quotes {
            if c == '"' {
                in_quotes = false;
            }
            continue;
        }
        if in_brackets {
            if c == ']' {
                in_brackets = false;
            }
            continue;
        }
        match c {
            '\\' | '_' | '*' => escaped = true,
            '"' => in_quotes = true,
            '[' => in_brackets = true,
            ';' => {
                sections.push(&format[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    sections.push(&format[start..]);
    sections
}

fn tokenize_section(section: &str) -> (Option<SectionCond>, Vec<FmtToken>) {
    let mut cond = None;
    let mut tokens: Vec<FmtToken> = Vec::new();
    let bytes = section.as_bytes();
    let mut i = 0_usize;

    let push_lit = |tokens: &mut Vec<FmtToken>, s: &str| {
        if s.is_empty() {
            return;
        }
        if let Some(FmtToken::Literal(prev)) = tokens.last_mut() {
            prev.push_str(s);
        } else {
            tokens.push(FmtToken::Literal(s.to_owned()));
        }
    };

    while i < section.len() {
        let rest = &section[i..];
        let mut ch_iter = rest.chars();
        let Some(c) = ch_iter.next() else {
            break;
        };
        let c_len = c.len_utf8();

        match c {
            '"' => {
                i += 1;
                let start = i;
                while i < section.len() && bytes[i] != b'"' {
                    i += 1;
                }
                push_lit(&mut tokens, &section[start..i]);
                if i < section.len() {
                    i += 1;
                }
            }
            '\\' => {
                i += 1;
                if let Some(escaped_c) = section[i..].chars().next() {
                    let mut buf = [0_u8; 4];
                    push_lit(&mut tokens, escaped_c.encode_utf8(&mut buf));
                    i += escaped_c.len_utf8();
                }
            }
            '_' | '*' => {
                // Skip alignment/fill argument character cleanly.
                i += 1;
                if let Some(skipped) = section[i..].chars().next() {
                    i += skipped.len_utf8();
                }
            }
            '[' => {
                i += 1;
                let start = i;
                while i < section.len() && bytes[i] != b']' {
                    i += 1;
                }
                let inner = section[start..i].trim();
                if i < section.len() {
                    i += 1;
                }
                let lower = inner.to_ascii_lowercase();
                if !lower.is_empty() && lower.bytes().all(|b| b == b'h') {
                    tokens.push(FmtToken::ElapsedHours(lower.len()));
                } else if !lower.is_empty() && lower.bytes().all(|b| b == b'm') {
                    tokens.push(FmtToken::ElapsedMinutes(lower.len()));
                } else if !lower.is_empty() && lower.bytes().all(|b| b == b's') {
                    tokens.push(FmtToken::ElapsedSeconds(lower.len()));
                } else if let Some(after_dollar) = inner.strip_prefix('$') {
                    let sym = after_dollar.split('-').next().unwrap_or_default();
                    push_lit(&mut tokens, sym);
                } else if let Some(parsed_cond) = parse_bracket_condition(inner) {
                    cond = Some(parsed_cond);
                }
                // Color names (`[Red]`, `[Color10]`) and locale tags (`[$-409]`) are stripped.
            }
            '0' | '#' | '?' => {
                tokens.push(FmtToken::Digit(c));
                i += 1;
            }
            '.' => {
                tokens.push(FmtToken::Dot);
                i += 1;
            }
            ',' => {
                tokens.push(FmtToken::Comma);
                i += 1;
            }
            '%' => {
                tokens.push(FmtToken::Percent);
                i += 1;
            }
            '/' => {
                if let Some((tok, consumed)) = match_ampm(rest) {
                    tokens.push(tok);
                    i += consumed;
                } else {
                    tokens.push(FmtToken::Slash);
                    i += 1;
                }
            }
            '@' => {
                tokens.push(FmtToken::TextAt);
                i += 1;
            }
            'G' | 'g' if rest.len() >= 7 && rest[..7].eq_ignore_ascii_case("general") => {
                tokens.push(FmtToken::General);
                i += 7;
            }
            'A' | 'a' => {
                if let Some((tok, consumed)) = match_ampm(rest) {
                    tokens.push(tok);
                    i += consumed;
                } else {
                    let mut buf = [0_u8; 4];
                    push_lit(&mut tokens, c.encode_utf8(&mut buf));
                    i += c_len;
                }
            }
            'E' | 'e' if rest.len() >= 2 && matches!(rest.as_bytes()[1], b'+' | b'-') => {
                let upper = c == 'E';
                let plus_sign = rest.as_bytes()[1] == b'+';
                tokens.push(FmtToken::Sci { upper, plus_sign });
                i += 2;
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let norm = c.to_ascii_lowercase();
                let mut count = 0_usize;
                while i < section.len() && section.as_bytes()[i].to_ascii_lowercase() == norm as u8
                {
                    count += 1;
                    i += 1;
                }
                tokens.push(FmtToken::DateRun(norm, count));
            }
            'b' | 'B' if rest.len() >= 2 && matches!(rest.as_bytes()[1], b'1' | b'2') => {
                // Buddhist / Thai year shorthand `b1`/`b2` -> treat as year.
                tokens.push(FmtToken::DateRun('y', 4));
                i += 2;
            }
            _ => {
                let mut buf = [0_u8; 4];
                push_lit(&mut tokens, c.encode_utf8(&mut buf));
                i += c_len;
            }
        }
    }
    (cond, tokens)
}

fn match_ampm(rest: &str) -> Option<(FmtToken, usize)> {
    if rest.len() >= 5 && rest[..5].eq_ignore_ascii_case("am/pm") {
        let upper = rest.as_bytes()[0].is_ascii_uppercase();
        return Some((
            FmtToken::AmPm {
                upper,
                short: false,
            },
            5,
        ));
    }
    if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("a/p") {
        let upper = rest.as_bytes()[0].is_ascii_uppercase();
        return Some((FmtToken::AmPm { upper, short: true }, 3));
    }
    None
}

fn parse_bracket_condition(inner: &str) -> Option<SectionCond> {
    type CondBuilder = fn(f64) -> SectionCond;
    let s = inner.trim();
    let ops: [(&str, CondBuilder); 6] = [
        ("<=", SectionCond::Le),
        (">=", SectionCond::Ge),
        ("<>", SectionCond::Ne),
        ("<", SectionCond::Lt),
        (">", SectionCond::Gt),
        ("=", SectionCond::Eq),
    ];
    for (op, build) in ops {
        if let Some(num_s) = s.strip_prefix(op)
            && let Ok(val) = num_s.trim().parse::<f64>()
        {
            return Some(build(val));
        }
    }
    None
}

fn format_excel_text(text: &str, format: &str) -> String {
    let sections = split_format_sections(format);
    let text_sec = if sections.len() >= 4 {
        sections[3]
    } else if sections.len() == 1 {
        let (_, toks) = tokenize_section(sections[0]);
        let has_num_or_date = toks.iter().any(|t| {
            matches!(
                t,
                FmtToken::Digit(_)
                    | FmtToken::DateRun(..)
                    | FmtToken::ElapsedHours(_)
                    | FmtToken::ElapsedMinutes(_)
                    | FmtToken::ElapsedSeconds(_)
            )
        });
        if has_num_or_date {
            return text.to_owned();
        }
        sections[0]
    } else {
        return text.to_owned();
    };

    let (_, toks) = tokenize_section(text_sec);
    if toks.is_empty() || toks.iter().any(|t| matches!(t, FmtToken::General)) {
        return text.to_owned();
    }
    if !toks.iter().any(|t| matches!(t, FmtToken::TextAt)) {
        return text.to_owned();
    }
    let mut out = String::new();
    for tok in &toks {
        match tok {
            FmtToken::Literal(s) => out.push_str(s),
            FmtToken::TextAt => out.push_str(text),
            _ => {}
        }
    }
    out
}

fn section_has_explicit_neg(tokens: &[FmtToken]) -> bool {
    tokens.iter().any(|t| match t {
        FmtToken::Literal(s) => s.contains('-') || s.contains('('),
        _ => false,
    })
}

pub(super) fn format_excel_number(value: f64, format: &str, date_1904: bool) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if format.trim().is_empty() {
        return format_general(value);
    }
    let raw_sections = split_format_sections(format);
    let parsed: Vec<(Option<SectionCond>, Vec<FmtToken>)> = raw_sections
        .into_iter()
        .take(4)
        .map(tokenize_section)
        .collect();

    let has_explicit_cond = parsed.iter().take(3).any(|(c, _)| c.is_some());
    let (tokens, effective_val, auto_neg_sign) = if has_explicit_cond {
        let mut chosen: Option<(&[FmtToken], bool)> = None;
        for (cond, toks) in parsed.iter().take(3) {
            match cond {
                Some(c) if c.matches(value) => {
                    let neg = value < 0.0 && !section_has_explicit_neg(toks);
                    chosen = Some((toks.as_slice(), neg));
                    break;
                }
                None => {
                    let neg = value < 0.0 && !section_has_explicit_neg(toks);
                    chosen = Some((toks.as_slice(), neg));
                    break;
                }
                _ => {}
            }
        }
        let Some((toks, neg)) = chosen else {
            return format_general(value);
        };
        (toks, value.abs(), neg)
    } else if value < 0.0 && parsed.len() >= 2 {
        (parsed[1].1.as_slice(), -value, false)
    } else if value == 0.0 && parsed.len() >= 3 {
        (parsed[2].1.as_slice(), 0.0, false)
    } else {
        (parsed[0].1.as_slice(), value.abs(), value < 0.0)
    };

    // An explicit empty section (e.g. `0;-0;;@` for zero or `;;;` for all values) hides output.
    if tokens.is_empty() {
        return String::new();
    }

    // Handle `General` both standalone and combined with literal prefixes/suffixes (`General" kg"`).
    if tokens.iter().any(|t| matches!(t, FmtToken::General)) {
        let mut out = String::new();
        let mut emitted_num = false;
        let signed = if auto_neg_sign {
            -effective_val
        } else {
            effective_val
        };
        for tok in tokens {
            match tok {
                FmtToken::General => {
                    if !emitted_num {
                        out.push_str(&format_general(signed));
                        emitted_num = true;
                    } else {
                        out.push_str(&format_general(effective_val));
                    }
                }
                FmtToken::Literal(s) => out.push_str(s),
                FmtToken::Percent => out.push('%'),
                FmtToken::Comma => out.push(','),
                FmtToken::Slash => out.push('/'),
                _ => {}
            }
        }
        return out;
    }

    if tokens.len() == 1 && matches!(tokens[0], FmtToken::TextAt) {
        return format_general(if auto_neg_sign {
            -effective_val
        } else {
            effective_val
        });
    }

    if is_datetime_tokens(tokens) {
        let signed_serial = if value < 0.0 {
            -effective_val
        } else {
            effective_val
        };
        return format_datetime_tokens(signed_serial, tokens, date_1904);
    }

    format_numeric_tokens(effective_val, auto_neg_sign, tokens)
}

fn format_general(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else if value.abs() >= 1e15 || (value.abs() < 1e-9 && value != 0.0) {
        format!("{value:.6E}")
    } else {
        let s = format!("{value:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn is_datetime_tokens(tokens: &[FmtToken]) -> bool {
    let has_dt_exclusive = tokens.iter().any(|t| {
        matches!(
            t,
            FmtToken::ElapsedHours(_)
                | FmtToken::ElapsedMinutes(_)
                | FmtToken::ElapsedSeconds(_)
                | FmtToken::AmPm { .. }
                | FmtToken::DateRun('y' | 'd' | 'h' | 's', _)
        )
    });
    if has_dt_exclusive {
        return true;
    }
    let has_m = tokens
        .iter()
        .any(|t| matches!(t, FmtToken::DateRun('m', _)));
    let has_digit = tokens.iter().any(|t| matches!(t, FmtToken::Digit(_)));
    has_m && !has_digit
}

fn format_datetime_tokens(serial: f64, tokens: &[FmtToken], date_1904: bool) -> String {
    const MONTHS_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTHS_LONG: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const MONTHS_NARROW: [&str; 12] = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
    const WEEKDAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const WEEKDAYS_LONG: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];

    // Elapsed time works directly on total seconds (`serial * 86400`), even for negative or >24h values.
    let abs_serial = serial.abs().clamp(0.0, 3_000_000.0);
    let has_subsec = tokens.windows(2).any(|w| {
        matches!(
            w,
            [
                FmtToken::DateRun('s', _) | FmtToken::ElapsedSeconds(_),
                FmtToken::Dot
            ]
        )
    });
    let raw_secs_f = abs_serial * 86_400.0;
    let total_secs: u64 = if has_subsec {
        raw_secs_f.floor() as u64
    } else {
        raw_secs_f.round() as u64
    };
    let rem_min = (total_secs % 3600) / 60;
    let rem_sec = total_secs % 60;

    // Excel 1900 fictional leap day (`serial == 60` -> `1900-02-29`).
    let (year, month, day, hour, minute, second) = if !date_1904 && (60.0..61.0).contains(&serial) {
        let (_, _, _, h, mi, se) = excel_serial_to_datetime(serial, false);
        (1900, 2, 29, h, mi, se)
    } else {
        excel_serial_to_datetime(serial, date_1904)
    };

    // Day of week: in 1900 system serial 1 (1900-01-01) is Sunday in Excel's buggy Jan-Feb 1900,
    // and post-1900-03-01 matches standard Gregorian (`(unix_days + 4).rem_euclid(7)`).
    let dow = {
        let days = serial.floor() as i64;
        let unix_days = if date_1904 {
            days - 24_107
        } else {
            let adj = if days >= 60 { days - 1 } else { days };
            adj - 25_568
        };
        (unix_days + 4).rem_euclid(7) as usize
    };

    let use_ampm = tokens.iter().any(|t| matches!(t, FmtToken::AmPm { .. }));
    let has_elapsed = tokens.iter().any(|t| {
        matches!(
            t,
            FmtToken::ElapsedHours(_) | FmtToken::ElapsedMinutes(_) | FmtToken::ElapsedSeconds(_)
        )
    });

    // Disambiguate `m` / `mm` (month vs minute):
    // `m` or `mm` is MINUTE if the nearest preceding date/time unit is `h` or `[h]`,
    // OR the nearest following date/time unit is `s` or `[s]`.
    let is_minute_at = |idx: usize| -> bool {
        let prev_unit = tokens[..idx].iter().rev().find_map(|t| match t {
            FmtToken::DateRun(u, _) => Some(*u),
            FmtToken::ElapsedHours(_) => Some('h'),
            FmtToken::ElapsedMinutes(_) => Some('m'),
            FmtToken::ElapsedSeconds(_) => Some('s'),
            _ => None,
        });
        if prev_unit == Some('h') {
            return true;
        }
        let next_unit = tokens[idx + 1..].iter().find_map(|t| match t {
            FmtToken::DateRun(u, _) => Some(*u),
            FmtToken::ElapsedHours(_) => Some('h'),
            FmtToken::ElapsedMinutes(_) => Some('m'),
            FmtToken::ElapsedSeconds(_) => Some('s'),
            _ => None,
        });
        next_unit == Some('s')
    };

    let mut out = String::new();
    if serial < 0.0 && has_elapsed {
        out.push('-');
    }

    let mut i = 0_usize;
    while i < tokens.len() {
        match &tokens[i] {
            FmtToken::Literal(s) => out.push_str(s),
            FmtToken::Slash => out.push('/'),
            FmtToken::Comma => out.push(','),
            FmtToken::Percent => out.push('%'),
            FmtToken::Dot => {
                // Fractional seconds `.0` / `.00` / `.000`.
                let mut zeros = 0_usize;
                while matches!(tokens.get(i + 1 + zeros), Some(FmtToken::Digit('0'))) {
                    zeros += 1;
                }
                if zeros > 0 {
                    let frac = (raw_secs_f - raw_secs_f.floor()).clamp(0.0, 0.999_999);
                    let scale = 10_u64.pow(zeros.min(6) as u32);
                    let sub = ((frac * scale as f64).round() as u64).min(scale - 1);
                    let _ = write!(out, ".{sub:0width$}", width = zeros.min(6));
                    i += zeros;
                } else {
                    out.push('.');
                }
            }
            FmtToken::ElapsedHours(width) => {
                let eh = total_secs / 3600;
                let _ = write!(out, "{eh:0w$}", w = *width);
            }
            FmtToken::ElapsedMinutes(width) => {
                let em = total_secs / 60;
                let _ = write!(out, "{em:0w$}", w = *width);
            }
            FmtToken::ElapsedSeconds(width) => {
                let _ = write!(out, "{total_secs:0w$}", w = *width);
            }
            FmtToken::AmPm { upper, short } => {
                let is_pm = hour >= 12;
                let label = match (*upper, *short, is_pm) {
                    (true, false, false) => "AM",
                    (true, false, true) => "PM",
                    (false, false, false) => "am",
                    (false, false, true) => "pm",
                    (true, true, false) => "A",
                    (true, true, true) => "P",
                    (false, true, false) => "a",
                    (false, true, true) => "p",
                };
                out.push_str(label);
            }
            FmtToken::DateRun('y', n) => {
                if *n <= 2 {
                    let _ = write!(out, "{:02}", year.rem_euclid(100));
                } else {
                    let _ = write!(out, "{year:04}");
                }
            }
            FmtToken::DateRun('m', n) => {
                if *n <= 2 && is_minute_at(i) {
                    let mv = if has_elapsed { rem_min as u32 } else { minute };
                    if *n == 1 {
                        let _ = write!(out, "{mv}");
                    } else {
                        let _ = write!(out, "{mv:02}");
                    }
                } else {
                    let m_idx = month.saturating_sub(1).min(11) as usize;
                    match *n {
                        1 => {
                            let _ = write!(out, "{month}");
                        }
                        2 => {
                            let _ = write!(out, "{month:02}");
                        }
                        3 => out.push_str(MONTHS_SHORT[m_idx]),
                        4 => out.push_str(MONTHS_LONG[m_idx]),
                        _ => out.push_str(MONTHS_NARROW[m_idx]),
                    }
                }
            }
            FmtToken::DateRun('d', n) => match *n {
                1 => {
                    let _ = write!(out, "{day}");
                }
                2 => {
                    let _ = write!(out, "{day:02}");
                }
                3 => out.push_str(WEEKDAYS_SHORT[dow]),
                _ => out.push_str(WEEKDAYS_LONG[dow]),
            },
            FmtToken::DateRun('h', n) => {
                let hv = if use_ampm {
                    match hour % 12 {
                        0 => 12,
                        h => h,
                    }
                } else {
                    hour
                };
                if *n == 1 {
                    let _ = write!(out, "{hv}");
                } else {
                    let _ = write!(out, "{hv:02}");
                }
            }
            FmtToken::DateRun('s', n) => {
                let sv = if has_elapsed { rem_sec as u32 } else { second };
                if *n == 1 {
                    let _ = write!(out, "{sv}");
                } else {
                    let _ = write!(out, "{sv:02}");
                }
            }
            FmtToken::Digit(d) => out.push(*d),
            _ => {}
        }
        i += 1;
    }
    out
}

fn format_numeric_tokens(abs_val: f64, neg_sign: bool, tokens: &[FmtToken]) -> String {
    let first_num = tokens
        .iter()
        .position(|t| matches!(t, FmtToken::Digit(_) | FmtToken::Dot));
    let Some(first_idx) = first_num else {
        // Pure literal section such as `"-"`.
        let mut out = String::new();
        if neg_sign {
            out.push('-');
        }
        for tok in tokens {
            match tok {
                FmtToken::Literal(s) => out.push_str(s),
                FmtToken::Percent => out.push('%'),
                FmtToken::Comma => out.push(','),
                FmtToken::Slash => out.push('/'),
                _ => {}
            }
        }
        return out;
    };

    // Check for fraction pattern (`# ?/?`, `?/?`, `# ?/8`) when no scientific `E+`/`E-` is present.
    let has_sci = tokens.iter().any(|t| matches!(t, FmtToken::Sci { .. }));
    if !has_sci
        && tokens.iter().any(|t| matches!(t, FmtToken::Slash))
        && let Some(formatted) = try_format_fraction(abs_val, neg_sign, tokens)
    {
        return formatted;
    }

    // Find the last numeric token (including any trailing scaling commas right after digits).
    let mut last_idx = tokens
        .iter()
        .rposition(|t| matches!(t, FmtToken::Digit(_) | FmtToken::Dot))
        .unwrap_or(first_idx);
    while matches!(tokens.get(last_idx + 1), Some(FmtToken::Comma)) {
        last_idx += 1;
    }

    let percent_count = tokens
        .iter()
        .filter(|t| matches!(t, FmtToken::Percent))
        .count();
    let mut scaled = abs_val * 100.0_f64.powi(percent_count as i32);

    let core = &tokens[first_idx..=last_idx];
    let body = if let Some(sci_pos) = core.iter().position(|t| matches!(t, FmtToken::Sci { .. })) {
        let FmtToken::Sci { upper, plus_sign } = core[sci_pos] else {
            unreachable!();
        };
        format_scientific_core(
            scaled,
            &core[..sci_pos],
            &core[sci_pos + 1..],
            upper,
            plus_sign,
        )
    } else {
        let spec = analyze_decimal_core(core);
        if spec.trailing_commas > 0 {
            scaled /= 1000.0_f64.powi(spec.trailing_commas as i32);
        }
        if core.iter().any(|t| matches!(t, FmtToken::Literal(_))) {
            format_masked_decimal_value(scaled, core, &spec)
        } else {
            format_decimal_value(scaled, &spec)
        }
    };

    let mut out = String::new();
    if neg_sign {
        out.push('-');
    }
    for tok in &tokens[..first_idx] {
        match tok {
            FmtToken::Literal(s) => out.push_str(s),
            FmtToken::Percent => out.push('%'),
            FmtToken::Comma => out.push(','),
            FmtToken::Slash => out.push('/'),
            _ => {}
        }
    }
    out.push_str(&body);
    for tok in &tokens[last_idx + 1..] {
        match tok {
            FmtToken::Literal(s) => out.push_str(s),
            FmtToken::Percent => out.push('%'),
            FmtToken::Comma => out.push(','),
            FmtToken::Slash => out.push('/'),
            _ => {}
        }
    }
    out
}

struct DecimalSpec {
    min_int_zeros: usize,
    int_slots: usize,
    min_frac_zeros: usize,
    max_frac_digits: usize,
    has_dot: bool,
    use_thousands: bool,
    trailing_commas: usize,
}

fn analyze_decimal_core(core: &[FmtToken]) -> DecimalSpec {
    let dot_pos = core.iter().position(|t| matches!(t, FmtToken::Dot));
    let (int_part, frac_part) = match dot_pos {
        Some(p) => (&core[..p], &core[p + 1..]),
        None => (core, &[][..]),
    };

    // Count trailing scaling commas at the end of `int_part` AND at the end of `frac_part`.
    let count_trailing_commas = |slice: &[FmtToken]| -> (usize, usize) {
        let last_digit = slice.iter().rposition(|t| matches!(t, FmtToken::Digit(_)));
        let Some(ld) = last_digit else {
            return (0, 0);
        };
        let trailing = slice[ld + 1..]
            .iter()
            .filter(|t| matches!(t, FmtToken::Comma))
            .count();
        let internal = slice[..=ld]
            .iter()
            .enumerate()
            .filter(|(idx, t)| {
                matches!(t, FmtToken::Comma)
                    && slice[..*idx]
                        .iter()
                        .any(|p| matches!(p, FmtToken::Digit(_)))
            })
            .count();
        (internal, trailing)
    };

    let (int_internal_commas, int_trailing_commas) = count_trailing_commas(int_part);
    let (_, frac_trailing_commas) = count_trailing_commas(frac_part);

    let min_int_zeros = int_part
        .iter()
        .filter(|t| matches!(t, FmtToken::Digit('0')))
        .count();
    let int_slots = int_part
        .iter()
        .filter(|t| matches!(t, FmtToken::Digit(_)))
        .count();

    let min_frac_zeros = frac_part
        .iter()
        .filter(|t| matches!(t, FmtToken::Digit('0')))
        .count()
        .min(12);
    let max_frac_digits = frac_part
        .iter()
        .filter(|t| matches!(t, FmtToken::Digit(_)))
        .count()
        .min(12);

    DecimalSpec {
        min_int_zeros,
        int_slots,
        min_frac_zeros,
        max_frac_digits,
        has_dot: dot_pos.is_some(),
        use_thousands: int_internal_commas > 0,
        trailing_commas: int_trailing_commas + frac_trailing_commas,
    }
}

fn format_decimal_value(val: f64, spec: &DecimalSpec) -> String {
    // Round half away from zero at `max_frac_digits` (matching Excel's rounding behavior).
    let factor = 10_f64.powi(spec.max_frac_digits as i32);
    let rounded = ((val * factor) + 0.5 + 1e-12).floor() / factor;
    let raw = format!("{rounded:.prec$}", prec = spec.max_frac_digits);
    let (raw_int, raw_frac) = match raw.split_once('.') {
        Some((i, f)) => (i, f),
        None => (raw.as_str(), ""),
    };

    let mut int_str = if raw_int == "0" && spec.min_int_zeros == 0 {
        String::new()
    } else if raw_int.len() < spec.min_int_zeros {
        format!("{raw_int:0>width$}", width = spec.min_int_zeros)
    } else {
        raw_int.to_owned()
    };

    if spec.use_thousands && int_str.len() > 3 {
        int_str = insert_thousands_commas(&int_str);
    }

    let mut frac_str = raw_frac.to_owned();
    while frac_str.len() > spec.min_frac_zeros && frac_str.ends_with('0') {
        frac_str.pop();
    }

    if !frac_str.is_empty() {
        format!("{int_str}.{frac_str}")
    } else if spec.has_dot && spec.max_frac_digits == 0 {
        format!("{int_str}.")
    } else if int_str.is_empty() {
        "0".to_owned()
    } else {
        int_str
    }
}

/// Formats a decimal value when literal characters appear inside the digit mask
/// (for example `000-00-0000` -> `123-45-6789` or `(000) 000-0000` -> `(555) 123-4567`).
fn format_masked_decimal_value(val: f64, core: &[FmtToken], spec: &DecimalSpec) -> String {
    let factor = 10_f64.powi(spec.max_frac_digits as i32);
    let rounded = ((val * factor) + 0.5 + 1e-12).floor() / factor;
    let raw = format!("{rounded:.prec$}", prec = spec.max_frac_digits);
    let (raw_int, raw_frac) = match raw.split_once('.') {
        Some((i, f)) => (i, f),
        None => (raw.as_str(), ""),
    };

    let int_str = if raw_int == "0" && spec.min_int_zeros == 0 {
        String::new()
    } else if raw_int.len() < spec.min_int_zeros {
        format!("{raw_int:0>width$}", width = spec.min_int_zeros)
    } else {
        raw_int.to_owned()
    };

    let mut frac_str = raw_frac.to_owned();
    while frac_str.len() > spec.min_frac_zeros && frac_str.ends_with('0') {
        frac_str.pop();
    }

    let dot_pos = core.iter().position(|t| matches!(t, FmtToken::Dot));
    let (int_tokens, frac_tokens) = match dot_pos {
        Some(p) => (&core[..p], &core[p + 1..]),
        None => (core, &[][..]),
    };

    let int_chars: Vec<char> = int_str.chars().collect();
    let int_slots = int_tokens
        .iter()
        .filter(|t| matches!(t, FmtToken::Digit(_)))
        .count();
    let overflow = int_chars.len().saturating_sub(int_slots);
    let pad = int_slots.saturating_sub(int_chars.len());

    let mut out = String::new();
    let mut slot_idx = 0_usize;
    for tok in int_tokens {
        match tok {
            FmtToken::Digit(kind) => {
                if slot_idx == 0 && overflow > 0 {
                    for &c in &int_chars[..overflow] {
                        out.push(c);
                    }
                }
                if slot_idx >= pad {
                    let ch_idx = overflow + (slot_idx - pad);
                    if let Some(&c) = int_chars.get(ch_idx) {
                        out.push(c);
                    }
                } else if *kind == '?' {
                    out.push(' ');
                }
                slot_idx += 1;
            }
            FmtToken::Literal(s) => out.push_str(s),
            _ => {}
        }
    }

    if !frac_str.is_empty() || (spec.has_dot && spec.max_frac_digits == 0) {
        out.push('.');
        let frac_chars: Vec<char> = frac_str.chars().collect();
        let mut f_idx = 0_usize;
        for tok in frac_tokens {
            match tok {
                FmtToken::Digit(kind) => {
                    if let Some(&c) = frac_chars.get(f_idx) {
                        out.push(c);
                    } else if *kind == '?' {
                        out.push(' ');
                    }
                    f_idx += 1;
                }
                FmtToken::Literal(s) => out.push_str(s),
                _ => {}
            }
        }
    }

    out
}

fn format_scientific_core(
    val: f64,
    mantissa_tokens: &[FmtToken],
    exp_tokens: &[FmtToken],
    upper: bool,
    plus_sign: bool,
) -> String {
    let mut m_spec = analyze_decimal_core(mantissa_tokens);
    let exp_zeros = exp_tokens
        .iter()
        .filter(|t| matches!(t, FmtToken::Digit('0')))
        .count()
        .max(1);

    let (mantissa, exp) = if val == 0.0 {
        (0.0, 0_i32)
    } else {
        let base_exp = val.log10().floor() as i32;
        let group = m_spec.int_slots.max(1) as i32;
        let adj_exp = if group > 1 {
            base_exp.div_euclid(group) * group
        } else {
            base_exp
        };
        let mut m = val / 10_f64.powi(adj_exp);
        let factor = 10_f64.powi(m_spec.max_frac_digits as i32);
        let rounded_m = ((m * factor) + 0.5 + 1e-12).floor() / factor;
        let limit = 10_f64.powi(group);
        if rounded_m >= limit {
            m /= limit;
            (m, adj_exp + group)
        } else {
            (m, adj_exp)
        }
    };

    m_spec.min_int_zeros = m_spec.min_int_zeros.max(1);
    m_spec.use_thousands = false;
    let m_str = format_decimal_value(mantissa, &m_spec);
    let e_ch = if upper { 'E' } else { 'e' };
    let sign = if exp < 0 {
        "-"
    } else if plus_sign {
        "+"
    } else {
        ""
    };
    let abs_exp = exp.unsigned_abs();
    format!("{m_str}{e_ch}{sign}{abs_exp:0width$}", width = exp_zeros)
}

fn try_format_fraction(abs_val: f64, neg_sign: bool, tokens: &[FmtToken]) -> Option<String> {
    let slash_idx = tokens.iter().position(|t| matches!(t, FmtToken::Slash))?;
    let before = &tokens[..slash_idx];
    let after = &tokens[slash_idx + 1..];

    // Denominator can be a fixed integer literal (`# ?/8`) or digit placeholders (`# ?/?`, `# ??/??`).
    let mut fixed_den_digits = String::new();
    let mut den_slots = 0_usize;
    let mut suffix_start = after.len();
    for (idx, tok) in after.iter().enumerate() {
        match tok {
            FmtToken::Digit(c) => {
                if !fixed_den_digits.is_empty() && c.is_ascii_digit() {
                    fixed_den_digits.push(*c);
                } else {
                    den_slots += 1;
                }
            }
            FmtToken::Literal(s) if den_slots == 0 && s.chars().all(|c| c.is_ascii_digit()) => {
                fixed_den_digits.push_str(s);
            }
            _ if den_slots > 0 || !fixed_den_digits.is_empty() => {
                suffix_start = idx;
                break;
            }
            _ => return None,
        }
    }

    // Numerator placeholders end right before `/`; an integer part exists if a space literal
    // separates an earlier placeholder group from the numerator placeholder group.
    let last_space_before_num = before
        .iter()
        .rposition(|t| matches!(t, FmtToken::Literal(s) if s.contains(' ')));
    let (prefix_and_int, has_whole) = if let Some(sp_idx) = last_space_before_num {
        let has_int_digits = before[..sp_idx]
            .iter()
            .any(|t| matches!(t, FmtToken::Digit(_)));
        let has_num_digits = before[sp_idx + 1..]
            .iter()
            .any(|t| matches!(t, FmtToken::Digit(_)));
        if !has_num_digits {
            return None;
        }
        (&before[..sp_idx], has_int_digits)
    } else if !before.iter().any(|t| matches!(t, FmtToken::Digit(_))) {
        return None;
    } else {
        (&[][..], false)
    };

    let prefix_end = prefix_and_int
        .iter()
        .position(|t| matches!(t, FmtToken::Digit(_)))
        .unwrap_or(prefix_and_int.len());
    let prefix_tokens = if has_whole {
        &prefix_and_int[..prefix_end]
    } else {
        let first_d = before
            .iter()
            .position(|t| matches!(t, FmtToken::Digit(_)))?;
        &before[..first_d]
    };
    let suffix_tokens = &after[suffix_start..];

    let (mut whole, rem) = if has_whole {
        (abs_val.floor() as u64, abs_val - abs_val.floor())
    } else {
        (0_u64, abs_val)
    };

    let (num, den) = if !fixed_den_digits.is_empty() {
        let d = fixed_den_digits.parse::<u64>().ok().filter(|&d| d > 0)?;
        let mut n = (rem * d as f64).round() as u64;
        if has_whole && n == d {
            whole += 1;
            n = 0;
        }
        (n, d)
    } else if den_slots > 0 {
        let max_den = 10_u64.pow(den_slots.min(4) as u32) - 1;
        let (mut n, d) = best_rational(rem, max_den.max(2));
        if has_whole && n == d {
            whole += 1;
            n = 0;
        }
        (n, d)
    } else {
        return None;
    };

    let mut out = String::new();
    if neg_sign {
        out.push('-');
    }
    for tok in prefix_tokens {
        if let FmtToken::Literal(s) = tok {
            out.push_str(s);
        }
    }
    if has_whole {
        if num == 0 {
            let _ = write!(out, "{whole}");
        } else if whole > 0 {
            let _ = write!(out, "{whole} {num}/{den}");
        } else {
            let _ = write!(out, "{num}/{den}");
        }
    } else {
        let _ = write!(out, "{num}/{den}");
    }
    for tok in suffix_tokens {
        if let FmtToken::Literal(s) = tok {
            out.push_str(s);
        }
    }
    Some(out)
}

fn best_rational(x: f64, max_den: u64) -> (u64, u64) {
    if x <= 0.0 {
        return (0, 1);
    }
    let (mut p0, mut q0) = (0_u64, 1_u64);
    let (mut p1, mut q1) = (1_u64, 0_u64);
    let mut rem = x;
    for _ in 0..16 {
        let a = rem.floor() as u64;
        let q2 = q0.saturating_add(a.saturating_mul(q1));
        if q2 > max_den {
            let k = (max_den.saturating_sub(q0)) / q1.max(1);
            let cand_p = p0 + k * p1;
            let cand_q = q0 + k * q1;
            if cand_q > 0
                && (x - cand_p as f64 / cand_q as f64).abs()
                    < (x - p1 as f64 / q1.max(1) as f64).abs()
            {
                return (cand_p, cand_q);
            }
            break;
        }
        let p2 = p0.saturating_add(a.saturating_mul(p1));
        p0 = p1;
        q0 = q1;
        p1 = p2;
        q1 = q2;
        let diff = rem - a as f64;
        if diff.abs() < 1e-10 {
            break;
        }
        rem = 1.0 / diff;
    }
    (p1, q1.max(1))
}

fn insert_thousands_commas(int_part: &str) -> String {
    let mut out = String::with_capacity(int_part.len() + int_part.len() / 3);
    let len = int_part.len();
    for (idx, c) in int_part.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use rupdf_display::{Event, LinkTarget, PageOptions};
    use rupdf_font::FontLibrary;

    use super::super::super::package::testing::zip;
    use super::*;

    fn test_options() -> OpenOptions {
        OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        }
    }

    fn collect_page_text(doc: &dyn PagedDocument, page: usize) -> String {
        let list = doc
            .display_list(page, &PageOptions::default())
            .expect("page renders");
        let mut out = String::new();
        for event in list.events() {
            if let Event::FillText { text, .. } = event {
                for span in &text.spans {
                    out.push_str(span.text());
                }
                out.push(' ');
            }
        }
        out
    }

    #[test]
    fn cell_refs_and_complete_excel_formats_work() {
        assert_eq!(parse_cell_ref("A1"), Some((0, 0)));
        assert_eq!(parse_cell_ref("$AB$10"), Some((9, 27)));
        assert_eq!(parse_cell_ref("12"), None);

        // Standard, zero-padding, percentages, scientific, fractions.
        assert_eq!(format_excel_number(1234.5, "#,##0.00", false), "1,234.50");
        assert_eq!(format_excel_number(42.0, "00000", false), "00042");
        assert_eq!(format_excel_number(0.256, "0.0%", false), "25.6%");
        assert_eq!(format_excel_number(1234.5, "0.00E+00", false), "1.23E+03");
        assert_eq!(format_excel_number(3.5, "# ?/?", false), "3 1/2");
        assert_eq!(format_excel_number(0.25, "# ?/?", false), "1/4");
        assert_eq!(format_excel_number(0.3, "# ?/10", false), "3/10");
        assert_eq!(format_excel_number(0.25, "# 0/0", false), "1/4");

        // Trailing comma thousands / millions scaling + quoted & backslash-escaped literals.
        assert_eq!(format_excel_number(1_234_567.0, "#,##0,", false), "1,235");
        assert_eq!(
            format_excel_number(12_500_000.0, "#,##0.0,,\"M\"", false),
            "12.5M"
        );
        assert_eq!(
            format_excel_number(85.4, "\"USD \"#,##0.00\\ \"kg\"", false),
            "USD 85.40 kg"
        );
        assert_eq!(
            format_excel_number(-45.0, "#,##0;[Red](#,##0);\"-\"", false),
            "(45)"
        );
        assert_eq!(
            format_excel_number(0.0, "#,##0;[Red](#,##0);\"-\"", false),
            "-"
        );

        // Elapsed time `[h]:mm:ss`, `[m]:ss`, `[s]`.
        assert_eq!(format_excel_number(2.5, "[h]:mm:ss", false), "60:00:00");
        assert_eq!(format_excel_number(1.25, "[hh]:mm", false), "30:00");
        assert_eq!(format_excel_number(0.5, "[m]:ss", false), "720:00");
        assert_eq!(format_excel_number(0.01, "[s]", false), "864");

        // Month vs minute disambiguation, 12-hour AM/PM, 1900 leap bug & 1904 epoch.
        assert_eq!(
            format_excel_number(45_306.562_5, "yyyy-mm-dd h:mm AM/PM", false),
            "2024-01-15 1:30 PM"
        );
        assert_eq!(format_excel_number(60.0, "yyyy-mm-dd", false), "1900-02-29");
        assert_eq!(format_excel_number(1.0, "yyyy-mm-dd", true), "1904-01-02");
    }

    #[test]
    fn xlsx_opens_with_drawings_visible_merges_indexed_colors_rich_runs_and_sheet_links() {
        let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
        </Relationships>"#;
        let wb_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
            <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
            <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
            <Relationship Id="rIdSst" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
            <Relationship Id="rIdSty" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
        </Relationships>"#;
        let wb = br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
            <sheets>
              <sheet name="Summary" sheetId="1" r:id="rId1"/>
              <sheet name="HiddenArchive" sheetId="2" state="hidden" r:id="rId2"/>
              <sheet name="Details Q2" sheetId="3" r:id="rId3"/>
            </sheets>
        </workbook>"#;
        let sst = br#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <si>
              <r><rPr><b/><color indexed="10"/></rPr><t>H</t></r>
              <r><rPr><vertAlign val="subscript"/></rPr><t>2</t></r>
              <r><t>O Output</t></r>
            </si>
            <si><t>Jump to Details</t></si>
        </sst>"#;
        let styles =
            br#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <numFmts count="2">
              <numFmt numFmtId="164" formatCode="[h]:mm:ss"/>
              <numFmt numFmtId="165" formatCode="&quot;USD &quot;#,##0.0,&quot;K&quot;"/>
            </numFmts>
            <fonts count="2">
              <font><sz val="10"/><name val="Helvetica"/></font>
              <font><b/><color indexed="57"/></font>
            </fonts>
            <fills count="2">
              <fill><patternFill patternType="none"/></fill>
              <fill><patternFill patternType="solid"><fgColor indexed="43"/></patternFill></fill>
            </fills>
            <borders count="1"><border/></borders>
            <cellXfs count="3">
              <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
              <xf numFmtId="164" fontId="1" fillId="1" borderId="0"/>
              <xf numFmtId="165" fontId="0" fillId="0" borderId="0"/>
            </cellXfs>
        </styleSheet>"#;
        let sheet1_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rIdDr1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/>
        </Relationships>"#;
        let drawing1_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rIdImg1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/badge.svg"/>
        </Relationships>"#;
        let badge_svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24"><rect width="48" height="24" fill="#339966"/></svg>"##;
        let drawing1 = br#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
            <xdr:oneCellAnchor>
              <xdr:from><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
              <xdr:ext cx="609600" cy="304800"/>
              <xdr:pic>
                <xdr:nvPicPr><xdr:cNvPr id="2" name="Badge" descr="Status Badge"/><xdr:cNvPicPr/></xdr:nvPicPr>
                <xdr:blipFill><a:blip r:embed="rIdImg1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>
                <xdr:spPr/>
              </xdr:pic>
              <xdr:clientData/>
            </xdr:oneCellAnchor>
            <xdr:oneCellAnchor>
              <xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
              <xdr:ext cx="1270000" cy="254000"/>
              <xdr:sp>
                <xdr:nvSpPr><xdr:cNvPr id="3" name="Callout"/><xdr:cNvSpPr/></xdr:nvSpPr>
                <xdr:spPr/>
                <xdr:txBody><a:bodyPr/><a:p><a:r><a:t>Approved Stamp</a:t></a:r></a:p></xdr:txBody>
              </xdr:sp>
              <xdr:clientData/>
            </xdr:oneCellAnchor>
        </xdr:wsDr>"#;

        // Note: A1:A3 is merged, and row 2 is hidden! Visible merge span must be rowspan=2 (rows 1 & 3),
        // keeping B3 ("USD 45.0K") aligned in column B rather than shifted!
        let sheet1 =
            br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
            <cols><col min="1" max="3" width="18"/></cols>
            <sheetData>
              <row r="1">
                <c r="A1" t="s"><v>0</v></c>
                <c r="B1" s="1"><v>2.5</v></c>
              </row>
              <row r="2" hidden="1">
                <c r="B2" t="inlineStr"><is><t>HiddenRowText</t></is></c>
              </row>
              <row r="3">
                <c r="B3" s="2"><v>45000</v></c>
              </row>
              <row r="6">
                <c r="A6" t="s"><v>1</v></c>
              </row>
            </sheetData>
            <mergeCells count="1"><mergeCell ref="A1:A3"/></mergeCells>
            <hyperlinks><hyperlink ref="A6" location="'Details Q2'!B5"/></hyperlinks>
            <pageSetup paperSize="9" orientation="landscape"/>
            <drawing r:id="rIdDr1"/>
        </worksheet>"#;
        let sheet2 = br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>SecretSheet</t></is></c></row></sheetData>
        </worksheet>"#;
        let sheet3 = br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row r="5"><c r="B5" t="inlineStr"><is><t>Q2 Anchor Cell</t></is></c></row></sheetData>
        </worksheet>"#;

        let file = zip(&[
            ("_rels/.rels", rels),
            ("xl/_rels/workbook.xml.rels", wb_rels),
            ("xl/workbook.xml", wb),
            ("xl/sharedStrings.xml", sst),
            ("xl/styles.xml", styles),
            ("xl/worksheets/_rels/sheet1.xml.rels", sheet1_rels),
            ("xl/worksheets/sheet1.xml", sheet1),
            ("xl/worksheets/sheet2.xml", sheet2),
            ("xl/worksheets/sheet3.xml", sheet3),
            ("xl/drawings/_rels/drawing1.xml.rels", drawing1_rels),
            ("xl/drawings/drawing1.xml", drawing1),
            ("xl/media/badge.svg", badge_svg),
        ]);

        // Verify HTML details directly via `render_sheet` first (64-color palette `#339966` & `#ffff99`,
        // rich `<sub>2</sub>`, visible-only `rowspan="2"` instead of `3`, empty spacer row 4,
        // embedded `<img src="/xl/media/badge.svg"...>`, and landscape `@page`).
        let pkg = Package::open(Arc::clone(&file), &OpenOptions::default()).expect("pkg");
        let theme = Theme::default();
        let wb_styles = WorkbookStyles::read(&pkg, "xl/styles.xml", &theme);
        let sst_parsed = read_shared_strings(
            &pkg,
            "xl/sharedStrings.xml",
            &theme,
            &wb_styles.indexed_colors,
        );
        let s1_doc = pkg.xml("xl/worksheets/sheet1.xml").expect("sheet1");
        let s1_rels = pkg.relationships("xl/worksheets/sheet1.xml");
        let mut dir = HashMap::new();
        dir.insert("summary".to_owned(), 0_usize);
        dir.insert("details q2".to_owned(), 1_usize);
        let (s1_html, s1_css) = render_sheet(
            s1_doc.root().expect("root"),
            &SheetRenderCtx {
                package: &pkg,
                sheet_idx: 0,
                sheet_name: "Summary",
                rels: &s1_rels,
                theme: &theme,
                shared_strings: &sst_parsed,
                styles: &wb_styles,
                name_to_idx: &dir,
                target_cells: &HashSet::new(),
                print_defs: None,
                date_1904: false,
                include_hidden: false,
            },
        );
        assert!(
            s1_html.contains("rowspan=\"2\"") && !s1_html.contains("rowspan=\"3\""),
            "hidden row inside A1:A3 merge must reduce rowspan to 2: {s1_html}"
        );
        assert!(
            s1_html.contains("<sub>2</sub>"),
            "rich run subscript missing: {s1_html}"
        );
        assert!(
            s1_html.contains("#ff0000"),
            "indexed color 10 (#ff0000) missing: {s1_html}"
        );
        assert!(
            s1_html.contains("class=\"xf1") && s1_css.contains("#339966"),
            "indexed color 57 (#339966) missing: {s1_css}"
        );
        assert!(
            s1_css.contains("#ffff99"),
            "indexed color 43 (#ffff99) missing: {s1_css}"
        );
        assert!(
            s1_html.contains("/xl/media/badge.svg") && s1_html.contains("width:48pt;height:24pt;"),
            "embedded drawing image with EMU dimensions missing: {s1_html}"
        );
        assert!(
            s1_html.contains("#sheet-1-B5"),
            "internal workbook hyperlink anchor missing: {s1_html}"
        );
        assert!(
            s1_css.contains("842pt 595pt"),
            "landscape A4 pageSetup missing: {s1_css}"
        );

        // Verify end-to-end laid-out document pages, text, hidden sheet filtering, and cross-sheet link!
        let doc = open(Arc::clone(&file), &test_options()).expect("opens XLSX");
        assert_eq!(doc.format(), DocumentFormat::Xlsx);
        assert_eq!(doc.outline().len(), 2);
        assert_eq!(doc.outline()[0].title, "Summary");
        assert_eq!(doc.outline()[1].title, "Details Q2");

        // Landscape page 0 has width > height (842 x 595).
        let (pw, ph) = doc.page_size(0).expect("page 0 size");
        assert!(pw > ph, "expected landscape page size, got {pw}x{ph}");

        let p0 = collect_page_text(doc.as_ref(), 0);
        assert!(p0.contains("60:00:00"), "elapsed time missing: {p0}");
        assert!(p0.contains("USD 45.0K"), "scaled currency missing: {p0}");
        assert!(
            p0.contains("Approved Stamp"),
            "drawing shape text missing: {p0}"
        );
        assert!(!p0.contains("HiddenRowText"), "hidden row leaked: {p0}");

        // Cross-sheet hyperlink on page 0 points to page 1 (`Details Q2` `#sheet-1-B5`).
        let links = doc.links(0).expect("page 0 links");
        assert!(
            links
                .iter()
                .any(|l| matches!(l.target, LinkTarget::Internal(dest) if dest.page == 1)),
            "expected internal workbook link to page 1, got: {links:?}"
        );
        assert_eq!(
            doc.named_destination("sheet-1-B5").map(|d| d.page),
            Some(1),
            "sheet-1-B5 anchor should resolve to page 1"
        );

        // Enabling `include_hidden` brings back `HiddenArchive` and `HiddenRowText`.
        let mut inc_opts = test_options();
        inc_opts.office.include_hidden = true;
        let all_doc = open(file, &inc_opts).expect("opens with hidden sheets/rows");
        assert_eq!(all_doc.outline().len(), 3);
        let all_p0 = collect_page_text(all_doc.as_ref(), 0);
        assert!(all_p0.contains("HiddenRowText"), "got: {all_p0}");
    }

    #[test]
    fn excel_number_formats_preserve_minus_general_literals_masks_and_empty_sections() {
        // Conditional default section preserves minus sign on negative values.
        assert_eq!(
            format_excel_number(-5.0, "[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", false),
            "-5"
        );
        assert_eq!(format_excel_number(-5.0, "[<0]-0;0", false), "-5");
        assert_eq!(format_excel_number(-5.0, "[<0](0);0", false), "(5)");
        assert_eq!(
            format_excel_number(2_500.0, "[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", false),
            "2.5K"
        );

        // General with quoted literal prefix/suffix.
        assert_eq!(
            format_excel_number(42.5, "General\" kg\"", false),
            "42.5 kg"
        );
        assert_eq!(
            format_excel_number(-12.0, "\"Delta: \"General\" u\"", false),
            "Delta: -12 u"
        );

        // Literals inside digit masks (SSN, phone numbers).
        assert_eq!(
            format_excel_number(123_456_789.0, "000-00-0000", false),
            "123-45-6789"
        );
        assert_eq!(
            format_excel_number(5_551_234_567.0, "(000) 000-0000", false),
            "(555) 123-4567"
        );

        // Empty sections suppress display (`0;-0;;@` hides zero, `;;;` hides everything).
        assert_eq!(format_excel_number(0.0, "0;-0;;@", false), "");
        assert_eq!(format_excel_number(7.0, "0;-0;;@", false), "7");
        assert_eq!(format_excel_number(-7.0, "0;-0;;@", false), "-7");
        assert_eq!(format_excel_number(99.0, ";;;", false), "");
        assert_eq!(format_excel_number(-99.0, ";;;", false), "");
        assert_eq!(format_excel_number(0.0, ";;;", false), "");
    }

    #[test]
    fn xlsx_caps_oversized_merged_cell_ranges_and_warns_on_row_col_truncation() {
        let sheet_xml =
            br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData>
              <row r="1">
                <c r="A1" t="inlineStr"><is><t>Origin</t></is></c>
                <c r="AMK1" t="inlineStr"><is><t>PastMaxCols</t></is></c>
              </row>
              <row r="50005">
                <c r="A50005" t="inlineStr"><is><t>PastMaxRows</t></is></c>
              </row>
            </sheetData>
            <mergeCells count="1"><mergeCell ref="A1:XFD50000"/></mergeCells>
        </worksheet>"#;
        let file = zip(&[("xl/worksheets/sheet1.xml", sheet_xml)]);
        let pkg = Package::open(file, &OpenOptions::default()).expect("pkg");
        let theme = Theme::default();
        let wb_styles = WorkbookStyles::read(&pkg, "xl/styles.xml", &theme);
        let s_doc = pkg.xml("xl/worksheets/sheet1.xml").expect("sheet1");
        let rels = HashMap::new();
        let dir = HashMap::new();
        let targets = HashSet::new();
        let (html, _) = render_sheet(
            s_doc.root().expect("root"),
            &SheetRenderCtx {
                package: &pkg,
                sheet_idx: 0,
                sheet_name: "Huge",
                rels: &rels,
                theme: &theme,
                shared_strings: &[],
                styles: &wb_styles,
                name_to_idx: &dir,
                target_cells: &targets,
                print_defs: None,
                date_1904: false,
                include_hidden: false,
            },
        );
        assert!(html.contains("Origin"), "origin cell preserved: {html}");
        assert!(!html.contains("PastMaxRows"));
        assert!(!html.contains("PastMaxCols"));
        let warnings = pkg.diagnostics.take();
        assert!(
            warnings.iter().any(|w| w.contains("merged-cell")),
            "expected merge cap warning, got {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("truncated 1 row")),
            "expected row truncation warning, got {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("truncated column")),
            "expected column truncation warning, got {warnings:?}"
        );
    }

    #[test]
    fn xlsx_wide_15_column_sheet_paginates_all_columns_with_print_titles() {
        use rupdf_core::CancelToken;

        let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
        </Relationships>"#;
        let wb_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
        </Relationships>"#;
        let wb = br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
            <sheets><sheet name="Wide15" sheetId="1" r:id="rId1"/></sheets>
            <definedNames>
              <definedName name="_xlnm.Print_Titles" localSheetId="0">Wide15!$A:$A,Wide15!$1:$1</definedName>
            </definedNames>
        </workbook>"#;

        let mut row1 = String::new();
        let mut row2 = String::new();
        for c in 0..15 {
            let col_lbl = alpha_label(c + 1, true);
            let _ = write!(
                row1,
                "<c r=\"{col_lbl}1\" t=\"inlineStr\"><is><t>ColHdr{:02}</t></is></c>",
                c + 1
            );
            let _ = write!(
                row2,
                "<c r=\"{col_lbl}2\" t=\"inlineStr\"><is><t>ValCell{:02}</t></is></c>",
                c + 1
            );
        }
        let sheet1 = format!(
            "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
             <cols><col min=\"1\" max=\"15\" width=\"22\"/></cols>\
             <sheetData><row r=\"1\">{row1}</row><row r=\"2\">{row2}</row></sheetData>\
             </worksheet>"
        );
        let file = zip(&[
            ("_rels/.rels", rels),
            ("xl/_rels/workbook.xml.rels", wb_rels),
            ("xl/workbook.xml", wb),
            ("xl/worksheets/sheet1.xml", sheet1.as_bytes()),
        ]);

        let doc = open(file, &test_options()).expect("opens wide XLSX");
        let page_count = doc.page_count(&CancelToken::new()).expect("page count");
        assert!(
            page_count >= 2,
            "15 wide columns should split into >= 2 landscape band pages, got {page_count}"
        );

        let mut all_text = String::new();
        for p in 0..page_count {
            let (pw, ph) = doc.page_size(p).expect("page size");
            assert!(pw > ph, "wide sheet page {p} must be landscape: {pw}x{ph}");
            let list = doc
                .display_list(p, &PageOptions::default())
                .expect("page display list");
            let mut page_text = String::new();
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
                        page_text.push_str(span.text());
                    }
                    page_text.push(' ');
                }
            }
            // Repeated row-header column A (`ColHdr01` / `ValCell01`) must appear on every band page!
            assert!(
                page_text.contains("ColHdr01") && page_text.contains("ValCell01"),
                "page {p} missing repeated Print_Titles column A: {page_text}"
            );
            all_text.push_str(&page_text);
        }
        for c in 1..=15 {
            let hdr = format!("ColHdr{c:02}");
            let val = format!("ValCell{c:02}");
            assert!(all_text.contains(&hdr), "missing {hdr} in: {all_text}");
            assert!(all_text.contains(&val), "missing {val} in: {all_text}");
        }
    }
}
