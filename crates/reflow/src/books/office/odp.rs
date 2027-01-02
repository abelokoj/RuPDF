//! `OpenDocument` Presentation (`ODP`, OASIS ODF 1.2 / 1.3).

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
    OdfPageLayout, OdfStyles, StylePart, TextPos, apply_odf_draw_transform, odf_shape_style_names,
    render_odf_vector_svg,
};
use super::{
    MAX_COLS, MAX_DEPTH, MAX_ROWS, MAX_SHAPES, MAX_SLIDES, NotesPlacement, attr_local,
    check_manifest_encryption, odf_alt_attribute, odf_metadata,
};
use crate::html::{Book, Chapter, HtmlSource, PageSizing, TocEntry};
use crate::{OpenOptions, ReflowError};

/// Most whitespace characters expanded by a single `<text:s text:c="..."/>`.
const MAX_SPACES: usize = 256;

/// Base style sheet for `ODP` slide chapters.
const SLIDE_CSS: &str = "html, body { margin: 0; padding: 0; font-family: sans-serif; font-size: 16pt; }
div.slide { position: relative; overflow: hidden; box-sizing: border-box; background-color: #ffffff; }
div.shape { position: absolute; box-sizing: border-box; overflow: visible; padding: 3pt 5pt; }
div.shape p { margin: 0 0 4pt 0; }
table.odp-table { border-collapse: collapse; width: 100%; height: 100%; table-layout: fixed; }
table.odp-table td { border: 0.75pt solid #888; padding: 3pt 5pt; vertical-align: middle; font-size: 12pt; }
div.notes { padding: 24pt; font-size: 11pt; line-height: 1.4; }
div.notes h3 { margin: 10pt 0 4pt 0; font-size: 13pt; }";

/// Settings specific to opening an `ODP` presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct OdpOptions {
    /// Where speaker notes are placed.
    pub notes: NotesPlacement,
}

/// Opens an `OpenDocument` presentation (`.odp`) using `options.office` settings.
///
/// # Errors
///
/// Returns [`ReflowError::Encrypted`] if `META-INF/manifest.xml` marks the package as encrypted,
/// or [`ReflowError::Corrupt`] if `content.xml` or its `office:presentation` body is missing.
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let odp_options = OdpOptions {
        notes: options.office.notes,
    };
    open_with(data, &odp_options, options)
}

