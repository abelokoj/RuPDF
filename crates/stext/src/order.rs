//! Puts the blocks of a page in reading order and finds the part each one plays.

use std::collections::{BTreeMap, BTreeSet};

use rupdf_core::{CancelToken, Cancelled, Rect};

use crate::blocks::try_join_colinear;
use crate::cover::{Cover, Span};
use crate::frame::shared;
use crate::letters::list_marker;
use crate::raw::{RawBlock, RawContent, RawLine, RawText, Rule};
use crate::tags::Tags;
use crate::{StextOptions, Style, TextRole, Tuning};

/// Greatest number of times an area is divided into smaller ones.
const MAX_DEPTH: usize = 64;
/// Pages with more blocks than this get no search for footnotes, which compares all of them.
const MAX_COMPARED: usize = 4096;
/// Footnotes without a separator rule start below this share of the page height.
const FOOTNOTE_TOP: f32 = 0.65;
/// Footnotes below a short separator rule may start below this share of the page height.
const FOOTNOTE_RULE_TOP: f32 = 0.4;
/// Share of the page width that the line above footnotes covers at most.
const FOOTNOTE_RULE_WIDTH: f32 = 0.6;
/// Lowest heading level.
const MAX_LEVEL: u8 = 6;
/// Share of page height at the top and bottom excluded as running header/footer bands when
/// deciding whether content-stream painting order is suitable.
const STREAM_MARGIN_BAND: f32 = 0.10;
/// Maximum width (as a share of page width) for a marginal side-note excluded from jump counting.
const STREAM_SIDENOTE_MAX_WIDTH: f32 = 0.18;
/// Outer left/right margin zone (as a share of page width) for marginal side-notes.
const STREAM_SIDENOTE_MARGIN: f32 = 0.22;
/// Minimum line width (as a share of page width) used to anchor the main body columns.
const STREAM_BODY_ANCHOR_WIDTH: f32 = 0.25;

/// A part of the page whose blocks belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Header,
    Body,
    Sidebar,
    Footnotes,
    Footer,
}

/// Blocks in reading order.
#[derive(Debug)]
pub(crate) struct Region {
    pub(crate) part: Part,
    pub(crate) blocks: Vec<RawBlock>,
}

/// Facts about the page that ordering needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Page<'page> {
    pub(crate) bounds: Rect,
    pub(crate) rules: &'page [Rule],
    /// Structure elements, if they decide the order.
    pub(crate) tags: Option<&'page Tags>,
    pub(crate) options: &'page StextOptions,
    /// Whether blocks should follow content-stream painting order rather than geometric layout.
    pub(crate) use_stream: bool,
}

/// Decides per page whether untagged plain-text extraction should follow content-stream painting
/// order instead of geometric layout order.
///
/// Running headers (top ~8% of the page), running footers / page numbers (bottom ~8%), and narrow
/// marginal side-notes outside the main body columns are excluded from jump counting. Returns
/// `true` when body lines progress smoothly in painting order (tolerating forward column breaks
/// and isolated jumps), and `false` when backward or wrong-column upward jumps occur repeatedly
/// across a meaningful share of body transitions.
pub(crate) fn prefer_stream_order(lines: &[RawLine], bounds: Rect, rules: &[Rule]) -> bool {
    if lines.len() < 3 {
        return true;
    }
    let mut ordered: Vec<&RawLine> = lines.iter().filter(|line| line.is_level()).collect();
    if ordered.len() < 3 {
        return true;
    }
    ordered.sort_by(|a, b| {
        a.seq
            .cmp(&b.seq)
            .then_with(|| a.v.total_cmp(&b.v))
            .then_with(|| a.u0.total_cmp(&b.u0))
    });
    let page_height = bounds.height().max(1.0);
    let page_width = bounds.width().max(1.0);
    let top_band = bounds.y0 + STREAM_MARGIN_BAND * page_height;
    let bottom_band = bounds.y1 - STREAM_MARGIN_BAND * page_height;
    let is_header_or_footer = |line: &RawLine| {
        line.v <= top_band
            || line.bbox.y1 <= top_band
            || line.v >= bottom_band
            || line.bbox.y0 >= bottom_band
    };
    let mut body_cover = Cover::default();
    let min_anchor_width = STREAM_BODY_ANCHOR_WIDTH * page_width;
    for &line in &ordered {
        if !is_header_or_footer(line) && line.u1 - line.u0 >= min_anchor_width {
            body_cover.add(Span::new(line.u0, line.u1), 0.0);
        }
    }
    let max_sidenote_width = STREAM_SIDENOTE_MAX_WIDTH * page_width;
    let left_margin = bounds.x0 + STREAM_SIDENOTE_MARGIN * page_width;
    let right_margin = bounds.x1 - STREAM_SIDENOTE_MARGIN * page_width;
    let has_body_anchor = !body_cover.spans().is_empty();
    let is_sidenote = |line: &RawLine| {
        has_body_anchor
            && (line.u1 - line.u0).max(0.0) <= max_sidenote_width
            && (line.u1 <= left_margin || line.u0 >= right_margin)
            && !cover_overlaps(&body_cover, line.u0, line.u1)
    };
    let body_lines: Vec<&RawLine> = ordered
        .into_iter()
        .filter(|&line| !is_header_or_footer(line) && !is_sidenote(line))
        .collect();
    if body_lines.len() < 3 {
        return true;
    }
    let (rtl_chars, ltr_chars) = body_lines.iter().fold((0_usize, 0_usize), |(r, l), line| {
        if line.is_rtl || line.is_vertical {
            (r + line.chars.len(), l)
        } else {
            (r, l + line.chars.len())
        }
    });
    let is_rtl = rtl_chars > ltr_chars;
    if has_interleaved_body_columns(&body_lines, bounds, rules, is_rtl) {
        return false;
    }
    let mut transitions = 0_usize;
    let mut backward_upward_jumps = 0_usize;
    let mut major_backward_jumps = 0_usize;
    for pair in body_lines.windows(2) {
        let [prev, curr] = pair else {
            continue;
        };
        transitions += 1;
        let max_size = prev.size.max(curr.size).max(1.0);
        let dy = prev.v - curr.v;
        if dy > 2.5 * max_size {
            let forward_column = if is_rtl {
                curr.u1 <= prev.u0 + 0.5 * max_size
            } else {
                curr.u0 >= prev.u1 - 0.5 * max_size
            };
            if !forward_column {
                backward_upward_jumps += 1;
                if dy > 0.22 * page_height {
                    major_backward_jumps += 1;
                }
            }
        }
    }
    if transitions == 0 {
        return true;
    }
    let too_many_major = major_backward_jumps >= 2 && major_backward_jumps * 8 >= transitions;
    let too_many_backward = backward_upward_jumps >= 3 && backward_upward_jumps * 5 >= transitions;
    !(too_many_major || too_many_backward)
}

