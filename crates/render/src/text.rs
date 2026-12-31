//! Drawing glyphs: from a cache of masks when small, as paths when large.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rupdf_color::{ColorParams, ColorSpace, ComponentMask, Converter};
use rupdf_core::{IntRect, Matrix, Path, Rect};
use rupdf_display::{
    BlendMode, DeviceError, DisplayList, Event, FillRule, GlyphDrawing, GlyphProgram, Group, Paint,
    StrokeStyle, Text, TextFont,
};
use rupdf_font::{BitmapPixels, ColorGlyph, Font, GlyphBitmap, GlyphId, PaintNode};

use crate::Depth;
use crate::cache::{FontKey, GlyphKey, GlyphMask, MaskData};
use crate::clip::{Placed, Source as ClipSource};
use crate::color_glyph::{GlyphPainter, bitmap_image, paint_bounds};
use crate::coverage::Coverage;
use crate::device::{RasterDevice, Shared};
use crate::error::device_error;
use crate::geom::{Affine, pixel_bounds, round_i32};
use crate::inks::Solid;
use crate::layer::{Layer, MaskSource, Mixing};
use crate::raster::{AntiAliasing, DENSE_MAX_PIXELS};
use crate::sample::Sample;
use crate::stroke::stroke_path;

/// Glyphs with a longer side in pixels are drawn at their exact place and not kept.
const MAX_CACHED_SIDE: u32 = 256;
/// Positions between two pixels at which glyphs are kept, in each direction.
const PHASES: i32 = 4;
/// Glyph programs that may draw text with glyph programs.
const MAX_PROGRAM_DEPTH: usize = 4;
/// Glyphs this far from the origin are never visible.
const MAX_POSITION: f32 = (1 << 28) as f32;

/// What there is to draw for a glyph.
enum Look {
    Outline,
    /// A drawing that only gives a shape.
    Shape(Arc<DisplayList>),
    /// A drawing with its own colors.
    Colored(Arc<DisplayList>),
    Layers(Vec<PaintNode>),
    Bitmap(GlyphBitmap),
    Nothing,
}

/// Which glyphs of a text count for its shape.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Glyphs {
    /// All, colored ones by their outline.
    All,
    /// Those painted with the text color.
    Plain,
}

/// A glyph and the font it comes from.
#[derive(Clone, Copy)]
struct Source<'a> {
    font: &'a TextFont,
    id: GlyphId,
}

impl Source<'_> {
    /// The identity of a glyph program, which is unique while it is alive.
    fn address(program: &Arc<dyn GlyphProgram>) -> usize {
        Arc::as_ptr(program).cast::<()>() as usize
    }

    fn key(&self) -> FontKey {
        match self.font {
            TextFont::Font(font) => FontKey::Font(font.id()),
            TextFont::Program(program) => FontKey::Program(Self::address(program)),
        }
    }

    fn look(&self, shared: &Shared, glyphs: Glyphs, has_color: bool) -> Look {
        match self.font {
            TextFont::Font(_) if glyphs == Glyphs::All || !has_color => Look::Outline,
            TextFont::Font(font) => match font.color_glyph(self.id) {
                None => Look::Outline,
                Some(ColorGlyph::Paint(nodes)) => Look::Layers(nodes),
                Some(ColorGlyph::Bitmap(bitmap)) => Look::Bitmap(bitmap),
                Some(ColorGlyph::Svg(svg)) => Self::svg(shared, font, self.id, &svg),
                Some(_) => Look::Outline,
            },
            TextFont::Program(program) => match program.glyph(self.id) {
                None => Look::Nothing,
                Some(GlyphDrawing::Shape(list)) => Look::Shape(list),
                Some(GlyphDrawing::Colored(list)) if glyphs == Glyphs::All => Look::Shape(list),
                Some(GlyphDrawing::Colored(list)) => Look::Colored(list),
            },
        }
    }

    fn svg(shared: &Shared, font: &Font, id: GlyphId, svg: &[u8]) -> Look {
        let drawing = match &shared.options.svg_glyphs {
            Some(renderer) => renderer.draw(font, id, svg),
            None => {
                shared.warn("SVG glyph drawn as a plain outline: no SVG renderer is set");
                None
            }
        };
        drawing.map_or(Look::Outline, Look::Colored)
    }
}

/// A glyph transform near the origin, its subpixel phase, and its whole-pixel offset.
type SplitPosition = (Matrix, (u8, u8), (i32, i32));

