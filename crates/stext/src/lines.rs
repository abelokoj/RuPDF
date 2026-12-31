//! Puts characters together into lines and adds the spaces that only show as gaps.

use std::cmp::Reverse;
use std::ops::Range;

use rupdf_core::text::visual_order;
use rupdf_core::{CancelToken, Cancelled, Rect};

use crate::frame::{Extent, Frame, shared};
use crate::letters::{is_ideographic, is_rtl};
use crate::raw::{RawChar, RawLine};
use crate::tags::Tags;
use crate::{StextOptions, Style, Tuning, bidi};

/// Directions told apart on one page; further ones join the closest.
const MAX_DIRECTIONS: usize = 256;
/// Rows and lines that a run is compared with. Real pages need two or three.
const MAX_COMPARED: usize = 16;
/// Part of an em above and below the baseline where most of a letter is.
const BODY_ABOVE: f32 = 0.7;
const BODY_BELOW: f32 = 0.2;

/// How lines are built.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LineRules<'page> {
    pub(crate) options: &'page StextOptions,
    /// Keeps content of different structure elements apart when present.
    pub(crate) tags: Option<&'page Tags>,
}

/// Characters painted one after another along one baseline.
#[derive(Debug, Clone)]
struct Run {
    chars: Range<usize>,
    u0: f32,
    u1: f32,
    v: f32,
    size: f32,
    node: u32,
    is_blank: bool,
}

/// Characters that move together when the line is sorted.
#[derive(Debug, Clone)]
struct Cluster {
    chars: Range<usize>,
    u0: f32,
    u1: f32,
    size: f32,
    /// First non-whitespace character of the cluster, or its first character if all are spaces.
    first: char,
    /// Whether every character in the cluster is whitespace.
    is_blank: bool,
}

impl Cluster {
    fn is_space(&self) -> bool {
        self.is_blank
    }
}

/// Reusable scratch buffers for line tracking and measurement.
#[derive(Default)]
struct LineScratch {
    gaps: Vec<f32>,
    sizes: Vec<f32>,
    baselines: Vec<f32>,
    cluster_spans: Vec<Range<usize>>,
}

/// A vertical column gutter detected across runs before line splitting.
#[derive(Debug, Clone, Copy)]
struct ColumnGutter {
    u0: f32,
    u1: f32,
    v_min: f32,
    v_max: f32,
}

/// Groups characters, given in painting order, into lines.
pub(crate) fn build(
    chars: &[RawChar],
    rules: LineRules<'_>,
    cancel: &CancelToken,
) -> Result<Vec<RawLine>, Cancelled> {
    let mut lines = Vec::new();
    let mut scratch = LineScratch::default();
    for direction in split_directions(chars, rules) {
        cancel.check()?;
        let gutters = if rules.tags.is_none() {
            find_column_gutters(
                chars,
                direction.frame,
                &direction.runs,
                direction.is_vertical,
            )
        } else {
            Vec::new()
        };
        for row in split_rows(direction.runs, direction.is_vertical, &rules.options.tuning) {
            cancel.check()?;
            for layer in split_layers(row, &rules.options.tuning, &gutters) {
                add_lines(
                    chars,
                    &layer,
                    &direction.frame,
                    rules,
                    &gutters,
                    &mut scratch,
                    &mut lines,
                );
            }
        }
    }
    Ok(lines)
}