/// Returns `true` when `body_lines` form two or more dense balanced prose columns separated by a
/// consistent vertical gutter (not a ruled table or narrow key-value list) and content-stream order
/// interleaves them row-by-row or paints a later column before an earlier one.
fn has_interleaved_body_columns(
    body_lines: &[&RawLine],
    bounds: Rect,
    rules: &[Rule],
    is_rtl: bool,
) -> bool {
    const MIN_COL_LINES: usize = 5;
    const MIN_COL_WIDTH_SHARE: f32 = 0.15;
    const MAX_COL_WIDTH_SHARE: f32 = 0.58;
    const MIN_COL_EM_WIDTH: f32 = 14.0;
    const MIN_COL_HEIGHT_SHARE: f32 = 0.20;
    const MIN_COL_WIDTH_RATIO: f32 = 0.55;

    if body_lines.len() < 2 * MIN_COL_LINES {
        return false;
    }
    let page_width = bounds.width().max(1.0);
    let page_height = bounds.height().max(1.0);
    let mut sizes: Vec<f32> = body_lines
        .iter()
        .map(|l| l.size)
        .filter(|s| *s > 0.0)
        .collect();
    if sizes.is_empty() {
        return false;
    }
    let mid = sizes.len() / 2;
    let body_size = *sizes.select_nth_unstable_by(mid, f32::total_cmp).1;
    let min_w = (MIN_COL_WIDTH_SHARE * page_width).max(MIN_COL_EM_WIDTH * body_size);
    let max_w = MAX_COL_WIDTH_SHARE * page_width;

    // Build horizontal column spans from column-width prose lines only, excluding full-width
    // spanning titles/abstracts and narrow table cells or side markers.
    let mut cover = Cover::default();
    let mut col_candidates: Vec<&RawLine> = Vec::new();
    for &line in body_lines {
        let width = (line.u1 - line.u0).max(0.0);
        if width >= min_w && width <= max_w {
            cover.add(
                Span {
                    start: line.u0,
                    end: line.u1,
                    lines: 1,
                    width: width / body_size.max(1.0),
                },
                body_size,
            );
            col_candidates.push(line);
        }
    }
    let cols: Vec<Span> =
        cover.columns(|span| span.lines >= MIN_COL_LINES && span.line_width() >= MIN_COL_EM_WIDTH);
    if cols.len() < 2 {
        return false;
    }
    let mut valid_cols: Vec<Span> = Vec::new();
    let mut band_min_v = f32::INFINITY;
    let mut band_max_v = f32::NEG_INFINITY;
    for col in cols {
        let (mut min_v, mut max_v, mut count) = (f32::INFINITY, f32::NEG_INFINITY, 0_usize);
        for &line in &col_candidates {
            let center = f32::midpoint(line.u0, line.u1);
            if center >= col.start && center <= col.end && line.u1 <= col.end + body_size {
                min_v = min_v.min(line.v);
                max_v = max_v.max(line.v);
                count += 1;
            }
        }
        if count >= MIN_COL_LINES && (max_v - min_v) >= MIN_COL_HEIGHT_SHARE * page_height {
            band_min_v = band_min_v.min(min_v);
            band_max_v = band_max_v.max(max_v);
            valid_cols.push(col);
        }
    }
    if valid_cols.len() < 2 {
        return false;
    }
    // Real multi-column prose pages have balanced column widths; unbalanced label/value tables
    // and narrow callout sidebars stay in stream order.
    let (min_col_w, max_col_w) = valid_cols
        .iter()
        .map(|col| (col.end - col.start).max(0.0))
        .fold((f32::INFINITY, 0.0_f32), |(lo, hi), w| {
            (lo.min(w), hi.max(w))
        });
    if max_col_w <= 0.0 || min_col_w < MIN_COL_WIDTH_RATIO * max_col_w {
        return false;
    }
    // Two or more horizontal rules crossing between adjacent columns mark a row-oriented table.
    let first_end = valid_cols[0].end;
    let second_start = valid_cols[1].start;
    let crossing_rules = rules
        .iter()
        .filter(|rule| {
            rule.is_horizontal
                && rule.at >= band_min_v - body_size
                && rule.at <= band_max_v + body_size
                && rule.from <= first_end
                && rule.to >= second_start
        })
        .count();
    if crossing_rules >= 2 {
        return false;
    }
    if is_rtl {
        valid_cols.reverse();
    }

    let mut seq: Vec<(usize, f32)> = Vec::with_capacity(body_lines.len());
    for &line in body_lines {
        let width = (line.u1 - line.u0).max(0.0);
        if width > max_w {
            continue;
        }
        let center = f32::midpoint(line.u0, line.u1);
        if let Some(col_idx) = valid_cols.iter().position(|col| {
            center >= col.start
                && center <= col.end
                && line.u0 >= col.start - body_size
                && line.u1 <= col.end + body_size
        }) {
            seq.push((col_idx, line.v));
        }
    }
    if seq.len() < 2 * MIN_COL_LINES {
        return false;
    }

    let mut backward_switches = 0_usize;
    let mut reversed_column_blocks = false;
    let mut run_len = 1_usize;
    for pair in seq.windows(2) {
        let [(prev_col, prev_v), (curr_col, curr_v)] = *pair else {
            continue;
        };
        if curr_col == prev_col {
            run_len += 1;
        } else {
            if curr_col < prev_col {
                backward_switches += 1;
                if run_len >= 3 && prev_v - curr_v > 0.15 * page_height {
                    reversed_column_blocks = true;
                }
            }
            run_len = 1;
        }
    }
    backward_switches >= 2 || reversed_column_blocks
}

/// A block during ordering.
#[derive(Debug, Clone, Copy)]
struct Slot {
    index: usize,
    area: Rect,
    /// Number of lines, and the sum of their widths in em.
    lines: usize,
    width: f32,
    size: f32,
    is_image: bool,
    node: u32,
    seq: u32,
    part: Part,
}

/// Orders the blocks of a page.
pub(crate) fn arrange(
    blocks: Vec<RawBlock>,
    page: &Page<'_>,
    cancel: &CancelToken,
) -> Result<Vec<Region>, Cancelled> {
    let tuning = &page.options.tuning;
    let (vectors, blocks): (Vec<RawBlock>, Vec<RawBlock>) = blocks
        .into_iter()
        .partition(|block| matches!(block.content, RawContent::Vector(_)));
    let body_size = body_size(&blocks);
    let mut slots: Vec<Slot> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| slot(index, block, body_size, tuning))
        .collect();
    let order = if page.use_stream {
        slots.sort_by_key(|slot| slot.seq);
        vec![(Part::Body, slots)]
    } else {
        find_margins(&mut slots, page, body_size);
        if page.tags.is_none() && slots.len() <= MAX_COMPARED {
            find_footnotes(&mut slots, &blocks, page, body_size);
        }
        let layout = Layout {
            size: body_size,
            is_rtl: reads_from_the_right(&blocks),
            tuning,
        };
        layout.sort_page(&slots, page, cancel)?
    };
    let mut waiting: Vec<Option<RawBlock>> = blocks.into_iter().map(Some).collect();
    let mut regions: Vec<Region> = order
        .into_iter()
        .map(|(part, slots)| Region {
            part,
            blocks: slots
                .iter()
                .filter_map(|slot| waiting.get_mut(slot.index)?.take())
                .collect(),
        })
        .filter(|region| !region.blocks.is_empty())
        .collect();
    if !page.use_stream {
        merge_colinear_blocks(&mut regions, !page.options.table_hunt, tuning);
    }
    set_roles(&mut regions, page.tags, body_size, tuning);
    insert_vectors(&mut regions, vectors);
    Ok(regions)
}