/// Opens an `OpenDocument` presentation (`.odp`) with explicit [`OdpOptions`].
///
/// # Errors
///
/// Returns [`ReflowError::Encrypted`] if `META-INF/manifest.xml` marks the package as encrypted,
/// or [`ReflowError::Corrupt`] if `content.xml` or its `office:presentation` body is missing.
pub fn open_with(
    data: Arc<[u8]>,
    odp_options: &OdpOptions,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let package = Package::open(data, options)?;
    check_manifest_encryption(&package)?;

    let content_doc = package
        .xml("content.xml")
        .ok_or(ReflowError::Corrupt("missing content.xml"))?;
    let content_root = content_doc
        .root()
        .ok_or(ReflowError::Corrupt("empty content.xml"))?;
    let styles_doc = package.xml("styles.xml");

    let styles_root = styles_doc.as_ref().and_then(|d| d.root());
    let mut styles = OdfStyles::default();
    if let Some(sroot) = styles_root {
        styles.load_root(sroot);
    }
    styles.load_root(content_root);

    // Map master page names -> (page layout, drawing-page properties, master node).
    let mut masters: HashMap<String, MasterPage<'_>> = HashMap::new();
    if let Some(ms) = styles_root.and_then(|r| r.child("master-styles")) {
        for mp in ms.elements().filter(|n| n.matches("master-page")) {
            let Some(name) = attr_local(mp, "name") else {
                continue;
            };
            let layout = attr_local(mp, "page-layout-name")
                .and_then(|ln| styles.page_layouts.get(ln))
                .cloned();
            let dp = attr_local(mp, "style-name")
                .map(|sn| drawing_page_props(styles_root, sn))
                .unwrap_or_default();
            masters.insert(
                name.to_owned(),
                MasterPage {
                    layout,
                    dp,
                    node: mp,
                },
            );
        }
    }

    let default_layout = styles
        .page_layouts
        .values()
        .next()
        .cloned()
        .unwrap_or(OdfPageLayout {
            width: 793.7,
            height: 595.3,
            margin_top: 0.0,
            margin_right: 0.0,
            margin_bottom: 0.0,
            margin_left: 0.0,
        });

    let pres = content_root
        .child("body")
        .and_then(|b| b.child("presentation"))
        .ok_or(ReflowError::Corrupt(
            "missing office:presentation in content.xml",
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
    let doc_date = metadata
        .iter()
        .find(|(k, _)| *k == MetadataKey::ModificationDate)
        .or_else(|| {
            metadata
                .iter()
                .find(|(k, _)| *k == MetadataKey::CreationDate)
        })
        .map(|(_, v)| v.split('T').next().unwrap_or(v).trim().to_owned())
        .filter(|s| !s.is_empty());

    let decls = read_odp_decls(pres, styles_root, doc_date.as_deref());

    let visible_pages: Vec<Node<'_>> = pres
        .elements()
        .filter(|n| n.matches("page"))
        .take(MAX_SLIDES)
        .filter(|page| {
            options.office.include_hidden || attr_local(*page, "visibility") != Some("hidden")
        })
        .collect();
    let total_slides = visible_pages.len();

    let mut chapters = Vec::new();
    let mut toc = Vec::new();
    let mut collected_notes: Vec<(usize, String, String)> = Vec::new();

    for (idx, page) in visible_pages.into_iter().enumerate() {
        let slide_num = idx + 1;
        let master = attr_local(page, "master-page-name").and_then(|n| masters.get(n));
        let layout = master
            .and_then(|m| m.layout.as_ref())
            .unwrap_or(&default_layout);
        let (slide_w, slide_h) = (
            layout.width.clamp(72.0, 14_400.0),
            layout.height.clamp(72.0, 14_400.0),
        );

        let page_dp = attr_local(page, "style-name")
            .map(|sn| drawing_page_props(Some(content_root), sn))
            .unwrap_or_default();
        let master_dp = master.map(|m| &m.dp);

        let page_bg = page_dp
            .bg
            .clone()
            .or_else(|| master_dp.and_then(|d| d.bg.clone()));

        let header_text = resolve_decl_ref(
            attr_local(page, "use-header-name"),
            &decls.headers,
            decls.default_header.as_deref(),
        );
        let footer_text = resolve_decl_ref(
            attr_local(page, "use-footer-name"),
            &decls.footers,
            decls.default_footer.as_deref(),
        );
        let date_time_text = resolve_decl_ref(
            attr_local(page, "use-date-time-name"),
            &decls.date_times,
            decls.default_date_time.as_deref(),
        );

        let display_header = page_dp
            .display_header
            .or_else(|| master_dp.and_then(|d| d.display_header))
            .unwrap_or(header_text.is_some());
        let display_footer = page_dp
            .display_footer
            .or_else(|| master_dp.and_then(|d| d.display_footer))
            .unwrap_or(footer_text.is_some());
        let display_date_time = page_dp
            .display_date_time
            .or_else(|| master_dp.and_then(|d| d.display_date_time))
            .unwrap_or(date_time_text.is_some());
        let explicit_page_num_flag = page_dp
            .display_page_number
            .or_else(|| master_dp.and_then(|d| d.display_page_number));
        let display_page_number = explicit_page_num_flag.unwrap_or(true);

        let mut slide_css = Css::default();
        slide_css.set("width", Pt(slide_w));
        slide_css.set("height", Pt(slide_h));
        if let Some(bg) = page_bg {
            slide_css.set("background-color", bg);
        }

        let slide_ctx = OdpSlideCtx {
            package: &package,
            styles: &styles,
            slide_num,
            total_slides,
            header_text,
            footer_text,
            date_time_text,
            display_header,
            display_footer,
            display_date_time,
            display_page_number,
        };
        let mut emitted_hf = OdpEmittedHf::default();

        let mut inner = String::new();
        let mut shapes_left = MAX_SHAPES;
        if let Some(mp) = master {
            render_page_children(
                mp.node,
                &slide_ctx,
                true,
                &mut emitted_hf,
                &mut inner,
                0,
                &mut shapes_left,
            );
        }
        render_page_children(
            page,
            &slide_ctx,
            false,
            &mut emitted_hf,
            &mut inner,
            0,
            &mut shapes_left,
        );

        // Emit any active slide header/footer/date/page-number declaration that no master or
        // slide placeholder frame rendered yet.
        emit_fallback_hf_bars(
            &slide_ctx,
            explicit_page_num_flag == Some(true),
            &emitted_hf,
            slide_w,
            slide_h,
            &mut inner,
        );

        let label = extract_slide_title(page)
            .or_else(|| {
                attr_local(page, "name")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| format!("Slide {slide_num}"));
        let chapter_path = format!("slides/slide{slide_num}.xhtml");
        let body = format!(
            "<div class=\"slide\"{}>{inner}</div>",
            slide_css.attribute()
        );
        let mut source = HtmlSource::xhtml(
            markup::document(
                if doc_title.is_empty() {
                    &label
                } else {
                    doc_title
                },
                language,
                "",
                &body,
            ),
            chapter_path.clone(),
        );
        source.css.push(SLIDE_CSS.to_owned());
        source.page = PageSizing::Fixed {
            width: slide_w,
            height: slide_h,
        };
        chapters.push(Chapter::new(source));
        toc.push(TocEntry::new(label.clone(), format!("/{chapter_path}")));

        if odp_options.notes != NotesPlacement::Omit
            && let Some(notes_node) = page.child("notes")
            && let Some(notes_text) = extract_notes_text(notes_node)
        {
            match odp_options.notes {
                NotesPlacement::AfterEachSlide => {
                    let mut nh = String::from("<div class=\"notes\"><h3>");
                    push_text(&mut nh, &format!("Notes - {label}"));
                    nh.push_str("</h3>");
                    for line in notes_text.lines() {
                        nh.push_str("<p>");
                        push_text(&mut nh, line);
                        nh.push_str("</p>");
                    }
                    nh.push_str("</div>");
                    let mut nsrc = HtmlSource::xhtml(
                        markup::document(&label, language, "", &nh),
                        format!("slides/notes{slide_num}.xhtml"),
                    );
                    nsrc.css.push(SLIDE_CSS.to_owned());
                    nsrc.page = PageSizing::Document;
                    chapters.push(Chapter::new(nsrc));
                }
                NotesPlacement::AfterPresentation => {
                    collected_notes.push((slide_num, label, notes_text));
                }
                NotesPlacement::Omit => {}
            }
        }
    }

    if chapters.is_empty() {
        return Err(ReflowError::Corrupt(
            "the presentation has no readable slides",
        ));
    }

    if !collected_notes.is_empty() {
        let mut nh = String::from("<div class=\"notes\"><h2>Slide Notes</h2>");
        for (num, label, text) in collected_notes {
            nh.push_str("<h3>");
            push_text(&mut nh, &format!("Slide {num}: {label}"));
            nh.push_str("</h3>");
            for line in text.lines() {
                nh.push_str("<p>");
                push_text(&mut nh, line);
                nh.push_str("</p>");
            }
        }
        nh.push_str("</div>");
        let mut nsrc = HtmlSource::xhtml(
            markup::document("Slide Notes", language, "", &nh),
            "slides/notes.xhtml",
        );
        nsrc.css.push(SLIDE_CSS.to_owned());
        nsrc.page = PageSizing::Document;
        chapters.push(Chapter::new(nsrc));
        toc.push(TocEntry::new("Slide Notes", "/slides/notes.xhtml"));
    }

    let mut builder = Book::builder(DocumentFormat::Odp)
        .chapters(chapters)
        .resources(Arc::clone(&package.archive))
        .toc(toc);
    for (key, value) in metadata {
        builder = builder.metadata(key, value);
    }
    Ok(Arc::new(builder.build(options)))
}

#[derive(Debug, Default)]
struct DrawingPageProps {
    bg: Option<String>,
    display_header: Option<bool>,
    display_footer: Option<bool>,
    display_date_time: Option<bool>,
    display_page_number: Option<bool>,
}

struct MasterPage<'doc> {
    layout: Option<OdfPageLayout>,
    dp: DrawingPageProps,
    node: Node<'doc>,
}

#[derive(Debug, Default)]
struct OdpDecls {
    headers: HashMap<String, String>,
    footers: HashMap<String, String>,
    date_times: HashMap<String, String>,
    default_header: Option<String>,
    default_footer: Option<String>,
    default_date_time: Option<String>,
}

struct OdpSlideCtx<'a> {
    package: &'a Package,
    styles: &'a OdfStyles,
    slide_num: usize,
    total_slides: usize,
    header_text: Option<&'a str>,
    footer_text: Option<&'a str>,
    date_time_text: Option<&'a str>,
    display_header: bool,
    display_footer: bool,
    display_date_time: bool,
    display_page_number: bool,
}

#[derive(Debug, Default)]
struct OdpEmittedHf {
    header: bool,
    footer: bool,
    date_time: bool,
    page_number: bool,
}

fn read_odp_decls(
    pres: Node<'_>,
    styles_root: Option<Node<'_>>,
    doc_date: Option<&str>,
) -> OdpDecls {
    let mut out = OdpDecls::default();
    let mut collect_from = |container: Node<'_>| {
        for child in container.elements() {
            match child.local_name() {
                "header-decl" => {
                    let text = squeeze(&text_without_annotations(child));
                    if !text.is_empty() {
                        if out.default_header.is_none() {
                            out.default_header = Some(text.clone());
                        }
                        if let Some(name) = attr_local(child, "name") {
                            out.headers.insert(name.to_owned(), text);
                        }
                    }
                }
                "footer-decl" => {
                    let text = squeeze(&text_without_annotations(child));
                    if !text.is_empty() {
                        if out.default_footer.is_none() {
                            out.default_footer = Some(text.clone());
                        }
                        if let Some(name) = attr_local(child, "name") {
                            out.footers.insert(name.to_owned(), text);
                        }
                    }
                }
                "date-time-decl" => {
                    let raw = squeeze(&text_without_annotations(child));
                    let text = if !raw.is_empty() {
                        raw
                    } else if let Some(d) = doc_date {
                        d.to_owned()
                    } else {
                        String::new()
                    };
                    if !text.is_empty() {
                        if out.default_date_time.is_none() {
                            out.default_date_time = Some(text.clone());
                        }
                        if let Some(name) = attr_local(child, "name") {
                            out.date_times.insert(name.to_owned(), text);
                        }
                    }
                }
                _ => {}
            }
        }
    };
    collect_from(pres);
    if let Some(sr) = styles_root {
        if let Some(st) = sr.child("styles") {
            collect_from(st);
        }
        collect_from(sr);
    }
    out
}

