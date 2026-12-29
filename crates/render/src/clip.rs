//! Clips, and painting through them.

use std::sync::Arc;

use rupdf_core::IntRect;

use crate::Depth;
use crate::cache::MaskData;
use crate::coverage::{Cover, Coverage, scale};
use crate::inks::Solid;
use crate::layer::{Colors, Layer, Mixing, RowBuffer, RowSource, Run};

/// Maximum deferred non-rectangular clip masks kept before collapsing into one intersection.
const MAX_DEFERRED_CLIPS: usize = 8;

/// The pixels that may be painted.
#[derive(Debug, Clone)]
pub(crate) struct Clip {
    pub(crate) area: IntRect,
    /// Non-rectangular clip masks kept lazily until painting touches their area.
    shapes: Vec<Arc<Coverage>>,
    /// Product of all soft masks.
    opacity: Option<Arc<Coverage>>,
}

impl Clip {
    pub(crate) const fn new(area: IntRect) -> Self {
        Self {
            area,
            shapes: Vec::new(),
            opacity: None,
        }
    }

    pub(crate) fn intersect_area(&mut self, area: IntRect) {
        self.area = self.area.intersect(area);
        if self.area.is_empty() {
            self.shapes.clear();
            self.opacity = None;
        }
    }

    pub(crate) fn intersect_shape(&mut self, coverage: Coverage) {
        self.intersect_area(coverage.area());
        if self.area.is_empty() || coverage.is_solid_rect(self.area) {
            return;
        }
        if self.shapes.len() >= MAX_DEFERRED_CLIPS {
            let mut merged = coverage;
            for existing in self.shapes.drain(..) {
                merged = existing.intersect(&merged);
            }
            self.intersect_area(merged.area());
            if !self.area.is_empty() && !merged.is_solid_rect(self.area) {
                self.shapes.push(Arc::new(merged));
            }
        } else {
            self.shapes.push(Arc::new(coverage));
        }
    }

    pub(crate) fn intersect_opacity(&mut self, coverage: Coverage) {
        self.intersect_area(coverage.area());
        if self.area.is_empty() {
            return;
        }
        self.opacity = Some(product(self.opacity.as_deref(), coverage));
    }

    /// Whether no non-rectangular clip shape or soft mask is active.
    pub(crate) fn is_unmasked(&self) -> bool {
        self.shapes.is_empty() && self.opacity.is_none()
    }
}

fn product(old: Option<&Coverage>, new: Coverage) -> Arc<Coverage> {
    Arc::new(match old {
        Some(old) => old.intersect(&new),
        None => new,
    })
}

/// Reference to either a sparse span-encoded [`Coverage`] or a dense row-major alpha bitmap.
#[derive(Debug, Clone, Copy)]
pub(crate) enum MaskRef<'a> {
    Sparse(&'a Coverage),
    Dense { area: IntRect, alpha: &'a [u8] },
}

/// Coverage moved by whole pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placed<'a> {
    pub(crate) mask: MaskRef<'a>,
    pub(crate) dx: i32,
    pub(crate) dy: i32,
}

impl<'a> Placed<'a> {
    pub(crate) const fn new(coverage: &'a Coverage) -> Self {
        Self {
            mask: MaskRef::Sparse(coverage),
            dx: 0,
            dy: 0,
        }
    }

    pub(crate) const fn dense(area: IntRect, alpha: &'a [u8], dx: i32, dy: i32) -> Self {
        Self {
            mask: MaskRef::Dense { area, alpha },
            dx,
            dy,
        }
    }

    pub(crate) fn from_mask_data(data: &'a MaskData, dx: i32, dy: i32) -> Self {
        match data {
            MaskData::Sparse(coverage) => Self {
                mask: MaskRef::Sparse(coverage),
                dx,
                dy,
            },
            MaskData::Dense { area, alpha } => Self {
                mask: MaskRef::Dense { area: *area, alpha },
                dx,
                dy,
            },
        }
    }

    fn area(&self) -> IntRect {
        let base = match self.mask {
            MaskRef::Sparse(coverage) => coverage.area(),
            MaskRef::Dense { area, .. } => area,
        };
        base.translate(self.dx, self.dy)
    }