/// Detects persistent vertical column gutters between wide multi-row prose columns before lines
/// are formed so narrow inter-column gutters (e.g. `1.2–1.9 em` with trailing spaces) never glue
/// adjacent columns into a single line.
fn find_column_gutters(
    chars: &[RawChar],
    frame: Frame,
    runs: &[Run],
    is_vertical: bool,
) -> Vec<ColumnGutter> {
    const MIN_GUTTER_ROWS: usize = 6;
    const MIN_GUTTER_EM: f32 = 0.9;
    const MIN_SIDE_EM: f32 = 12.0;

    if is_vertical || runs.len() < MIN_GUTTER_ROWS {
        return Vec::new();
    }
    let mut sizes: Vec<f32> = runs
        .iter()
        .filter(|r| !r.is_blank && r.size > 0.0)
        .map(|r| r.size)
        .collect();
    if sizes.len() < MIN_GUTTER_ROWS {
        return Vec::new();
    }
    let mid = sizes.len() / 2;
    let body_size = *sizes.select_nth_unstable_by(mid, f32::total_cmp).1;
    let (min_u, max_u) = runs
        .iter()
        .filter(|r| !r.is_blank)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), r| {
            (lo.min(r.u0), hi.max(r.u1))
        });
    let total_u = max_u - min_u;
    if !total_u.is_finite() || total_u < (2.0 * MIN_SIDE_EM + MIN_GUTTER_EM) * body_size {
        return Vec::new();
    }

    let min_gap = MIN_GUTTER_EM * body_size;
    // Split each body-sized run into visual non-whitespace sub-spans whenever consecutive
    // non-space clusters are separated by at least `min_gap`. Tight inter-column gutters
    // (<= `run_gap`, or narrowed by a trailing space glyph) can merge two columns into one `Run`
    // during `split_directions`, so scanning inside runs exposes the true visual gutter.
    let mut body_runs: Vec<(f32, f32, f32)> = Vec::new();
    for run in runs {
        if run.is_blank || run.size < 0.7 * body_size || run.size > 1.6 * body_size {
            continue;
        }
        let mut cur_u0 = f32::INFINITY;
        let mut cur_u1 = f32::NEG_INFINITY;
        let mut idx = run.chars.start;
        while idx < run.chars.end {
            let cluster = cluster_at(chars, idx);
            idx = cluster.end;
            let is_space = chars
                .get(cluster.clone())
                .is_none_or(|slice| slice.iter().all(|raw| raw.ch.c.is_whitespace()));
            if is_space {
                continue;
            }
            let (u0, u1) = advance_of(chars, &cluster, frame);
            if !u0.is_finite() || !u1.is_finite() {
                continue;
            }
            if cur_u1.is_finite() && (u0 - cur_u1 >= min_gap || cur_u0 - u1 >= min_gap) {
                body_runs.push((run.v, cur_u0, cur_u1));
                cur_u0 = u0;
                cur_u1 = u1;
            } else {
                cur_u0 = cur_u0.min(u0);
                cur_u1 = cur_u1.max(u1);
            }
        }
        if cur_u0.is_finite() && cur_u1.is_finite() {
            body_runs.push((run.v, cur_u0, cur_u1));
        }
    }
    if body_runs.len() < 2 * MIN_GUTTER_ROWS {
        return Vec::new();
    }
    body_runs.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));

    // Group into approximate rows by baseline `v`.
    let mut rows: Vec<(f32, Vec<(f32, f32)>)> = Vec::new();
    for (v, u0, u1) in body_runs {
        if let Some((row_v, spans)) = rows.last_mut()
            && (v - *row_v).abs() <= 0.5 * body_size
        {
            spans.push((u0, u1));
        } else {
            rows.push((v, vec![(u0, u1)]));
        }
    }
    let bucket_step = (0.5 * body_size).max(1.0);
    let mut buckets: Vec<(i32, usize, f32)> = Vec::new();
    for (_, spans) in &mut rows {
        if spans.len() < 2 {
            continue;
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut right_edge = spans[0].1;
        for &(u0, u1) in &spans[1..] {
            if u0 - right_edge >= min_gap {
                let gx = f32::midpoint(right_edge, u0);
                let key = (gx / bucket_step).round() as i32;
                if let Some(entry) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
                    entry.1 += 1;
                    entry.2 += gx;
                } else {
                    buckets.push((key, 1, gx));
                }
            }
            right_edge = right_edge.max(u1);
        }
    }
    buckets.sort_by_key(|b| Reverse(b.1));

    let min_side = MIN_SIDE_EM * body_size;
    let mut gutters: Vec<ColumnGutter> = Vec::new();
    for (_, count, sum_gx) in buckets {
        if count < MIN_GUTTER_ROWS {
            break;
        }
        let gx = sum_gx / count as f32;
        if gutters
            .iter()
            .any(|g| gx >= g.u0 - body_size && gx <= g.u1 + body_size)
        {
            continue;
        }
        let mut split_rows_count = 0_usize;
        let mut v_min = f32::INFINITY;
        let mut v_max = f32::NEG_INFINITY;
        let mut left_min = f32::INFINITY;
        let mut left_max = f32::NEG_INFINITY;
        let mut right_min = f32::INFINITY;
        let mut right_max = f32::NEG_INFINITY;
        for (v, spans) in &rows {
            if spans.iter().any(|&(u0, u1)| u0 < gx && u1 > gx) {
                continue;
            }
            let (mut l0, mut l1, mut has_l) = (f32::INFINITY, f32::NEG_INFINITY, false);
            let (mut r0, mut r1, mut has_r) = (f32::INFINITY, f32::NEG_INFINITY, false);
            for &(u0, u1) in spans {
                if u1 <= gx {
                    l0 = l0.min(u0);
                    l1 = l1.max(u1);
                    has_l = true;
                } else if u0 >= gx {
                    r0 = r0.min(u0);
                    r1 = r1.max(u1);
                    has_r = true;
                }
            }
            if has_l && has_r && r0 - l1 >= min_gap {
                split_rows_count += 1;
                v_min = v_min.min(*v);
                v_max = v_max.max(*v);
                left_min = left_min.min(l0);
                left_max = left_max.max(l1);
                right_min = right_min.min(r0);
                right_max = right_max.max(r1);
            }
        }
        if split_rows_count < MIN_GUTTER_ROWS
            || left_max - left_min < min_side
            || right_max - right_min < min_side
            || right_min - left_max < min_gap
        {
            continue;
        }
        let band_crossings = rows
            .iter()
            .filter(|(v, spans)| {
                *v >= v_min && *v <= v_max && spans.iter().any(|&(u0, u1)| u0 < gx && u1 > gx)
            })
            .count();
        if band_crossings <= 1 && band_crossings * 10 <= split_rows_count {
            gutters.push(ColumnGutter {
                u0: left_max,
                u1: right_min,
                v_min,
                v_max,
            });
        }
    }
    gutters
}

/// Returns `true` when joining `left_u1` to `right_u0` at baseline `v` would bridge a detected
/// vertical column gutter.
fn crosses_gutter(
    left_u1: f32,
    right_u0: f32,
    v: f32,
    size: f32,
    gutters: &[ColumnGutter],
) -> bool {
    gutters.iter().any(|g| {
        v >= g.v_min - size
            && v <= g.v_max + size
            && left_u1 <= g.u0 + 0.25 * size
            && right_u0 >= g.u1 - 0.25 * size
    })
}

/// Runs of text that all advance in one direction.
struct Direction {
    frame: Frame,
    is_vertical: bool,
    runs: Vec<Run>,
}

