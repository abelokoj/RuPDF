//! Turns outlines into coverage masks.
//!
//! Each edge is cut at pixel borders. Every piece adds two whole numbers to its pixel: the height
//! it covers, which also counts for all pixels to its right, and the area right of it inside the
//! pixel. Sums of whole numbers do not depend on order or on where the window starts, so tiles
//! meet exactly.

use rupdf_core::{IntRect, Path, PathSegment};
use rupdf_display::{DeviceError, FillRule};

use crate::coverage::{Coverage, CoverageBuilder};
use crate::geom::{Affine, Vec2, ceil_i32, curve_steps, flatten_curve, floor_i32};

/// Steps per pixel to which edges are rounded where they cross pixel borders.
pub(crate) const UNIT: i32 = 1024;
/// Maximum pixel count eligible for the dense small-bbox accumulator.
pub(crate) const DENSE_MAX_PIXELS: usize = 4096;
/// Shift corresponding to `FULL = 2 * UNIT * UNIT = 1 << 21`.
const FULL_SHIFT: u32 = 21;
/// Twice the area of a pixel, in square steps (`1 << 21`).
const FULL_U64: u64 = 1_u64 << FULL_SHIFT;
/// Bitmask for modulo `2 * FULL` (`(1 << 22) - 1`).
const TWO_FULL_MASK: u64 = (2 * FULL_U64) - 1;
/// Coordinates are clamped to this distance from the origin.
const FAR: f64 = (1 << 30) as f64;
/// Minimum sparse cell count at which row-bucketed sorting replaces a single global sort.
const BUCKET_SORT_MIN_CELLS: usize = 256;
/// Maximum window height eligible for O(N) counting-bucket row sorting.
const MAX_BUCKET_ROWS: usize = 65_536;

/// Cells collected before equal ones are merged.
const MERGE_AT: usize = 1 << 20;

/// How partly covered pixels are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AntiAliasing {
    /// By the exact share of the pixel that is covered.
    #[default]
    Full,
    /// Like `Full`, rounded to this many bits, from 1 to 8.
    Bits(u8),
    /// Pixels are painted when at least half of their area is covered.
    Off,
    /// Pixels are painted when their center is inside the shape.
    CenterOfPixel,
    /// Pixels are painted when the shape touches any part of them.
    AnyPartOfPixel,
}

/// What an edge adds to one pixel.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cell {
    /// Row within the window times two, plus one if the pixel must be painted.
    key: u32,
    x: i32,
    cover: i32,
    area: i32,
}

impl Cell {
    const fn row(&self) -> u32 {
        self.key >> 1
    }

    /// Packed `(row, x)` order-preserving key for single-integer sorting.
    const fn sort_key(&self) -> u64 {
        ((self.row() as u64) << 32) | (((self.x as u32) ^ 0x8000_0000) as u64)
    }
}

/// Backing cell accumulation storage for a [`Rasterizer`].
#[derive(Debug)]
enum Storage {
    Sparse {
        cells: Vec<Cell>,
        merge_at: usize,
        max_cells: usize,
        overflowed: bool,
    },
    Dense {
        /// Row-major `(cover, area)` accumulator with stride `w + 1`.
        ///
        /// Column `0` accumulates `cover` for all crossings left of `window.x0`; columns `1..=w`
        /// correspond to `window.x0..window.x1`.
        cells: Vec<(i64, i64)>,
        stride: usize,
    },
}

/// Collects the edges of one shape.
#[derive(Debug)]
pub(crate) struct Rasterizer {
    window: IntRect,
    mode: AntiAliasing,
    tolerance: f64,
    storage: Storage,
}

impl Rasterizer {
    /// Creates a rasterizer for the pixels in `window`, using at most about `limit` bytes.
    pub(crate) fn new(window: IntRect, mode: AntiAliasing, tolerance: f64, limit: usize) -> Self {
        Self::with_cells(window, mode, tolerance, limit, Vec::new())
    }

    /// Creates a rasterizer that reuses an existing `cells` scratch buffer.
    pub(crate) fn with_cells(
        window: IntRect,
        mode: AntiAliasing,
        tolerance: f64,
        limit: usize,
        mut cells: Vec<Cell>,
    ) -> Self {
        cells.clear();
        Self {
            window,
            mode,
            tolerance,
            storage: Storage::Sparse {
                cells,
                merge_at: MERGE_AT,
                max_cells: (limit / size_of::<Cell>()).max(MERGE_AT),
                overflowed: false,
            },
        }
    }