/// Joins consecutive single-line text blocks in the same region that share a horizontal baseline
/// (for example, a page number and running title like `"1536"` and `"Federal Register / Vol. 63"`).
fn merge_colinear_blocks(regions: &mut [Region], merge_body: bool, tuning: &Tuning) {
    for region in regions {
        let allow_region = matches!(region.part, Part::Header | Part::Footer)
            || (merge_body && region.part == Part::Body);
        if !allow_region || region.blocks.len() < 2 {
            continue;
        }
        let blocks = std::mem::take(&mut region.blocks);
        let mut merged: Vec<RawBlock> = Vec::with_capacity(blocks.len());
        for mut block in blocks {
            let can_try = merged
                .last()
                .and_then(RawBlock::as_text)
                .is_some_and(|text| text.lines.len() == 1)
                && block.as_text().is_some_and(|text| text.lines.len() == 1);
            if can_try
                && let Some(prev) = merged.last_mut()
                && let (RawContent::Text(prev_text), RawContent::Text(curr_text)) =
                    (&mut prev.content, &mut block.content)
                && let Some(curr_line) = curr_text.lines.pop()
            {
                match try_join_colinear(&mut prev_text.lines[0], curr_line, tuning) {
                    Ok(()) => {
                        prev.bbox = prev.bbox.enclose(prev_text.lines[0].bbox);
                        prev.seq = prev.seq.min(block.seq);
                        continue;
                    }
                    Err(curr_line) => {
                        curr_text.lines.push(curr_line);
                    }
                }
            }
            merged.push(block);
        }
        region.blocks = merged;
    }
}

fn slot(index: usize, block: &RawBlock, body_size: f32, tuning: &Tuning) -> Slot {
    let across = |size: f32| {
        if size > 0.0 {
            block.bbox.width() / size
        } else {
            0.0
        }
    };
    let (lines, width, size) = match &block.content {
        RawContent::Text(text) => {
            let size = text.size();
            let width = text
                .lines
                .iter()
                .map(|line| {
                    if line.is_level() {
                        line.width_in_em()
                    } else {
                        across(size)
                    }
                })
                .sum();
            (text.lines.len(), width, size)
        }
        RawContent::Table(table) => {
            let rows = table.row_edges.len().max(tuning.column_min_lines);
            (rows, rows as f32 * across(body_size), body_size)
        }
        RawContent::Image(_) | RawContent::Vector(_) => {
            let lines = tuning.column_min_lines;
            (lines, lines as f32 * across(body_size), body_size)
        }
    };
    Slot {
        index,
        area: block.bbox,
        lines,
        width,
        size,
        is_image: matches!(block.content, RawContent::Image(_)),
        node: block.node,
        seq: block.seq,
        part: Part::Body,
    }
}

/// Font sizes that differ by less than half a point count as one.
fn size_key(size: f32) -> i32 {
    (size * 2.0).round() as i32
}

/// Returns the font size of most of the text.
fn body_size(blocks: &[RawBlock]) -> f32 {
    // Number of characters of each size, and one exact size.
    let mut sizes: BTreeMap<i32, (usize, f32)> = BTreeMap::new();
    let lines = blocks
        .iter()
        .filter_map(RawBlock::as_text)
        .flat_map(|text| &text.lines);
    for line in lines {
        let entry = sizes.entry(size_key(line.size)).or_insert((0, line.size));
        entry.0 += line.chars.len();
    }
    sizes
        .values()
        .max_by_key(|(count, _)| *count)
        .map_or(10.0, |(_, size)| *size)
}

/// Returns `true` for pages of right-to-left text, and of vertical text, whose lines follow each
/// other to the left.
fn reads_from_the_right(blocks: &[RawBlock]) -> bool {
    let (mut right, mut left) = (0, 0);
    let lines = blocks
        .iter()
        .filter_map(RawBlock::as_text)
        .flat_map(|text| &text.lines);
    for line in lines {
        if line.is_rtl || line.is_vertical {
            right += line.chars.len();
        } else {
            left += line.chars.len();
        }
    }
    right > left
}

/// Marks the topmost and lowest rows of small text that stand apart from the rest.
fn find_margins(slots: &mut [Slot], page: &Page<'_>, body_size: f32) {
    let tuning = &page.options.tuning;
    let band = tuning.margin_band * page.bounds.height();
    for part in [Part::Header, Part::Footer] {
        // Distances from the edge of the page at which a block starts and ends.
        let from_edge = |slot: &Slot| match part {
            Part::Footer => (page.bounds.y1 - slot.area.y1, page.bounds.y1 - slot.area.y0),
            _ => (slot.area.y0 - page.bounds.y0, slot.area.y1 - page.bounds.y0),
        };
        let is_candidate = |slot: &Slot| {
            let is_content = page
                .tags
                .is_some_and(|tags| slot.node != 0 && !tags.is_artifact(slot.node));
            !slot.is_image
                && !is_content
                && slot.part == Part::Body
                && slot.lines <= tuning.margin_lines
                && slot.size <= tuning.heading_size * body_size
                && from_edge(slot).1 <= band
        };
        let Some(row_end) = slots
            .iter()
            .filter(|slot| is_candidate(slot))
            .map(from_edge)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, end)| end)
        else {
            continue;
        };
        let is_in_row = |slot: &Slot| is_candidate(slot) && from_edge(slot).0 < row_end;
        let others = slots
            .iter()
            .filter(|slot| !is_in_row(slot) && !is_background(slot, page))
            .map(|slot| from_edge(slot).0)
            .fold(f32::INFINITY, f32::min);
        if others.is_finite() && others - row_end >= tuning.margin_gap * body_size {
            let row: Vec<bool> = slots.iter().map(is_in_row).collect();
            for (slot, is_in_row) in slots.iter_mut().zip(row) {
                if is_in_row {
                    slot.part = part;
                }
            }
        }
    }
}

/// Returns `true` for images that lie behind the page.
fn is_background(slot: &Slot, page: &Page<'_>) -> bool {
    let page_area = page.bounds.width() * page.bounds.height();
    let area = slot.area.width() * slot.area.height();
    slot.is_image && page_area > 0.0 && area > page.options.tuning.background_area * page_area
}