fn resolve_decl_ref<'a>(
    name: Option<&str>,
    map: &'a HashMap<String, String>,
    default_val: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(n) = name {
        map.get(n).map(String::as_str).or(default_val)
    } else {
        None
    }
}

fn parse_odf_bool(val: Option<&str>) -> Option<bool> {
    match val {
        Some("true" | "1") => Some(true),
        Some("false" | "0") => Some(false),
        _ => None,
    }
}

fn drawing_page_props(root: Option<Node<'_>>, style_name: &str) -> DrawingPageProps {
    let mut out = DrawingPageProps::default();
    let Some(root) = root else {
        return out;
    };
    for container in ["automatic-styles", "styles"] {
        let Some(c) = root.child(container) else {
            continue;
        };
        for st in c.elements().filter(|n| n.matches("style")) {
            if attr_local(st, "name") == Some(style_name)
                && let Some(dp) = st.child("drawing-page-properties")
            {
                if attr_local(dp, "fill") != Some("none")
                    && let Some(color) = attr_local(dp, "fill-color")
                {
                    out.bg = Some(color.to_owned());
                }
                if let Some(b) = parse_odf_bool(attr_local(dp, "display-header")) {
                    out.display_header = Some(b);
                }
                if let Some(b) = parse_odf_bool(attr_local(dp, "display-footer")) {
                    out.display_footer = Some(b);
                }
                if let Some(b) = parse_odf_bool(attr_local(dp, "display-date-time")) {
                    out.display_date_time = Some(b);
                }
                if let Some(b) = parse_odf_bool(attr_local(dp, "display-page-number")) {
                    out.display_page_number = Some(b);
                }
                return out;
            }
        }
    }
    out
}

fn emit_fallback_hf_bars(
    ctx: &OdpSlideCtx<'_>,
    explicit_page_num: bool,
    emitted: &OdpEmittedHf,
    slide_w: f32,
    slide_h: f32,
    out: &mut String,
) {
    let bar_h = 22.0_f32;
    let bottom_y = (slide_h - bar_h - 6.0).max(0.0);
    if ctx.display_header
        && !emitted.header
        && let Some(hdr) = ctx.header_text
    {
        let _ = write!(
            out,
            "<div class=\"shape\" style=\"left:24pt;top:6pt;width:{};height:{};font-size:9pt;color:#555555;\"><p>",
            Pt((slide_w - 48.0).max(60.0)),
            Pt(bar_h)
        );
        push_text(out, hdr);
        out.push_str("</p></div>");
    }
    if ctx.display_date_time
        && !emitted.date_time
        && let Some(dt) = ctx.date_time_text
    {
        let _ = write!(
            out,
            "<div class=\"shape\" style=\"left:24pt;top:{};width:{};height:{};font-size:9pt;color:#555555;\"><p>",
            Pt(bottom_y),
            Pt((slide_w * 0.28).max(60.0)),
            Pt(bar_h)
        );
        push_text(out, dt);
        out.push_str("</p></div>");
    }
    if ctx.display_footer
        && !emitted.footer
        && let Some(ftr) = ctx.footer_text
    {
        let _ = write!(
            out,
            "<div class=\"shape\" style=\"left:{};top:{};width:{};height:{};font-size:9pt;color:#555555;text-align:center;\"><p>",
            Pt(slide_w * 0.30),
            Pt(bottom_y),
            Pt((slide_w * 0.40).max(60.0)),
            Pt(bar_h)
        );
        push_text(out, ftr);
        out.push_str("</p></div>");
    }
    if explicit_page_num && ctx.display_page_number && !emitted.page_number {
        let _ = write!(
            out,
            "<div class=\"shape\" style=\"left:{};top:{};width:{};height:{};font-size:9pt;color:#555555;text-align:right;\"><p>{}</p></div>",
            Pt((slide_w * 0.72).max(24.0)),
            Pt(bottom_y),
            Pt((slide_w * 0.24).max(40.0)),
            Pt(bar_h),
            ctx.slide_num
        );
    }
}