    /// Creates a dense small-bbox rasterizer reusing `dense_cells`.
    ///
    /// Callers must ensure `!window.is_empty()`, `window.width() * window.height() <=
    /// DENSE_MAX_PIXELS`, and `mode != AntiAliasing::AnyPartOfPixel`.
    pub(crate) fn with_dense(
        window: IntRect,
        mode: AntiAliasing,
        tolerance: f64,
        mut dense_cells: Vec<(i64, i64)>,
    ) -> Self {
        debug_assert!(!window.is_empty());
        debug_assert!(mode != AntiAliasing::AnyPartOfPixel);
        let w = window.width() as usize;
        let h = window.height() as usize;
        let stride = w + 1;
        let total = stride * h;
        dense_cells.clear();
        dense_cells.resize(total, (0, 0));
        Self {
            window,
            mode,
            tolerance,
            storage: Storage::Dense {
                cells: dense_cells,
                stride,
            },
        }
    }

    fn is_overflowed(&self) -> bool {
        matches!(
            self.storage,
            Storage::Sparse {
                overflowed: true,
                ..
            }
        )
    }

    /// Adds every subpath of `path`, closing open ones.
    ///
    /// Outlines whose transformed bounding box lies completely outside the rasterizer's clip
    /// window are skipped before iterating or flattening any curves.
    pub(crate) fn path(&mut self, path: &Path, matrix: &Affine) {
        if self.window.is_empty() || self.is_overflowed() {
            return;
        }
        let local = path.control_bounds();
        if local.is_valid() && !local.is_infinite() {
            let corners = [
                matrix.apply_point(rupdf_core::Point::new(local.x0, local.y0)),
                matrix.apply_point(rupdf_core::Point::new(local.x1, local.y0)),
                matrix.apply_point(rupdf_core::Point::new(local.x1, local.y1)),
                matrix.apply_point(rupdf_core::Point::new(local.x0, local.y1)),
            ];
            if corners.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
                let min_x = corners.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
                let max_x = corners
                    .iter()
                    .map(|p| p.x)
                    .fold(f64::NEG_INFINITY, f64::max);
                let min_y = corners.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
                let max_y = corners
                    .iter()
                    .map(|p| p.y)
                    .fold(f64::NEG_INFINITY, f64::max);
                let (wx0, wy0) = (f64::from(self.window.x0), f64::from(self.window.y0));
                let (wx1, wy1) = (f64::from(self.window.x1), f64::from(self.window.y1));
                // Any closed outline wholly to one side of the clip window has zero net winding
                // inside the window and touches zero pixels in the window.
                if max_y <= wy0 || min_y >= wy1 || min_x >= wx1 || max_x <= wx0 {
                    return;
                }
            }
        }
        let mut start = Vec2::default();
        let mut current: Option<Vec2> = None;
        for segment in path.segments() {
            match *segment {
                PathSegment::MoveTo(point) => {
                    if let Some(from) = current {
                        self.line(from, start);
                    }
                    start = matrix.apply_point(point);
                    current = Some(start);
                }
                PathSegment::LineTo(point) => {
                    let end = matrix.apply_point(point);
                    match current {
                        Some(from) => self.line(from, end),
                        None => start = end,
                    }
                    current = Some(end);
                }
                PathSegment::CurveTo(control1, control2, end) => {
                    let [control1, control2, end] =
                        [control1, control2, end].map(|p| matrix.apply_point(p));
                    let from = current.unwrap_or_else(|| {
                        start = control1;
                        control1
                    });
                    self.curve(&[from, control1, control2, end]);
                    current = Some(end);
                }
                PathSegment::Close => {
                    if let Some(from) = current {
                        self.line(from, start);
                        current = Some(start);
                    }
                }
            }
        }
        if let Some(from) = current {
            self.line(from, start);
        }
    }

    /// Adds a closed polygon.
    pub(crate) fn polygon(&mut self, points: &[Vec2]) {
        let Some(&last) = points.last() else {
            return;
        };
        let mut from = last;
        for &to in points {
            self.line(from, to);
            from = to;
        }
    }

    fn curve(&mut self, p: &[Vec2; 4]) {
        // A curve outside the window adds only its height, which its chord has too.
        let (x0, y0) = (f64::from(self.window.x0), f64::from(self.window.y0));
        let (x1, y1) = (f64::from(self.window.x1), f64::from(self.window.y1));
        if (p[0].x < x0 && p[1].x < x0 && p[2].x < x0 && p[3].x < x0)
            || (p[0].x > x1 && p[1].x > x1 && p[2].x > x1 && p[3].x > x1)
            || (p[0].y < y0 && p[1].y < y0 && p[2].y < y0 && p[3].y < y0)
            || (p[0].y > y1 && p[1].y > y1 && p[2].y > y1 && p[3].y > y1)
        {
            self.line(p[0], p[3]);
            return;
        }
        let mut from = p[0];
        flatten_curve(p, curve_steps(p, self.tolerance), |to| {
            self.line(from, to);
            from = to;
        });
    }

    /// Adds one edge.
    pub(crate) fn line(&mut self, from: Vec2, to: Vec2) {
        let (from, to) = (sane(from), sane(to));
        // Shared edges of neighboring shapes must give the same numbers in either direction.
        let (top, bottom, sign) = if (from.y, from.x) <= (to.y, to.x) {
            (from, to, 1)
        } else {
            (to, from, -1)
        };
        if top.y == bottom.y {
            if self.mode == AntiAliasing::AnyPartOfPixel {
                self.touch_row(top, bottom);
            }
            return;
        }
        let (first, end) = (f64::from(self.window.y0), f64::from(self.window.y1));
        if bottom.y <= first
            || top.y >= end
            || top.x.min(bottom.x) >= f64::from(self.window.x1)
            || self.is_overflowed()
        {
            return;
        }
        // Very-short-segment single-pixel fast path: avoids slope division and scanline stepping
        // when the entire edge lies within one pixel cell inside the window.
        if self.mode != AntiAliasing::CenterOfPixel && top.y >= first && bottom.y <= end {
            let row = floor_i32(top.y);
            let row_f = f64::from(row);
            if bottom.y <= row_f + 1.0 {
                let (low, high) = (top.x.min(bottom.x), top.x.max(bottom.x));
                let wx0 = f64::from(self.window.x0);
                if high <= wx0 {
                    let cover = sign * (steps(bottom.y - row_f) - steps(top.y - row_f));
                    self.add(row, self.window.x0 - 1, cover, 0, false);
                    return;
                }
                if low >= wx0 {
                    let col = floor_i32(low);
                    let col_f = f64::from(col);
                    if high <= col_f + 1.0 {
                        let cover = sign * (steps(bottom.y - row_f) - steps(top.y - row_f));
                        let (from, to) = (steps(low - col_f), steps(high - col_f));
                        let touches = from > 0 || to > 0;
                        self.add(row, col, cover, cover * (2 * UNIT - from - to), touches);
                        return;
                    }
                }
            }
        }
        let slope = (bottom.x - top.x) / (bottom.y - top.y);
        let (low, high) = (top.x.min(bottom.x), top.x.max(bottom.x));
        // Each crossing is computed from the ends of the edge, never from the previous crossing.
        let x_at = |y: f64| {
            if y <= top.y {
                top.x
            } else if y >= bottom.y {
                bottom.x
            } else {
                (top.x + (y - top.y) * slope).clamp(low, high)
            }
        };
        if self.mode == AntiAliasing::CenterOfPixel {
            let row_start = ceil_i32(top.y - 0.5).max(self.window.y0);
            let row_end = ceil_i32(bottom.y - 0.5).min(self.window.y1);
            let min_x = self.window.x0 - 1;
            for row in row_start..row_end {
                let x = ceil_i32(x_at(f64::from(row) + 0.5) - 0.5).max(min_x);
                if x < self.window.x1 {
                    self.add(row, x, sign * UNIT, sign * 2 * UNIT * UNIT, false);
                }
            }
            return;
        }
        let row_start = floor_i32(top.y).max(self.window.y0);
        let row_end = ceil_i32(bottom.y).min(self.window.y1);
        if row_start >= row_end {
            return;
        }
        let mut y0 = top.y.max(f64::from(row_start));
        let mut x0 = x_at(y0);
        for row in row_start..row_end {
            let base = f64::from(row);
            let y1 = bottom.y.min(base + 1.0);
            let x1 = x_at(y1);
            let upper = Vec2::new(x0, y0 - base);
            let lower = Vec2::new(x1, y1 - base);
            self.piece(row, upper, lower, sign);
            y0 = y1;
            x0 = x1;
        }
    }

    /// Adds the part of an edge inside one row. `y` runs from 0 to 1 there.
    fn piece(&mut self, row: i32, upper: Vec2, lower: Vec2, sign: i32) {
        let (left, right, sign) = if upper.x <= lower.x {
            (upper, lower, sign)
        } else {
            (lower, upper, -sign)
        };
        let (start, end) = (f64::from(self.window.x0), f64::from(self.window.x1));
        if left.x >= end {
            return;
        }
        if right.x <= start {
            let cover = sign * (steps(right.y) - steps(left.y));
            self.add(row, self.window.x0 - 1, cover, 0, false);
            return;
        }
        if left.x == right.x {
            let x = left.x;
            let cover = sign * (steps(right.y) - steps(left.y));
            let col = floor_i32(x);
            let pos = steps(x - f64::from(col));
            self.add(row, col, cover, cover * (2 * UNIT - 2 * pos), pos > 0);
            return;
        }
        // Same-column fast path: avoid the `dy_dx` division and loop when the piece stays in one pixel column.
        if left.x >= start {
            let col = floor_i32(left.x);
            let column = f64::from(col);
            if right.x <= column + 1.0 {
                let (from, to) = (steps(left.x - column), steps(right.x - column));
                let cover = sign * (steps(right.y) - steps(left.y));
                let touches = from > 0 || to > 0;
                self.add(row, col, cover, cover * (2 * UNIT - from - to), touches);
                return;
            }
        }
        let dy_dx = (right.y - left.y) / (right.x - left.x);
        let y_at = |x: f64| {
            if x >= right.x {
                steps(right.y)
            } else {
                steps(left.y + (x - left.x) * dy_dx)
            }
        };
        let mut x = left.x;
        let mut y = steps(left.y);
        if x < start {
            let next = right.x.min(start);
            let next_y = y_at(next);
            self.add(row, self.window.x0 - 1, sign * (next_y - y), 0, false);
            if right.x <= start {
                return;
            }
            (x, y) = (next, next_y);
        }
        while x < end {
            let col = floor_i32(x);
            let column = f64::from(col);
            let next = right.x.min(column + 1.0);
            let next_y = y_at(next);
            let (from, to) = (steps(x - column), steps(next - column));
            let cover = sign * (next_y - y);
            // A piece along the left border of a pixel does not enter it.
            let touches = from > 0 || to > 0;
            self.add(row, col, cover, cover * (2 * UNIT - from - to), touches);
            if next >= right.x {
                return;
            }
            (x, y) = (next, next_y);
        }
    }

    /// Marks the pixels that a horizontal line enters.
    fn touch_row(&mut self, left: Vec2, right: Vec2) {
        let row = floor_i32(left.y);
        if row < self.window.y0 || row >= self.window.y1 || f64::from(row) == left.y {
            return;
        }
        let from = floor_i32(left.x).max(self.window.x0);
        let to = ceil_i32(right.x).min(self.window.x1);
        for x in from..to {
            self.add(row, x, 0, 0, true);
        }
    }

    #[inline(always)]
    fn add(&mut self, row: i32, x: i32, cover: i32, area: i32, touches: bool) {
        match &mut self.storage {
            Storage::Dense { cells, stride } => {
                if cover == 0
                    || row < self.window.y0
                    || row >= self.window.y1
                    || x >= self.window.x1
                {
                    return;
                }
                let row_idx = row.abs_diff(self.window.y0) as usize;
                let row_off = row_idx * *stride;
                if x < self.window.x0 {
                    cells[row_off].0 += i64::from(cover);
                } else {
                    let col = x.abs_diff(self.window.x0) as usize + 1;
                    let slot = &mut cells[row_off + col];
                    slot.0 += i64::from(cover);
                    slot.1 += i64::from(area);
                }
            }
            Storage::Sparse {
                cells,
                merge_at,
                max_cells,
                overflowed,
            } => {
                let touches = touches && self.mode == AntiAliasing::AnyPartOfPixel;
                if (cover == 0 && !touches) || *overflowed {
                    return;
                }
                let key = (row.abs_diff(self.window.y0) << 1) | u32::from(touches);
                let cell = Cell {
                    key,
                    x,
                    cover,
                    area,
                };
                if cells.last_mut().is_some_and(|last| last.merge(&cell)) {
                    return;
                }
                cells.push(cell);
                if cells.len() >= *merge_at {
                    let rows = self.window.height() as usize;
                    merge_sparse(cells, rows, merge_at, *max_cells, overflowed);
                }
            }
        }
    }

    /// Returns the pixels inside the edges added so far.
    pub(crate) fn finish(self, rule: FillRule) -> Result<Coverage, DeviceError> {
        self.finish_reuse(rule).0
    }

    /// Returns the coverage and the underlying `cells` buffer for reuse.
    pub(crate) fn finish_reuse(self, rule: FillRule) -> (Result<Coverage, DeviceError>, Vec<Cell>) {
        let Storage::Sparse {
            mut cells,
            mut merge_at,
            max_cells,
            mut overflowed,
        } = self.storage
        else {
            return (Ok(Coverage::default()), Vec::new());
        };
        let rows = self.window.height() as usize;
        merge_sparse(&mut cells, rows, &mut merge_at, max_cells, &mut overflowed);
        if overflowed {
            return (Err(DeviceError::LimitExceeded("path complexity")), cells);
        }
        let Some(first) = cells.first().map(Cell::row) else {
            return (Ok(Coverage::default()), cells);
        };
        let shade = Shade {
            rule,
            mode: self.mode,
        };
        // Rows fit `i32` because the window does.
        let mut builder = CoverageBuilder::new(self.window.y0 + first as i32);
        let mut previous = first;
        for row in cells.chunk_by(|a, b| a.row() == b.row()) {
            for _ in previous..row[0].row() {
                builder.end_row();
            }
            previous = row[0].row();
            let mut height = 0_i64;
            let mut x = self.window.x0;
            // Cells of one pixel can still be separate when their sums do not fit 32 bits.
            for pixel in row.chunk_by(|a, b| a.x == b.x) {
                let column = pixel[0].x;
                if column >= x {
                    builder.uniform(x, column, shade.value(height * i64::from(2 * UNIT)));
                    let area: i64 = pixel.iter().map(|cell| i64::from(cell.area)).sum();
                    let value = if pixel.iter().any(|cell| cell.key & 1 == 1) {
                        255
                    } else {
                        shade.value(height * i64::from(2 * UNIT) + area)
                    };
                    builder.value(column, value);
                    x = column + 1;
                }
                height += pixel.iter().map(|cell| i64::from(cell.cover)).sum::<i64>();
            }
            let rest = shade.value(height * i64::from(2 * UNIT));
            builder.uniform(x, self.window.x1, rest);
        }
        builder.end_row();
        (Ok(builder.finish()), cells)
    }

    /// Sweeps a dense small-bbox rasterizer into a tight row-major alpha buffer in `out`,
    /// returning the tight covered [`IntRect`] and the reusable dense cell buffer.
    pub(crate) fn finish_dense_into(
        self,
        rule: FillRule,
        out: &mut Vec<u8>,
    ) -> (IntRect, Vec<(i64, i64)>) {
        let Storage::Dense { cells, stride } = self.storage else {
            out.clear();
            return (IntRect::default(), Vec::new());
        };
        let w = self.window.width() as usize;
        let h = self.window.height() as usize;
        out.clear();
        out.resize(w * h, 0);
        let mode = self.mode;
        let mut min_x = w;
        let mut max_x = 0;
        let mut min_y = h;
        let mut max_y = 0;
        for ry in 0..h {
            let row_cells = &cells[ry * stride..(ry + 1) * stride];
            let row_out = &mut out[ry * w..(ry + 1) * w];
            let mut height = row_cells[0].0;
            let mut row_min_x = w;
            let mut row_max_x = 0;
            for (rx, (&(cover, area), dst)) in
                row_cells[1..].iter().zip(row_out.iter_mut()).enumerate()
            {
                let cov = if height == 0 && area == 0 {
                    0
                } else {
                    shade_value(rule, mode, height * i64::from(2 * UNIT) + area)
                };
                *dst = cov;
                if cov != 0 {
                    if row_min_x == w {
                        row_min_x = rx;
                    }
                    row_max_x = rx + 1;
                }
                height += cover;
            }
            if row_min_x < row_max_x {
                if min_y == h {
                    min_y = ry;
                }
                max_y = ry + 1;
                min_x = min_x.min(row_min_x);
                max_x = max_x.max(row_max_x);
            }
        }
        if min_y >= max_y {
            out.clear();
            return (IntRect::default(), cells);
        }
        let tw = max_x - min_x;
        let th = max_y - min_y;
        if min_x == 0 && max_x == w {
            if min_y > 0 {
                out.copy_within(min_y * w..max_y * w, 0);
            }
            out.truncate(th * w);
        } else {
            for ry in 0..th {
                let src_start = (min_y + ry) * w + min_x;
                let dst_start = ry * tw;
                out.copy_within(src_start..src_start + tw, dst_start);
            }
            out.truncate(tw * th);
        }
        let tight = IntRect {
            x0: self.window.x0 + min_x as i32,
            y0: self.window.y0 + min_y as i32,
            x1: self.window.x0 + max_x as i32,
            y1: self.window.y0 + max_y as i32,
        };
        (tight, cells)
    }

    /// Sweeps a dense small-bbox rasterizer directly into a tight owned `Box<[u8]>` alpha bitmap
    /// and returns the reusable dense cell buffer.
    pub(crate) fn finish_dense_alpha(
        self,
        rule: FillRule,
        scratch_alpha: &mut Vec<u8>,
    ) -> (IntRect, Box<[u8]>, Vec<(i64, i64)>) {
        let (area, cells) = self.finish_dense_into(rule, scratch_alpha);
        let alpha = if area.is_empty() {
            Box::default()
        } else {
            scratch_alpha.as_slice().into()
        };
        (area, alpha, cells)
    }
}