/// Marks small text at the bottom of the page that starts with a mark or below a short line.
fn find_footnotes(slots: &mut [Slot], blocks: &[RawBlock], page: &Page<'_>, body_size: f32) {
    let tuning = &page.options.tuning;
    let top = page.bounds.y0 + FOOTNOTE_TOP * page.bounds.height();
    let rule_top = page.bounds.y0 + FOOTNOTE_RULE_TOP * page.bounds.height();
    let widest = FOOTNOTE_RULE_WIDTH * page.bounds.width();
    let mut rules: Vec<&Rule> = page
        .rules
        .iter()
        .filter(|rule| rule.is_horizontal && rule.to - rule.from <= widest)
        .collect();
    rules.sort_by(|a, b| a.at.total_cmp(&b.at));
    let sides = |slot: &Slot| (slot.area.x0, slot.area.x1);
    let is_small = |slot: &Slot| {
        blocks
            .get(slot.index)
            .is_some_and(|block| block.as_text().is_some())
            && slot.size <= tuning.footnote_size * body_size
    };
    let is_below_rule = |slot: &Slot| {
        let from = slot.area.y0 - tuning.footnote_rule_distance * slot.size;
        let to = slot.area.y0 + 0.3 * slot.size;
        rules
            .iter()
            .skip(rules.partition_point(|rule| rule.at < from))
            .take_while(|rule| rule.at <= to)
            .take(MAX_COMPARED)
            .any(|rule| shared((rule.from, rule.to), sides(slot)) > 0.0)
    };
    let mut candidates: Vec<Slot> = slots
        .iter()
        .filter(|slot| slot.part == Part::Body && slot.area.y0 >= rule_top && is_small(slot))
        .copied()
        .collect();
    candidates.sort_by(|a, b| a.area.y0.total_cmp(&b.area.y0));

    // Bottom-up sweep: track X-intervals covered by non-small body blocks strictly below each candidate.
    let mut large_body: Vec<(f32, f32, f32)> = slots
        .iter()
        .filter(|other| other.part == Part::Body && !is_small(other))
        .map(|other| (other.area.y0, other.area.x0, other.area.x1))
        .collect();
    large_body.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut has_below = vec![false; candidates.len()];
    let mut below_cover = Cover::default();
    let mut large_idx = 0_usize;
    for (cand_idx, slot) in candidates.iter().enumerate().rev() {
        while large_idx < large_body.len() && large_body[large_idx].0 > slot.area.y0 {
            let (_, x0, x1) = large_body[large_idx];
            if x0 < x1 {
                below_cover.add(Span::new(x0, x1), 0.0);
            }
            large_idx += 1;
        }
        has_below[cand_idx] = cover_overlaps(&below_cover, slot.area.x0, slot.area.x1);
    }

    let mut found: Vec<Slot> = Vec::new();
    let mut found_cover = Cover::default();
    for (cand_idx, slot) in candidates.into_iter().enumerate() {
        let has_content_below = has_below[cand_idx];
        let continues = cover_overlaps(&found_cover, slot.area.x0, slot.area.x1);
        let has_mark = blocks
            .get(slot.index)
            .and_then(RawBlock::as_text)
            .is_some_and(starts_with_mark);
        let below_rule = is_below_rule(&slot);
        let in_footnote_zone = slot.area.y0 >= top;
        if !has_content_below && (below_rule || (in_footnote_zone && (continues || has_mark))) {
            if slot.area.x0 < slot.area.x1 {
                found_cover.add(Span::new(slot.area.x0, slot.area.x1), 0.0);
            }
            found.push(slot);
        }
    }
    for note in found {
        if let Some(slot) = slots.get_mut(note.index) {
            slot.part = Part::Footnotes;
        }
    }
}

/// Returns `true` when `cover` shares positive horizontal overlap with `(x0, x1)`.
fn cover_overlaps(cover: &Cover, x0: f32, x1: f32) -> bool {
    if x0 >= x1 {
        return false;
    }
    let spans = cover.spans();
    let idx = spans.partition_point(|span| span.end <= x0);
    spans.get(idx).is_some_and(|span| span.start < x1)
}

/// Returns `true` for text that starts with a raised number or a symbol used for footnotes.
fn starts_with_mark(text: &RawText) -> bool {
    /// Digits a footnote number has at most.
    const MAX_DIGITS: usize = 3;
    let Some(line) = text.lines.first() else {
        return false;
    };
    let Some(first) = line.chars.first() else {
        return false;
    };
    let digits = line.letters().take_while(char::is_ascii_digit).count();
    first.ch.style.contains(Style::SUPERSCRIPT)
        || matches!(
            first.ch.c,
            '*' | '\u{2020}' | '\u{2021}' | '\u{A7}' | '\u{B6}'
        )
        || ((1..=MAX_DIGITS).contains(&digits)
            && line.letters().nth(digits).is_some_and(char::is_whitespace))
}

/// Bands of the page that share their columns.
struct Group {
    slots: Vec<Slot>,
    cover: Cover,
    /// Vertical extent of all slots in the group.
    top: f32,
    bottom: f32,
    /// Whether text stands side by side.
    has_columns: bool,
}

/// Finds the order from the places of the blocks.
struct Layout<'page> {
    /// Size of the body text.
    size: f32,
    is_rtl: bool,
    tuning: &'page Tuning,
}

type Parts = Vec<(Part, Vec<Slot>)>;

