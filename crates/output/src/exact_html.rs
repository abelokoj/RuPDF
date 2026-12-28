//! Pixel-accurate positioned `HTML`+`CSS` export (`E-45`) and heading-aware `LLM`/`RAG` document
//! chunking (`E-42`).

use std::fmt::Write as _;
use std::io::Write;

use rupdf_core::number::format_real_f32;
use rupdf_core::xml::escape_text;
use rupdf_core::{ColorRgba8, Rect};
use rupdf_display::DisplayList;
use rupdf_font::WritingMode;
use rupdf_stext::{
    Block, BlockContent, FontInfo, Line, Style, Table, TextChar, TextPage, TextRole,
};

use crate::OutputError;
use crate::svg::{render_background_layer, render_text_page_background};

// =========================================================================
// E-45: Exact-Layout HTML + CSS
// =========================================================================

/// Visual presentation of page containers in [`write_exact_html`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PageShadowMode {
    /// Render each page as a centered white sheet with a subtle drop shadow on a neutral backdrop.
    #[default]
    Framed,
    /// Render pages flat with no drop shadow or backdrop margin.
    Flat,
}

/// How detected tables are emitted in [`write_exact_html`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TableLayoutMode {
    /// Position every text line and table cell line using exact absolute coordinates.
    #[default]
    Positioned,
    /// Also render table grid overlay borders matching detected column/row edges.
    WithGridGuides,
}

/// Options controlling [`write_exact_html`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ExactHtmlOptions {
    /// HTML `<title>` text.
    pub title: String,
    /// Uniform scale factor applied to page dimensions, positions, and font sizes (default `1.0`).
    pub scale: f32,
    /// Vertical spacing in pixels between consecutive pages (default `16.0`).
    pub page_gap_px: f32,
    /// Visual framing around each page container.
    pub page_shadow: PageShadowMode,
    /// Table rendering overlay mode.
    pub table_layout: TableLayoutMode,
}

impl Default for ExactHtmlOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            scale: 1.0,
            page_gap_px: 16.0,
            page_shadow: PageShadowMode::Framed,
            table_layout: TableLayoutMode::Positioned,
        }
    }
}

/// Writes `pages` as a standalone pixel-accurate positioned `HTML`+`CSS` document (`E-45`).
///
/// Each page is wrapped in an explicitly sized `.rupdf-page` container with absolutely positioned
/// `.rupdf-line` elements and styled `.rupdf-span` runs preserving font family, font size, weight,
/// italics, decorations, color, `RTL` direction, vertical writing mode, and rotation angle.
///
/// # Errors
///
/// Returns [`OutputError::Io`] if writing to `out` fails.
pub fn write_exact_html(
    pages: &[TextPage],
    options: &ExactHtmlOptions,
    out: &mut impl Write,
) -> Result<(), OutputError> {
    let pairs: Vec<(&TextPage, Option<&DisplayList>)> = pages.iter().map(|p| (p, None)).collect();
    write_exact_html_internal(&pairs, options, out)
}

/// Writes `pages` as a standalone pixel-accurate positioned `HTML`+`CSS` document (`E-45`) with
/// an inline `<svg class="rupdf-bg">` background layer containing all non-text vector paths,
/// shadings, and raster images from each page's [`DisplayList`].
///
/// # Errors
///
/// Returns [`OutputError::Io`] or rendering errors if writing to `out` fails.
pub fn write_exact_html_with_display_lists(
    pages: &[(&TextPage, &DisplayList)],
    options: &ExactHtmlOptions,
    out: &mut impl Write,
) -> Result<(), OutputError> {
    let pairs: Vec<(&TextPage, Option<&DisplayList>)> =
        pages.iter().map(|&(p, dl)| (p, Some(dl))).collect();
    write_exact_html_internal(&pairs, options, out)
}