fn split_directions(chars: &[RawChar], rules: LineRules<'_>) -> Vec<Direction> {
    let tuning = &rules.options.tuning;
    let mut directions: Vec<Direction> = Vec::new();
    let mut current = 0;
    let mut node = (0, 0);
    let mut start = 0;
    while start < chars.len() {
        let cluster = cluster_at(chars, start);
        let Some(first) = chars.get(start) else {
            break;
        };
        start = cluster.end;
        let fits = |known: &Direction| {
            known.is_vertical == first.is_vertical
                && known.frame.is_parallel(first.frame, tuning.direction_sine)
        };
        if !directions.get(current).is_some_and(fits) {
            current = match directions.iter().position(fits) {
                Some(index) => index,
                None if directions.len() < MAX_DIRECTIONS => {
                    directions.push(Direction {
                        frame: first.frame,
                        is_vertical: first.is_vertical,
                        runs: Vec::new(),
                    });
                    directions.len() - 1
                }
                None => closest(&directions, first),
            };
        }
        let Some(direction) = directions.get_mut(current) else {
            continue;
        };
        if node.0 != first.node {
            node = (
                first.node,
                rules.tags.map_or(0, |tags| tags.block_node(first.node)),
            );
        }
        let (u0, u1) = advance_of(chars, &cluster, direction.frame);
        let is_blank = chars
            .get(cluster.clone())
            .is_none_or(|slice| slice.iter().all(|raw| raw.ch.c.is_whitespace()));
        let run = Run {
            u0,
            u1,
            v: direction.frame.v(first.pen),
            size: first.ch.size,
            node: node.1,
            is_blank,
            chars: cluster,
        };
        match direction.runs.last_mut() {
            Some(last) if continues(chars, last, &run, direction.frame, tuning) => {
                last.chars.end = run.chars.end;
                if last.is_blank == run.is_blank {
                    (last.u0, last.u1) = (last.u0.min(run.u0), last.u1.max(run.u1));
                } else if last.is_blank {
                    // Spaces do not count for the extent of a run.
                    (last.u0, last.u1, last.is_blank) = (run.u0, run.u1, false);
                }
            }
            _ => direction.runs.push(run),
        }
    }
    directions
}

/// Returns the characters of the cluster that starts at `start`.
fn cluster_at(chars: &[RawChar], start: usize) -> Range<usize> {
    let more = chars
        .iter()
        .skip(start + 1)
        .take_while(|raw| !raw.starts)
        .count();
    start..start + 1 + more
}

/// Returns the smallest and largest `u` that the pen reaches in a cluster.
fn advance_of(chars: &[RawChar], cluster: &Range<usize>, frame: Frame) -> (f32, f32) {
    chars
        .get(cluster.clone())
        .unwrap_or_default()
        .iter()
        .flat_map(|raw| [frame.u(raw.pen), frame.u(raw.end)])
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), u| {
            (low.min(u), high.max(u))
        })
}

fn closest(directions: &[Direction], raw: &RawChar) -> usize {
    let likeness = |known: &Direction| {
        let (a, b) = (known.frame.along, raw.frame.along);
        let same_mode = known.is_vertical == raw.is_vertical;
        a.x * b.x + a.y * b.y - if same_mode { 0.0 } else { 4.0 }
    };
    directions
        .iter()
        .enumerate()
        .max_by(|a, b| likeness(a.1).total_cmp(&likeness(b.1)))
        .map_or(0, |(index, _)| index)
}

/// Returns `true` when `next`, a single cluster, continues the run painted before it.
fn continues(chars: &[RawChar], run: &Run, next: &Run, frame: Frame, tuning: &Tuning) -> bool {
    if run.node != next.node
        || (run.size - next.size).abs() > 0.05 * run.size
        || (run.v - next.v).abs() > tuning.run_baseline_shift * run.size
    {
        return false;
    }
    let Some(last) = chars.get(run.chars.end.saturating_sub(1)) else {
        return false;
    };
    let (u0, u1) = (
        frame.u(last.pen).min(frame.u(last.end)),
        frame.u(last.pen).max(frame.u(last.end)),
    );
    let limits = -0.5 * run.size..=tuning.run_gap * run.size;
    let first = chars.get(next.chars.start).map_or(' ', |raw| raw.ch.c);
    let goes_left = is_rtl(first) || is_rtl(last.ch.c);
    limits.contains(&(next.u0 - u1)) || (goes_left && limits.contains(&(u0 - next.u1)))
}

/// Runs whose heights overlap.
struct Row {
    v: f32,
    size: f32,
    runs: Vec<Run>,
}

