//! Repeated pattern cells.
//!
//! A pattern repeats with a fixed period, so one period is drawn into a bitmap and then read back.
//! Cells that overlap their neighbors are drawn into the period once for every neighbor. Upright
//! periods of some size are stretched by less than one pixel, so that every copy starts and ends on
//! whole pixels: copies then meet without seams and never drift. Small or slanted periods are drawn
//! enlarged and averaged for each pixel of the page.

use std::mem;
use std::sync::Arc;

use rupdf_core::{IntRect, Path};
use rupdf_display::{BlendMode, DeviceError, Event, FillRule, Tile};

use crate::Depth;
use crate::cache::{Cell, CellKey};
use crate::clip::Source;
use crate::device::RasterDevice;
use crate::error::device_error;
use crate::geom::{Affine, Vec2, clamped, corners, pixel_bounds};
use crate::layer::{Layer, Mixing, RowBuffer, RowSource};
use crate::sample::Sample;

/// Shortest period in pixels that is stretched to whole pixels, which moves nothing by over 1/128.
const MIN_SNAPPED: f64 = 64.0;
/// Most pixels of one period. Larger ones are drawn onto the page directly.
const MAX_PIXELS: f64 = (1 << 22) as f64;
/// Most neighbors in one direction that a cell may cover.
const MAX_OVERLAP: f64 = 16.0;
/// Most copies drawn one by one.
const MAX_COPIES: f64 = 65_536.0;
/// Patterns inside the cells of other patterns.
const MAX_NESTING: usize = 16;

/// The events of a cell, collected until it is complete.
#[derive(Debug)]
pub(crate) struct Recording {
    tile: Arc<Tile>,
    events: Vec<Event>,
    /// Patterns that started inside the cell and have not ended.
    open: usize,
}

impl Recording {
    pub(crate) const fn new(tile: Arc<Tile>) -> Self {
        Self {
            tile,
            events: Vec::new(),
            open: 0,
        }
    }

    /// Adds an event, and returns `true` when it ends the cell.
    pub(crate) fn push(&mut self, event: &Event) -> bool {
        match event {
            Event::BeginTile(_) => self.open += 1,
            Event::EndTile if self.open == 0 => return true,
            Event::EndTile => self.open -= 1,
            _ => {}
        }
        self.events.push(event.clone());
        false
    }
}

/// How the copies of a cell are placed.
#[derive(Debug, Clone, Copy)]
struct Lattice {
    /// Maps pattern space to pixels.
    matrix: Affine,
    /// Corner of the first cell in pattern space.
    origin: Vec2,
    cell: (f64, f64),
    /// Distances between cells in pattern space, both positive.
    steps: (f64, f64),
    /// The same distances in pixels.
    lengths: (f64, f64),
}

impl Lattice {
    /// Returns `None` when the pattern has no area.
    fn new(tile: &Tile) -> Option<Self> {
        let matrix = Affine::from(tile.transform);
        matrix.invert()?;
        let side = |low: f32, high: f32| {
            let side = f64::from(high) - f64::from(low);
            (side > 0.0 && side.is_finite()).then_some(side)
        };
        let cell = (
            side(tile.cell.x0, tile.cell.x1)?,
            side(tile.cell.y0, tile.cell.y1)?,
        );
        let step = |step: f32, side: f64| {
            let step = f64::from(step).abs();
            if step > 0.0 && step.is_finite() {
                // Cells that lie closer together than this are thinned out.
                step * (side / step / MAX_OVERLAP).ceil().max(1.0)
            } else {
                side
            }
        };
        let steps = (step(tile.x_step, cell.0), step(tile.y_step, cell.1));
        let length = |v: Vec2| matrix.apply_vector(v).length();
        let lengths = (
            length(Vec2::new(steps.0, 0.0)),
            length(Vec2::new(0.0, steps.1)),
        );
        let is_sound = [lengths.0, lengths.1]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0);
        is_sound.then_some(Self {
            matrix,
            origin: Vec2::new(f64::from(tile.cell.x0), f64::from(tile.cell.y0)),
            cell,
            steps,
            lengths,
        })
    }

    fn is_upright(&self) -> bool {
        let Affine { a, b, c, d, .. } = self.matrix;
        (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0)
    }

    /// The distance in pixels between the first cell and another one.
    fn shift(&self, column: f64, row: f64) -> Vec2 {
        let (x, y) = (self.steps.0 * column, self.steps.1 * row);
        self.matrix.apply_vector(Vec2::new(x, y))
    }

    /// Positions of copies along the x and y axes of the page, for upright patterns.
    fn axes(&self) -> (Axis, Axis) {
        let base = self.matrix.apply(self.origin);
        let (across, down) = (self.shift(1.0, 0.0), self.shift(0.0, 1.0));
        // In patterns turned by 90 degrees, columns run down the page.
        let (x, y) = if self.matrix.b == 0.0 && self.matrix.c == 0.0 {
            (across.x, down.y)
        } else {
            (down.x, across.y)
        };
        (
            Axis {
                base: base.x,
                step: x,
            },
            Axis {
                base: base.y,
                step: y,
            },
        )
    }

    /// Columns and rows left of and above the first cell that reach into its period.
    fn overlaps(&self) -> (u32, u32) {
        // Rounding noise must not add a neighbor.
        let count = |cell: f64, step: f64| (cell / step - 1e-4).ceil().max(1.0) as u32 - 1;
        (
            count(self.cell.0, self.steps.0),
            count(self.cell.1, self.steps.1),
        )
    }
}