fn write_exact_html_internal(
    pages: &[(&TextPage, Option<&DisplayList>)],
    options: &ExactHtmlOptions,
    out: &mut impl Write,
) -> Result<(), OutputError> {
    let scale = if options.scale.is_finite() && options.scale > 0.0 {
        options.scale
    } else {
        1.0
    };
    let gap = if options.page_gap_px.is_finite() && options.page_gap_px >= 0.0 {
        options.page_gap_px
    } else {
        16.0
    };

    let (body_bg, page_shadow_css) = match options.page_shadow {
        PageShadowMode::Framed => ("#e9ecef", "box-shadow:0 2px 10px rgba(0,0,0,0.16);"),
        PageShadowMode::Flat => ("#ffffff", ""),
    };

    writeln!(
        out,
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <title>{}</title>\n\
         <style>\n\
         body{{margin:0;padding:{}px;background:{body_bg};display:flex;flex-direction:column;\
         align-items:center;gap:{}px;}}\n\
         .rupdf-page{{position:relative;background:#ffffff;overflow:hidden;{page_shadow_css}}}\n\
         .rupdf-bg{{position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none;}}\n\
         .rupdf-line{{position:absolute;white-space:pre;margin:0;padding:0;line-height:1;}}\n\
         .rupdf-cell-guide{{position:absolute;border:0.5pt solid rgba(0,0,0,0.18);\
         pointer-events:none;box-sizing:border-box;}}\n\
         </style>\n\
         </head>\n\
         <body>",
        escape_text(&options.title),
        format_real_f32(gap),
        format_real_f32(gap),
    )?;

    for (page_idx, &(page, display_list)) in pages.iter().enumerate() {
        let bounds = page.bounds();
        let page_w = bounds.width() * scale;
        let page_h = bounds.height() * scale;
        writeln!(
            out,
            "<section class=\"rupdf-page\" data-page=\"{}\" \
             style=\"width:{}pt;height:{}pt;\">",
            page_idx + 1,
            format_real_f32(page_w),
            format_real_f32(page_h),
        )?;

        let id_prefix = format!("p{}-", page_idx + 1);
        let bg_svg = match display_list {
            Some(list) => render_background_layer(list, bounds, scale, &id_prefix)?,
            None => render_text_page_background(page, bounds, scale, &id_prefix),
        };
        if let Some(svg) = bg_svg {
            writeln!(out, "{svg}")?;
        }

        if options.table_layout == TableLayoutMode::WithGridGuides {
            for table in page.tables() {
                for cell in &table.cells {
                    let left = (cell.bbox.x0 - bounds.x0) * scale;
                    let top = (cell.bbox.y0 - bounds.y0) * scale;
                    let w = cell.bbox.width() * scale;
                    let h = cell.bbox.height() * scale;
                    writeln!(
                        out,
                        "<div class=\"rupdf-cell-guide\" \
                         style=\"left:{}pt;top:{}pt;width:{}pt;height:{}pt;\"></div>",
                        format_real_f32(left),
                        format_real_f32(top),
                        format_real_f32(w),
                        format_real_f32(h),
                    )?;
                }
            }
        }

        // Emit each line once in reading order.
        for line in page.lines() {
            write_positioned_line(out, page, line, bounds, scale)?;
        }

        writeln!(out, "</section>")?;
    }

    writeln!(out, "</body>\n</html>")?;
    Ok(())
}

fn write_positioned_line(
    out: &mut impl Write,
    page: &TextPage,
    line: &Line,
    bounds: Rect,
    scale: f32,
) -> Result<(), OutputError> {
    let chars = page.line_chars(line);
    if chars.is_empty() {
        return Ok(());
    }

    let is_vertical = line.writing_mode == WritingMode::Vertical;
    let (ref_dx, ref_dy) = if is_vertical {
        (0.0_f32, 1.0_f32)
    } else {
        (1.0_f32, 0.0_f32)
    };
    let angle_rad = line.direction.y.atan2(line.direction.x) - ref_dy.atan2(ref_dx);
    let is_rotated = angle_rad.abs() > 0.01;

    let style = if is_rotated {
        // Anchor rotated text directly at the line's baseline origin `(origin.x, origin.y)` so
        // rotating around `transform-origin:0 0` does not displace the line by its AABB extent.
        let first = &chars[0];
        let left = (first.origin.x - bounds.x0) * scale;
        let top = (first.origin.y - bounds.y0) * scale;
        let ascent_em = page
            .font(first.font)
            .map_or(0.8, |f| if f.ascent > 0.0 { f.ascent } else { 0.8 });
        let ascent_pt = (first.size * ascent_em * scale).max(0.0);
        let mut s = format!(
            "left:{}pt;top:{}pt;",
            format_real_f32(left),
            format_real_f32(top),
        );
        if is_vertical {
            s.push_str("writing-mode:vertical-rl;");
        }
        let _ = write!(
            s,
            "transform-origin:0 0;transform:rotate({}deg) translateY(-{}pt);",
            format_real_f32(angle_rad.to_degrees()),
            format_real_f32(ascent_pt),
        );
        s
    } else {
        let left = (line.bbox.x0 - bounds.x0) * scale;
        let top = (line.bbox.y0 - bounds.y0) * scale;
        let height = (line.bbox.height() * scale).max(1.0);
        let mut s = format!(
            "left:{}pt;top:{}pt;height:{}pt;",
            format_real_f32(left),
            format_real_f32(top),
            format_real_f32(height),
        );
        if is_vertical {
            s.push_str("writing-mode:vertical-rl;");
        }
        s
    };

    let is_rtl = chars.iter().map(|c| c.bidi_level).min().unwrap_or(0) % 2 == 1;
    let dir_attr = if is_rtl { " dir=\"rtl\"" } else { "" };
    write!(
        out,
        "<div class=\"rupdf-line\"{dir_attr} style=\"{style}\">"
    )?;

    for span_range in page.spans(line) {
        let Some(span_chars) = page
            .chars()
            .get(span_range.start as usize..span_range.end as usize)
        else {
            continue;
        };
        let Some(first) = span_chars.first() else {
            continue;
        };
        let text: String = span_chars.iter().map(|c| c.c).collect();
        let span_css = build_span_css(page, first, scale);
        write!(
            out,
            "<span class=\"rupdf-span\" style=\"{span_css}\">{}</span>",
            escape_text(&text),
        )?;
    }

    writeln!(out, "</div>")?;
    Ok(())
}

fn build_span_css(page: &TextPage, ch: &TextChar, scale: f32) -> String {
    let font = page.font(ch.font);
    let clean_name = sanitized_font_name(font);
    let generic = generic_family(font);
    let mut css = if clean_name.is_empty() {
        format!("font-family:{generic};")
    } else if clean_name.contains(' ') || clean_name.starts_with(|c: char| !c.is_alphabetic()) {
        format!("font-family:'{clean_name}',{generic};")
    } else {
        format!("font-family:{clean_name},{generic};")
    };

    let _ = write!(css, "font-size:{}pt;", format_real_f32(ch.size * scale));
    if ch.style.contains(Style::BOLD) {
        css.push_str("font-weight:bold;");
    }
    if ch.style.contains(Style::ITALIC) {
        css.push_str("font-style:italic;");
    }
    if ch.style.contains(Style::HIGHLIGHT) {
        css.push_str("background-color:#fff3a0;");
    }
    if ch.style.contains(Style::INVISIBLE) {
        css.push_str("opacity:0;");
    }
    let underline = ch.style.contains(Style::UNDERLINE);
    let strikeout = ch.style.contains(Style::STRIKEOUT);
    match (underline, strikeout) {
        (true, true) => css.push_str("text-decoration:underline line-through;"),
        (true, false) => css.push_str("text-decoration:underline;"),
        (false, true) => css.push_str("text-decoration:line-through;"),
        (false, false) => {}
    }
    if ch.color.a < 255 {
        let alpha = f32::from(ch.color.a) / 255.0;
        let _ = write!(
            css,
            "color:rgba({},{},{},{});",
            ch.color.r,
            ch.color.g,
            ch.color.b,
            format_real_f32(alpha),
        );
    } else if ch.color != ColorRgba8::BLACK {
        let _ = write!(
            css,
            "color:#{:02x}{:02x}{:02x};",
            ch.color.r, ch.color.g, ch.color.b
        );
    }
    css
}

fn sanitized_font_name(font: Option<&FontInfo>) -> String {
    let raw = font.map_or("", |f| f.name.as_str());
    let stripped = match raw.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => raw,
    };
    stripped
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .collect()
}

fn generic_family(font: Option<&FontInfo>) -> &'static str {
    let style = font.map_or(Style::default(), |f| f.style);
    if style.contains(Style::MONOSPACE) {
        "monospace"
    } else if style.contains(Style::SERIF) {
        "serif"
    } else {
        "sans-serif"
    }
}