fn split_rows(mut runs: Vec<Run>, is_vertical: bool, tuning: &Tuning) -> Vec<Vec<Run>> {
    let body = |v: f32, size: f32| {
        if is_vertical {
            (v - 0.5 * size, v + 0.5 * size)
        } else {
            (v - BODY_ABOVE * size, v + BODY_BELOW * size)
        }
    };
    runs.sort_by(|a, b| a.v.total_cmp(&b.v));
    let mut rows: Vec<Row> = Vec::new();
    for run in runs {
        let mut best: Option<(f32, usize)> = None;
        for (index, row) in rows.iter().enumerate().rev().take(MAX_COMPARED) {
            let smaller = row.size.min(run.size);
            let larger = row.size.max(run.size);
            let row_chars: usize = row.runs.iter().map(|r| r.chars.len()).sum();
            let is_drop_cap = larger >= tuning.drop_cap_size * smaller && {
                let (large_len, small_len) = if row.size >= run.size {
                    (row_chars, run.chars.len())
                } else {
                    (run.chars.len(), row_chars)
                };
                // A genuine drop cap is a 1–2 char initial beside a multi-char line (aligned to
                // the top line and spanning down to subsequent lines), or an extreme display-size
                // contrast (>= 3.5x). Small 4–6 pt superscripts and subscripts next to 10–12 pt
                // prose remain eligible to join their host line.
                larger >= 3.5 * smaller || (large_len <= 2 && small_len >= 3)
            };
            if is_drop_cap {
                continue;
            }
            let height = (BODY_ABOVE + BODY_BELOW) * smaller;
            let share = shared(body(row.v, row.size), body(run.v, run.size)) / height;
            let script_overlap = !is_vertical && smaller <= tuning.script_size * larger && {
                let (small_v, small_len, main_v) = if run.size < row.size {
                    (run.v, run.chars.len(), row.v)
                } else {
                    (row.v, row_chars, run.v)
                };
                small_len <= 8
                    && small_v >= main_v - 0.85 * larger
                    && small_v <= main_v + 0.45 * larger
            };
            let min_share = if script_overlap {
                0.25_f32.min(tuning.row_overlap)
            } else {
                tuning.row_overlap
            };
            if share >= min_share && best.is_none_or(|(known, _)| share > known) {
                best = Some((share, index));
            }
        }
        match best.and_then(|(_, index)| rows.get_mut(index)) {
            Some(row) => {
                if run.size > row.size {
                    (row.v, row.size) = (run.v, run.size);
                }
                row.runs.push(run);
            }
            None => rows.push(Row {
                v: run.v,
                size: run.size,
                runs: vec![run],
            }),
        }
    }
    rows.into_iter().map(|row| row.runs).collect()
}

/// Splits a row where runs lie on top of each other, or far apart.
fn split_layers(mut row: Vec<Run>, tuning: &Tuning, gutters: &[ColumnGutter]) -> Vec<Vec<Run>> {
    row.sort_by(|a, b| a.u0.total_cmp(&b.u0));
    let mut layers: Vec<Vec<Run>> = Vec::new();
    // End of each layer, not counting spaces.
    let mut ends: Vec<f32> = Vec::new();
    for run in row {
        let width = run.u1 - run.u0;
        let allowed = (tuning.run_overlap * width).max(0.3 * run.size);
        let mut best: Option<(f32, usize)> = None;
        for (index, layer) in layers.iter().enumerate().rev().take(MAX_COMPARED) {
            let (Some(last), Some(end)) = (layer.last(), ends.get(index)) else {
                continue;
            };
            let gap = run.u0 - end;
            let size = run.size.max(last.size);
            let fits = last.node == run.node
                && gap >= -allowed
                && gap <= tuning.line_gap_with_space * size
                && !crosses_gutter(*end, run.u0, run.v, size, gutters);
            if fits && best.is_none_or(|(known, _)| gap.abs() < known) {
                best = Some((gap.abs(), index));
            }
        }
        match best {
            Some((_, index)) => {
                if let (Some(layer), Some(end)) = (layers.get_mut(index), ends.get_mut(index)) {
                    if !run.is_blank {
                        *end = end.max(run.u1);
                    }
                    layer.push(run);
                }
            }
            None => {
                ends.push(if run.is_blank { run.u0 } else { run.u1 });
                layers.push(vec![run]);
            }
        }
    }
    layers
}

/// Returns `true` for repeated leader characters (periods, middle dots, ellipses) used to join
/// entries with page numbers or prices in tables of contents and price lists.
const fn is_leader_char(c: char) -> bool {
    matches!(
        c,
        '.' | '\u{00B7}' | '\u{2024}' | '\u{2025}' | '\u{2026}' | '\u{2219}' | '\u{22C5}'
    )
}