impl Layout<'_> {
    fn sort_page(
        &self,
        slots: &[Slot],
        page: &Page<'_>,
        cancel: &CancelToken,
    ) -> Result<Parts, Cancelled> {
        let of_part = |part: Part| -> Vec<Slot> {
            slots
                .iter()
                .filter(|slot| slot.part == part && !is_background(slot, page))
                .copied()
                .collect()
        };
        let mut body = Vec::new();
        self.divide(of_part(Part::Body), 0, &mut body, cancel)?;
        if let Some(tags) = page.tags {
            let slots: Vec<Slot> = body.into_iter().flat_map(|(_, slots)| slots).collect();
            let (mut tagged, extras): (Vec<Slot>, Vec<Slot>) = slots
                .into_iter()
                .partition(|slot| slot.node != 0 && !tags.is_artifact(slot.node));
            // Sort cleanly by logical structure rank, breaking ties within a shared container in
            // content-stream order so multi-column web blocks never scramble under geometric layout.
            tagged.sort_by_key(|slot| (tags.rank(slot.node), slot.seq));
            let merged = if extras.is_empty() {
                tagged
            } else if tagged.is_empty() {
                extras
            } else {
                merge_extras_visually(tagged, extras, self.is_rtl)
            };
            body = vec![(Part::Body, merged)];
        }
        let mut notes = Vec::new();
        self.divide(of_part(Part::Footnotes), 0, &mut notes, cancel)?;
        let notes = notes.into_iter().flat_map(|(_, slots)| slots).collect();
        let behind = slots
            .iter()
            .filter(|slot| is_background(slot, page))
            .copied()
            .collect();
        let mut parts = vec![
            (Part::Body, behind),
            (Part::Header, self.sort_rows(of_part(Part::Header))),
        ];
        parts.append(&mut body);
        parts.push((Part::Footnotes, notes));
        parts.push((Part::Footer, self.sort_rows(of_part(Part::Footer))));
        Ok(parts)
    }

    /// Splits an area into bands, and bands into columns, until only single columns are left.
    fn divide(
        &self,
        slots: Vec<Slot>,
        depth: usize,
        parts: &mut Parts,
        cancel: &CancelToken,
    ) -> Result<(), Cancelled> {
        for group in self.groups(slots, cancel)? {
            let columns = if group.has_columns && depth < MAX_DEPTH {
                self.columns(&group.cover)
            } else {
                Vec::new()
            };
            if columns.len() < 2 {
                parts.push((Part::Body, self.sort_rows(group.slots)));
                continue;
            }
            let width = |column: &Span| column.end - column.start;
            let widest = columns.iter().map(width).fold(0.0, f32::max);
            let mut members: Vec<(Span, Vec<Slot>)> = columns
                .into_iter()
                .map(|column| (column, Vec::new()))
                .collect();
            for slot in group.slots {
                let center = f32::midpoint(slot.area.x0, slot.area.x1);
                let index = members
                    .partition_point(|(column, _)| column.end < center)
                    .min(members.len() - 1);
                if let Some((_, column)) = members.get_mut(index) {
                    column.push(slot);
                }
            }
            if self.is_rtl {
                members.reverse();
            }
            let column_bounds = |slots: &[Slot]| -> Option<(f32, f32)> {
                let mut top = f32::INFINITY;
                let mut bottom = f32::NEG_INFINITY;
                for slot in slots {
                    top = top.min(slot.area.y0);
                    bottom = bottom.max(slot.area.y1);
                }
                (top <= bottom).then_some((top, bottom))
            };
            let (main_top, main_height) = members
                .iter()
                .filter(|(column, _)| width(column) > self.tuning.sidebar_width * widest)
                .filter_map(|(_, slots)| column_bounds(slots))
                .fold((f32::INFINITY, 0.0_f32), |(top, max_h), (y0, y1)| {
                    (top.min(y0), max_h.max(y1 - y0))
                });
            let first_main_idx = members
                .iter()
                .position(|(column, _)| width(column) > self.tuning.sidebar_width * widest)
                .unwrap_or(members.len());
            let mut main = Vec::new();
            let mut side = Vec::new();
            for (idx, (column, slots)) in members.into_iter().enumerate() {
                let is_wide = width(&column) > self.tuning.sidebar_width * widest;
                // Keep a leading narrow column before the main column when it aligns with the
                // main content top and spans a comparable height; shorter callout sidebars stay
                // deferred to `Part::Sidebar`.
                let is_primary_leading = idx < first_main_idx
                    && main_height > 0.0
                    && column_bounds(&slots).is_some_and(|(y0, y1)| {
                        (y0 - main_top).abs() <= 2.0 * self.size && (y1 - y0) >= 0.75 * main_height
                    });
                if is_wide || is_primary_leading {
                    main.push((column, slots));
                } else {
                    side.push((column, slots));
                }
            }
            for (_, slots) in main {
                self.divide(slots, depth + 1, parts, cancel)?;
            }
            for (_, slots) in side {
                parts.push((Part::Sidebar, self.sort_rows(slots)));
            }
        }
        Ok(())
    }

    fn min_gap(&self) -> f32 {
        self.tuning.column_gap * self.size
    }

    fn cover(&self, slots: &[Slot]) -> Cover {
        let mut cover = Cover::default();
        for slot in slots {
            let span = Span {
                start: slot.area.x0,
                end: slot.area.x1,
                lines: slot.lines,
                width: slot.width,
            };
            cover.add(span, self.min_gap());
        }
        cover
    }

    fn columns(&self, cover: &Cover) -> Vec<Span> {
        cover.columns(|span| {
            span.lines >= self.tuning.column_min_lines
                && span.line_width() >= self.tuning.column_min_width
        })
    }

    /// Joins neighboring bands as long as the gaps between their columns stay open.
    fn groups(&self, slots: Vec<Slot>, cancel: &CancelToken) -> Result<Vec<Group>, Cancelled> {
        let mut groups: Vec<Group> = Vec::new();
        for band in self.bands(slots) {
            cancel.check()?;
            let (top, bottom) = band
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), slot| {
                    (t.min(slot.area.y0), b.max(slot.area.y1))
                });
            let cover = self.cover(&band);
            let next = Group {
                has_columns: self.columns(&cover).len() >= 2,
                slots: band,
                cover,
                top,
                bottom,
            };
            let joined = groups.last().and_then(|last| self.join(last, &next));
            match (groups.last_mut(), joined) {
                (Some(last), Some(cover)) => {
                    last.cover = cover;
                    last.top = last.top.min(next.top);
                    last.bottom = last.bottom.max(next.bottom);
                    last.has_columns |= next.has_columns;
                    last.slots.extend(next.slots);
                }
                _ => groups.push(next),
            }
        }
        Ok(groups)
    }

    /// Returns the common cover of two groups if they share their columns.
    fn join(&self, last: &Group, next: &Group) -> Option<Cover> {
        let cover = last.cover.union(&next.cover, self.min_gap());
        if !last.has_columns && !next.has_columns {
            return Some(cover);
        }
        // Keep standalone single-column headers, dates, or notes apart from a multi-column region
        // when separated by a distinct vertical gap.
        let vertical_gap = next.top - last.bottom;
        if (!last.has_columns || !next.has_columns) && vertical_gap > 2.5 * self.size {
            return None;
        }
        // Lines that are set apart from each other, as in a letterhead, start no columns.
        let can_start = last.has_columns || last.cover.spans().len() == 1;
        (can_start && self.columns(&cover).len() >= 2).then_some(cover)
    }

    /// Splits blocks wherever a horizontal line passes between them.
    fn bands(&self, mut slots: Vec<Slot>) -> Vec<Vec<Slot>> {
        slots.sort_by(|a, b| a.area.y0.total_cmp(&b.area.y0));
        let mut bands: Vec<Vec<Slot>> = Vec::new();
        let mut bottom = f32::NEG_INFINITY;
        for slot in slots {
            let is_below = slot.area.y0 >= bottom - self.tuning.band_overlap * slot.size;
            bottom = bottom.max(slot.area.y1);
            match bands.last_mut() {
                Some(band) if !is_below => band.push(slot),
                _ => bands.push(vec![slot]),
            }
        }
        bands
    }

    /// Orders blocks of one column: from top to bottom, and side by side along the line.
    fn sort_rows(&self, mut slots: Vec<Slot>) -> Vec<Slot> {
        slots.sort_by(|a, b| a.area.y0.total_cmp(&b.area.y0));
        let mut sorted = Vec::with_capacity(slots.len());
        let mut row: Vec<Slot> = Vec::new();
        // Extent of the first block of the row.
        let mut extent = (0.0, 0.0);
        for slot in slots {
            let own = (slot.area.y0, slot.area.y1);
            let smaller = slot.area.height().min(extent.1 - extent.0);
            if row.is_empty() || shared(extent, own) < 0.5 * smaller || smaller <= 0.0 {
                self.finish_row(&mut row, &mut sorted);
                extent = own;
            }
            row.push(slot);
        }
        self.finish_row(&mut row, &mut sorted);
        sorted
    }

    /// Moves a row, which is sorted from top to bottom, to the end of `sorted`.
    fn finish_row(&self, row: &mut Vec<Slot>, sorted: &mut Vec<Slot>) {
        if row.len() > 1 {
            let mut cover = Cover::default();
            for slot in row.iter() {
                cover.add(Span::new(slot.area.x0, slot.area.x1), 0.0);
            }
            let count = cover.spans().len();
            let stack_of = |slot: &Slot| {
                let stack = cover
                    .spans()
                    .partition_point(|span| span.end < slot.area.x1);
                if self.is_rtl {
                    count - stack.min(count)
                } else {
                    stack
                }
            };
            row.sort_by_key(stack_of);
            // Within each stack, horizontally adjacent blocks that share vertical extent (e.g.
            // slightly touching bounding boxes on the same visual line) still sort across the line.
            for group in row.chunk_by_mut(|a, b| stack_of(a) == stack_of(b)) {
                if group.len() < 2 {
                    continue;
                }
                let mut start = 0;
                while start < group.len() {
                    let extent = (group[start].area.y0, group[start].area.y1);
                    let mut end = start + 1;
                    while end < group.len() {
                        let own = (group[end].area.y0, group[end].area.y1);
                        let smaller = group[end].area.height().min(extent.1 - extent.0);
                        if smaller > 0.0 && shared(extent, own) >= 0.5 * smaller {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    if end - start > 1 {
                        if self.is_rtl {
                            group[start..end].sort_by(|a, b| b.area.x1.total_cmp(&a.area.x1));
                        } else {
                            group[start..end].sort_by(|a, b| a.area.x0.total_cmp(&b.area.x0));
                        }
                    }
                    start = end;
                }
            }
        }
        sorted.append(row);
    }
}

/// Interleaves untagged and artifact slots into `tagged` near their visual positions so top page
/// numbers, banners, and untagged elements are not pushed to the end of a tagged page.
fn merge_extras_visually(tagged: Vec<Slot>, extras: Vec<Slot>, is_rtl: bool) -> Vec<Slot> {
    let min_y0 = tagged
        .iter()
        .map(|slot| slot.area.y0)
        .fold(f32::INFINITY, f32::min);
    let max_y1 = tagged
        .iter()
        .map(|slot| slot.area.y1)
        .fold(f32::NEG_INFINITY, f32::max);

    let mut placements: Vec<(usize, usize, Slot)> = Vec::with_capacity(extras.len());
    for (order_idx, extra) in extras.into_iter().enumerate() {
        let half_line = 0.5 * extra.size.max(1.0);
        let insert_at = if extra.area.y1 <= min_y0 + half_line || extra.area.y0 < min_y0 - half_line
        {
            0
        } else if extra.area.y0 >= max_y1 - half_line {
            tagged.len()
        } else {
            let is_after = |t: &Slot| {
                let min_h = t.area.height().min(extra.area.height());
                let same_row = min_h > 0.0
                    && shared((t.area.y0, t.area.y1), (extra.area.y0, extra.area.y1))
                        >= 0.5 * min_h;
                if same_row {
                    if is_rtl {
                        t.area.x1 < extra.area.x1
                    } else {
                        t.area.x0 > extra.area.x0
                    }
                } else {
                    t.area.y0 > extra.area.y0 + half_line
                }
            };
            let same_col = tagged.iter().position(|t| {
                shared((t.area.x0, t.area.x1), (extra.area.x0, extra.area.x1)) > 0.0 && is_after(t)
            });
            same_col
                .or_else(|| tagged.iter().position(is_after))
                .unwrap_or(tagged.len())
        };
        placements.push((insert_at, order_idx, extra));
    }
    placements.sort_by_key(|(pos, order_idx, _)| (*pos, *order_idx));

    let mut merged = Vec::with_capacity(tagged.len() + placements.len());
    let mut extras_iter = placements.into_iter().peekable();
    for (idx, slot) in tagged.into_iter().enumerate() {
        while let Some((_, _, extra)) = extras_iter.next_if(|(pos, _, _)| *pos <= idx) {
            merged.push(extra);
        }
        merged.push(slot);
    }
    merged.extend(extras_iter.map(|(_, _, extra)| extra));
    merged
}

/// Decides for each block of text what it is.
fn set_roles(regions: &mut [Region], tags: Option<&Tags>, body_size: f32, tuning: &Tuning) {
    let is_large = |text: &RawText| {
        text.lines.len() <= tuning.heading_lines && text.size() >= tuning.heading_size * body_size
    };
    let bodies = || {
        regions
            .iter()
            .filter(|region| region.part == Part::Body)
            .flat_map(|region| &region.blocks)
            .filter_map(RawBlock::as_text)
    };
    let sizes: BTreeSet<i32> = bodies()
        .filter(|text| is_large(text))
        .map(|text| size_key(text.size()))
        .collect();
    let (heavy, all) = bodies()
        .flat_map(|text| &text.lines)
        .fold((0, 0), |(heavy, all), line| {
            let count = line.chars.len();
            (heavy + if line.is_bold() { count } else { 0 }, all + count)
        });
    let bold_is_rare = 2 * heavy < all;
    // Level 1 is the largest size.
    let level = |size: f32| {
        let larger = sizes.range(size_key(size) + 1..).count();
        u8::try_from(larger + 1).map_or(MAX_LEVEL, |level| level.min(MAX_LEVEL))
    };
    let role_of = |part: Part, node: u32, text: &RawText| {
        let tagged = tags.and_then(|tags| tags.text_role(node));
        match part {
            Part::Header => TextRole::Header,
            Part::Footer => TextRole::Footer,
            Part::Footnotes => TextRole::Footnote,
            Part::Sidebar => TextRole::Sidebar,
            Part::Body if tagged.is_some() => tagged.unwrap_or_default(),
            // The tags say that it is ordinary text.
            Part::Body if tags.is_some() && node != 0 => TextRole::Body,
            Part::Body if is_large(text) => TextRole::Heading(level(text.size())),
            Part::Body if bold_is_rare && is_bold_heading(text, tuning) => {
                TextRole::Heading(level(0.0))
            }
            Part::Body => plain_role(text),
        }
    };
    for region in regions.iter_mut() {
        for block in &mut region.blocks {
            let node = block.node;
            if let Some(text) = block.as_text_mut() {
                text.role = role_of(region.part, node, text);
            }
        }
    }
}

/// Returns `true` for a few bold lines that do not end like a sentence.
fn is_bold_heading(text: &RawText, tuning: &Tuning) -> bool {
    text.lines.len() <= tuning.heading_lines
        && text.lines.iter().all(|line| line.is_bold())
        && text
            .lines
            .last()
            .and_then(|line| line.letters().next_back())
            .is_some_and(|last| !matches!(last, '.' | ',' | ':' | ';'))
}

/// Returns the role of text that is no heading, from how it starts and its font.
fn plain_role(text: &RawText) -> TextRole {
    /// Letters read to recognize a caption.
    const LONGEST_START: usize = 16;
    let Some(first) = text.lines.first() else {
        return TextRole::Body;
    };
    let start: String = first.letters().take(LONGEST_START).collect();
    let mut words = start.split_whitespace();
    let is_label = words.next().is_some_and(|word| {
        ["figure", "fig.", "table", "listing", "chart", "plate"]
            .iter()
            .any(|label| word.eq_ignore_ascii_case(label))
    });
    if is_label
        && words
            .next()
            .is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit()))
    {
        return TextRole::Caption;
    }
    let is_code = text
        .lines
        .iter()
        .flat_map(|line| &line.chars)
        .all(|raw| raw.ch.style.contains(Style::MONOSPACE));
    if is_code {
        TextRole::Code
    } else if list_marker(first.letters()).is_some() {
        TextRole::ListItem
    } else {
        TextRole::Body
    }
}