/// Evenly spaced copies along one axis of the page, with borders on whole pixels.
#[derive(Debug, Clone, Copy)]
struct Axis {
    base: f64,
    step: f64,
}

impl Axis {
    fn border(&self, index: f64) -> i32 {
        (self.base + index * self.step).round() as i32
    }

    /// First pixel of a copy and the pixel after it.
    fn range(&self, index: f64) -> (i32, i32) {
        let (from, to) = (self.border(index), self.border(index + 1.0));
        (from.min(to), from.max(to))
    }

    /// The copy that a pixel belongs to. Steps are longer than a pixel.
    fn index(&self, pixel: i32) -> f64 {
        let index = ((f64::from(pixel) + 0.5 - self.base) / self.step).floor();
        let (from, to) = self.range(index);
        // Rounding a border moves at most one pixel to the neighbor.
        let forward = if self.step > 0.0 { 1.0 } else { -1.0 };
        if pixel < from {
            index - forward
        } else if pixel >= to {
            index + forward
        } else {
            index
        }
    }

    /// The different sizes of the copies that touch `from..to`.
    fn sizes(&self, from: i32, to: i32) -> Vec<u32> {
        let (mut sizes, mut pixel) = (Vec::new(), from);
        while pixel < to {
            let (start, end) = self.range(self.index(pixel));
            let size = end.abs_diff(start);
            if !sizes.contains(&size) {
                sizes.push(size);
            }
            pixel = end.max(pixel + 1);
        }
        sizes
    }

    /// Maps the first copy exactly to the pixels `start..start + size`, as scale and offset.
    fn stretch(&self, start: f64, size: f64) -> (f64, f64) {
        let scale = size / self.step.abs();
        let left = self.base.min(self.base + self.step);
        (scale, start - left * scale)
    }
}

impl RasterDevice {
    /// Paints a finished recording.
    pub(crate) fn paint_pattern(&mut self, recording: &Recording) -> Result<(), DeviceError> {
        let tile = &recording.tile;
        let window = pixel_bounds(tile.area, tile.transform, self.clip.area);
        let Some(lattice) = Lattice::new(tile) else {
            return Ok(());
        };
        if window.is_empty() {
            return Ok(());
        }
        if self.nesting >= MAX_NESTING {
            self.shared
                .warn("pattern left out: patterns are nested too deeply");
            return Ok(());
        }
        let (width, height) = lattice.lengths;
        if lattice.is_upright() && width >= MIN_SNAPPED && height >= MIN_SNAPPED {
            if (width + 1.0) * (height + 1.0) > MAX_PIXELS {
                return self.paint_copies(recording, &lattice, window);
            }
            let (x, y) = lattice.axes();
            let mut cells = Vec::new();
            for h in y.sizes(window.y0, window.y1) {
                for w in x.sizes(window.x0, window.x1) {
                    let (a, e) = x.stretch(0.0, f64::from(w));
                    let (d, f) = y.stretch(0.0, f64::from(h));
                    let to_cell = Affine {
                        a,
                        b: 0.0,
                        c: 0.0,
                        d,
                        e,
                        f,
                    };
                    cells.push(self.cell(recording, &lattice, (w, h), &to_cell)?);
                }
            }
            let channels = self.layer.inks.colorants() + 1;
            let mut rows = SnappedRows {
                cells,
                channels,
                x,
                y,
            };
            self.paint_rows(window, &mut rows);
            return Ok(());
        }
        // Enlarging small periods keeps their thin lines apart from each other.
        let size = |length: f64| {
            let zoom = if length < MIN_SNAPPED {
                4.0
            } else if length < 8.0 * MIN_SNAPPED {
                2.0
            } else {
                1.0
            };
            clamped((length * zoom).ceil(), 1.0, MAX_PIXELS + 1.0)
        };
        let (w, h) = (size(width), size(height));
        if w * h > MAX_PIXELS {
            return self.paint_copies(recording, &lattice, window);
        }
        let Some(inverse) = lattice.matrix.invert() else {
            return Ok(());
        };
        let (a, d) = (w / lattice.steps.0, h / lattice.steps.1);
        let to_cell = inverse.then(&Affine {
            a,
            b: 0.0,
            c: 0.0,
            d,
            e: -lattice.origin.x * a,
            f: -lattice.origin.y * d,
        });
        let mut rows = AveragedRows::new(
            self.cell(recording, &lattice, (w as u32, h as u32), &to_cell)?,
            to_cell,
            (
                clamped(to_cell.a.hypot(to_cell.c), 1.0, w),
                clamped(to_cell.b.hypot(to_cell.d), 1.0, h),
            ),
            self.layer.depth(),
        );
        self.paint_rows(window, &mut rows);
        Ok(())
    }