// =========================================================================
// E-42: LLM / RAG Document Chunking
// =========================================================================

/// How [`extract_rag_chunks`] splits text across section headings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ChunkBoundary {
    /// Start a new chunk whenever a heading block is encountered, preserving its heading hierarchy.
    #[default]
    HeadingAware,
    /// Pack text strictly by token budget regardless of heading boundaries (still tracking heading
    /// metadata).
    FixedSize,
}

/// Configuration for [`extract_rag_chunks`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ChunkOptions {
    /// Soft maximum estimated tokens per chunk (default `512`).
    pub max_tokens: usize,
    /// Number of trailing tokens repeated at the start of the next chunk within the same section
    /// (default `64`).
    pub overlap_tokens: usize,
    /// Chunk boundary strategy.
    pub boundary: ChunkBoundary,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_tokens: 512,
            overlap_tokens: 64,
            boundary: ChunkBoundary::HeadingAware,
        }
    }
}

/// A page-anchored bounding box contributing to a [`DocumentChunk`].
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkBBox {
    /// Zero-based page index.
    pub page: usize,
    /// Bounding rectangle in page space.
    pub bbox: Rect,
}

/// A retrieval-ready chunk of document text with provenance (`page_start`, `page_end`,
/// `heading_path`, and `bboxes`) for `LLM` / `RAG` ingestion (`E-42`).
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentChunk {
    /// Deterministic chunk identifier (e.g., `"chunk-0001"`).
    pub id: String,
    /// First zero-based page contributing text to this chunk.
    pub page_start: usize,
    /// Last zero-based page contributing text to this chunk.
    pub page_end: usize,
    /// Active section heading hierarchy at the start of this chunk.
    pub heading_path: Vec<String>,
    /// Extracted chunk text (including Markdown-formatted tables when present).
    pub text: String,
    /// Estimated BPE token count for `text`.
    pub token_estimate: usize,
    /// Source page bounding boxes covered by this chunk.
    pub bboxes: Vec<ChunkBBox>,
}