/// Destination metadata for the hoisted direct 8-bit RGB blitter.
#[derive(Clone, Copy)]
pub(crate) struct Rgb8Target {
    pub(crate) area: IntRect,
    pub(crate) stride: usize,
    pub(crate) clip: IntRect,
}

/// Blits a dense alpha mask in opaque black directly into an opaque 8-bit RGB pixmap.
#[inline]
pub(crate) fn blit_dense_rgb8_black(
    samples: &mut [u8],
    target: Rgb8Target,
    mask_area: IntRect,
    alpha: &[u8],
    offset: (i32, i32),
) {
    let (dx, dy) = offset;
    let dst = mask_area.translate(dx, dy).intersect(target.clip);
    if dst.is_empty() {
        return;
    }
    let mask_w = mask_area.width() as usize;
    let src_x0 = (dst.x0 - dx).abs_diff(mask_area.x0) as usize;
    let src_y0 = (dst.y0 - dy).abs_diff(mask_area.y0) as usize;
    let dst_x0 = dst.x0.abs_diff(target.area.x0) as usize * 3;
    let dst_y0 = dst.y0.abs_diff(target.area.y0) as usize;
    let span_w = dst.width() as usize;
    let span_h = dst.height() as usize;
    let row_bytes = span_w * 3;
    let last_src = (src_y0 + span_h - 1) * mask_w + src_x0 + span_w;
    let last_dst = (dst_y0 + span_h - 1) * target.stride + dst_x0 + row_bytes;
    if last_src > alpha.len() || last_dst > samples.len() {
        return;
    }
    for row in 0..span_h {
        let src_off = (src_y0 + row) * mask_w + src_x0;
        let dst_off = (dst_y0 + row) * target.stride + dst_x0;
        let covs = &alpha[src_off..src_off + span_w];
        let pixels = &mut samples[dst_off..dst_off + row_bytes];
        let (px_blocks, px_tail) = pixels.as_chunks_mut::<12>();
        let (cov_blocks, cov_tail) = covs.as_chunks::<4>();
        for (block, &c) in px_blocks.iter_mut().zip(cov_blocks) {
            if u32::from_ne_bytes(c) == 0 {
                continue;
            }
            for (p, cov) in block.as_chunks_mut::<3>().0.iter_mut().zip(c) {
                let inv = 255 - cov;
                p[0] = p[0].mul(inv);
                p[1] = p[1].mul(inv);
                p[2] = p[2].mul(inv);
            }
        }
        for (p, &cov) in px_tail.as_chunks_mut::<3>().0.iter_mut().zip(cov_tail) {
            let inv = 255 - cov;
            p[0] = p[0].mul(inv);
            p[1] = p[1].mul(inv);
            p[2] = p[2].mul(inv);
        }
    }
}

/// Blits a dense alpha mask in an opaque RGB color directly into an opaque 8-bit RGB pixmap.
#[inline]
pub(crate) fn blit_dense_rgb8_color(
    samples: &mut [u8],
    target: Rgb8Target,
    mask_area: IntRect,
    alpha: &[u8],
    offset: (i32, i32),
    rgb: [u8; 3],
) {
    let (dx, dy) = offset;
    let dst = mask_area.translate(dx, dy).intersect(target.clip);
    if dst.is_empty() {
        return;
    }
    let mask_w = mask_area.width() as usize;
    let src_x0 = (dst.x0 - dx).abs_diff(mask_area.x0) as usize;
    let src_y0 = (dst.y0 - dy).abs_diff(mask_area.y0) as usize;
    let dst_x0 = dst.x0.abs_diff(target.area.x0) as usize * 3;
    let dst_y0 = dst.y0.abs_diff(target.area.y0) as usize;
    let span_w = dst.width() as usize;
    let span_h = dst.height() as usize;
    let row_bytes = span_w * 3;
    let last_src = (src_y0 + span_h - 1) * mask_w + src_x0 + span_w;
    let last_dst = (dst_y0 + span_h - 1) * target.stride + dst_x0 + row_bytes;
    if last_src > alpha.len() || last_dst > samples.len() {
        return;
    }
    let [r, g, b] = rgb;
    for row in 0..span_h {
        let src_off = (src_y0 + row) * mask_w + src_x0;
        let dst_off = (dst_y0 + row) * target.stride + dst_x0;
        let covs = &alpha[src_off..src_off + span_w];
        let pixels = &mut samples[dst_off..dst_off + row_bytes];
        let (px_blocks, px_tail) = pixels.as_chunks_mut::<12>();
        let (cov_blocks, cov_tail) = covs.as_chunks::<4>();
        for (block, &c) in px_blocks.iter_mut().zip(cov_blocks) {
            if u32::from_ne_bytes(c) == 0 {
                continue;
            }
            for (p, cov) in block.as_chunks_mut::<3>().0.iter_mut().zip(c) {
                let inv = 255 - cov;
                p[0] = r.mul(cov).saturating_add(p[0].mul(inv));
                p[1] = g.mul(cov).saturating_add(p[1].mul(inv));
                p[2] = b.mul(cov).saturating_add(p[2].mul(inv));
            }
        }
        for (p, &cov) in px_tail.as_chunks_mut::<3>().0.iter_mut().zip(cov_tail) {
            let inv = 255 - cov;
            p[0] = r.mul(cov).saturating_add(p[0].mul(inv));
            p[1] = g.mul(cov).saturating_add(p[1].mul(inv));
            p[2] = b.mul(cov).saturating_add(p[2].mul(inv));
        }
    }
}