    fn paint_rows(&mut self, window: IntRect, rows: &mut dyn RowSource) {
        let mixing = Mixing {
            mode: BlendMode::Normal,
            written: self.all_colorants(),
        };
        self.paint(None, window, &mut Source::Rows(rows), mixing);
    }

    /// Draws one period into a bitmap of the given size, or finds it in the cache.
    fn cell(
        &self,
        recording: &Recording,
        lattice: &Lattice,
        size: (u32, u32),
        to_cell: &Affine,
    ) -> Result<Arc<Cell>, DeviceError> {
        let tile = &recording.tile;
        let inks = &self.layer.inks;
        let key = CellKey {
            id: tile.id,
            geometry: [
                tile.transform.a,
                tile.transform.b,
                tile.transform.c,
                tile.transform.d,
                tile.transform.e,
                tile.transform.f,
                tile.cell.x0,
                tile.cell.y0,
                tile.cell.x1,
                tile.cell.y1,
                tile.x_step,
                tile.y_step,
            ]
            .map(f32::to_bits),
            size,
            space: inks.space.clone(),
            colorants: inks.colorants(),
            depth: self.layer.depth(),
            fit: self.hints.image_fit,
            nesting: self.nesting,
            defaults: self
                .defaults
                .as_ref()
                .map_or(0, |defaults| Arc::as_ptr(defaults) as usize),
        };
        // Images are placed differently inside glyphs, so those cells are not shared.
        let is_shared = tile.id != 0 && self.programs.is_empty();
        if is_shared && let Some(cell) = self.shared.cache.cells.get(&key) {
            return Ok(cell);
        }
        // Both sides are at most `MAX_PIXELS`.
        let area = IntRect::new(0, 0, size.0 as i32, size.1 as i32);
        let depth = self.layer.depth();
        let layer = Layer::transparent(area, Arc::clone(inks), depth, self.layer_limit())
            .map_err(device_error)?;
        let mut child = self.child(layer);
        child.nesting += 1;
        let (columns, rows) = lattice.overlaps();
        for row in (0..=rows).rev() {
            for column in (0..=columns).rev() {
                let shift = lattice.shift(-f64::from(column), -f64::from(row));
                child.draw_copy(recording, &Affine::translate(shift).then(to_cell))?;
            }
        }
        let cell = Arc::new(Cell {
            pixmap: child.into_layer()?.pixmap,
            _defaults: self.defaults.clone(),
        });
        if !is_shared {
            return Ok(cell);
        }
        let cost = cell.pixmap.bytes();
        Ok(self.shared.cache.cells.insert(key, cell, cost))
    }

    /// Draws the cell once, clipped to its own size.
    fn draw_copy(&mut self, recording: &Recording, matrix: &Affine) -> Result<(), DeviceError> {
        let tile = &recording.tile;
        let matrix = matrix.to_matrix();
        let mut outline = Path::new();
        outline.rect(tile.cell);
        self.draw(&Event::ClipPath {
            path: Arc::new(outline),
            rule: FillRule::NonZero,
            transform: tile.transform.concat(matrix),
        })?;
        let (hints, defaults) = (self.hints, self.defaults.clone());
        for event in &recording.events {
            self.shared.options.cancel.check()?;
            self.draw(&event.transformed(matrix))?;
        }
        self.hints = hints;
        self.defaults = defaults;
        self.draw(&Event::PopClip)
    }