/// Puts each vector before the first block that was painted after it.
fn insert_vectors(regions: &mut Vec<Region>, vectors: Vec<RawBlock>) {
    if vectors.is_empty() {
        return;
    }
    if regions.is_empty() {
        regions.push(Region {
            part: Part::Body,
            blocks: Vec::new(),
        });
    }
    // The greatest number up to each block, which grows from block to block.
    let mut latest = Vec::new();
    for block in regions.iter().flat_map(|region| &region.blocks) {
        latest.push(block.seq.max(latest.last().copied().unwrap_or(0)));
    }
    let mut vectors: Vec<(usize, RawBlock)> = vectors
        .into_iter()
        .map(|vector| (latest.partition_point(|seq| *seq <= vector.seq), vector))
        .collect();
    vectors.sort_by_key(|(place, vector)| (*place, vector.seq));
    let mut vectors = vectors.into_iter().peekable();
    let mut place = 0;
    for region in regions.iter_mut() {
        let blocks = std::mem::take(&mut region.blocks);
        for block in blocks {
            while let Some((_, vector)) = vectors.next_if(|(before, _)| *before <= place) {
                region.blocks.push(vector);
            }
            region.blocks.push(block);
            place += 1;
        }
    }
    if let Some(last) = regions.last_mut() {
        last.blocks.extend(vectors.map(|(_, vector)| vector));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VectorBlock;
    use rupdf_core::ColorRgba8;

    const PAGE: Rect = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: 600.0,
        y1: 800.0,
    };

    /// Makes a slot of body text whose lines are 12 points high.
    fn text_slot(index: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> Slot {
        let lines = ((y1 - y0) / 12.0).round().max(1.0);
        Slot {
            index,
            area: Rect::new(x0, y0, x1, y1),
            lines: lines as usize,
            width: lines * (x1 - x0) / 10.0,
            size: 10.0,
            is_image: false,
            node: 0,
            seq: index as u32,
            part: Part::Body,
        }
    }

    fn order(slots: &[Slot], is_rtl: bool) -> Vec<(Part, Vec<usize>)> {
        let options = StextOptions::default();
        let page = Page {
            bounds: PAGE,
            rules: &[],
            tags: None,
            options: &options,
            use_stream: false,
        };
        let layout = Layout {
            size: 10.0,
            is_rtl,
            tuning: &options.tuning,
        };
        layout
            .sort_page(slots, &page, &CancelToken::new())
            .expect("not cancelled")
            .into_iter()
            .filter(|(_, slots)| !slots.is_empty())
            .map(|(part, slots)| (part, slots.iter().map(|slot| slot.index).collect()))
            .collect()
    }

    #[test]
    fn columns_are_read_one_after_another() {
        // A title, two columns whose blocks are staggered, and a full line below them.
        let slots = [
            text_slot(0, 50.0, 50.0, 550.0, 74.0),
            text_slot(1, 310.0, 100.0, 550.0, 250.0),
            text_slot(2, 50.0, 100.0, 290.0, 300.0),
            text_slot(3, 50.0, 312.0, 290.0, 500.0),
            text_slot(4, 310.0, 262.0, 550.0, 500.0),
            text_slot(5, 50.0, 520.0, 550.0, 560.0),
        ];
        assert_eq!(
            order(&slots, false),
            [
                (Part::Body, vec![0]),
                (Part::Body, vec![2, 3]),
                (Part::Body, vec![1, 4]),
                (Part::Body, vec![5]),
            ]
        );
        let flat: Vec<usize> = order(&slots, true).into_iter().flat_map(|p| p.1).collect();
        assert_eq!(flat, [0, 1, 4, 2, 3, 5]);
    }

    #[test]
    fn narrow_columns_are_sidebars() {
        let slots = [
            text_slot(0, 50.0, 100.0, 170.0, 300.0),
            text_slot(1, 200.0, 100.0, 550.0, 500.0),
        ];
        assert_eq!(
            order(&slots, false),
            [(Part::Body, vec![1]), (Part::Sidebar, vec![0])]
        );
    }

    #[test]
    fn full_height_leading_narrow_column_precedes_main_column() {
        let slots = [
            text_slot(0, 50.0, 100.0, 180.0, 480.0),
            text_slot(1, 210.0, 100.0, 550.0, 500.0),
        ];
        assert_eq!(
            order(&slots, false),
            [(Part::Body, vec![0]), (Part::Body, vec![1])]
        );
    }

    #[test]
    fn a_letterhead_is_read_from_top_to_bottom() {
        let slots = [
            text_slot(0, 400.0, 50.0, 550.0, 62.0),
            text_slot(1, 50.0, 100.0, 200.0, 136.0),
            text_slot(2, 50.0, 150.0, 550.0, 500.0),
        ];
        assert_eq!(order(&slots, false), [(Part::Body, vec![0, 1, 2])]);
    }

    #[test]
    fn page_numbers_and_running_titles_are_margins() {
        let options = StextOptions::default();
        let page = Page {
            bounds: PAGE,
            rules: &[],
            tags: None,
            options: &options,
            use_stream: false,
        };
        let mut slots = [
            text_slot(0, 50.0, 30.0, 200.0, 42.0),
            text_slot(1, 50.0, 100.0, 550.0, 700.0),
            text_slot(2, 290.0, 760.0, 310.0, 772.0),
        ];
        find_margins(&mut slots, &page, 10.0);
        let parts: Vec<Part> = slots.iter().map(|slot| slot.part).collect();
        assert_eq!(parts, [Part::Header, Part::Body, Part::Footer]);
        // Without other content there is nothing to stand apart from.
        let mut alone = [text_slot(0, 50.0, 30.0, 200.0, 42.0)];
        find_margins(&mut alone, &page, 10.0);
        assert_eq!(alone[0].part, Part::Body);
    }

    #[test]
    fn vectors_keep_their_place_in_painting_order() {
        let block = |seq: u32, is_stroked: bool| RawBlock {
            content: RawContent::Vector(VectorBlock {
                is_stroked,
                is_rectangle: false,
                color: ColorRgba8::BLACK,
            }),
            bbox: PAGE,
            node: 0,
            seq,
        };
        let mut regions = vec![
            Region {
                part: Part::Body,
                blocks: vec![block(4, false), block(2, false)],
            },
            Region {
                part: Part::Footer,
                blocks: vec![block(8, false)],
            },
        ];
        insert_vectors(
            &mut regions,
            vec![block(9, true), block(1, true), block(5, true)],
        );
        let order: Vec<Vec<u32>> = regions
            .iter()
            .map(|region| region.blocks.iter().map(|block| block.seq).collect())
            .collect();
        assert_eq!(order, [vec![1, 4, 2], vec![5, 8, 9]]);
    }

    #[test]
    fn top_right_date_above_two_columns_precedes_both_columns() {
        let slots = [
            text_slot(0, 420.0, 40.0, 550.0, 52.0),
            text_slot(1, 50.0, 100.0, 280.0, 400.0),
            text_slot(2, 310.0, 100.0, 550.0, 400.0),
        ];
        assert_eq!(
            order(&slots, false),
            [
                (Part::Body, vec![0]),
                (Part::Body, vec![1]),
                (Part::Body, vec![2]),
            ]
        );
    }

    #[test]
    fn touching_blocks_on_same_row_sort_left_to_right() {
        let slots = [
            // Right block sits 0.5 pt higher than left block and touches at x = 200.
            text_slot(0, 200.0, 100.0, 350.0, 112.0),
            text_slot(1, 50.0, 100.5, 200.0, 112.5),
        ];
        assert_eq!(order(&slots, false), [(Part::Body, vec![1, 0])]);
    }

    fn raw_line(seq: u32, x0: f32, x1: f32, y: f32, size: f32) -> RawLine {
        RawLine {
            chars: Vec::new(),
            frame: crate::frame::Frame::HORIZONTAL,
            is_vertical: false,
            u0: x0,
            u1: x1,
            v: y,
            size,
            bbox: Rect::new(x0, y - size, x1, y + 0.2 * size),
            is_rtl: false,
            node: 0,
            seq,
        }
    }

    #[test]
    fn prefer_stream_order_ignores_running_header_and_footer_jumps() {
        // Main body flows downward; running footer and running header are painted last,
        // creating large upward jumps into the top/bottom 8% margin bands.
        let mut lines = Vec::new();
        for i in 0..8_u32 {
            lines.push(raw_line(i, 72.0, 520.0, 120.0 + i as f32 * 40.0, 10.0));
        }
        // Bottom page number in bottom 8% (>= 736), then top running header in top 8% (<= 64).
        lines.push(raw_line(8, 290.0, 310.0, 770.0, 9.0));
        lines.push(raw_line(9, 72.0, 260.0, 36.0, 9.0));
        assert!(
            prefer_stream_order(&lines, PAGE, &[]),
            "header/footer margin jumps should not reject painting order"
        );
    }

    #[test]
    fn prefer_stream_order_ignores_narrow_sidenote_and_single_body_jump() {
        // Body column at x = 140..540 flows downward; narrow marginal side-notes in the outer
        // left margin (x = 20..100) are painted out of vertical order, plus one isolated body jump.
        let mut lines = Vec::new();
        for i in 0..10_u32 {
            lines.push(raw_line(i, 140.0, 540.0, 110.0 + i as f32 * 45.0, 10.0));
        }
        // Narrow marginal side-notes jumping backward in the outer left margin.
        lines.push(raw_line(10, 20.0, 96.0, 180.0, 9.0));
        lines.push(raw_line(11, 20.0, 92.0, 120.0, 9.0));
        assert!(
            prefer_stream_order(&lines, PAGE, &[]),
            "narrow outer-margin side-note jumps should keep painting order"
        );

        // One isolated backward jump inside the body on a 12-line page also stays in stream order.
        lines.push(raw_line(12, 140.0, 320.0, 160.0, 10.0));
        lines.push(raw_line(13, 140.0, 540.0, 620.0, 10.0));
        assert!(
            prefer_stream_order(&lines, PAGE, &[]),
            "a single isolated body jump should not reject painting order"
        );
    }

    #[test]
    fn prefer_stream_order_rejects_chaotic_multicolumn_backward_jumps() {
        // Two wide body columns jumping repeatedly backward from right column to left column.
        let lines = vec![
            raw_line(0, 320.0, 550.0, 120.0, 10.0),
            raw_line(1, 320.0, 550.0, 360.0, 10.0),
            raw_line(2, 50.0, 280.0, 120.0, 10.0), // major backward wrong-column jump #1
            raw_line(3, 50.0, 280.0, 360.0, 10.0),
            raw_line(4, 320.0, 550.0, 420.0, 10.0),
            raw_line(5, 320.0, 550.0, 680.0, 10.0),
            raw_line(6, 50.0, 280.0, 420.0, 10.0), // major backward wrong-column jump #2
            raw_line(7, 50.0, 280.0, 680.0, 10.0),
            raw_line(8, 50.0, 280.0, 200.0, 10.0), // major backward same-column jump #3
        ];
        assert!(
            !prefer_stream_order(&lines, PAGE, &[]),
            "repeated multi-column backward jumps must switch to layout order"
        );
    }

    #[test]
    fn prefer_stream_order_keeps_clean_forward_multicolumn_stream() {
        // Three columns painted cleanly left-to-right, top-to-bottom.
        let lines = vec![
            raw_line(0, 40.0, 190.0, 120.0, 10.0),
            raw_line(1, 40.0, 190.0, 300.0, 10.0),
            raw_line(2, 220.0, 370.0, 120.0, 10.0),
            raw_line(3, 220.0, 370.0, 300.0, 10.0),
            raw_line(4, 400.0, 550.0, 120.0, 10.0),
            raw_line(5, 400.0, 550.0, 300.0, 10.0),
        ];
        assert!(
            prefer_stream_order(&lines, PAGE, &[]),
            "clean forward column-by-column streams should keep painting order"
        );
    }
}