/// Buckets sparse cells by scanline row, sorts each row by `x`, and merges equal pixels.
fn merge_sparse(
    cells: &mut Vec<Cell>,
    window_rows: usize,
    merge_at: &mut usize,
    max_cells: usize,
    overflowed: &mut bool,
) {
    if cells.len() >= BUCKET_SORT_MIN_CELLS && (1..=MAX_BUCKET_ROWS).contains(&window_rows) {
        let mut counts = vec![0_usize; window_rows];
        let mut in_range = true;
        for cell in cells.iter() {
            let row = cell.row() as usize;
            if let Some(count) = counts.get_mut(row) {
                *count += 1;
            } else {
                in_range = false;
                break;
            }
        }
        if in_range {
            let mut offsets = Vec::with_capacity(window_rows + 1);
            let mut sum = 0_usize;
            for count in &counts {
                offsets.push(sum);
                sum += *count;
            }
            offsets.push(sum);
            let mut cursors = offsets[..window_rows].to_vec();
            let mut bucketed = vec![
                Cell {
                    key: 0,
                    x: 0,
                    cover: 0,
                    area: 0,
                };
                cells.len()
            ];
            for &cell in cells.iter() {
                let row = cell.row() as usize;
                let dst = cursors[row];
                bucketed[dst] = cell;
                cursors[row] = dst + 1;
            }
            cells.clear();
            for window in offsets.windows(2) {
                let [start, end] = *window else {
                    continue;
                };
                if start == end {
                    continue;
                }
                let slice = &mut bucketed[start..end];
                if slice.len() == 2 {
                    if slice[0].x > slice[1].x {
                        slice.swap(0, 1);
                    }
                } else if slice.len() > 2 {
                    slice.sort_unstable_by_key(|cell| cell.x);
                }
                let mut current = slice[0];
                for &next in &slice[1..] {
                    if !current.merge(&next) {
                        cells.push(current);
                        current = next;
                    }
                }
                cells.push(current);
            }
            *merge_at = cells.len().saturating_mul(2).max(MERGE_AT);
            *overflowed = cells.len() > max_cells;
            return;
        }
    }
    cells.sort_unstable_by_key(Cell::sort_key);
    cells.dedup_by(|next, kept| kept.merge(next));
    *merge_at = cells.len().saturating_mul(2).max(MERGE_AT);
    *overflowed = cells.len() > max_cells;
}