    /// Draws every visible copy at its place, for cells too large to keep.
    fn paint_copies(
        &mut self,
        recording: &Recording,
        lattice: &Lattice,
        window: IntRect,
    ) -> Result<(), DeviceError> {
        let Some(inverse) = lattice.matrix.invert() else {
            return Ok(());
        };
        let points = corners(window.into(), &inverse);
        // First and last copy that can touch the window along one axis of the pattern.
        let range = |value: &dyn Fn(Vec2) -> f64, origin: f64, cell: f64, step: f64| {
            let low = points
                .iter()
                .map(|p| value(*p))
                .fold(f64::INFINITY, f64::min);
            let high = points
                .iter()
                .map(|p| value(*p))
                .fold(f64::NEG_INFINITY, f64::max);
            let first = ((low - origin - cell) / step).floor();
            (first, ((high - origin) / step).ceil() - first + 1.0)
        };
        let (cell, steps) = (lattice.cell, lattice.steps);
        let (left, columns) = range(&|p| p.x, lattice.origin.x, cell.0, steps.0);
        let (top, rows) = range(&|p| p.y, lattice.origin.y, cell.1, steps.1);
        if columns.is_nan() || rows.is_nan() || columns * rows > MAX_COPIES {
            self.shared
                .warn("pattern left out: too many copies of a large cell");
            return Ok(());
        }
        let depth = self.layer.depth();
        let inks = Arc::clone(&self.layer.inks);
        let layer =
            Layer::transparent(window, inks, depth, self.layer_limit()).map_err(device_error)?;
        let mut child = self.child(layer);
        child.nesting += 1;
        for row in 0..rows as u32 {
            for column in 0..columns as u32 {
                let (column, row) = (left + f64::from(column), top + f64::from(row));
                let shift = Affine::translate(lattice.shift(column, row));
                let place = if lattice.is_upright() {
                    shift.then(&snapped(lattice, column, row))
                } else {
                    shift
                };
                child.draw_copy(recording, &place)?;
            }
        }
        let layer = child.into_layer()?;
        self.composite(&layer, 1.0, BlendMode::Normal);
        Ok(())
    }
}

/// Moves the borders of one copy to whole pixels.
fn snapped(lattice: &Lattice, column: f64, row: f64) -> Affine {
    let (x, y) = lattice.axes();
    let is_turned = lattice.matrix.a == 0.0 && lattice.matrix.d == 0.0;
    let (along_x, along_y) = if is_turned {
        (row, column)
    } else {
        (column, row)
    };
    let stretch = |axis: Axis, index: f64| {
        let (from, to) = axis.range(index);
        if from == to {
            return (1.0, 0.0);
        }
        let own = Axis {
            base: axis.base + index * axis.step,
            ..axis
        };
        own.stretch(f64::from(from), f64::from(to) - f64::from(from))
    };
    let ((a, e), (d, f)) = (stretch(x, along_x), stretch(y, along_y));
    Affine {
        a,
        b: 0.0,
        c: 0.0,
        d,
        e,
        f,
    }
}

/// Copies whole pixels from stretched periods.
struct SnappedRows {
    /// One for each size that occurs.
    cells: Vec<Arc<Cell>>,
    /// Samples per pixel.
    channels: usize,
    x: Axis,
    y: Axis,
}

impl RowSource for SnappedRows {
    fn fill(&mut self, y: i32, x0: i32, x1: i32, out: &mut RowBuffer) {
        match out.samples.depth() {
            Depth::Eight => self.copy(y, x0, x1, u8::of_mut(&mut out.samples)),
            Depth::Sixteen => self.copy(y, x0, x1, u16::of_mut(&mut out.samples)),
        }
    }
}

impl SnappedRows {
    fn copy<S: Sample>(&self, y: i32, x0: i32, x1: i32, mut out: &mut [S]) {
        let (top, bottom) = self.y.range(self.y.index(y));
        let mut x = x0;
        while x < x1 {
            let (left, right) = self.x.range(self.x.index(x));
            let end = right.clamp(x + 1, x1);
            let size = (right.abs_diff(left), bottom.abs_diff(top));
            let cell = self
                .cells
                .iter()
                .find(|cell| (cell.pixmap.width(), cell.pixmap.height()) == size);
            let samples = end.abs_diff(x) as usize * self.channels;
            let (own, rest) = mem::take(&mut out).split_at_mut(samples);
            let part = cell.and_then(|cell| cell.pixmap.part::<S>(y - top, x - left, end - left));
            if let Some(part) = part {
                own.copy_from_slice(part);
            } else {
                own.fill(S::default());
            }
            (x, out) = (end, rest);
        }
    }
}