/// Partitions `pages` into retrieval-ready [`DocumentChunk`]s preserving section heading paths,
/// page ranges, bounding-box provenance, and token budgets (`E-42`).
#[must_use]
pub fn extract_rag_chunks(pages: &[TextPage], options: &ChunkOptions) -> Vec<DocumentChunk> {
    let max_tokens = options.max_tokens.max(16);
    let overlap_tokens = options.overlap_tokens.min(max_tokens / 2);

    let mut chunks: Vec<DocumentChunk> = Vec::new();
    let mut heading_stack: Vec<(u8, String)> = Vec::new();
    let mut builder = ChunkAccumulator::new();

    for (page_idx, page) in pages.iter().enumerate() {
        let segments = collect_page_segments(page, page_idx);
        for seg in segments {
            match seg.kind {
                SegmentKind::Heading(level) => {
                    if options.boundary == ChunkBoundary::HeadingAware && !builder.is_empty() {
                        builder.flush(&mut chunks);
                    }
                    while heading_stack.last().is_some_and(|(lvl, _)| *lvl >= level) {
                        heading_stack.pop();
                    }
                    heading_stack.push((level, seg.text.clone()));
                    let path: Vec<String> = heading_stack.iter().map(|(_, h)| h.clone()).collect();
                    if builder.is_empty() {
                        builder.set_heading_path(path);
                    }
                    builder.push_segment(
                        seg.page,
                        seg.bbox,
                        &seg.text,
                        max_tokens,
                        overlap_tokens,
                        &mut chunks,
                    );
                }
                SegmentKind::Body => {
                    if builder.is_empty() {
                        let path: Vec<String> =
                            heading_stack.iter().map(|(_, h)| h.clone()).collect();
                        builder.set_heading_path(path);
                    }
                    builder.push_segment(
                        seg.page,
                        seg.bbox,
                        &seg.text,
                        max_tokens,
                        overlap_tokens,
                        &mut chunks,
                    );
                }
            }
        }
    }

    if !builder.is_empty() {
        builder.flush(&mut chunks);
    }

    chunks
}

/// Serializes `chunks` to pretty-printed `JSON` without external dependencies (`E-42`).
///
/// # Errors
///
/// Returns [`OutputError::Io`] if writing to `out` fails.
pub fn write_chunks_json(
    chunks: &[DocumentChunk],
    out: &mut impl Write,
) -> Result<(), OutputError> {
    let mut buf = String::from("{\n  \"chunks\": [");
    for (idx, chunk) in chunks.iter().enumerate() {
        if idx > 0 {
            buf.push(',');
        }
        buf.push_str("\n    {\n");
        buf.push_str("      \"id\": ");
        push_json_str(&mut buf, &chunk.id);
        let _ = write!(
            buf,
            ",\n      \"page_start\": {},\n      \"page_end\": {},\n      \"heading_path\": [",
            chunk.page_start, chunk.page_end
        );
        for (h_idx, heading) in chunk.heading_path.iter().enumerate() {
            if h_idx > 0 {
                buf.push_str(", ");
            }
            push_json_str(&mut buf, heading);
        }
        buf.push_str("],\n      \"text\": ");
        push_json_str(&mut buf, &chunk.text);
        let _ = write!(
            buf,
            ",\n      \"token_estimate\": {},\n      \"bboxes\": [",
            chunk.token_estimate
        );
        for (b_idx, b) in chunk.bboxes.iter().enumerate() {
            if b_idx > 0 {
                buf.push_str(", ");
            }
            let _ = write!(
                buf,
                "{{\"page\": {}, \"x0\": {}, \"y0\": {}, \"x1\": {}, \"y1\": {}}}",
                b.page,
                format_real_f32(b.bbox.x0),
                format_real_f32(b.bbox.y0),
                format_real_f32(b.bbox.x1),
                format_real_f32(b.bbox.y1),
            );
        }
        buf.push_str("]\n    }");
    }
    if !chunks.is_empty() {
        buf.push('\n');
    }
    buf.push_str("  ]\n}\n");
    out.write_all(buf.as_bytes())?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SegmentKind {
    Heading(u8),
    Body,
}

struct PageSegment {
    page: usize,
    bbox: Rect,
    kind: SegmentKind,
    text: String,
}

fn collect_page_segments(page: &TextPage, page_idx: usize) -> Vec<PageSegment> {
    let mut out = Vec::new();
    for block in page.blocks() {
        collect_block_segments(page, block, page_idx, &mut out);
    }
    if out.is_empty() && !page.lines().is_empty() {
        let mut combined = String::new();
        let mut bbox = Rect::INVALID;
        for line in page.lines() {
            let lt = page.line_text(line);
            let trimmed = lt.trim();
            if !trimmed.is_empty() {
                if !combined.is_empty() {
                    combined.push(' ');
                }
                combined.push_str(trimmed);
                bbox = bbox.enclose(line.bbox);
            }
        }
        if !combined.is_empty() {
            out.push(PageSegment {
                page: page_idx,
                bbox: if bbox.is_valid() { bbox } else { page.bounds() },
                kind: SegmentKind::Body,
                text: combined,
            });
        }
    }
    out
}

fn collect_block_segments(
    page: &TextPage,
    block: &Block,
    page_idx: usize,
    out: &mut Vec<PageSegment>,
) {
    match &block.content {
        BlockContent::Text(tb) => {
            let mut text = String::new();
            for line in page.block_lines(tb) {
                let lt = page.line_text(line);
                let trimmed = lt.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(trimmed);
            }
            if !text.is_empty() {
                let kind = match tb.role {
                    TextRole::Heading(level) => SegmentKind::Heading(level),
                    _ => SegmentKind::Body,
                };
                out.push(PageSegment {
                    page: page_idx,
                    bbox: block.bbox,
                    kind,
                    text,
                });
            }
        }
        BlockContent::Grid(table) => {
            let md = format_table_markdown(page, table);
            if !md.is_empty() {
                out.push(PageSegment {
                    page: page_idx,
                    bbox: block.bbox,
                    kind: SegmentKind::Body,
                    text: md,
                });
            }
        }
        BlockContent::Structure(sb) => {
            for child in &sb.children {
                collect_block_segments(page, child, page_idx, out);
            }
        }
        BlockContent::Image(_) | BlockContent::Vector(_) => {}
        _ => {}
    }
}

fn format_table_markdown(page: &TextPage, table: &Table) -> String {
    let rows = table.rows();
    let cols = table.columns();
    if rows == 0 || cols == 0 {
        return String::new();
    }
    let mut out = String::new();
    for r in 0..rows {
        out.push('|');
        for c in 0..cols {
            let cell_text = table
                .cell(r, c)
                .filter(|cell| cell.row as usize == r && cell.column as usize == c)
                .map(|cell| extract_cell_plain_text(page, &cell.blocks))
                .unwrap_or_default();
            let escaped = cell_text.replace('|', "\\|");
            let _ = write!(out, " {escaped} |");
        }
        out.push('\n');
        if r == 0 {
            out.push('|');
            for _ in 0..cols {
                out.push_str(" --- |");
            }
            out.push('\n');
        }
    }
    out.trim_end().to_owned()
}

fn extract_cell_plain_text(page: &TextPage, blocks: &[Block]) -> String {
    let mut parts = Vec::new();
    for b in blocks {
        match &b.content {
            BlockContent::Text(tb) => {
                for line in page.block_lines(tb) {
                    let t = page.line_text(line);
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_owned());
                    }
                }
            }
            BlockContent::Structure(sb) => {
                let inner = extract_cell_plain_text(page, &sb.children);
                if !inner.is_empty() {
                    parts.push(inner);
                }
            }
            _ => {}
        }
    }
    parts.join(" ")
}