    fn spans_within(
        &self,
        y: i32,
        (x0, x1): (i32, i32),
        mut each: impl FnMut(i32, i32, Cover<'_>),
    ) {
        let ly = y - self.dy;
        let (lx0, lx1) = (x0 - self.dx, x1 - self.dx);
        match self.mask {
            MaskRef::Sparse(coverage) => {
                coverage.spans_within(ly, (lx0, lx1), |from, to, cover| {
                    each(from + self.dx, to + self.dx, cover);
                });
            }
            MaskRef::Dense { area, alpha } => {
                if ly < area.y0 || ly >= area.y1 {
                    return;
                }
                let from = lx0.max(area.x0);
                let to = lx1.min(area.x1);
                if from >= to {
                    return;
                }
                let width = area.width() as usize;
                let row_off = ly.abs_diff(area.y0) as usize * width;
                let c0 = from.abs_diff(area.x0) as usize;
                let c1 = to.abs_diff(area.x0) as usize;
                if let Some(slice) = alpha.get(row_off + c0..row_off + c1) {
                    each(from + self.dx, to + self.dx, Cover::Values(slice));
                }
            }
        }
    }

    fn multiply_row(&self, y: i32, x0: i32, out: &mut [u8]) {
        let ly = y - self.dy;
        let lx0 = x0 - self.dx;
        match self.mask {
            MaskRef::Sparse(coverage) => coverage.multiply_row(ly, lx0, out),
            MaskRef::Dense { area, alpha } => {
                if ly < area.y0 || ly >= area.y1 {
                    out.fill(0);
                    return;
                }
                let end = lx0.saturating_add(i32::try_from(out.len()).unwrap_or(i32::MAX));
                let from = lx0.max(area.x0);
                let to = end.min(area.x1);
                if from >= to {
                    out.fill(0);
                    return;
                }
                let dst0 = from.abs_diff(lx0) as usize;
                let dst1 = to.abs_diff(lx0) as usize;
                out[..dst0].fill(0);
                let width = area.width() as usize;
                let row_off = ly.abs_diff(area.y0) as usize * width;
                let c0 = from.abs_diff(area.x0) as usize;
                let c1 = to.abs_diff(area.x0) as usize;
                if let Some(src) = alpha.get(row_off + c0..row_off + c1) {
                    for (o, &cov) in out[dst0..dst1].iter_mut().zip(src) {
                        *o = scale(*o, cov);
                    }
                }
                out[dst1..].fill(0);
            }
        }
    }
}

/// Where colors come from.
pub(crate) enum Source<'a> {
    Solid(&'a Solid),
    Rows(&'a mut dyn RowSource),
}

/// Paints on a layer, through a clip and a mask of the object itself.
#[derive(Debug)]
pub(crate) struct Brush {
    buffer: RowBuffer,
    shape: Vec<u8>,
    opacity: Vec<u8>,
}

impl Default for Brush {
    fn default() -> Self {
        Self::new()
    }
}

impl Brush {
    pub(crate) fn new() -> Self {
        Self {
            buffer: RowBuffer::new(Depth::Eight),
            shape: Vec::new(),
            opacity: Vec::new(),
        }
    }

    /// Paints the pixels of `area` that `clip` and `object` let through.
    pub(crate) fn paint(
        &mut self,
        layer: &mut Layer,
        clip: &Clip,
        object: Option<Placed<'_>>,
        area: IntRect,
        source: &mut Source<'_>,
        mixing: Mixing,
    ) {
        if self.buffer.samples.depth() != layer.depth() {
            self.buffer = RowBuffer::new(layer.depth());
        }
        let mut area = area.intersect(clip.area).intersect(layer.area());
        if let Some(object) = &object {
            area = area.intersect(object.area());
        }
        if area.is_empty() {
            return;
        }
        let opacity = clip.opacity.as_deref().map(Placed::new);
        let range = (area.x0, area.x1);
        let is_split = layer.tracks_shape() && opacity.is_some();
        let mask_count =
            usize::from(object.is_some()) + clip.shapes.len() + usize::from(opacity.is_some());
        for y in area.y0..area.y1 {
            let mut run = |x0: i32, x1: i32, shape: Cover<'_>, opacity: Cover<'_>| {
                let run = Run {
                    y,
                    x0,
                    x1,
                    shape,
                    opacity,
                };
                paint_run(layer, &mut self.buffer, &run, source, mixing);
            };
            if mask_count == 0 {
                run(area.x0, area.x1, Cover::FULL, Cover::FULL);
            } else if mask_count == 1 && !is_split {
                let only = object
                    .or_else(|| clip.shapes.first().map(|s| Placed::new(s)))
                    .or(opacity);
                if let Some(only) = only {
                    only.spans_within(y, range, |x0, x1, cover| {
                        run(x0, x1, cover, Cover::FULL);
                    });
                }
            } else {
                let width = area.width() as usize;
                self.shape.clear();
                self.shape.resize(width, 255);
                self.opacity.clear();
                self.opacity.resize(width, 255);
                if let Some(obj) = &object {
                    multiply(obj, y, area.x0, &mut self.shape);
                }
                for mask in &clip.shapes {
                    multiply(&Placed::new(mask), y, area.x0, &mut self.shape);
                }
                if let Some(mask) = &opacity {
                    let target = if is_split {
                        &mut self.opacity
                    } else {
                        &mut self.shape
                    };
                    multiply(mask, y, area.x0, target);
                }
                let mut x = area.x0;
                for part in self.shape.chunk_by(|a, b| (*a == 0) == (*b == 0)) {
                    let start = x.abs_diff(area.x0) as usize;
                    let end = x + part.len() as i32;
                    if part[0] != 0 {
                        let opacity = &self.opacity[start..start + part.len()];
                        run(x, end, Cover::Values(part), Cover::Values(opacity));
                    }
                    x = end;
                }
            }
        }
    }

    /// Paints `area` with a uniform object coverage `cover` through `clip`.
    pub(crate) fn paint_uniform(
        &mut self,
        layer: &mut Layer,
        clip: &Clip,
        area: IntRect,
        cover: u8,
        source: &mut Source<'_>,
        mixing: Mixing,
    ) {
        if cover == 0 {
            return;
        }
        if cover == 255 {
            self.paint(layer, clip, None, area, source, mixing);
            return;
        }
        if self.buffer.samples.depth() != layer.depth() {
            self.buffer = RowBuffer::new(layer.depth());
        }
        let area = area.intersect(clip.area).intersect(layer.area());
        if area.is_empty() {
            return;
        }
        let opacity = clip.opacity.as_deref().map(Placed::new);
        if clip.shapes.is_empty() && opacity.is_none() {
            for y in area.y0..area.y1 {
                let run = Run {
                    y,
                    x0: area.x0,
                    x1: area.x1,
                    shape: Cover::Uniform(cover),
                    opacity: Cover::FULL,
                };
                paint_run(layer, &mut self.buffer, &run, source, mixing);
            }
            return;
        }
        let is_split = layer.tracks_shape() && opacity.is_some();
        let width = area.width() as usize;
        for y in area.y0..area.y1 {
            self.shape.clear();
            self.shape.resize(width, cover);
            self.opacity.clear();
            self.opacity.resize(width, 255);
            for mask in &clip.shapes {
                multiply(&Placed::new(mask), y, area.x0, &mut self.shape);
            }
            if let Some(mask) = &opacity {
                let target = if is_split {
                    &mut self.opacity
                } else {
                    &mut self.shape
                };
                multiply(mask, y, area.x0, target);
            }
            let mut x = area.x0;
            for part in self.shape.chunk_by(|a, b| (*a == 0) == (*b == 0)) {
                let start = x.abs_diff(area.x0) as usize;
                let end = x + part.len() as i32;
                if part[0] != 0 {
                    let opacity_slice = &self.opacity[start..start + part.len()];
                    let run = Run {
                        y,
                        x0: x,
                        x1: end,
                        shape: Cover::Values(part),
                        opacity: Cover::Values(opacity_slice),
                    };
                    paint_run(layer, &mut self.buffer, &run, source, mixing);
                }
                x = end;
            }
        }
    }
}

fn multiply(mask: &Placed<'_>, y: i32, x0: i32, out: &mut [u8]) {
    mask.multiply_row(y, x0, out);
}

fn paint_run(
    layer: &mut Layer,
    buffer: &mut RowBuffer,
    run: &Run<'_>,
    source: &mut Source<'_>,
    mixing: Mixing,
) {
    match source {
        Source::Solid(solid) => layer.composite(run, Colors::Solid(solid), mixing),
        Source::Rows(rows) => {
            let pixels = run.x1.abs_diff(run.x0) as usize;
            buffer
                .samples
                .ensure_len(pixels * (layer.inks.colorants() + 1));
            buffer.shape.clear();
            rows.fill(run.y, run.x0, run.x1, buffer);
            if layer.tracks_shape() && buffer.shape.is_empty() {
                buffer.shape_from_alpha(layer.inks.colorants());
            }
            layer.composite(run, Colors::Pixels(buffer), mixing);
        }
    }
}

#[cfg(test)]
mod tests {
    use rupdf_color::{ColorSpace, ComponentMask, Separations};
    use rupdf_display::BlendMode;

    use super::*;
    use crate::coverage::CoverageBuilder;
    use crate::inks::Inks;
    use crate::{AlphaChannel, Pixmap};

    fn mask(x0: i32, values: &[u8]) -> Coverage {
        let mut builder = CoverageBuilder::new(0);
        builder.dense(x0, values);
        builder.end_row();
        builder.finish()
    }

    fn paint(clip: &Clip, object: Option<Placed<'_>>) -> Vec<u8> {
        let inks = Inks::new(&ColorSpace::device_gray(), Separations::new()).expect("gray");
        let format = inks.format(AlphaChannel::None, Depth::Eight);
        let area = IntRect::new(0, 0, 6, 1);
        let pixmap = Pixmap::new(area, format, 1 << 10).expect("small");
        let mut layer = Layer::page(pixmap, Arc::new(inks));
        let white = Solid::new(&[1.0], 1.0, ComponentMask::first(1), Depth::Eight);
        let mixing = Mixing {
            mode: BlendMode::Normal,
            written: ComponentMask::first(1),
        };
        let mut source = Source::Solid(&white);
        Brush::new().paint(&mut layer, clip, object, area, &mut source, mixing);
        layer.pixmap.row_8(0).expect("one row").to_vec()
    }

    #[test]
    fn clips_multiply() {
        let mut clip = Clip::new(IntRect::new(1, 0, 6, 1));
        assert_eq!(paint(&clip, None), [0, 255, 255, 255, 255, 255]);
        clip.intersect_shape(mask(0, &[255, 128, 255, 255, 0, 0]));
        assert_eq!(paint(&clip, None), [0, 128, 255, 255, 0, 0]);
        clip.intersect_opacity(mask(0, &[255, 255, 128, 0, 255, 255]));
        assert_eq!(paint(&clip, None), [0, 128, 128, 0, 0, 0]);
    }

    #[test]
    fn objects_can_be_moved() {
        let clip = Clip::new(IntRect::new(0, 0, 6, 1));
        let object = mask(-1, &[7, 8, 9]);
        let placed = Placed {
            mask: MaskRef::Sparse(&object),
            dx: 4,
            dy: 0,
        };
        assert_eq!(paint(&clip, Some(placed)), [0, 0, 0, 7, 8, 9]);
    }

    #[test]
    fn solid_rect_clip_stays_unmasked_and_nested_clips_compose_lazily() {
        let mut clip = Clip::new(IntRect::new(0, 0, 6, 1));
        // A full-coverage rectangular mask keeps the clip in fast `IntRect` mode.
        clip.intersect_shape(mask(1, &[255, 255, 255, 255]));
        assert!(clip.is_unmasked());
        assert_eq!(clip.area, IntRect::new(1, 0, 5, 1));

        // Multiple non-rectangular masks compose accurately without eager full-page merges.
        clip.intersect_shape(mask(0, &[255, 128, 255, 200, 255, 0]));
        clip.intersect_shape(mask(0, &[255, 255, 128, 128, 0, 0]));
        assert!(!clip.is_unmasked());
        assert_eq!(paint(&clip, None), [0, 128, 128, scale(200, 128), 0, 0]);
    }
}