/// Maximum pixel count of a pre-baked repeating averaged pattern tile.
const MAX_BAKED_TILE_PIXELS: usize = 65_536;
/// Maximum byte size of a pre-baked repeating averaged pattern tile.
const MAX_BAKED_TILE_BYTES: usize = 256 * 1024;

/// Cached horizontal column weights for an axis-aligned span `x0..x0 + count`.
struct ColumnCache {
    x0: i32,
    count: usize,
    /// `offsets[i]..offsets[i + 1]` slices `taps` for output column `i`.
    offsets: Vec<usize>,
    /// `(cell_column, horizontal_weight)` pairs.
    taps: Vec<(u32, f32)>,
}

/// Pre-averaged single repeating period for exact integer-period axis-aligned 8-bit patterns.
struct BakedTile {
    width: usize,
    height: usize,
    channels: usize,
    data: Vec<u8>,
}

/// Averages the part of a period under each pixel.
struct AveragedRows {
    cell: Arc<Cell>,
    /// Maps pixels to pixels of the period, which repeats.
    to_cell: Affine,
    /// Size of a pixel in the period.
    footprint: (f64, f64),
    /// Reusable per-pixel accumulator (avoids per-row heap allocations).
    sums: Vec<f32>,
    /// Vertically blended cell row (`cell.width * channels` floats) for axis-aligned patterns.
    blended_row: Vec<f32>,
    /// Cached horizontal column taps reused across rows of the same scanline span.
    col_cache: Option<ColumnCache>,
    /// Pre-baked tile when the axis-aligned pattern repeats with an exact integer pixel period.
    baked_tile: Option<BakedTile>,
}

impl AveragedRows {
    fn new(cell: Arc<Cell>, to_cell: Affine, footprint: (f64, f64), depth: Depth) -> Self {
        let channels = cell.pixmap.channels();
        let is_axis_aligned = to_cell.b == 0.0 && to_cell.c == 0.0;
        let mut rows = Self {
            cell,
            to_cell,
            footprint,
            sums: vec![0.0_f32; channels],
            blended_row: Vec::new(),
            col_cache: None,
            baked_tile: None,
        };
        if is_axis_aligned && depth == Depth::Eight {
            rows.baked_tile = rows.try_bake_tile_8();
        }
        rows
    }

    /// Pre-renders one averaged tile when an axis-aligned 8-bit pattern repeats on an exact
    /// integer pixel period along both axes.
    fn try_bake_tile_8(&mut self) -> Option<BakedTile> {
        let pixmap = &self.cell.pixmap;
        let (cell_w, cell_h) = (pixmap.width(), pixmap.height());
        let channels = pixmap.channels();
        let (a, d) = (self.to_cell.a.abs(), self.to_cell.d.abs());
        if !(a > 1e-9 && d > 1e-9 && a.is_finite() && d.is_finite()) {
            return None;
        }
        let period_x = f64::from(cell_w) / a;
        let period_y = f64::from(cell_h) / d;
        let px = period_x.round();
        let py = period_y.round();
        if !(px >= 1.0 && py >= 1.0)
            || (period_x - px).abs() > 1e-9 * px
            || (period_y - py).abs() > 1e-9 * py
        {
            return None;
        }
        let (tw, th) = (px as usize, py as usize);
        let pixels = tw.checked_mul(th)?;
        let bytes = pixels.checked_mul(channels)?;
        if pixels > MAX_BAKED_TILE_PIXELS || bytes > MAX_BAKED_TILE_BYTES {
            return None;
        }
        let mut data = vec![0_u8; bytes];
        let row_bytes = tw * channels;
        for y in 0..th {
            let dst = &mut data[y * row_bytes..(y + 1) * row_bytes];
            self.average_axis_aligned_8(y as i32, 0, dst);
        }
        Some(BakedTile {
            width: tw,
            height: th,
            channels,
            data,
        })
    }