impl Cell {
    /// Adds `other` if it belongs to the same pixel and the sums fit.
    fn merge(&mut self, other: &Self) -> bool {
        if self.x != other.x || self.row() != other.row() {
            return false;
        }
        let (Some(cover), Some(area)) = (
            self.cover.checked_add(other.cover),
            self.area.checked_add(other.area),
        ) else {
            return false;
        };
        self.cover = cover;
        self.area = area;
        self.key |= other.key;
        true
    }
}

/// Turns signed area into coverage.
struct Shade {
    rule: FillRule,
    mode: AntiAliasing,
}

impl Shade {
    fn value(&self, area: i64) -> u8 {
        shade_value(self.rule, self.mode, area)
    }
}

/// Converts a quantized signed area (in units of `1 / FULL`) into 8-bit coverage.
pub(crate) fn shade_value(rule: FillRule, mode: AntiAliasing, area: i64) -> u8 {
    let abs = area.unsigned_abs();
    let inside = match rule {
        FillRule::NonZero => abs.min(FULL_U64),
        FillRule::EvenOdd => {
            let rest = abs & TWO_FULL_MASK;
            rest.min(2 * FULL_U64 - rest)
        }
    };
    let painted = match mode {
        AntiAliasing::Full => return ((inside * 255 + (FULL_U64 >> 1)) >> FULL_SHIFT) as u8,
        AntiAliasing::Bits(bits) => {
            let levels = (1_u64 << bits.clamp(1, 8)) - 1;
            let stepped = (inside * levels + (FULL_U64 >> 1)) >> FULL_SHIFT;
            return (stepped * 255 / levels) as u8;
        }
        AntiAliasing::Off | AntiAliasing::CenterOfPixel => inside >= (FULL_U64 >> 1),
        AntiAliasing::AnyPartOfPixel => inside > 0,
    };
    if painted { 255 } else { 0 }
}