/// Sorts the characters of a layer, splits it at wide gaps, and adds the lines.
fn add_lines(
    chars: &[RawChar],
    layer: &[Run],
    frame: &Frame,
    rules: LineRules<'_>,
    gutters: &[ColumnGutter],
    scratch: &mut LineScratch,
    lines: &mut Vec<RawLine>,
) {
    let tuning = &rules.options.tuning;
    let mut clusters: Vec<Cluster> = Vec::new();
    for run in layer {
        let mut start = run.chars.start;
        while start < run.chars.end {
            let range = cluster_at(chars, start);
            start = range.end;
            let Some(first) = chars.get(range.start) else {
                break;
            };
            let (u0, u1) = advance_of(chars, &range, *frame);
            let slice = chars.get(range.clone()).unwrap_or_default();
            let first_non_space = slice
                .iter()
                .map(|raw| raw.ch.c)
                .find(|c| !c.is_whitespace());
            clusters.push(Cluster {
                chars: range,
                u0,
                u1,
                size: first.ch.size,
                first: first_non_space.unwrap_or(first.ch.c),
                is_blank: first_non_space.is_none(),
            });
        }
    }
    clusters.sort_by(|a, b| a.u0.total_cmp(&b.u0));
    let node = layer.first().map_or(0, |run| run.node);
    let row_v = layer.first().map_or(0.0, |run| run.v);
    let mut piece: Vec<Cluster> = Vec::new();
    let mut spaces: Vec<Cluster> = Vec::new();
    // End of the last cluster that is not a space.
    let mut end: Option<(f32, f32)> = None;
    // Number of consecutive non-space leader characters at the end of `piece`.
    let mut trailing_leaders = 0_usize;
    let mut finish = |piece: &mut Vec<Cluster>| {
        lines.extend(make_line(chars, piece, *frame, node, rules, scratch));
        piece.clear();
    };
    let next_is_leader: Vec<bool> = {
        let mut flags = vec![false; clusters.len()];
        let mut next_leader = false;
        for (idx, cluster) in clusters.iter().enumerate().rev() {
            flags[idx] = next_leader;
            if !cluster.is_space() {
                next_leader = is_leader_char(cluster.first);
            }
        }
        flags
    };
    for (cluster, next_leader) in clusters.into_iter().zip(next_is_leader) {
        if cluster.is_space() {
            if end.is_some() {
                spaces.push(cluster);
            }
            continue;
        }
        if let Some((u1, size)) = end {
            let gap = cluster.u0 - u1;
            let current_is_leader = is_leader_char(cluster.first);
            // Keep spaced dot leaders (e.g. `Item . . . . 15`) on one line without bridging
            // unrelated prose columns that happen to end with a single sentence period.
            let leader_bridge = (trailing_leaders >= 1 && current_is_leader)
                || (current_is_leader && next_leader)
                || trailing_leaders >= 2;
            let limit = if !spaces.is_empty() || leader_bridge {
                tuning.line_gap_with_space
            } else {
                tuning.line_gap
            };
            if gap > limit * size.max(cluster.size)
                || crosses_gutter(u1, cluster.u0, row_v, size.max(cluster.size), gutters)
            {
                finish(&mut piece);
                spaces.clear();
                trailing_leaders = 0;
            } else if rules.options.preserve_whitespace {
                piece.append(&mut spaces);
            } else if let Some(space) = spaces.drain(..).next() {
                let zero_width_space = space.u1 <= space.u0;
                let is_visible = if zero_width_space {
                    gap >= 0.0
                } else {
                    gap >= tuning.spurious_space_gap * cluster.size
                };
                if is_visible {
                    piece.push(space);
                }
            }
        }
        if is_leader_char(cluster.first) {
            trailing_leaders += 1;
        } else {
            trailing_leaders = 0;
        }
        end = Some((
            end.filter(|_| !piece.is_empty())
                .map_or(cluster.u1, |(u1, _)| u1.max(cluster.u1)),
            cluster.size,
        ));
        piece.push(cluster);
    }
    finish(&mut piece);
}

/// Smallest median alphabetic gap, in em, that counts as intentional letter tracking.
const MIN_TRACKING: f32 = 0.08;
/// Greatest allowed spread between the lower quartile and median of alphabetic gaps for a line
/// to be treated as uniformly letter-spaced rather than separate narrow-column tokens.
const MAX_TRACKING_SPREAD: f32 = 0.08;
/// Extra gap, in em, required above a line's detected letter tracking to split words.
const TRACKED_WORD_MARGIN: f32 = 0.08;

/// Returns the extra gap allowance, in em, added to [`Tuning::space_gap`] for a tracked line.
///
/// Only triggers when neighboring alphabetic letters show consistent positive spacing in
/// `[MIN_TRACKING, tuning.max_tracking]`, avoiding false merges on normal prose, numeric strips,
/// or irregular multi-column rows.
fn tracking(clusters: &[Cluster], tuning: &Tuning, gaps: &mut Vec<f32>) -> f32 {
    if tuning.max_tracking <= 0.0 {
        return 0.0;
    }
    gaps.clear();
    for pair in clusters.windows(2) {
        if let [a, b] = pair
            && a.first.is_alphabetic()
            && b.first.is_alphabetic()
        {
            gaps.push((b.u0 - a.u1) / a.size.min(b.size));
        }
    }
    if gaps.len() < tuning.tracking_samples {
        return 0.0;
    }
    gaps.sort_by(f32::total_cmp);
    let q1 = gaps[gaps.len() / 4];
    let median = gaps[gaps.len() / 2];
    if median < MIN_TRACKING
        || median > tuning.max_tracking
        || q1 < 0.0
        || (median - q1) > MAX_TRACKING_SPREAD
    {
        return 0.0;
    }
    (median + TRACKED_WORD_MARGIN - tuning.space_gap).max(0.0)
}