    fn ensure_col_cache(&mut self, x0: i32, count: usize) {
        if self
            .col_cache
            .as_ref()
            .is_some_and(|cache| cache.x0 == x0 && cache.count == count)
        {
            return;
        }
        let width = self.cell.pixmap.width();
        let mut offsets = Vec::with_capacity(count + 1);
        let mut taps = Vec::with_capacity(count.saturating_mul(2));
        offsets.push(0);
        for i in 0..count {
            let at_x = (f64::from(x0 + i as i32) + 0.5) * self.to_cell.a + self.to_cell.e;
            each_part(at_x, self.footprint.0, width, |column, across| {
                taps.push((column, across));
            });
            offsets.push(taps.len());
        }
        self.col_cache = Some(ColumnCache {
            x0,
            count,
            offsets,
            taps,
        });
    }

    fn average_axis_aligned_8(&mut self, y: i32, x0: i32, out: &mut [u8]) {
        let channels = self.cell.pixmap.channels();
        let count = out.len() / channels.max(1);
        if count == 0 {
            return;
        }
        self.ensure_col_cache(x0, count);
        let pixmap = &self.cell.pixmap;
        let (width, height) = (pixmap.width() as usize, pixmap.height());
        let row_len = width * channels;
        if self.blended_row.len() != row_len {
            self.blended_row.resize(row_len, 0.0);
        }
        self.blended_row.fill(0.0);
        let at_y = (f64::from(y) + 0.5) * self.to_cell.d + self.to_cell.f;
        let blended = &mut self.blended_row;
        each_part(at_y, self.footprint.1, height, |row, down| {
            let Some(src_row) = pixmap.row::<u8>(row as i32) else {
                return;
            };
            let (dst_chunks, dst_rem) = blended.as_chunks_mut::<8>();
            let (src_chunks, src_rem) = src_row.as_chunks::<8>();
            for (d, s) in dst_chunks.iter_mut().zip(src_chunks) {
                for i in 0..8 {
                    d[i] += f32::from(s[i]) * down;
                }
            }
            for (d, s) in dst_rem.iter_mut().zip(src_rem) {
                *d += f32::from(*s) * down;
            }
        });
        let Some(cache) = self.col_cache.as_ref() else {
            return;
        };
        if channels == 4 {
            for (i, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let start = cache.offsets[i];
                let end = cache.offsets[i + 1];
                let mut acc = [0.0_f32; 4];
                for &(col, across) in &cache.taps[start..end] {
                    let base = col as usize * 4;
                    if let Some(src) = blended.get(base..base + 4) {
                        acc[0] += src[0] * across;
                        acc[1] += src[1] * across;
                        acc[2] += src[2] * across;
                        acc[3] += src[3] * across;
                    }
                }
                for (dst, val) in pixel.iter_mut().zip(acc) {
                    *dst = val.clamp(0.0, 255.0).round() as u8;
                }
            }
        } else {
            for (i, pixel) in out.chunks_exact_mut(channels).enumerate() {
                let start = cache.offsets[i];
                let end = cache.offsets[i + 1];
                self.sums.fill(0.0);
                for &(col, across) in &cache.taps[start..end] {
                    let base = col as usize * channels;
                    if let Some(src) = blended.get(base..base + channels) {
                        for (sum, &val) in self.sums.iter_mut().zip(src) {
                            *sum += val * across;
                        }
                    }
                }
                for (sample, &sum) in pixel.iter_mut().zip(&self.sums) {
                    *sample = sum.clamp(0.0, 255.0).round() as u8;
                }
            }
        }
    }

    fn blit_baked_8(tile: &BakedTile, y: i32, x0: i32, mut out: &mut [u8]) {
        let ch = tile.channels;
        let ty = y.rem_euclid(tile.height as i32) as usize;
        let tile_row = &tile.data[ty * tile.width * ch..(ty + 1) * tile.width * ch];
        let mut tx = x0.rem_euclid(tile.width as i32) as usize;
        while !out.is_empty() {
            let take_px = (tile.width - tx).min(out.len() / ch);
            if take_px == 0 {
                break;
            }
            let take_bytes = take_px * ch;
            let (dst, rest) = mem::take(&mut out).split_at_mut(take_bytes);
            dst.copy_from_slice(&tile_row[tx * ch..tx * ch + take_bytes]);
            tx = 0;
            out = rest;
        }
    }