/// Splits a glyph matrix into whole pixels and a matrix near the origin.
///
/// Returns `None` for glyphs that cannot be on any page.
fn split_position(matrix: Matrix) -> Option<SplitPosition> {
    let is_near = |v: f32| v.abs() < MAX_POSITION;
    if !matrix.is_finite() || !is_near(matrix.e) || !is_near(matrix.f) {
        return None;
    }
    let split = |v: f32| {
        // At most 2^30, so the inline round is exact.
        let steps = round_i32(f64::from(v) * f64::from(PHASES));
        (steps.div_euclid(PHASES), steps.rem_euclid(PHASES) as u8)
    };
    let ((x, phase_x), (y, phase_y)) = (split(matrix.e), split(matrix.f));
    let near = Matrix {
        e: f32::from(phase_x) / PHASES as f32,
        f: f32::from(phase_y) / PHASES as f32,
        ..matrix
    };
    Some((near, (phase_x, phase_y), (x, y)))
}

/// The pixels a mask near the origin needs, or `None` if it is too large to keep.
fn cached_area(bounds: Rect, matrix: Matrix) -> Option<IntRect> {
    let area = pixel_bounds(bounds, matrix, IntRect::INFINITE);
    let fits = area.width() <= MAX_CACHED_SIDE && area.height() <= MAX_CACHED_SIDE;
    fits.then_some(area)
}

impl RasterDevice {
    /// Paints text with one color; colored glyphs keep their own.
    pub(crate) fn fill_text(
        &mut self,
        text: &Text,
        transform: Matrix,
        paint: &Paint,
    ) -> Result<(), DeviceError> {
        let Some(solid) = self.solid(paint) else {
            return Ok(());
        };
        let count: usize = text.spans.iter().map(|span| span.glyphs.len()).sum();
        // Where translucent glyphs overlap, the color must not get darker.
        let is_merged = solid.alpha < 1.0 && count > 1;
        if is_merged {
            let shape = self.text_shape(text, transform, None, Glyphs::Plain)?;
            self.paint_solid(&solid, Some(Placed::new(&shape)), shape.area());
        }
        self.glyphs(text, transform, paint, (!is_merged).then_some(&solid))
    }

    /// Strokes the outlines of text. Glyphs drawn by programs are painted as usual.
    pub(crate) fn stroke_text(
        &mut self,
        text: &Text,
        style: &StrokeStyle,
        transform: Matrix,
        paint: &Paint,
    ) -> Result<(), DeviceError> {
        let Some(solid) = self.solid(paint) else {
            return Ok(());
        };
        let shape = self.text_shape(text, transform, Some(style), Glyphs::Plain)?;
        self.paint_solid(&solid, Some(Placed::new(&shape)), shape.area());
        self.glyphs(text, transform, paint, None)
    }