/// Makes a line of clusters sorted by position, or `None` if there are none.
fn make_line(
    chars: &[RawChar],
    clusters: &[Cluster],
    frame: Frame,
    node: u32,
    rules: LineRules<'_>,
    scratch: &mut LineScratch,
) -> Option<RawLine> {
    let tuning = &rules.options.tuning;
    let first = chars.get(clusters.first()?.chars.start)?;
    let is_vertical = first.is_vertical;
    let spacing = tracking(clusters, tuning, &mut scratch.gaps);
    let needs_bidi = !is_vertical
        && clusters.iter().any(|c| {
            is_rtl(c.first)
                || chars
                    .get(c.chars.start)
                    .is_some_and(|raw| raw.ch.bidi_level > 0)
        });
    let mut line_chars: Vec<RawChar> = Vec::with_capacity(clusters.len());
    scratch.cluster_spans.clear();
    let mut previous: Option<&Cluster> = None;
    let mut u0 = f32::INFINITY;
    let mut u1 = f32::NEG_INFINITY;
    for cluster in clusters {
        u0 = u0.min(cluster.u0);
        u1 = u1.max(cluster.u1);
        if let Some(before) = previous.filter(|_| !rules.options.inhibit_spaces)
            && is_gap(
                chars,
                before,
                cluster,
                spacing,
                rules.options.preserve_whitespace,
                tuning,
            )
            && let Some(raw) = chars.get(before.chars.end - 1)
        {
            let start = line_chars.len();
            line_chars.push(space_after(raw, before.u1, cluster.u0, frame));
            if needs_bidi {
                scratch.cluster_spans.push(start..start + 1);
            }
        }
        let slice = chars.get(cluster.chars.clone())?;
        let start = line_chars.len();
        line_chars.extend_from_slice(slice);
        if needs_bidi {
            scratch.cluster_spans.push(start..line_chars.len());
        }
        previous = Some(cluster);
    }
    let is_line_rtl = if needs_bidi {
        put_in_reading_order(&mut line_chars, &scratch.cluster_spans)
    } else {
        false
    };
    let mut line = RawLine {
        frame,
        is_vertical,
        u0,
        u1,
        v: 0.0,
        size: 0.0,
        bbox: Rect::INVALID,
        is_rtl: is_line_rtl,
        node,
        seq: 0,
        chars: line_chars,
    };
    measure_with_scratch(
        &mut line,
        tuning,
        &mut scratch.sizes,
        &mut scratch.baselines,
    );
    Some(line)
}

/// Returns `true` when the gap between two clusters stands for a space.
fn is_gap(
    chars: &[RawChar],
    before: &Cluster,
    after: &Cluster,
    spacing: f32,
    preserve_whitespace: bool,
    tuning: &Tuning,
) -> bool {
    if before.is_space() || after.is_space() {
        return false;
    }
    if !preserve_whitespace {
        let before_ends_space = before
            .chars
            .end
            .checked_sub(1)
            .and_then(|idx| chars.get(idx))
            .is_some_and(|raw| raw.ch.c.is_whitespace());
        let after_starts_space = chars
            .get(after.chars.start)
            .is_some_and(|raw| raw.ch.c.is_whitespace());
        if before_ends_space || after_starts_space {
            return false;
        }
    }
    let least = if is_ideographic(before.first) && is_ideographic(after.first) {
        tuning.ideograph_space_gap
    } else {
        tuning.space_gap
    };
    (after.u0 - before.u1) / before.size.min(after.size) > spacing + least
}

/// Makes a space that fills the gap after a character.
fn space_after(raw: &RawChar, u0: f32, u1: f32, frame: Frame) -> RawChar {
    let height = frame.extent(raw.ch.quad);
    let v = frame.v(raw.pen);
    let mut space = *raw;
    space.starts = true;
    space.pen = frame.point(u0, v);
    space.end = frame.point(u1, v);
    space.ch.c = ' ';
    space.ch.origin = space.pen;
    space.ch.quad = frame.quad(Extent { u0, u1, ..height }, raw.is_vertical);
    space.ch.style = raw.ch.style.without(Style::UNKNOWN | Style::CLIPPED) | Style::SYNTHETIC;
    space
}

/// Makes a space that fills the gap between a line and the line to its right.
pub(crate) fn space_between(left: &RawLine, right: &RawLine) -> Option<RawChar> {
    let raw = if left.is_rtl {
        left.chars.first()
    } else {
        left.chars.last()
    };
    raw.map(|raw| space_after(raw, left.u1, right.u0.max(left.u1), left.frame))
}

/// Sorts clusters from visual to reading order; returns `true` for a right-to-left line.
fn put_in_reading_order(line_chars: &mut Vec<RawChar>, spans: &[Range<usize>]) -> bool {
    let firsts: Vec<char> = spans
        .iter()
        .map(|span| line_chars.get(span.start).map_or(' ', |raw| raw.ch.c))
        .collect();
    let given: Vec<u8> = spans
        .iter()
        .map(|span| {
            line_chars
                .get(span.start)
                .map_or(0, |raw| raw.ch.bidi_level)
        })
        .collect();
    let (levels, is_rtl) = if given.iter().any(|level| *level > 0) {
        // The document says how the text was laid out. Spaces added in between take the lower
        // level of their neighbors.
        let mut levels = given;
        for index in 1..levels.len().saturating_sub(1) {
            let is_added = spans
                .get(index)
                .and_then(|span| line_chars.get(span.start))
                .is_some_and(|raw| raw.ch.style.contains(Style::SYNTHETIC));
            if is_added {
                levels[index] = levels[index - 1].min(levels[index + 1]);
            }
        }
        let is_rtl = levels.iter().min().is_some_and(|lowest| lowest % 2 == 1);
        (levels, is_rtl)
    } else {
        match bidi::levels(&firsts) {
            Some(found) => (found.levels, found.is_rtl),
            None => return false,
        }
    };
    // Reversing nested sequences twice restores them, so the reordering is its own inverse.
    let mut sorted = Vec::with_capacity(line_chars.len());
    for index in visual_order(&levels) {
        let Some(span) = spans.get(index) else {
            continue;
        };
        let level = levels[index];
        if let Some(slice) = line_chars.get(span.clone()) {
            for &(mut raw) in slice {
                raw.ch.bidi_level = level;
                sorted.push(raw);
            }
        }
    }
    *line_chars = sorted;
    is_rtl
}