    fn average_axis_aligned<S: Sample>(&mut self, y: i32, x0: i32, out: &mut [S]) {
        let channels = self.cell.pixmap.channels();
        let count = out.len() / channels.max(1);
        if count == 0 {
            return;
        }
        self.ensure_col_cache(x0, count);
        let pixmap = &self.cell.pixmap;
        let (width, height) = (pixmap.width() as usize, pixmap.height());
        let row_len = width * channels;
        if self.blended_row.len() != row_len {
            self.blended_row.resize(row_len, 0.0);
        }
        self.blended_row.fill(0.0);
        let at_y = (f64::from(y) + 0.5) * self.to_cell.d + self.to_cell.f;
        let blended = &mut self.blended_row;
        each_part(at_y, self.footprint.1, height, |row, down| {
            let Some(src_row) = pixmap.row::<S>(row as i32) else {
                return;
            };
            for (d, s) in blended.iter_mut().zip(src_row) {
                *d += s.to_unit() * down;
            }
        });
        let Some(cache) = self.col_cache.as_ref() else {
            return;
        };
        for (i, pixel) in out.chunks_exact_mut(channels).enumerate() {
            let start = cache.offsets[i];
            let end = cache.offsets[i + 1];
            self.sums.fill(0.0);
            for &(col, across) in &cache.taps[start..end] {
                let base = col as usize * channels;
                if let Some(src) = blended.get(base..base + channels) {
                    for (sum, &val) in self.sums.iter_mut().zip(src) {
                        *sum += val * across;
                    }
                }
            }
            for (sample, &sum) in pixel.iter_mut().zip(&self.sums) {
                *sample = S::from_unit(sum);
            }
        }
    }

    fn average_general<S: Sample>(&mut self, y: i32, x0: i32, out: &mut [S]) {
        let pixmap = &self.cell.pixmap;
        let (width, height) = (pixmap.width(), pixmap.height());
        let channels = pixmap.channels();
        for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
            let center = Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
            let at = self.to_cell.apply(center);
            self.sums.fill(0.0);
            each_part(at.y, self.footprint.1, height, |row, down| {
                let Some(row) = pixmap.row::<S>(row as i32) else {
                    return;
                };
                each_part(at.x, self.footprint.0, width, |column, across| {
                    let start = column as usize * channels;
                    let samples = row.get(start..start + channels).unwrap_or(&[]);
                    let factor = across * down;
                    for (sum, sample) in self.sums.iter_mut().zip(samples) {
                        *sum += sample.to_unit() * factor;
                    }
                });
            });
            for (sample, &sum) in pixel.iter_mut().zip(&self.sums) {
                *sample = S::from_unit(sum);
            }
        }
    }
}

impl RowSource for AveragedRows {
    fn fill(&mut self, y: i32, x0: i32, _x1: i32, out: &mut RowBuffer) {
        let is_axis_aligned = self.to_cell.b == 0.0 && self.to_cell.c == 0.0;
        match out.samples.depth() {
            Depth::Eight => {
                let dst = u8::of_mut(&mut out.samples);
                if let Some(tile) = self.baked_tile.as_ref() {
                    Self::blit_baked_8(tile, y, x0, dst);
                } else if is_axis_aligned {
                    self.average_axis_aligned_8(y, x0, dst);
                } else {
                    self.average_general(y, x0, dst);
                }
            }
            Depth::Sixteen => {
                let dst = u16::of_mut(&mut out.samples);
                if is_axis_aligned {
                    self.average_axis_aligned(y, x0, dst);
                } else {
                    self.average_general(y, x0, dst);
                }
            }
        }
    }
}

/// Calls `part` for every pixel of a repeating row that lies under a stretch, with its share.
fn each_part(center: f64, length: f64, count: u32, mut part: impl FnMut(u32, f32)) {
    let start = (center - length / 2.0).rem_euclid(f64::from(count));
    let end = start + length;
    if !end.is_finite() {
        return;
    }
    let mut pixel = start.floor();
    while pixel < end {
        let share = (end.min(pixel + 1.0) - start.max(pixel)) / length;
        part(pixel as u32 % count, share as f32);
        pixel += 1.0;
    }
}

#[cfg(test)]
mod tests {
    use rupdf_core::{Matrix, Rect};

    use super::*;

    fn tile(cell: Rect, step: f32, transform: Matrix) -> Tile {
        Tile {
            area: Rect::INFINITE,
            cell,
            x_step: step,
            y_step: step,
            transform,
            id: 0,
        }
    }

    #[test]
    fn borders_do_not_drift() {
        let axis = Axis {
            base: 0.25,
            step: 70.3,
        };
        assert_eq!(axis.range(0.0), (0, 71));
        assert_eq!(axis.range(1000.0), (70_300, 70_371));
        for pixel in -500..500 {
            let (from, to) = axis.range(axis.index(pixel));
            assert!((from..to).contains(&pixel), "{pixel}");
        }
        let mirrored = Axis {
            base: 10.0,
            step: -70.3,
        };
        for pixel in -500..500 {
            let (from, to) = mirrored.range(mirrored.index(pixel));
            assert!((from..to).contains(&pixel), "{pixel}");
        }
        let mut sizes = axis.sizes(0, 1000);
        sizes.sort_unstable();
        assert_eq!(sizes, [70, 71]);
    }