/// Rounds a position inside a pixel, from 0 to 1.
#[inline(always)]
pub(crate) fn steps(position: f64) -> i32 {
    let scaled = (position * f64::from(UNIT)).max(0.0);
    let t = scaled as i32;
    t + i32::from(scaled - f64::from(t) >= 0.5)
}

/// Replaces NaN and pulls in far points, so that later sums and casts are exact.
fn sane(point: Vec2) -> Vec2 {
    let fix = |v: f64| {
        if v.is_nan() { 0.0 } else { v.clamp(-FAR, FAR) }
    };
    Vec2::new(fix(point.x), fix(point.y))
}

#[cfg(test)]
mod tests {
    use rupdf_core::{Matrix, Point, Rect};

    use super::*;
    use crate::coverage::tests::pixels;

    fn draw(path: &Path, window: IntRect, mode: AntiAliasing, rule: FillRule) -> Vec<u8> {
        let mut rasterizer = Rasterizer::new(window, mode, 0.05, usize::MAX);
        rasterizer.path(path, &Affine::IDENTITY);
        pixels(&rasterizer.finish(rule).expect("small path"), window)
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Path {
        let mut path = Path::new();
        path.rect(Rect::new(x0, y0, x1, y1));
        path
    }

    fn blob() -> Path {
        let p = Point::new;
        let mut path = Path::new();
        path.move_to(p(3.3, 1.1))
            .curve_to(p(20.0, -4.0), p(25.0, 30.0), p(12.7, 17.2))
            .line_to(p(-5.0, 9.5))
            .curve_to(p(0.0, 30.0), p(18.0, 2.0), p(8.0, 25.0))
            .close();
        path
    }

    const FULL_AA: AntiAliasing = AntiAliasing::Full;

    #[test]
    fn coverage_is_the_exact_area() {
        let window = IntRect::new(0, 0, 4, 3);
        assert_eq!(
            draw(
                &rect(0.5, 0.5, 3.25, 2.0),
                window,
                FULL_AA,
                FillRule::NonZero
            ),
            [64, 128, 128, 32, 128, 255, 255, 64, 0, 0, 0, 0]
        );
        let mut triangle = Path::new();
        triangle
            .move_to(Point::new(0.0, 0.0))
            .line_to(Point::new(2.0, 2.0))
            .line_to(Point::new(0.0, 2.0));
        assert_eq!(
            draw(
                &triangle,
                IntRect::new(0, 0, 2, 2),
                FULL_AA,
                FillRule::NonZero
            ),
            [128, 0, 255, 128]
        );
    }

    #[test]
    fn rules_differ_where_shapes_overlap() {
        let mut path = rect(0.0, 0.0, 3.0, 1.0);
        path.append(&rect(1.0, 0.0, 2.0, 1.0));
        let window = IntRect::new(0, 0, 3, 1);
        assert_eq!(draw(&path, window, FULL_AA, FillRule::NonZero), [255; 3]);
        assert_eq!(
            draw(&path, window, FULL_AA, FillRule::EvenOdd),
            [255, 0, 255]
        );
    }

    #[test]
    fn modes_choose_pixels() {
        let path = rect(0.6, 0.0, 2.3, 1.0);
        let window = IntRect::new(0, 0, 4, 1);
        let run = |mode| draw(&path, window, mode, FillRule::NonZero);
        assert_eq!(run(AntiAliasing::Off), [0, 255, 0, 0]);
        assert_eq!(run(AntiAliasing::CenterOfPixel), [0, 255, 0, 0]);
        assert_eq!(run(AntiAliasing::AnyPartOfPixel), [255, 255, 255, 0]);
        assert_eq!(run(AntiAliasing::Bits(1)), [0, 255, 0, 0]);
        let aligned = rect(1.0, 0.0, 3.0, 1.0);
        assert_eq!(
            draw(
                &aligned,
                window,
                AntiAliasing::AnyPartOfPixel,
                FillRule::NonZero
            ),
            [0, 255, 255, 0]
        );
    }

    #[test]
    fn every_window_gives_the_same_pixels() {
        let whole = IntRect::new(-8, -6, 28, 34);
        for mode in [
            AntiAliasing::Full,
            AntiAliasing::CenterOfPixel,
            AntiAliasing::AnyPartOfPixel,
        ] {
            for rule in [FillRule::NonZero, FillRule::EvenOdd] {
                let expected = draw(&blob(), whole, mode, rule);
                for y in (whole.y0..whole.y1).step_by(7) {
                    for x in (whole.x0..whole.x1).step_by(5) {
                        let part = IntRect::new(x, y, x + 5, y + 7).intersect(whole);
                        let got = draw(&blob(), part, mode, rule);
                        for (i, value) in got.iter().enumerate() {
                            let (px, py) = (i % part.width() as usize, i / part.width() as usize);
                            let index = (y.abs_diff(whole.y0) as usize + py)
                                * whole.width() as usize
                                + x.abs_diff(whole.x0) as usize
                                + px;
                            assert_eq!(*value, expected[index], "{mode:?} {rule:?} {part:?} {i}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn huge_and_broken_coordinates_do_not_overflow() {
        let mut path = rect(-1e30, -1e30, 1e30, 1e30);
        path.move_to(Point::new(f32::NAN, f32::INFINITY))
            .line_to(Point::new(f32::NEG_INFINITY, 3.0));
        let window = IntRect::new(0, 0, 2, 2);
        let mut rasterizer = Rasterizer::new(window, FULL_AA, 0.05, 1024);
        rasterizer.path(&path, &Affine::from(Matrix::scale(1e8, -1e8)));
        let coverage = rasterizer.finish(FillRule::NonZero).expect("few cells");
        assert_eq!(pixels(&coverage, window), [255; 4]);
    }

    #[test]
    fn dense_matches_sparse_bit_for_bit() {
        let whole = IntRect::new(-8, -6, 28, 34);
        let mut scratch_alpha = Vec::new();
        let mut dense_cells = Vec::new();
        for mode in [
            AntiAliasing::Full,
            AntiAliasing::Bits(4),
            AntiAliasing::Off,
            AntiAliasing::CenterOfPixel,
        ] {
            for rule in [FillRule::NonZero, FillRule::EvenOdd] {
                for window in [
                    whole,
                    IntRect::new(0, 0, 16, 16),
                    IntRect::new(4, 5, 19, 23),
                    IntRect::new(-3, 2, 11, 20),
                ] {
                    let mut sparse = Rasterizer::new(window, mode, 0.05, usize::MAX);
                    sparse.path(&blob(), &Affine::IDENTITY);
                    let coverage = sparse.finish(rule).expect("small path");
                    let expected = pixels(&coverage, window);

                    let mut dense = Rasterizer::with_dense(window, mode, 0.05, dense_cells);
                    dense.path(&blob(), &Affine::IDENTITY);
                    let (tight, alpha, returned_cells) =
                        dense.finish_dense_alpha(rule, &mut scratch_alpha);
                    dense_cells = returned_cells;

                    if !tight.is_empty() {
                        let area = coverage.area();
                        assert!(
                            !area.is_empty()
                                && tight.x0 >= area.x0
                                && tight.y0 >= area.y0
                                && tight.x1 <= area.x1
                                && tight.y1 <= area.y1,
                            "tight {tight:?} exceeds sparse area {area:?} for {mode:?} {rule:?} {window:?}"
                        );
                    }
                    let mut got = vec![0_u8; window.width() as usize * window.height() as usize];
                    if !tight.is_empty() {
                        let tw = tight.width() as usize;
                        let ww = window.width() as usize;
                        for y in tight.y0..tight.y1 {
                            let sy = y.abs_diff(tight.y0) as usize;
                            let dy = y.abs_diff(window.y0) as usize;
                            let dx = tight.x0.abs_diff(window.x0) as usize;
                            got[dy * ww + dx..dy * ww + dx + tw]
                                .copy_from_slice(&alpha[sy * tw..(sy + 1) * tw]);
                        }
                    }
                    assert_eq!(got, expected, "{mode:?} {rule:?} {window:?}");
                }
            }
        }
    }

    #[test]
    fn inline_rounding_helpers_are_bit_exact() {
        use crate::geom::round_i32;

        let values = [
            0.0,
            -0.0,
            0.5,
            -0.5,
            0.499_999_999_999_999_94,
            -0.499_999_999_999_999_94,
            0.500_000_000_000_000_1,
            -0.500_000_000_000_000_1,
            1.0,
            -1.0,
            1.5,
            -1.5,
            2.5,
            -2.5,
            1e-12,
            -1e-12,
            123_456.75,
            -123_456.75,
            123_456.5,
            -123_456.5,
            123_456.25,
            -123_456.25,
            1_000_000.0,
            -1_000_000.0,
        ];
        for v in values {
            assert_eq!(floor_i32(v), v.floor() as i32, "floor {v}");
            assert_eq!(ceil_i32(v), v.ceil() as i32, "ceil {v}");
            assert_eq!(round_i32(v), v.round() as i32, "round {v}");
        }
        for i in 0..=4096 {
            let p = f64::from(i) / 4096.0;
            assert_eq!(steps(p), (p * f64::from(UNIT)).round() as i32, "steps {p}");
        }
    }

    #[test]
    fn row_bucketed_short_segments_and_off_clip_outlines_match_reference() {
        // Off-clip closed outlines on all 4 sides must produce zero coverage cleanly.
        let window = IntRect::new(10, 10, 50, 50);
        for off in [
            rect(-40.0, 15.0, 10.0, 45.0),
            rect(50.0, 15.0, 90.0, 45.0),
            rect(15.0, -30.0, 45.0, 10.0),
            rect(15.0, 50.0, 45.0, 90.0),
        ] {
            let cov = draw(&off, window, FULL_AA, FillRule::NonZero);
            assert!(cov.iter().all(|&b| b == 0), "off-clip path drew pixels");
        }

        // Many tiny sub-pixel segments trigger both the single-pixel fast path and row-bucketed
        // sorting (> BUCKET_SORT_MIN_CELLS).
        let small_window = IntRect::new(0, 0, 32, 32);
        let mut many = Path::new();
        for y in 0..32 {
            for x in 0..32 {
                let fx = x as f32 + 0.15;
                let fy = y as f32 + 0.2;
                many.move_to(Point::new(fx, fy))
                    .line_to(Point::new(fx + 0.6, fy + 0.1))
                    .line_to(Point::new(fx + 0.5, fy + 0.7))
                    .close();
            }
        }
        let got = draw(&many, small_window, FULL_AA, FillRule::NonZero);
        assert!(
            got.iter().all(|&v| v > 0 && v < 255),
            "all 1024 triangles should produce interior AA coverage"
        );
    }
}