/// Makes a line of some characters of another one; `None` if only spaces are left.
pub(crate) fn part_of(line: &RawLine, chars: &[RawChar], tuning: &Tuning) -> Option<RawLine> {
    let is_ink = |raw: &RawChar| !raw.ch.c.is_whitespace();
    let first = chars.iter().position(is_ink)?;
    let last = chars.iter().rposition(is_ink)?;
    let chars = chars.get(first..=last)?.to_vec();
    let (u0, u1) = advance_of(&chars, &(0..chars.len()), line.frame);
    let mut part = RawLine {
        chars,
        u0,
        u1,
        ..line.clone()
    };
    measure(&mut part, tuning);
    Some(part)
}

/// Fills in the size, baseline, box, and order of a line, and marks superscripts and subscripts.
pub(crate) fn measure(line: &mut RawLine, tuning: &Tuning) {
    let mut sizes = Vec::new();
    let mut baselines = Vec::new();
    measure_with_scratch(line, tuning, &mut sizes, &mut baselines);
}

fn measure_with_scratch(
    line: &mut RawLine,
    tuning: &Tuning,
    sizes: &mut Vec<f32>,
    baselines: &mut Vec<f32>,
) {
    sizes.clear();
    sizes.extend(
        line.chars
            .iter()
            .filter(|raw| !raw.ch.c.is_whitespace())
            .map(|raw| raw.ch.size),
    );
    line.size = if sizes.is_empty() {
        0.0
    } else {
        let kth = sizes.len() / 2;
        *sizes.select_nth_unstable_by(kth, f32::total_cmp).1
    };
    let frame = line.frame;
    baselines.clear();
    baselines.extend(
        line.chars
            .iter()
            .filter(|raw| raw.ch.size >= 0.9 * line.size)
            .map(|raw| frame.v(raw.pen)),
    );
    line.v = if baselines.is_empty() {
        0.0
    } else {
        let kth = baselines.len() / 2;
        *baselines.select_nth_unstable_by(kth, f32::total_cmp).1
    };
    line.seq = line.chars.iter().map(|raw| raw.seq).min().unwrap_or(0);
    line.bbox = line.chars.iter().fold(Rect::INVALID, |area, raw| {
        area.enclose(raw.ch.quad.bounds())
    });
    if line.is_vertical {
        return;
    }
    for raw in &mut line.chars {
        if raw.ch.size > tuning.script_size * line.size {
            continue;
        }
        let rise = (line.v - frame.v(raw.pen)) / line.size;
        if rise >= tuning.superscript_rise {
            raw.ch.style |= Style::SUPERSCRIPT;
        } else if -rise >= tuning.subscript_drop {
            raw.ch.style |= Style::SUBSCRIPT;
        }
    }
}

/// Returns the position of the top and bottom of most letters of a line.
pub(crate) fn body(line: &RawLine) -> (f32, f32) {
    (
        line.v - BODY_ABOVE * line.size,
        line.v + BODY_BELOW * line.size,
    )
}

#[cfg(test)]
mod tests {
    use rupdf_core::{ColorRgba8, Point, Quad};

    use super::*;
    use crate::{FontId, TextChar};

    fn make_raw_char(c: char, x0: f32, x1: f32, seq: u32) -> RawChar {
        let size = 10.0;
        let y = 20.0;
        RawChar {
            ch: TextChar {
                c,
                origin: Point::new(x0, y),
                quad: Quad {
                    ul: Point::new(x0, y - 8.0),
                    ur: Point::new(x1, y - 8.0),
                    ll: Point::new(x0, y + 2.0),
                    lr: Point::new(x1, y + 2.0),
                },
                size,
                color: ColorRgba8::BLACK,
                style: Style::default(),
                bidi_level: 0,
                font: FontId(0),
                language: None,
                structure: None,
            },
            pen: Point::new(x0, y),
            end: Point::new(x1, y),
            frame: Frame::HORIZONTAL,
            is_vertical: false,
            starts: true,
            node: 0,
            seq,
        }
    }