    #[test]
    fn overlapping_neighbors_are_counted() {
        let overlaps = |side: f32, step: f32| {
            let cell = Rect::new(0.0, 0.0, side, side);
            Lattice::new(&tile(cell, step, Matrix::IDENTITY))
                .expect("has an area")
                .overlaps()
        };
        assert_eq!(overlaps(10.0, 10.0), (0, 0));
        assert_eq!(overlaps(5.0, 10.0), (0, 0));
        assert_eq!(overlaps(25.0, 10.0), (2, 2));
        // Absurdly close cells are thinned out.
        assert!(overlaps(1e6, 1e-3).0 < 16);
        assert!(Lattice::new(&tile(Rect::default(), 1.0, Matrix::IDENTITY)).is_none());
    }

    #[test]
    fn shares_wrap_around_and_add_up() {
        let mut parts = Vec::new();
        each_part(0.25, 1.0, 4, |index, share| parts.push((index, share)));
        assert_eq!(parts, [(3, 0.25), (0, 0.75)]);
        let mut sum = 0.0;
        each_part(17.3, 3.7, 4, |_, share| sum += share);
        assert!((sum - 1.0_f32).abs() < 1e-6);
    }

    #[test]
    fn axis_aligned_averaged_rows_match_general_averaging() {
        use crate::{AlphaChannel, PixelFormat, Pixmap};
        use rupdf_color::ColorSpace;

        let format =
            PixelFormat::new(ColorSpace::device_rgb()).with_alpha(AlphaChannel::Premultiplied);
        let mut pixmap =
            Pixmap::new(IntRect::new(0, 0, 12, 8), format, 1024 * 1024).expect("small tile");
        let buf = pixmap.samples_8_mut().expect("8-bit samples");
        for (idx, px) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px[0] = ((idx * 37) % 251) as u8;
            px[1] = ((idx * 73) % 251) as u8;
            px[2] = ((idx * 19) % 251) as u8;
            px[3] = 255;
        }
        let cell = Arc::new(Cell {
            pixmap,
            _defaults: None,
        });

        // 1. Exact integer period (4x2 output tile -> baked blit path).
        let to_cell_int = Affine {
            a: 3.0,
            b: 0.0,
            c: 0.0,
            d: 4.0,
            e: 0.25,
            f: 0.5,
        };
        let mut fast_int =
            AveragedRows::new(Arc::clone(&cell), to_cell_int, (3.0, 4.0), Depth::Eight);
        assert!(fast_int.baked_tile.is_some());
        let mut slow_int =
            AveragedRows::new(Arc::clone(&cell), to_cell_int, (3.0, 4.0), Depth::Eight);
        slow_int.baked_tile = None;

        for y in -5..12 {
            let mut got = vec![0_u8; 32 * 4];
            let mut want = vec![0_u8; 32 * 4];
            AveragedRows::blit_baked_8(
                fast_int.baked_tile.as_ref().expect("baked"),
                y,
                -7,
                &mut got,
            );
            slow_int.average_general(y, -7, &mut want);
            for (g, w) in got.iter().zip(&want) {
                assert!(g.abs_diff(*w) <= 1, "int period y={y}: {g} vs {w}");
            }
        }

        // 2. Fractional period (row-preblend + cached column taps path).
        let to_cell_frac = Affine {
            a: 1.7,
            b: 0.0,
            c: 0.0,
            d: 2.3,
            e: 0.4,
            f: 0.9,
        };
        let mut fast_frac =
            AveragedRows::new(Arc::clone(&cell), to_cell_frac, (1.7, 2.3), Depth::Eight);
        assert!(fast_frac.baked_tile.is_none());
        let mut slow_frac = AveragedRows::new(cell, to_cell_frac, (1.7, 2.3), Depth::Eight);
        for y in 0..8 {
            let mut got = vec![0_u8; 24 * 4];
            let mut want = vec![0_u8; 24 * 4];
            fast_frac.average_axis_aligned_8(y, 3, &mut got);
            slow_frac.average_general(y, 3, &mut want);
            for (g, w) in got.iter().zip(&want) {
                assert!(g.abs_diff(*w) <= 1, "frac period y={y}: {g} vs {w}");
            }
        }
    }
}