fn extract_slide_title(page: Node<'_>) -> Option<String> {
    for frame in page.elements().filter(|n| n.matches("frame")) {
        if attr_local(frame, "class") == Some("title") {
            let text = squeeze(&text_without_annotations(frame));
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn extract_notes_text(notes: Node<'_>) -> Option<String> {
    let mut lines = Vec::new();
    for frame in notes.elements().filter(|n| n.matches("frame")) {
        if attr_local(frame, "class") == Some("notes")
            && let Some(tb) = frame.child("text-box")
        {
            for p in tb.elements().filter(|n| n.matches("p")) {
                let text = squeeze(&text_without_annotations(p));
                if !text.is_empty() {
                    lines.push(text);
                }
            }
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn text_without_annotations(node: Node<'_>) -> String {
    fn walk(cur: Node<'_>, out: &mut String, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for child in cur.children() {
            match child.kind() {
                NodeKind::Text | NodeKind::CData => {
                    out.push_str(child.value().unwrap_or_default());
                }
                NodeKind::Element
                    if !matches!(child.local_name(), "annotation" | "tracked-changes") =>
                {
                    walk(child, out, depth + 1);
                }
                _ => {}
            }
        }
    }
    let mut out = String::new();
    walk(node, &mut out, 0);
    out
}

fn render_page_children(
    parent: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    is_master: bool,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
    depth: usize,
    shapes_left: &mut usize,
) {
    if depth > MAX_DEPTH || *shapes_left == 0 {
        return;
    }
    for child in parent.elements() {
        if *shapes_left == 0 {
            break;
        }
        if is_master && attr_local(child, "placeholder") == Some("true") {
            let allowed = match attr_local(child, "class") {
                Some("footer") => ctx.display_footer,
                Some("header") => ctx.display_header,
                Some("date-time") => ctx.display_date_time,
                Some("page-number") => ctx.display_page_number,
                _ => false,
            };
            if !allowed {
                continue;
            }
        }
        match child.local_name() {
            "frame" => {
                *shapes_left -= 1;
                render_frame(child, ctx, emitted, out, depth + 1);
            }
            "custom-shape" | "rect" | "ellipse" | "circle" | "path" | "polygon" | "polyline"
            | "connector" | "regular-polygon" => {
                *shapes_left -= 1;
                render_shape(child, ctx, emitted, out);
            }
            "line" => {
                *shapes_left -= 1;
                render_line(child, ctx.styles, out);
            }
            "g" => {
                *shapes_left -= 1;
                render_page_children(child, ctx, is_master, emitted, out, depth + 1, shapes_left);
            }
            _ => {}
        }
    }
}

/// Resolves box-level graphic styling (`fill`, `stroke`, `padding`) and bounds for a frame/shape.
fn position_css(node: Node<'_>, styles: &OdfStyles) -> Css {
    let (pres_style, draw_style, _) = odf_shape_style_names(node);
    let mut css = Css::default();
    if pres_style.is_some() {
        styles.apply_resolved_into("presentation", pres_style, StylePart::Graphic, &mut css);
    }
    if draw_style.is_some() {
        styles.apply_resolved_into("graphic", draw_style, StylePart::Graphic, &mut css);
    }

    let x = attr_local(node, "x").and_then(length);
    let y = attr_local(node, "y").and_then(length);
    let w = attr_local(node, "width").and_then(length);
    let h = attr_local(node, "height").and_then(length);

    if let (None, None, Some(x1), Some(y1), Some(x2), Some(y2)) = (
        x,
        y,
        attr_local(node, "x1").and_then(length),
        attr_local(node, "y1").and_then(length),
        attr_local(node, "x2").and_then(length),
        attr_local(node, "y2").and_then(length),
    ) {
        css.set("left", Pt(x1.min(x2)));
        css.set("top", Pt(y1.min(y2)));
        css.set("width", Pt((x1 - x2).abs().max(1.0)));
        css.set("height", Pt((y1 - y2).abs().max(1.0)));
    } else {
        if let Some(x) = x {
            css.set("left", Pt(x));
        }
        if let Some(y) = y {
            css.set("top", Pt(y));
        }
        if let Some(w) = w {
            css.set("width", Pt(w));
        }
        if let Some(h) = h {
            css.set("height", Pt(h));
        }
    }
    apply_odf_draw_transform(node, &mut css, true);
    css
}

/// Resolves paragraph and text properties defined on a `<draw:frame>` or shape
/// (`presentation:style-name`, `draw:style-name`, `draw:text-style-name`) so inner
/// `<draw:text-box>` paragraphs inherit them while retaining per-paragraph overrides.
fn inherited_frame_para_css(node: Node<'_>, styles: &OdfStyles) -> Css {
    let (pres_style, draw_style, text_style) = odf_shape_style_names(node);
    let mut css = Css::default();
    styles.apply_resolved_into("paragraph", None, StylePart::Paragraph, &mut css);
    if pres_style.is_some() {
        styles.apply_resolved_into("presentation", pres_style, StylePart::Paragraph, &mut css);
    }
    if draw_style.is_some() {
        styles.apply_resolved_into("graphic", draw_style, StylePart::Paragraph, &mut css);
    }
    if text_style.is_some() {
        styles.apply_chain_into(text_style, StylePart::Paragraph, &mut css);
    }
    css
}

fn render_frame(
    frame: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
    depth: usize,
) {
    let css = position_css(frame, ctx.styles);
    let base_para = inherited_frame_para_css(frame, ctx.styles);
    let pres_class = attr_local(frame, "class");

    // Check embedded `<draw:object>` (MathML or ODF `<chart:chart>`) BEFORE `<draw:image>`,
    // because LibreOffice often writes a sibling `<draw:image xlink:href="ObjectReplacements/..."/>`.
    if let Some(obj) = frame.child("object")
        && let Some(href) = attr_local(obj, "href")
    {
        let clean = href
            .trim()
            .trim_start_matches('/')
            .trim_start_matches("./")
            .trim_end_matches('/');
        let obj_path = normalize_name(&format!("{clean}/content.xml"));
        if let Some(obj_doc) = ctx.package.xml(&obj_path)
            && let Some(root) = obj_doc.root()
        {
            if root.matches("math") {
                let _ = write!(
                    out,
                    "<div class=\"shape\"{}>{}</div>",
                    css.attribute(),
                    root.to_xml()
                );
                return;
            }
            if let Some(model) = charts::parse_odf_chart(root) {
                let w = attr_local(frame, "width")
                    .and_then(length)
                    .unwrap_or(360.0)
                    .clamp(140.0, 1_440.0);
                let h = attr_local(frame, "height")
                    .and_then(length)
                    .unwrap_or(240.0)
                    .clamp(90.0, 1_080.0);
                let svg = charts::render_chart_svg(&model, w, h);
                let mut chart_css = css;
                chart_css.set("padding", "0");
                let _ = write!(
                    out,
                    "<div class=\"shape\"{}>{svg}</div>",
                    chart_css.attribute()
                );
                return;
            }
        }
    }
    if let Some(img) = frame.child("image")
        && let Some(href) = attr_local(img, "href")
    {
        let path = normalize_name(href);
        if ctx.package.archive.contains(&path) {
            let alt = odf_alt_attribute(frame);
            let _ = write!(
                out,
                "<div class=\"shape\"{}><img src=\"{}\"{alt} style=\"width:100%;height:100%;display:block;\"/></div>",
                css.attribute(),
                escape_attribute(&address(&path))
            );
            return;
        }
    }
    if let Some(tbl) = frame.child("table") {
        let _ = write!(out, "<div class=\"shape\"{}>", css.attribute());
        render_slide_table(tbl, ctx, &base_para, emitted, out);
        out.push_str("</div>");
        return;
    }

    let mut box_html = String::new();
    if let Some(tb) = frame.child("text-box") {
        render_text_nodes(
            tb,
            ctx,
            &base_para,
            emitted,
            &mut box_html,
            depth + 1,
            1,
            None,
        );
    }

    // Master-page footer/header/date-time/page-number placeholder frames frequently have an empty
    // `<draw:text-box/>` or omit `<draw:text-box>` altogether, relying on slide declarations.
    let synthetic_text: Option<String> = if html_text_is_empty(&box_html) {
        match pres_class {
            Some("footer") if ctx.display_footer => {
                emitted.footer = true;
                ctx.footer_text.map(str::to_owned)
            }
            Some("header") if ctx.display_header => {
                emitted.header = true;
                ctx.header_text.map(str::to_owned)
            }
            Some("date-time") if ctx.display_date_time => {
                emitted.date_time = true;
                ctx.date_time_text.map(str::to_owned)
            }
            Some("page-number") if ctx.display_page_number => {
                emitted.page_number = true;
                Some(ctx.slide_num.to_string())
            }
            _ => None,
        }
    } else {
        match pres_class {
            Some("footer") => emitted.footer = true,
            Some("header") => emitted.header = true,
            Some("date-time") => emitted.date_time = true,
            Some("page-number") => emitted.page_number = true,
            _ => {}
        }
        None
    };

    if let Some(text) = synthetic_text {
        let _ = write!(
            out,
            "<div class=\"shape\"{}><p{}>",
            css.attribute(),
            base_para.attribute()
        );
        push_text(out, &text);
        out.push_str("</p></div>");
    } else if !box_html.is_empty() {
        let _ = write!(
            out,
            "<div class=\"shape\"{}>{box_html}</div>",
            css.attribute()
        );
    }
}

fn html_text_is_empty(html: &str) -> bool {
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag && !c.is_whitespace() => return false,
            _ => {}
        }
    }
    true
}

fn render_shape(
    shape: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
) {
    let mut css = position_css(shape, ctx.styles);
    let base_para = inherited_frame_para_css(shape, ctx.styles);

    let vector_svg = render_odf_vector_svg(shape, ctx.styles);
    if vector_svg.is_some() {
        css.set("background-color", "transparent");
        css.set("border", "none");
        css.set("padding", "0");
    } else if shape.matches("ellipse") || shape.matches("circle") {
        css.set("border-radius", "50%");
    } else if shape.matches("rect")
        && let Some(r) = attr_local(shape, "corner-radius").and_then(length)
    {
        css.set("border-radius", Pt(r));
    }

    let mut text_html = String::new();
    render_text_nodes(shape, ctx, &base_para, emitted, &mut text_html, 0, 1, None);

    let _ = write!(out, "<div class=\"shape\"{}>", css.attribute());
    if let Some(svg) = vector_svg {
        if text_html.is_empty() {
            out.push_str(&svg);
        } else {
            let _ = write!(
                out,
                "<div style=\"position:absolute;inset:0;\">{svg}</div><div style=\"position:relative;padding:3pt 5pt;\">{text_html}</div>"
            );
        }
    } else {
        out.push_str(&text_html);
    }
    out.push_str("</div>");
}

fn render_line(line: Node<'_>, styles: &OdfStyles, out: &mut String) {
    let x1 = attr_local(line, "x1").and_then(length).unwrap_or(0.0);
    let y1 = attr_local(line, "y1").and_then(length).unwrap_or(0.0);
    let x2 = attr_local(line, "x2").and_then(length).unwrap_or(0.0);
    let y2 = attr_local(line, "y2").and_then(length).unwrap_or(0.0);
    let min_x = x1.min(x2);
    let min_y = y1.min(y2);
    let w = (x1 - x2).abs().max(1.0);
    let h = (y1 - y2).abs().max(1.0);
    let (pres_style, draw_style, _) = odf_shape_style_names(line);
    let paint = styles.resolve_graphic_paint(pres_style, draw_style);
    let stroke = paint.stroke.as_deref().unwrap_or("#000000");
    let sw = paint.stroke_width;
    let dash_attr = if paint.stroke_dash {
        " stroke-dasharray=\"4 3\""
    } else {
        ""
    };
    let _ = write!(
        out,
        "<div class=\"shape\" style=\"left:{};top:{};width:{};height:{};padding:0;\"><svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.1} {h:.1}\" width=\"100%\" height=\"100%\"><line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{}\" stroke-width=\"{sw:.2}\"{dash_attr}/></svg></div>",
        Pt(min_x),
        Pt(min_y),
        Pt(w),
        Pt(h),
        x1 - min_x,
        y1 - min_y,
        x2 - min_x,
        y2 - min_y,
        escape_attribute(stroke)
    );
}

fn render_slide_table(
    table: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    base_para: &Css,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
) {
    out.push_str("<table class=\"odp-table\"><tbody>");
    for row in table
        .elements()
        .filter(|n| n.matches("table-row"))
        .take(MAX_ROWS)
    {
        out.push_str("<tr>");
        for cell in row.elements().take(MAX_COLS) {
            if cell.matches("covered-table-cell") {
                continue;
            }
            if !cell.matches("table-cell") {
                continue;
            }
            let css = ctx.styles.resolve_css(
                "table-cell",
                attr_local(cell, "style-name"),
                StylePart::Cell,
            );
            let colspan = attr_local(cell, "number-columns-spanned")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, MAX_COLS);
            let rowspan = attr_local(cell, "number-rows-spanned")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, MAX_ROWS);
            out.push_str("<td");
            if colspan > 1 {
                let _ = write!(out, " colspan=\"{colspan}\"");
            }
            if rowspan > 1 {
                let _ = write!(out, " rowspan=\"{rowspan}\"");
            }
            out.push_str(&css.attribute());
            out.push('>');
            render_text_nodes(cell, ctx, base_para, emitted, out, 0, 1, None);
            out.push_str("</td>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive ODP text and list rendering state"
)]
fn render_text_nodes(
    parent: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    base_para: &Css,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
    depth: usize,
    list_level: usize,
    inherited_list_style: Option<&str>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in parent.elements() {
        match child.local_name() {
            "p" | "h" => {
                let mut css = base_para.clone();
                ctx.styles.apply_chain_into(
                    attr_local(child, "style-name"),
                    StylePart::Paragraph,
                    &mut css,
                );
                let _ = write!(out, "<p{}>", css.attribute());
                render_inlines(child, ctx, emitted, out, depth + 1);
                out.push_str("</p>");
            }
            "list" => render_list_element(
                child,
                ctx,
                base_para,
                emitted,
                out,
                depth + 1,
                list_level,
                inherited_list_style,
            ),
            _ => {}
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive ODP nested list rendering state"
)]
fn render_list_element(
    list_node: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    base_para: &Css,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
    depth: usize,
    list_level: usize,
    inherited_list_style: Option<&str>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let list_style = attr_local(list_node, "style-name").or(inherited_list_style);
    let is_ordered = ctx.styles.is_ordered_list(list_style, list_level);
    let lvl_spec = ctx.styles.list_level(list_style, list_level);
    let tag = if is_ordered { "ol" } else { "ul" };

    let mut list_css = Css::default();
    if let Some(spec) = lvl_spec
        && !spec.has_custom_affix()
    {
        list_css.set("list-style-type", spec.css_list_type());
    }
    let start = lvl_spec.map_or(1, |s| s.start_value);

    let _ = write!(out, "<{tag}");
    if is_ordered && start != 1 {
        let _ = write!(out, " start=\"{start}\"");
    }
    out.push_str(&list_css.attribute());
    out.push('>');

    for item in list_node
        .elements()
        .filter(|n| n.matches("list-item") || n.matches("list-header"))
    {
        if item.matches("list-header") {
            out.push_str("<li style=\"list-style-type:none;\">");
        } else {
            out.push_str("<li>");
        }
        render_text_nodes(
            item,
            ctx,
            base_para,
            emitted,
            out,
            depth + 1,
            list_level + 1,
            list_style,
        );
        out.push_str("</li>");
    }
    let _ = write!(out, "</{tag}>");
}

fn render_inlines(
    node: Node<'_>,
    ctx: &OdpSlideCtx<'_>,
    emitted: &mut OdpEmittedHf,
    out: &mut String,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        push_text(out, &text_without_annotations(node));
        return;
    }
    for child in node.children() {
        match child.kind() {
            NodeKind::Text | NodeKind::CData => {
                push_text(out, child.value().unwrap_or_default());
            }
            NodeKind::Element => match child.local_name() {
                "span" => {
                    let (mut css, pos) = ctx
                        .styles
                        .resolve_text_span(attr_local(child, "style-name"));
                    match pos {
                        TextPos::Super(scale) => {
                            if (scale - 0.75).abs() > 0.01 || !css.as_str().contains("font-size:") {
                                css.set("font-size", format!("{scale:.2}em"));
                            }
                            let _ = write!(out, "<sup{}>", css.attribute());
                            render_inlines(child, ctx, emitted, out, depth + 1);
                            out.push_str("</sup>");
                        }
                        TextPos::Sub(scale) => {
                            if (scale - 0.75).abs() > 0.01 || !css.as_str().contains("font-size:") {
                                css.set("font-size", format!("{scale:.2}em"));
                            }
                            let _ = write!(out, "<sub{}>", css.attribute());
                            render_inlines(child, ctx, emitted, out, depth + 1);
                            out.push_str("</sub>");
                        }
                        TextPos::Normal => {
                            let _ = write!(out, "<span{}>", css.attribute());
                            render_inlines(child, ctx, emitted, out, depth + 1);
                            out.push_str("</span>");
                        }
                    }
                }
                "a" => {
                    let raw_href = attr_local(child, "href").unwrap_or("");
                    let rewritten;
                    let href = if let Some(fragment) = raw_href.strip_prefix('#') {
                        rewritten = format!("#{}", identifier("bm-", fragment));
                        rewritten.as_str()
                    } else {
                        raw_href
                    };
                    let _ = write!(out, "<a href=\"{}\">", escape_attribute(href));
                    render_inlines(child, ctx, emitted, out, depth + 1);
                    out.push_str("</a>");
                }
                "page-number" => {
                    if ctx.display_page_number {
                        emitted.page_number = true;
                        let _ = write!(out, "{}", ctx.slide_num);
                    }
                }
                "page-count" => {
                    let _ = write!(out, "{}", ctx.total_slides);
                }
                "footer" => {
                    if ctx.display_footer
                        && let Some(ftr) = ctx.footer_text
                    {
                        emitted.footer = true;
                        push_text(out, ftr);
                    }
                }
                "header" => {
                    if ctx.display_header
                        && let Some(hdr) = ctx.header_text
                    {
                        emitted.header = true;
                        push_text(out, hdr);
                    }
                }
                "date-time" => {
                    if ctx.display_date_time
                        && let Some(dt) = ctx.date_time_text
                    {
                        emitted.date_time = true;
                        push_text(out, dt);
                    }
                }
                "date" => {
                    let txt = squeeze(&text_without_annotations(child));
                    if !txt.is_empty() {
                        push_text(out, &txt);
                    } else if let Some(val) = attr_local(child, "date-value") {
                        push_text(out, val);
                    }
                }
                "time" => {
                    let txt = squeeze(&text_without_annotations(child));
                    if !txt.is_empty() {
                        push_text(out, &txt);
                    } else if let Some(val) = attr_local(child, "time-value") {
                        push_text(out, val);
                    }
                }
                "bookmark" | "bookmark-start" => {
                    if let Some(name) = attr_local(child, "name") {
                        let id = identifier("bm-", name);
                        let _ = write!(out, "<a id=\"{}\"></a>", escape_attribute(&id));
                    }
                }
                "annotation" | "annotation-end" | "bookmark-end" | "tracked-changes" => {}
                "line-break" => out.push_str("<br/>"),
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
                _ => render_inlines(child, ctx, emitted, out, depth + 1),
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use rupdf_core::CancelToken;
    use rupdf_display::{Event, PageOptions};

    use super::super::super::package::testing::zip;
    use super::*;

    fn test_options() -> OpenOptions {
        OpenOptions {
            fonts: Arc::new(rupdf_font::FontLibrary::bundled()),
            ..OpenOptions::default()
        }
    }

    #[test]
    fn odp_opens_slides_with_positioned_frames_and_notes() {
        let styles = br#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
            <office:automatic-styles><style:page-layout style:name="PM1"><style:page-layout-properties fo:page-width="28cm" fo:page-height="21cm"/></style:page-layout></office:automatic-styles>
            <office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM1"/></office:master-styles>
        </office:document-styles>"#;
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0"
            xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:body><office:presentation>
              <draw:page draw:name="Slide 1" draw:master-page-name="Default">
                <draw:frame presentation:class="title" svg:x="2cm" svg:y="1cm" svg:width="24cm" svg:height="3cm">
                  <draw:text-box><text:p>Welcome Deck</text:p></draw:text-box>
                </draw:frame>
                <presentation:notes>
                  <draw:frame presentation:class="notes"><draw:text-box><text:p>Talk slowly.</text:p></draw:text-box></draw:frame>
                </presentation:notes>
              </draw:page>
            </office:presentation></office:body>
        </office:document-content>"#;
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.presentation",
            ),
            ("styles.xml", styles),
            ("content.xml", content),
        ]);
        let doc = open(file, &OpenOptions::default()).expect("opens ODP");
        assert_eq!(doc.format(), DocumentFormat::Odp);
        let outline = doc.outline();
        assert_eq!(outline.len(), 2);
        assert_eq!(outline[0].title, "Welcome Deck");
        assert_eq!(outline[1].title, "Slide Notes");
    }

    #[test]
    fn odp_frame_style_inheritance_ordered_lists_shapes_notes_and_hidden_slides() {
        let styles = br#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
            <office:automatic-styles>
              <style:page-layout style:name="PM1"><style:page-layout-properties fo:page-width="400pt" fo:page-height="300pt"/></style:page-layout>
            </office:automatic-styles>
            <office:master-styles><style:master-page style:name="Default" style:page-layout-name="PM1"/></office:master-styles>
        </office:document-styles>"#;
        let content = br##"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0"
            xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
            xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
            <office:automatic-styles>
              <style:style style:name="prTitle" style:family="presentation">
                <style:paragraph-properties fo:text-align="center"/>
                <style:text-properties fo:font-size="28pt" fo:color="#cc2244"/>
              </style:style>
              <style:style style:name="grShape" style:family="graphic">
                <style:graphic-properties draw:fill-color="#2288dd" draw:stroke="solid" svg:stroke-color="#113355"/>
              </style:style>
              <text:list-style style:name="LNum">
                <text:list-level-style-number text:level="1" style:num-format="1" text:start-value="3"/>
              </text:list-style>
              <text:list-style style:name="LBul">
                <text:list-level-style-bullet text:level="1" text:bullet-char="*"/>
              </text:list-style>
            </office:automatic-styles>
            <office:body><office:presentation>
              <draw:page draw:name="Visible" draw:master-page-name="Default">
                <draw:frame presentation:class="title" presentation:style-name="prTitle" svg:x="20pt" svg:y="10pt" svg:width="360pt" svg:height="50pt">
                  <draw:text-box><text:p>Styled Title</text:p></draw:text-box>
                </draw:frame>
                <draw:frame svg:x="20pt" svg:y="70pt" svg:width="180pt" svg:height="120pt">
                  <draw:text-box>
                    <text:list text:style-name="LNum">
                      <text:list-item><text:p>Third Item</text:p></text:list-item>
                    </text:list>
                    <text:list text:style-name="LBul">
                      <text:list-item><text:p>Bullet Item</text:p></text:list-item>
                    </text:list>
                  </draw:text-box>
                </draw:frame>
                <draw:custom-shape draw:style-name="grShape" svg:x="220pt" svg:y="80pt" svg:width="120pt" svg:height="80pt">
                  <text:p>Arrow</text:p>
                  <draw:enhanced-geometry svg:viewBox="0 0 100 100" draw:modifiers="60" draw:enhanced-path="M 0 25 L ?f0 25 L ?f0 0 L 100 50 L ?f0 100 L ?f0 75 L 0 75 Z">
                    <draw:equation draw:name="f0" draw:formula="$0"/>
                  </draw:enhanced-geometry>
                </draw:custom-shape>
                <draw:polygon draw:style-name="grShape" svg:x="220pt" svg:y="180pt" svg:width="80pt" svg:height="60pt" svg:viewBox="0 0 100 100" draw:points="0,100 50,0 100,100"/>
                <presentation:notes>
                  <draw:frame presentation:class="notes"><draw:text-box><text:p>Hidden Note</text:p></draw:text-box></draw:frame>
                </presentation:notes>
              </draw:page>
              <draw:page draw:name="SecretSlide" draw:master-page-name="Default" presentation:visibility="hidden">
                <draw:frame presentation:class="title" svg:x="20pt" svg:y="10pt" svg:width="300pt" svg:height="50pt">
                  <draw:text-box><text:p>Hidden Slide</text:p></draw:text-box>
                </draw:frame>
              </draw:page>
            </office:presentation></office:body>
        </office:document-content>"##;
        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.presentation",
            ),
            ("styles.xml", styles),
            ("content.xml", content),
        ]);

        // Omit notes + default exclude hidden slides -> exactly 1 page.
        let mut opts = test_options();
        opts.office.notes = NotesPlacement::Omit;
        let doc = open(Arc::clone(&file), &opts).expect("opens ODP");
        assert_eq!(doc.page_count(&CancelToken::new()).expect("page count"), 1);
        assert_eq!(doc.outline().len(), 1);

        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("slide 0 display list");
        let mut has_title_style = false;
        let mut has_shape_path = false;
        let mut all_text = String::new();
        for event in list.events() {
            match event {
                Event::FillText { text, paint, .. } => {
                    for span in &text.spans {
                        all_text.push_str(span.text());
                        all_text.push(' ');
                        let font_size = span.matrix.a.hypot(span.matrix.b);
                        let is_crimson = paint.components.len() >= 3
                            && (paint.components[0] - (0xcc as f32 / 255.0)).abs() < 0.02
                            && (paint.components[1] - (0x22 as f32 / 255.0)).abs() < 0.02;
                        if span.text().contains("Styled")
                            && (font_size - 28.0).abs() < 0.5
                            && is_crimson
                        {
                            has_title_style = true;
                        }
                    }
                }
                Event::FillPath { .. } => {
                    has_shape_path = true;
                }
                _ => {}
            }
        }
        assert!(
            has_title_style,
            "frame presentation style did not cascade to text"
        );
        assert!(
            has_shape_path,
            "enhanced-geometry / polygon SVG path did not render"
        );
        assert!(
            all_text.contains("3."),
            "ordered list marker missing: {all_text}"
        );

        // With include_hidden = true -> 2 slides.
        opts.office.include_hidden = true;
        let doc_with_hidden = open(file, &opts).expect("opens ODP with hidden slide");
        assert_eq!(
            doc_with_hidden
                .page_count(&CancelToken::new())
                .expect("page count"),
            2
        );
    }

    #[test]
    fn odp_renders_master_footers_dates_slide_numbers_and_embedded_charts() {
        let styles = br#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0"
            xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
            xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
            <office:automatic-styles>
              <style:page-layout style:name="PM1">
                <style:page-layout-properties fo:page-width="640pt" fo:page-height="480pt"/>
              </style:page-layout>
            </office:automatic-styles>
            <office:master-styles>
              <style:master-page style:name="Default" style:page-layout-name="PM1">
                <draw:frame presentation:class="date-time" presentation:placeholder="true" svg:x="20pt" svg:y="440pt" svg:width="150pt" svg:height="32pt">
                  <draw:text-box><text:p><presentation:date-time/></text:p></draw:text-box>
                </draw:frame>
                <draw:frame presentation:class="footer" presentation:placeholder="true" svg:x="200pt" svg:y="440pt" svg:width="240pt" svg:height="32pt">
                  <draw:text-box/>
                </draw:frame>
                <draw:frame presentation:class="page-number" presentation:placeholder="true" svg:x="500pt" svg:y="440pt" svg:width="120pt" svg:height="32pt">
                  <draw:text-box><text:p><text:page-number>&lt;number&gt;</text:page-number></text:p></draw:text-box>
                </draw:frame>
              </style:master-page>
            </office:master-styles>
        </office:document-styles>"#;
        let content = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0"
            xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
            xmlns:xlink="http://www.w3.org/1999/xlink">
            <office:automatic-styles>
              <style:style style:name="dp1" style:family="drawing-page">
                <style:drawing-page-properties presentation:display-footer="true" presentation:display-date-time="true" presentation:display-page-number="true"/>
              </style:style>
            </office:automatic-styles>
            <office:body><office:presentation>
              <presentation:footer-decl presentation:name="ftr1">Acme Confidential</presentation:footer-decl>
              <presentation:date-time-decl presentation:name="dtd1" presentation:source="fixed">2026-12-31</presentation:date-time-decl>
              <draw:page draw:name="Slide 1" draw:style-name="dp1" draw:master-page-name="Default"
                  presentation:use-footer-name="ftr1" presentation:use-date-time-name="dtd1">
                <draw:frame presentation:class="title" svg:x="24pt" svg:y="16pt" svg:width="580pt" svg:height="48pt">
                  <draw:text-box><text:p>Annual Growth</text:p></draw:text-box>
                </draw:frame>
                <draw:frame svg:x="40pt" svg:y="80pt" svg:width="540pt" svg:height="320pt">
                  <draw:object xlink:href="./Object 1"/>
                  <draw:image xlink:href="ObjectReplacements/Object 1"/>
                </draw:frame>
              </draw:page>
              <draw:page draw:name="Slide 2" draw:style-name="dp1" draw:master-page-name="Default"
                  presentation:use-footer-name="ftr1" presentation:use-date-time-name="dtd1">
                <draw:frame presentation:class="title" svg:x="24pt" svg:y="16pt" svg:width="580pt" svg:height="48pt">
                  <draw:text-box><text:p>Summary Slide</text:p></draw:text-box>
                </draw:frame>
              </draw:page>
            </office:presentation></office:body>
        </office:document-content>"#;
        let chart_xml = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:chart="urn:oasis:names:tc:opendocument:xmlns:chart:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:body><office:chart>
              <chart:chart chart:class="chart:bar">
                <chart:title><text:p>Regional Revenue</text:p></chart:title>
                <chart:legend/>
                <chart:plot-area>
                  <chart:axis chart:dimension="x"><chart:title><text:p>Region</text:p></chart:title></chart:axis>
                  <chart:axis chart:dimension="y"><chart:title><text:p>Millions</text:p></chart:title></chart:axis>
                  <chart:series/>
                </chart:plot-area>
                <table:table table:name="local-table">
                  <table:table-header-rows>
                    <table:table-row>
                      <table:table-cell/>
                      <table:table-cell office:value-type="string"><text:p>FY26</text:p></table:table-cell>
                    </table:table-row>
                  </table:table-header-rows>
                  <table:table-rows>
                    <table:table-row>
                      <table:table-cell office:value-type="string"><text:p>EMEA</text:p></table:table-cell>
                      <table:table-cell office:value-type="float" office:value="310"><text:p>310</text:p></table:table-cell>
                    </table:table-row>
                    <table:table-row>
                      <table:table-cell office:value-type="string"><text:p>APAC</text:p></table:table-cell>
                      <table:table-cell office:value-type="float" office:value="490"><text:p>490</text:p></table:table-cell>
                    </table:table-row>
                  </table:table-rows>
                </table:table>
              </chart:chart>
            </office:chart></office:body>
        </office:document-content>"#;

        let file = zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.presentation",
            ),
            ("styles.xml", styles),
            ("content.xml", content),
            ("Object 1/content.xml", chart_xml),
            ("ObjectReplacements/Object 1", b"not-an-image"),
        ]);

        let doc = open(file, &test_options()).expect("opens ODP");
        assert_eq!(doc.page_count(&CancelToken::new()).expect("pages"), 2);

        let extract_page = |p: usize| {
            let list = doc
                .display_list(p, &PageOptions::default())
                .expect("renders slide");
            let mut text = String::new();
            let mut paths = 0_usize;
            for event in list.events() {
                match event {
                    Event::FillText { text: run, .. } => {
                        for span in &run.spans {
                            text.push_str(span.text());
                        }
                        text.push(' ');
                    }
                    Event::FillPath { .. } => paths += 1,
                    _ => {}
                }
            }
            (text, paths)
        };

        let (p0, paths0) = extract_page(0);
        assert!(paths0 > 0, "expected SVG chart vector paths on slide 1");
        assert!(p0.contains("Regional Revenue"), "chart title: {p0}");
        assert!(p0.contains("FY26"), "chart series legend: {p0}");
        assert!(
            p0.contains("EMEA") && p0.contains("APAC"),
            "categories: {p0}"
        );
        assert!(p0.contains("310") && p0.contains("490"), "values: {p0}");
        assert!(
            p0.contains("Region") && p0.contains("Millions"),
            "axis titles: {p0}"
        );
        assert!(p0.contains("Acme Confidential"), "footer: {p0}");
        assert!(p0.contains("2026-12-31"), "date: {p0}");
        assert!(
            p0.contains(" 1 ") || p0.ends_with("1 "),
            "slide 1 number: {p0}"
        );

        let (p1, _) = extract_page(1);
        assert!(p1.contains("Acme Confidential"), "slide 2 footer: {p1}");
        assert!(p1.contains("2026-12-31"), "slide 2 date: {p1}");
        assert!(
            p1.contains(" 2 ") || p1.ends_with("2 "),
            "slide 2 number: {p1}"
        );
    }
}