    #[test]
    fn zero_width_explicit_space_is_preserved_when_non_overlapping() {
        let options = StextOptions::default();
        let rules = LineRules {
            options: &options,
            tags: None,
        };

        // Non-overlapping (`gap == 0.0`) explicit zero-width space (e.g. Type 3 font with 0 Tw).
        let chars = vec![
            make_raw_char('a', 0.0, 10.0, 0),
            make_raw_char(' ', 10.0, 10.0, 1),
            make_raw_char('b', 10.0, 20.0, 2),
        ];
        let lines = build(&chars, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(lines.len(), 1);
        let text: String = lines[0].letters().collect();
        assert_eq!(text, "a b");

        // Overlapping (`gap < 0.0`) zero-width space is still dropped as spurious.
        let overlapping = vec![
            make_raw_char('a', 0.0, 10.0, 0),
            make_raw_char(' ', 9.0, 9.0, 1),
            make_raw_char('b', 9.0, 19.0, 2),
        ];
        let lines_ov = build(&overlapping, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(lines_ov.len(), 1);
        let text_ov: String = lines_ov[0].letters().collect();
        assert_eq!(text_ov, "ab");
    }

    #[test]
    fn gaps_of_016_em_and_dotted_leaders_insert_spaces_consistently() {
        let options = StextOptions::default();
        let rules = LineRules {
            options: &options,
            tags: None,
        };

        // 0.16 em gaps (including IEEE-754 rounding just under 0.16) split consistently.
        let mut x = 0.0_f32;
        let mut seq = 0_u32;
        let mut chars = Vec::new();
        for (word_idx, word) in ["AAA", "BBB", "CCC"].iter().enumerate() {
            if word_idx > 0 {
                x += if word_idx == 1 { 1.599_998_5 } else { 1.6 };
            }
            for ch in word.chars() {
                chars.push(make_raw_char(ch, x, x + 6.67, seq));
                x += 6.67;
                seq += 1;
            }
        }
        let lines = build(&chars, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(lines.len(), 1);
        let text: String = lines[0].letters().collect();
        assert_eq!(text, "AAA BBB CCC");

        // Uniform 0.16 em letter tracking with 0.278 em word gaps joins letters into words
        // while keeping the word boundary intact.
        let mut tracked = Vec::new();
        let mut tx = 0.0_f32;
        for (i, ch) in "REASONSAND".chars().enumerate() {
            if i > 0 {
                tx += if i == 7 { 2.78 } else { 1.6 };
            }
            tracked.push(make_raw_char(ch, tx, tx + 6.67, i as u32));
            tx += 6.67;
        }
        let tracked_lines = build(&tracked, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(tracked_lines.len(), 1);
        let tracked_text: String = tracked_lines[0].letters().collect();
        assert_eq!(tracked_text, "REASONS AND");

        // Widely tracked single-word headings (e.g. `DEPARTAMENTO` at 0.22 em) join cleanly,
        // while evenly spaced digit strips stay separated.
        let mut heading = Vec::new();
        let mut hx = 0.0_f32;
        for (i, ch) in "DEPARTAMENTO".chars().enumerate() {
            if i > 0 {
                hx += 2.2;
            }
            heading.push(make_raw_char(ch, hx, hx + 6.5, i as u32));
            hx += 6.5;
        }
        let heading_lines = build(&heading, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(heading_lines.len(), 1);
        let heading_text: String = heading_lines[0].letters().collect();
        assert_eq!(heading_text, "DEPARTAMENTO");

        let mut digits = Vec::new();
        let mut dx = 0.0_f32;
        for (i, ch) in "12345678".chars().enumerate() {
            if i > 0 {
                dx += 2.5;
            }
            digits.push(make_raw_char(ch, dx, dx + 5.5, i as u32));
            dx += 5.5;
        }
        let digit_lines = build(&digits, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(digit_lines.len(), 1);
        let digit_text: String = digit_lines[0].letters().collect();
        assert_eq!(digit_text, "1 2 3 4 5 6 7 8");

        // Dotted leader TOC (`-190` between dots, `-250` between words) keeps words separated
        // both with default tuning and when a caller opts into `max_tracking`.
        let mut toc = Vec::new();
        let mut lx = 0.0_f32;
        let mut lseq = 0_u32;
        for word in ["1.1", "Research", "question"] {
            if lseq > 0 {
                lx += 2.5;
            }
            for ch in word.chars() {
                toc.push(make_raw_char(ch, lx, lx + 5.0, lseq));
                lx += 5.0;
                lseq += 1;
            }
        }
        for _ in 0..16 {
            lx += 1.9;
            toc.push(make_raw_char('.', lx, lx + 2.5, lseq));
            lx += 2.5;
            lseq += 1;
        }
        lx += 2.5;
        toc.push(make_raw_char('5', lx, lx + 5.0, lseq));
        for max_tracking in [0.0, 0.3, 0.5] {
            let mut opts = StextOptions::default();
            opts.tuning.max_tracking = max_tracking;
            let custom = LineRules {
                options: &opts,
                tags: None,
            };
            let toc_lines = build(&toc, custom, &CancelToken::new()).expect("not cancelled");
            assert_eq!(toc_lines.len(), 1);
            let toc_text: String = toc_lines[0].letters().collect();
            assert!(
                toc_text.starts_with("1.1 Research question "),
                "max_tracking={max_tracking}: {toc_text:?}"
            );
            assert!(
                toc_text.ends_with(" 5"),
                "max_tracking={max_tracking}: {toc_text:?}"
            );
        }
    }

    #[test]
    fn space_prefixed_multi_char_glyph_clusters_are_not_dropped() {
        let options = StextOptions::default();
        let rules = LineRules {
            options: &options,
            tags: None,
        };

        // Simulates a font whose single dot-leader glyph maps to `" ."` (`starts = true` on `' '`
        // and `starts = false` on `'.'`), as in `safedocs-6222237`.
        let mut chars = Vec::new();
        let mut x = 50.0_f32;
        let mut seq = 0_u32;
        for ch in "Chapter".chars() {
            chars.push(make_raw_char(ch, x, x + 5.0, seq));
            x += 5.0;
            seq += 1;
        }
        for _ in 0..12 {
            let sp = make_raw_char(' ', x, x + 4.0, seq);
            let mut dot = make_raw_char('.', x + 4.0, x + 7.0, seq);
            dot.starts = false;
            chars.push(sp);
            chars.push(dot);
            x += 7.0;
            seq += 1;
        }
        x += 3.0;
        let sp_num = make_raw_char(' ', x, x + 3.0, seq);
        let mut num = make_raw_char('2', x + 3.0, x + 8.0, seq);
        num.starts = false;
        chars.push(sp_num);
        chars.push(num);

        let built = build(&chars, rules, &CancelToken::new()).expect("not cancelled");
        assert_eq!(built.len(), 1);
        let text: String = built[0].letters().collect();
        assert_eq!(
            text.chars().filter(|&c| c == '.').count(),
            12,
            "every space+dot multi-char glyph must be preserved: {text:?}"
        );
        assert!(text.starts_with("Chapter "), "got {text:?}");
        assert!(text.ends_with(" 2"), "got {text:?}");
    }
}