struct ChunkAccumulator {
    page_start: Option<usize>,
    page_end: usize,
    heading_path: Vec<String>,
    text: String,
    bboxes: Vec<ChunkBBox>,
}

impl ChunkAccumulator {
    const fn new() -> Self {
        Self {
            page_start: None,
            page_end: 0,
            heading_path: Vec::new(),
            text: String::new(),
            bboxes: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn set_heading_path(&mut self, path: Vec<String>) {
        self.heading_path = path;
    }

    fn push_segment(
        &mut self,
        page: usize,
        bbox: Rect,
        segment: &str,
        max_tokens: usize,
        overlap_tokens: usize,
        out: &mut Vec<DocumentChunk>,
    ) {
        let seg_tokens = estimate_tokens(segment);
        let cur_tokens = estimate_tokens(&self.text);

        if seg_tokens <= max_tokens {
            if !self.is_empty() && cur_tokens + seg_tokens > max_tokens {
                let tail = trailing_overlap(&self.text, overlap_tokens);
                let path = self.heading_path.clone();
                self.flush(out);
                self.set_heading_path(path);
                if !tail.is_empty() {
                    self.append_raw(page, bbox, &tail);
                }
            }
            self.append_raw(page, bbox, segment);
            return;
        }

        // Oversized single segment: split across word boundaries.
        let words: Vec<&str> = segment.split_whitespace().collect();
        let mut idx = 0_usize;
        while idx < words.len() {
            if !self.is_empty() && estimate_tokens(&self.text) >= max_tokens {
                let tail = trailing_overlap(&self.text, overlap_tokens);
                let path = self.heading_path.clone();
                self.flush(out);
                self.set_heading_path(path);
                if !tail.is_empty() {
                    self.append_raw(page, bbox, &tail);
                }
            }
            let mut piece = String::new();
            while idx < words.len() {
                let candidate_len = if piece.is_empty() {
                    estimate_tokens(words[idx])
                } else {
                    estimate_tokens(&piece) + estimate_tokens(words[idx])
                };
                if !piece.is_empty() && estimate_tokens(&self.text) + candidate_len > max_tokens {
                    break;
                }
                if !piece.is_empty() {
                    piece.push(' ');
                }
                piece.push_str(words[idx]);
                idx += 1;
                if estimate_tokens(&piece) >= max_tokens {
                    break;
                }
            }
            if !piece.is_empty() {
                self.append_raw(page, bbox, &piece);
            }
        }
    }

    fn append_raw(&mut self, page: usize, bbox: Rect, part: &str) {
        if self.page_start.is_none() {
            self.page_start = Some(page);
        }
        self.page_end = page;
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(part);
        if bbox.is_valid() {
            let duplicate = self
                .bboxes
                .last()
                .is_some_and(|last| last.page == page && last.bbox == bbox);
            if !duplicate {
                self.bboxes.push(ChunkBBox { page, bbox });
            }
        }
    }

    fn flush(&mut self, out: &mut Vec<DocumentChunk>) {
        if self.is_empty() {
            return;
        }
        let id = format!("chunk-{:04}", out.len() + 1);
        let text = std::mem::take(&mut self.text);
        let token_estimate = estimate_tokens(&text);
        let chunk = DocumentChunk {
            id,
            page_start: self.page_start.unwrap_or(0),
            page_end: self.page_end,
            heading_path: self.heading_path.clone(),
            text,
            token_estimate,
            bboxes: std::mem::take(&mut self.bboxes),
        };
        out.push(chunk);
        self.page_start = None;
        self.page_end = 0;
    }
}

/// Estimates BPE token count for `text`.
fn estimate_tokens(text: &str) -> usize {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let words = trimmed.split_whitespace().count();
    let chars = trimmed.chars().count();
    ((words * 4).div_ceil(3)).max(chars.div_ceil(4))
}

fn trailing_overlap(text: &str, overlap_tokens: usize) -> String {
    if overlap_tokens == 0 {
        return String::new();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let approx_words = (overlap_tokens * 3 / 4).max(1);
    let take = approx_words.min(words.len());
    words[words.len() - take..].join(" ")
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<PageShadowMode>();
    assert_shared::<TableLayoutMode>();
    assert_shared::<ExactHtmlOptions>();
    assert_shared::<ChunkBoundary>();
    assert_shared::<ChunkOptions>();
    assert_shared::<ChunkBBox>();
    assert_shared::<DocumentChunk>();
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rupdf_core::{CancelToken, Matrix, Point};
    use rupdf_display::{Event, Paint, Text, TextFont, TextSpan};
    use rupdf_stext::StextOptions;

    use super::*;
    use crate::webfont::tests::proportional;

    fn make_page(lines: &[(&str, f32, f32, f32)]) -> TextPage {
        let font = proportional(
            "TestSans",
            1000.0,
            " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,:-",
        );
        let mut builder = DisplayList::builder(Rect::new(0.0, 0.0, 500.0, 400.0));
        for &(content, x, y, size) in lines {
            let mut span = TextSpan::new(
                TextFont::Font(font.clone()),
                Matrix::scale(size, -size),
                WritingMode::Horizontal,
            );
            let mut cursor = x;
            for ch in content.chars() {
                let id = font.glyph_for_char(ch);
                let adv = id.map_or(0.6, |g| font.advance(g, WritingMode::Horizontal));
                let mut buf = [0_u8; 4];
                span.push(
                    id,
                    Point::new(cursor, y),
                    adv,
                    u32::from(ch),
                    ch.encode_utf8(&mut buf),
                );
                cursor += adv * size;
            }
            builder.push(Event::FillText {
                text: Arc::new(Text { spans: vec![span] }),
                transform: Matrix::IDENTITY,
                paint: Paint::rgb(0.0, 0.0, 1.0),
            });
        }
        let list = builder.finish();
        TextPage::from_display_list(&list, &StextOptions::semantic(), &CancelToken::new())
            .expect("extracts text page")
    }

    #[test]
    fn exact_html_preserves_coordinates_and_styles() {
        let page = make_page(&[
            ("Quarterly Report", 24.0, 40.0, 20.0),
            ("Revenue grew steadily.", 24.0, 72.0, 12.0),
        ]);
        let mut out = Vec::new();
        let opts = ExactHtmlOptions {
            title: "Report".to_owned(),
            ..ExactHtmlOptions::default()
        };
        write_exact_html(&[page], &opts, &mut out).expect("writes exact html");
        let html = String::from_utf8(out).expect("utf8");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<title>Report</title>"));
        assert!(html.contains("class=\"rupdf-page\""));
        assert!(html.contains("class=\"rupdf-line\""));
        assert!(html.contains("Quarterly Report"));
        assert!(html.contains("font-size:20pt;"));
        assert!(html.contains("color:#0000ff;"));
    }

    #[test]
    fn rag_chunks_respect_token_budget_and_serialize_to_json() {
        let p1 = make_page(&[
            ("Introduction", 24.0, 40.0, 22.0),
            (
                "One two three four five six seven eight nine ten eleven twelve.",
                24.0,
                80.0,
                11.0,
            ),
        ]);
        let p2 = make_page(&[
            ("Results", 24.0, 40.0, 22.0),
            (
                "Alpha beta gamma delta epsilon zeta eta theta iota kappa lambda.",
                24.0,
                80.0,
                11.0,
            ),
        ]);
        let opts = ChunkOptions {
            max_tokens: 24,
            overlap_tokens: 4,
            boundary: ChunkBoundary::HeadingAware,
        };
        let chunks = extract_rag_chunks(&[p1, p2], &opts);
        assert!(
            chunks.len() >= 2,
            "expected >= 2 chunks, got {}",
            chunks.len()
        );
        assert_eq!(chunks[0].id, "chunk-0001");
        assert!(!chunks[0].bboxes.is_empty());
        assert!(chunks[0].token_estimate > 0);

        let mut json_buf = Vec::new();
        write_chunks_json(&chunks, &mut json_buf).expect("writes chunks json");
        let json = String::from_utf8(json_buf).expect("utf8");
        assert!(json.contains("\"chunks\": ["));
        assert!(json.contains("\"id\": \"chunk-0001\""));
        assert!(json.contains("\"token_estimate\":"));
        assert!(json.contains("\"bboxes\":"));
    }

    #[test]
    fn exact_html_emits_svg_background_and_anchors_rotated_text_at_origin() {
        let font = proportional(
            "TestSans",
            1000.0,
            " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,:-",
        );
        let mut builder = DisplayList::builder(Rect::new(0.0, 0.0, 300.0, 300.0));

        // Add a non-text vector rectangle path.
        let mut rect_path = rupdf_core::Path::new();
        rect_path.rect(Rect::new(10.0, 20.0, 120.0, 80.0));
        builder.push(Event::FillPath {
            path: Arc::new(rect_path),
            rule: rupdf_display::FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::rgb(1.0, 0.0, 0.0),
        });

        // Add a 90-degree rotated text line starting at baseline origin (100, 200) going upward.
        let size = 12.0_f32;
        let rot = Matrix::new(0.0, -size, -size, 0.0, 0.0, 0.0);
        let mut span = TextSpan::new(TextFont::Font(font.clone()), rot, WritingMode::Horizontal);
        let mut y = 200.0_f32;
        for ch in "SIDEWAYS".chars() {
            let id = font.glyph_for_char(ch);
            let adv = id.map_or(0.6, |g| font.advance(g, WritingMode::Horizontal));
            let mut buf = [0_u8; 4];
            span.push(
                id,
                Point::new(100.0, y),
                adv,
                u32::from(ch),
                ch.encode_utf8(&mut buf),
            );
            y -= adv * size;
        }
        builder.push(Event::FillText {
            text: Arc::new(Text { spans: vec![span] }),
            transform: Matrix::IDENTITY,
            paint: Paint::rgb(0.0, 0.0, 0.0),
        });

        let list = builder.finish();
        let page =
            TextPage::from_display_list(&list, &StextOptions::semantic(), &CancelToken::new())
                .expect("extracts text page");

        let mut out = Vec::new();
        write_exact_html_with_display_lists(
            &[(&page, &list)],
            &ExactHtmlOptions::default(),
            &mut out,
        )
        .expect("writes exact html with background");
        let html = String::from_utf8(out).expect("utf8");

        // Inline SVG background layer must exist and contain the red path, without duplicating text.
        let svg_pos = html
            .find("<svg class=\"rupdf-bg\"")
            .expect("inline background svg");
        let line_pos = html
            .find("<div class=\"rupdf-line\"")
            .expect("positioned text line");
        assert!(svg_pos < line_pos, "background svg must precede text layer");
        assert!(html.contains("#ff0000"), "red vector fill preserved in svg");
        assert!(
            !html[svg_pos..line_pos].contains("<text"),
            "background svg must not duplicate text elements"
        );

        // Rotated line must anchor at baseline origin (100, 200), not AABB top-left (~y=142).
        let line_tag = &html[line_pos..];
        assert!(
            line_tag.contains("left:100pt;top:200pt;"),
            "rotated text must anchor at baseline origin (100, 200), got: {line_tag}"
        );
        assert!(line_tag.contains("transform-origin:0 0;transform:rotate(-90deg)"));
    }

    #[test]
    fn multi_page_exact_html_emits_globally_unique_svg_ids() {
        use std::collections::HashSet;

        use rupdf_color::ColorParams;
        use rupdf_display::FillRule;

        use crate::picture::tests::two_pixels;

        let build_page = || {
            let mut builder = DisplayList::builder(Rect::new(0.0, 0.0, 200.0, 200.0));
            let mut clip = rupdf_core::Path::new();
            clip.rect(Rect::new(10.0, 10.0, 180.0, 180.0));
            builder.push(Event::ClipPath {
                path: Arc::new(clip),
                rule: FillRule::NonZero,
                transform: Matrix::IDENTITY,
            });
            builder.push(Event::FillImage {
                image: two_pixels(false, None),
                transform: Matrix::new(40.0, 0.0, 0.0, 20.0, 20.0, 20.0),
                alpha: 1.0,
                params: ColorParams::default(),
            });
            builder.push(Event::PopClip);
            let list = builder.finish();
            let page =
                TextPage::from_display_list(&list, &StextOptions::semantic(), &CancelToken::new())
                    .expect("extracts text page");
            (page, list)
        };

        let (p1, dl1) = build_page();
        let (p2, dl2) = build_page();

        let assert_unique_ids = |html: &str| {
            let mut ids = HashSet::new();
            let mut rest = html;
            while let Some(pos) = rest.find("id=\"") {
                rest = &rest[pos + 4..];
                let end = rest.find('"').expect("closing quote on id");
                let id = &rest[..end];
                assert!(ids.insert(id.to_owned()), "duplicate SVG id {id:?} in HTML");
                rest = &rest[end + 1..];
            }
            assert!(!ids.is_empty(), "expected SVG defs with ids");
        };

        // 1. DisplayList background path (`render_background_layer`).
        let mut out_dl = Vec::new();
        write_exact_html_with_display_lists(
            &[(&p1, &dl1), (&p2, &dl2)],
            &ExactHtmlOptions::default(),
            &mut out_dl,
        )
        .expect("writes multi-page exact html with display lists");
        let html_dl = String::from_utf8(out_dl).expect("utf8");
        assert!(html_dl.contains("id=\"p1-c"));
        assert!(html_dl.contains("clip-path=\"url(#p1-c"));
        assert!(html_dl.contains("id=\"p1-i"));
        assert!(html_dl.contains("href=\"#p1-i"));
        assert!(html_dl.contains("id=\"p2-c"));
        assert!(html_dl.contains("clip-path=\"url(#p2-c"));
        assert!(html_dl.contains("id=\"p2-i"));
        assert!(html_dl.contains("href=\"#p2-i"));
        assert_unique_ids(&html_dl);

        // 2. TextPage-only background path (`render_text_page_background`).
        let mut out_tp = Vec::new();
        write_exact_html(&[p1, p2], &ExactHtmlOptions::default(), &mut out_tp)
            .expect("writes multi-page exact html");
        let html_tp = String::from_utf8(out_tp).expect("utf8");
        assert!(html_tp.contains("id=\"p1-i"));
        assert!(html_tp.contains("href=\"#p1-i"));
        assert!(html_tp.contains("id=\"p2-i"));
        assert!(html_tp.contains("href=\"#p2-i"));
        assert_unique_ids(&html_tp);
    }

    #[test]
    fn exact_html_preserves_alpha_channel_on_semi_transparent_text() {
        let font = proportional(
            "TestSans",
            1000.0,
            " ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
        );
        let mut builder = DisplayList::builder(Rect::new(0.0, 0.0, 400.0, 200.0));
        for &(label, y, paint_rgb, alpha) in &[
            ("WATERMARK", 40.0_f32, (0.0_f32, 0.0_f32, 0.0_f32), 0.2_f32),
            ("FADED", 80.0_f32, (1.0_f32, 0.0_f32, 0.0_f32), 0.5_f32),
            ("OPAQUE", 120.0_f32, (0.0_f32, 0.0_f32, 0.0_f32), 1.0_f32),
        ] {
            let mut span = TextSpan::new(
                TextFont::Font(font.clone()),
                Matrix::scale(14.0, -14.0),
                WritingMode::Horizontal,
            );
            let mut x = 20.0_f32;
            for ch in label.chars() {
                let id = font.glyph_for_char(ch);
                let adv = id.map_or(0.6, |g| font.advance(g, WritingMode::Horizontal));
                let mut buf = [0_u8; 4];
                span.push(
                    id,
                    Point::new(x, y),
                    adv,
                    u32::from(ch),
                    ch.encode_utf8(&mut buf),
                );
                x += adv * 14.0;
            }
            builder.push(Event::FillText {
                text: Arc::new(Text { spans: vec![span] }),
                transform: Matrix::IDENTITY,
                paint: Paint::rgb(paint_rgb.0, paint_rgb.1, paint_rgb.2).with_alpha(alpha),
            });
        }
        let list = builder.finish();
        let page =
            TextPage::from_display_list(&list, &StextOptions::semantic(), &CancelToken::new())
                .expect("extracts text page");

        let mut out = Vec::new();
        write_exact_html(&[page], &ExactHtmlOptions::default(), &mut out)
            .expect("writes exact html");
        let html = String::from_utf8(out).expect("utf8");
        assert!(
            html.contains("color:rgba(0,0,0,0.2);"),
            "semi-transparent black text must emit rgba(0,0,0,0.2), got: {html}"
        );
        assert!(
            html.contains("color:rgba(255,0,0,"),
            "semi-transparent red text must emit rgba(255,0,0,...), got: {html}"
        );
    }
}