    /// Draws glyph by glyph. Without a `solid`, glyphs in the text color are already painted.
    fn glyphs(
        &mut self,
        text: &Text,
        transform: Matrix,
        paint: &Paint,
        solid: Option<&Solid>,
    ) -> Result<(), DeviceError> {
        let (ta, tb, tc, td, te, tf) = (
            f64::from(transform.a),
            f64::from(transform.b),
            f64::from(transform.c),
            f64::from(transform.d),
            f64::from(transform.e),
            f64::from(transform.f),
        );
        let mode = self.shared.options.text_anti_aliasing;
        let nesting = self.programs.len();
        for span in &text.spans {
            let has_color = match &span.font {
                TextFont::Font(font) => font.has_color_tables(),
                TextFont::Program(_) => true,
            };
            if solid.is_none() && !has_color {
                continue;
            }
            let linear = span.matrix.concat(transform);
            let matrix_bits = [linear.a, linear.b, linear.c, linear.d].map(f32::to_bits);
            let font_key = match &span.font {
                TextFont::Font(font) => FontKey::Font(font.id()),
                TextFont::Program(program) => FontKey::Program(Source::address(program)),
            };
            let font_bbox_px = match &span.font {
                TextFont::Font(font) if !has_color => {
                    let linear_only = Matrix {
                        e: 0.0,
                        f: 0.0,
                        ..linear
                    };
                    // Union stated bbox with a generous [-1, -1, 2, 2] em envelope so tight or
                    // inaccurate font bboxes and synthetic bold/slant overhangs never clip.
                    let safe = font.bbox().enclose(Rect::new(-1.0, -1.0, 2.0, 2.0));
                    let rel = linear_only.transform_rect(safe).inset(-2.0, -2.0);
                    (rel.is_valid()
                        && rel.x0.is_finite()
                        && rel.y0.is_finite()
                        && rel.x1.is_finite()
                        && rel.y1.is_finite())
                    .then_some(rel)
                }
                _ => None,
            };
            let clip = self.clip.area;
            let (clip_x0, clip_y0, clip_x1, clip_y1) = (
                clip.x0 as f32,
                clip.y0 as f32,
                clip.x1 as f32,
                clip.y1 as f32,
            );
            let is_plain_outline = matches!(&span.font, TextFont::Font(_)) && !has_color;

            // Hoisted direct RGB8 glyph blitter for opaque solid text on an unmasked plain surface.
            if is_plain_outline
                && let Some(solid) = solid
                && self.clip.is_unmasked()
                && self.layer.is_plain_surface()
                && self.layer.depth() == Depth::Eight
                && self.layer.pixmap.channels() == 3
                && self.layer.inks.colorants() == 3
            {
                let all = ComponentMask::first(3);
                let color = solid.pixel_8();
                if solid.written.bits() & all.bits() == all.bits()
                    && color.len() == 4
                    && color[3] == 255
                {
                    let target = Rgb8Target {
                        area: self.layer.pixmap.area(),
                        stride: self.layer.pixmap.stride(),
                        clip: self.clip.area.intersect(self.layer.area()),
                    };
                    let rgb = [color[0], color[1], color[2]];
                    let is_black = rgb == [0, 0, 0];
                    for glyph in &span.glyphs {
                        let Some(id) = glyph.id else {
                            continue;
                        };
                        let (ox, oy) = (f64::from(glyph.origin.x), f64::from(glyph.origin.y));
                        let e = (ox * ta + oy * tc + te) as f32;
                        let f = (ox * tb + oy * td + tf) as f32;
                        if let Some(bbox) = font_bbox_px
                            && (e + bbox.x1 <= clip_x0
                                || e + bbox.x0 >= clip_x1
                                || f + bbox.y1 <= clip_y0
                                || f + bbox.y0 >= clip_y1)
                        {
                            continue;
                        }
                        let matrix = Matrix { e, f, ..linear };
                        let Some((near, phase, (dx, dy))) = split_position(matrix) else {
                            continue;
                        };
                        let key = GlyphKey {
                            font: font_key,
                            glyph: id.0,
                            matrix: matrix_bits,
                            phase,
                            mode,
                            nesting,
                        };
                        if let Some(mask) = self.glyph_l1.get(&key) {
                            match &mask.data {
                                MaskData::Dense { area, alpha } => {
                                    if let Some(samples) = self.layer.pixmap.samples_8_mut() {
                                        if is_black {
                                            blit_dense_rgb8_black(
                                                samples,
                                                target,
                                                *area,
                                                alpha,
                                                (dx, dy),
                                            );
                                        } else {
                                            blit_dense_rgb8_color(
                                                samples,
                                                target,
                                                *area,
                                                alpha,
                                                (dx, dy),
                                                rgb,
                                            );
                                        }
                                        self.layer.mark_dirty(
                                            area.translate(dx, dy).intersect(target.clip),
                                        );
                                    }
                                }
                                MaskData::Sparse(coverage) => {
                                    let placed = Placed::from_mask_data(&mask.data, dx, dy);
                                    let area = coverage.area().translate(dx, dy);
                                    let mixing = Mixing {
                                        mode: BlendMode::Normal,
                                        written: solid.written,
                                    };
                                    self.brush.paint(
                                        &mut self.layer,
                                        &self.clip,
                                        Some(placed),
                                        area,
                                        &mut ClipSource::Solid(solid),
                                        mixing,
                                    );
                                }
                            }
                            continue;
                        }
                        let source = Source {
                            font: &span.font,
                            id,
                        };
                        if let Some((mask, dx, dy)) = self.glyph_mask_miss(
                            source,
                            &Look::Outline,
                            matrix,
                            near,
                            key,
                            (dx, dy),
                        )? {
                            match &mask.data {
                                MaskData::Dense { area, alpha } => {
                                    if let Some(samples) = self.layer.pixmap.samples_8_mut() {
                                        if is_black {
                                            blit_dense_rgb8_black(
                                                samples,
                                                target,
                                                *area,
                                                alpha,
                                                (dx, dy),
                                            );
                                        } else {
                                            blit_dense_rgb8_color(
                                                samples,
                                                target,
                                                *area,
                                                alpha,
                                                (dx, dy),
                                                rgb,
                                            );
                                        }
                                        self.layer.mark_dirty(
                                            area.translate(dx, dy).intersect(target.clip),
                                        );
                                    }
                                }
                                MaskData::Sparse(coverage) => {
                                    let placed = Placed::from_mask_data(&mask.data, dx, dy);
                                    let area = coverage.area().translate(dx, dy);
                                    self.paint_solid(solid, Some(placed), area);
                                }
                            }
                        }
                    }
                    continue;
                }
            }

            for glyph in &span.glyphs {
                let Some(id) = glyph.id else {
                    continue;
                };
                let (ox, oy) = (f64::from(glyph.origin.x), f64::from(glyph.origin.y));
                let e = (ox * ta + oy * tc + te) as f32;
                let f = (ox * tb + oy * td + tf) as f32;
                if let Some(bbox) = font_bbox_px
                    && (e + bbox.x1 <= clip_x0
                        || e + bbox.x0 >= clip_x1
                        || f + bbox.y1 <= clip_y0
                        || f + bbox.y0 >= clip_y1)
                {
                    continue;
                }
                let matrix = Matrix { e, f, ..linear };
                let source = Source {
                    font: &span.font,
                    id,
                };
                if is_plain_outline {
                    let Some(solid) = solid else {
                        continue;
                    };
                    let Some((near, phase, (dx, dy))) = split_position(matrix) else {
                        continue;
                    };
                    let key = GlyphKey {
                        font: font_key,
                        glyph: id.0,
                        matrix: matrix_bits,
                        phase,
                        mode,
                        nesting,
                    };
                    if let Some(mask) = self.glyph_l1.get(&key) {
                        let placed = Placed::from_mask_data(&mask.data, dx, dy);
                        let area = mask.data.area().translate(dx, dy);
                        let mixing = Mixing {
                            mode: BlendMode::Normal,
                            written: solid.written,
                        };
                        self.brush.paint(
                            &mut self.layer,
                            &self.clip,
                            Some(placed),
                            area,
                            &mut ClipSource::Solid(solid),
                            mixing,
                        );
                        continue;
                    }
                    if let Some((mask, dx, dy)) =
                        self.glyph_mask_miss(source, &Look::Outline, matrix, near, key, (dx, dy))?
                    {
                        let placed = Placed::from_mask_data(&mask.data, dx, dy);
                        let area = mask.data.area().translate(dx, dy);
                        self.paint_solid(solid, Some(placed), area);
                    }
                    continue;
                }
                match source.look(&self.shared, Glyphs::Plain, has_color) {
                    Look::Nothing => {}
                    look @ (Look::Outline | Look::Shape(_)) => {
                        let Some(solid) = solid else {
                            continue;
                        };
                        let Some((near, phase, (dx, dy))) = split_position(matrix) else {
                            continue;
                        };
                        let key = GlyphKey {
                            font: font_key,
                            glyph: id.0,
                            matrix: matrix_bits,
                            phase,
                            mode,
                            nesting,
                        };
                        if let Some(mask) = self.glyph_l1.get(&key) {
                            let placed = Placed::from_mask_data(&mask.data, dx, dy);
                            let area = mask.data.area().translate(dx, dy);
                            let mixing = Mixing {
                                mode: BlendMode::Normal,
                                written: solid.written,
                            };
                            self.brush.paint(
                                &mut self.layer,
                                &self.clip,
                                Some(placed),
                                area,
                                &mut ClipSource::Solid(solid),
                                mixing,
                            );
                            continue;
                        }
                        if let Some((mask, dx, dy)) =
                            self.glyph_mask_miss(source, &look, matrix, near, key, (dx, dy))?
                        {
                            let placed = Placed::from_mask_data(&mask.data, dx, dy);
                            let area = mask.data.area().translate(dx, dy);
                            self.paint_solid(solid, Some(placed), area);
                        }
                    }
                    Look::Colored(list) => {
                        let key = (font_key, id.0);
                        if self.enter_program(key) {
                            let result = self.draw_list(&list, matrix, paint.alpha);
                            self.programs.pop();
                            result?;
                        }
                    }
                    Look::Layers(nodes) => self.layered_glyph(&nodes, matrix, paint)?,
                    Look::Bitmap(bitmap) => {
                        let FontKey::Font(font) = font_key else {
                            continue;
                        };
                        let bounds = bitmap.bounds;
                        let place = Matrix::new(
                            bounds.width(),
                            0.0,
                            0.0,
                            bounds.height(),
                            bounds.x0,
                            bounds.y0,
                        );
                        let key = (font, id.0);
                        let image = match self.shared.cache.glyph_images.get(&key) {
                            Some(image) => image,
                            None => {
                                let cost = bitmap_cost(&bitmap);
                                let image = Arc::new(bitmap_image(bitmap));
                                self.shared.cache.glyph_images.insert(key, image, cost)
                            }
                        };
                        self.draw_image(
                            &image,
                            place.concat(matrix),
                            None,
                            paint.alpha,
                            ColorParams::default(),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Starts drawing a glyph program, unless it is already being drawn or nested too deeply.
    fn enter_program(&mut self, key: (FontKey, u32)) -> bool {
        if self.programs.contains(&key) || self.programs.len() >= MAX_PROGRAM_DEPTH {
            self.is_cut.store(true, Ordering::Relaxed);
            self.shared
                .warn("glyph program left out: it draws itself or is nested too deeply");
            return false;
        }
        self.programs.push(key);
        true
    }

    /// Resolves an L1 glyph cache miss via the shared L2 cache or fresh rasterization.
    fn glyph_mask_miss(
        &mut self,
        source: Source<'_>,
        look: &Look,
        matrix: Matrix,
        near: Matrix,
        key: GlyphKey,
        (dx, dy): (i32, i32),
    ) -> Result<Option<(Arc<GlyphMask>, i32, i32)>, DeviceError> {
        if let Some(mask) = self.shared.cache.glyphs.get(&key) {
            self.glyph_l1.insert(key, Arc::clone(&mask));
            return Ok(Some((mask, dx, dy)));
        }
        let owner = match source.font {
            TextFont::Font(_) => None,
            TextFont::Program(program) => Some(Arc::clone(program)),
        };
        let once = |coverage: Coverage| {
            let mask = GlyphMask {
                data: MaskData::Sparse(coverage),
                _owner: None,
            };
            Some((Arc::new(mask), 0, 0))
        };
        match (look, source.font) {
            (Look::Outline, TextFont::Font(font)) => {
                let Some(cached) = font.outline_cached(source.id) else {
                    return Ok(None);
                };
                let (outline, control_bounds) = &*cached;
                if let Some(area) = cached_area(*control_bounds, near) {
                    let data = self.outline_mask_data(outline, near, area)?;
                    let cost = data.bytes() + size_of::<GlyphKey>();
                    let mask = Arc::new(GlyphMask {
                        data,
                        _owner: owner,
                    });
                    let mask = self.shared.cache.glyphs.insert(key, mask, cost);
                    self.glyph_l1.insert(key, Arc::clone(&mask));
                    return Ok(Some((mask, dx, dy)));
                }
                self.outline_mask(outline, matrix, self.clip.area).map(once)
            }
            (Look::Shape(list), TextFont::Program(_)) => {
                let entry = (key.font, key.glyph);
                if let Some(area) = cached_area(list.bounds(), near) {
                    let (coverage, is_cut) = self.program_mask(entry, list, near, area)?;
                    let data = MaskData::Sparse(coverage);
                    // What is missing depends on the programs around this one.
                    let mask = if is_cut {
                        Arc::new(GlyphMask { data, _owner: None })
                    } else {
                        let cost = data.bytes() + size_of::<GlyphKey>();
                        let mask = Arc::new(GlyphMask {
                            data,
                            _owner: owner,
                        });
                        let mask = self.shared.cache.glyphs.insert(key, mask, cost);
                        self.glyph_l1.insert(key, Arc::clone(&mask));
                        mask
                    };
                    return Ok(Some((mask, dx, dy)));
                }
                let (coverage, _) = self.program_mask(entry, list, matrix, self.clip.area)?;
                Ok(once(coverage))
            }
            _ => Ok(None),
        }
    }

    fn outline_mask_data(
        &mut self,
        outline: &Path,
        matrix: Matrix,
        area: IntRect,
    ) -> Result<MaskData, DeviceError> {
        let mode = self.shared.options.text_anti_aliasing;
        if area.is_empty() {
            return Ok(MaskData::Dense {
                area: IntRect::default(),
                alpha: Box::default(),
            });
        }
        let pixels = (area.width() as usize).checked_mul(area.height() as usize);
        if mode != AntiAliasing::AnyPartOfPixel && pixels.is_some_and(|n| n <= DENSE_MAX_PIXELS) {
            let mut rasterizer = self.rasterizer_dense(area, mode);
            rasterizer.path(outline, &Affine::from(matrix));
            let (tight, alpha) = self.finish_dense_alpha(rasterizer, FillRule::NonZero);
            return Ok(MaskData::Dense { area: tight, alpha });
        }
        self.outline_mask(outline, matrix, area)
            .map(MaskData::Sparse)
    }

    fn outline_mask(
        &mut self,
        outline: &Path,
        matrix: Matrix,
        area: IntRect,
    ) -> Result<Coverage, DeviceError> {
        let mode = self.shared.options.text_anti_aliasing;
        let mut rasterizer = self.rasterizer_reusing(area, mode);
        rasterizer.path(outline, &Affine::from(matrix));
        self.finish_rasterizer(rasterizer, FillRule::NonZero)
    }

    /// Draws a glyph program and keeps only where it paints.
    ///
    /// Also returns whether glyph programs inside it were left out.
    fn program_mask(
        &self,
        key: (FontKey, u32),
        list: &DisplayList,
        matrix: Matrix,
        area: IntRect,
    ) -> Result<(Coverage, bool), DeviceError> {
        let area = pixel_bounds(list.bounds(), matrix, area);
        if area.is_empty() {
            return Ok((Coverage::default(), false));
        }
        let inks = self.shared.mask_inks(&ColorSpace::device_gray())?;
        let layer = Layer::transparent(area, inks, Depth::Eight, self.layer_limit())
            .map_err(device_error)?;
        let mut child = self.child(layer);
        let is_cut = Arc::new(AtomicBool::new(false));
        child.is_cut = Arc::clone(&is_cut);
        if child.enter_program(key) {
            child.draw_list(list, matrix, 1.0)?;
        }
        let coverage = child.into_layer()?.to_mask(MaskSource::Alpha, None);
        let is_cut = is_cut.load(Ordering::Relaxed);
        self.is_cut.fetch_or(is_cut, Ordering::Relaxed);
        Ok((coverage, is_cut))
    }

    /// The union of all glyphs, or of their strokes.
    pub(crate) fn text_shape(
        &mut self,
        text: &Text,
        transform: Matrix,
        style: Option<&StrokeStyle>,
        glyphs: Glyphs,
    ) -> Result<Coverage, DeviceError> {
        let matrix = Affine::from(transform);
        let mode = self.shared.options.text_anti_aliasing;
        let settings = self.stroke_settings();
        let mut union: Option<Coverage> = None;
        let mut add = |coverage: Coverage| {
            if !coverage.area().is_empty() {
                union = Some(match union.take() {
                    Some(union) => union.union(&coverage),
                    None => coverage,
                });
            }
        };
        for span in &text.spans {
            let has_color = match &span.font {
                TextFont::Font(font) => glyphs != Glyphs::All && font.has_color_tables(),
                TextFont::Program(_) => true,
            };
            // Outlines of one font turn the same way, so they can share a rasterizer.
            let mut outlines = self.rasterizer_reusing(self.clip.area, mode);
            for glyph in &span.glyphs {
                let Some(id) = glyph.id else {
                    continue;
                };
                let source = Source {
                    font: &span.font,
                    id,
                };
                let own = span.glyph_matrix(glyph);
                match (source.look(&self.shared, glyphs, has_color), source.font) {
                    (Look::Outline, TextFont::Font(font)) => {
                        let Some(cached) = font.outline_cached(id) else {
                            continue;
                        };
                        let outline = &cached.0;
                        match style {
                            Some(style) => stroke_path(
                                &mut outlines,
                                &outline.transformed(own),
                                style,
                                &matrix,
                                settings,
                            ),
                            None => outlines.path(outline, &Affine::from(own).then(&matrix)),
                        }
                    }
                    (Look::Shape(list), _) => {
                        let key = (source.key(), id.0);
                        let own = own.concat(transform);
                        add(self.program_mask(key, &list, own, self.clip.area)?.0);
                    }
                    _ => {}
                }
            }
            let span_coverage = self.finish_rasterizer(outlines, FillRule::NonZero)?;
            add(span_coverage);
        }
        Ok(union.unwrap_or_default())
    }

    /// Draws a glyph made of layered paint.
    fn layered_glyph(
        &mut self,
        nodes: &[PaintNode],
        matrix: Matrix,
        paint: &Paint,
    ) -> Result<(), DeviceError> {
        fn store<S: Sample>(layer: &mut Layer, pixels: &[[f32; 4]]) {
            let channels = layer.pixmap.channels();
            let area = layer.area();
            let rows = pixels.chunks_exact(area.width() as usize);
            for (y, colors) in (area.y0..area.y1).zip(rows) {
                let Some(row) = layer.pixmap.row_mut::<S>(y) else {
                    continue;
                };
                for (pixel, [r, g, b, a]) in row.chunks_exact_mut(channels).zip(colors) {
                    // Spot colors, if any, lie between blue and alpha and stay 0.
                    for (sample, value) in pixel.iter_mut().zip([r, g, b]) {
                        *sample = S::from_unit(*value);
                    }
                    if let Some(sample) = pixel.last_mut() {
                        *sample = S::from_unit(*a);
                    }
                }
            }
            layer.mark_dirty(area);
        }
        let bounds = paint_bounds(nodes, matrix, 0);
        let area = pixel_bounds(bounds, Matrix::IDENTITY, self.clip.area);
        if area.is_empty() {
            return Ok(());
        }
        let rgb = ColorSpace::device_rgb();
        let mut foreground = [0.0; 3];
        match Converter::new(&self.resolve(&paint.space), &rgb, paint.params) {
            Ok(converter) => converter.convert(&paint.components, &mut foreground),
            Err(error) => self.shared.warn(format!("text color ignored: {error}")),
        }
        let pixels = GlyphPainter {
            options: &self.shared.options,
            foreground,
            area,
        }
        .draw(nodes, &Affine::from(matrix))?;
        let inks = self.layer.inks.with_space(&rgb).map_err(device_error)?;
        let depth = self.layer.depth();
        let mut layer = Layer::transparent(area, Arc::new(inks), depth, self.layer_limit())
            .map_err(device_error)?;
        match depth {
            Depth::Eight => store::<u8>(&mut layer, &pixels),
            Depth::Sixteen => store::<u16>(&mut layer, &pixels),
        }
        self.composite(&layer, paint.alpha, BlendMode::Normal);
        Ok(())
    }

    /// Draws a list inside this drawing, as one object with the given opacity.
    pub(crate) fn draw_list(
        &mut self,
        list: &DisplayList,
        matrix: Matrix,
        alpha: f32,
    ) -> Result<(), DeviceError> {
        let (hints, defaults) = (self.hints, self.defaults.clone());
        let is_translucent = alpha < 1.0;
        if is_translucent {
            self.draw(&Event::BeginGroup(Arc::new(Group {
                area: list.bounds(),
                transform: matrix,
                space: None,
                isolated: false,
                knockout: false,
                blend_mode: BlendMode::Normal,
                alpha,
            })))?;
        }
        self.replay(list, matrix, None)?;
        if is_translucent {
            self.draw(&Event::EndGroup)?;
        }
        self.hints = hints;
        self.defaults = defaults;
        Ok(())
    }
}

fn bitmap_cost(bitmap: &GlyphBitmap) -> usize {
    match &bitmap.pixels {
        BitmapPixels::Png(data) | BitmapPixels::Rgba(data) => data.len(),
        // Kinds added later: assume four bytes per pixel.
        _ => (bitmap.width as usize).saturating_mul(bitmap.height as usize * 4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_split_into_pixels_and_quarters() {
        let split = |e, f| split_position(Matrix::new(9.0, 0.0, 0.0, -9.0, e, f));
        let (near, phase, whole) = split(10.3, -0.3).expect("near");
        assert_eq!((phase, whole), ((1, 3), (10, -1)));
        assert_eq!((near.e, near.f), (0.25, 0.75));
        let (_, phase, whole) = split(2.9, 0.0).expect("near");
        assert_eq!((phase, whole), ((0, 0), (3, 0)));
        assert!(split(1e30, 0.0).is_none());
        assert!(split(f32::NAN, 0.0).is_none());
    }

    #[test]
    fn only_small_glyphs_are_kept() {
        let em = Rect::new(0.0, 0.0, 1.0, 1.0);
        assert!(cached_area(em, Matrix::scale(100.0, 100.0)).is_some());
        assert!(cached_area(em, Matrix::scale(300.0, 10.0)).is_none());
        assert!(cached_area(Rect::INFINITE, Matrix::IDENTITY).is_none());
    }
}
