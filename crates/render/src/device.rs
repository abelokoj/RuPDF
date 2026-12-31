//! The device that draws events into a pixmap.

use std::collections::HashSet;
use std::mem;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use rupdf_color::{
    ColorError, ColorParams, ColorSpace, ComponentMask, Converter, DefaultColorSpaces, Overprint,
    Separations,
};
use rupdf_core::{IntRect, Matrix, Path, PathSegment, Point, Rect};
use rupdf_display::{
    BlendMode, Device, DeviceError, DisplayList, Event, FillRule, Group, Image, ImageFit,
    ImageSourceError, LineCap, LineJoin, Mask, MaskKind, Paint, RenderHints, ReplayOptions,
    Shading, ShadingKind, StrokeStyle,
};

use crate::cache::{FontKey, GlyphL1, RenderCache};
use crate::clip::{Brush, Clip, Placed, Source};
use crate::coverage::Coverage;
use crate::error::device_error;
use crate::geom::{Affine, corners, path_rect, pixel_bounds};
use crate::image::{Conversion, Loader, Placement, UNIT_SQUARE};
use crate::inks::{Inks, Link, Solid, can_draw_in};
use crate::layer::{GroupKind, GroupRows, Layer, MaskSource, Mixing};
use crate::options::{OverprintMode, RenderOptions};
use crate::pattern::Recording;
use crate::pixmap::MAX_COLORANTS;
use crate::raster::{AntiAliasing, Cell, DENSE_MAX_PIXELS, Rasterizer, UNIT, shade_value, steps};
use crate::sample::Sample;
use crate::shading::{ColorPipe, ShadingRows};
use crate::stroke::{StrokeSettings, is_even as is_even_scale, max_scale, stroke_path};
use crate::text::{Glyphs, Rgb8Target, blit_dense_rgb8_black, blit_dense_rgb8_color};
use crate::{AlphaChannel, Depth, Pixmap, PixmapError};

/// Different warnings remembered, so that each is reported once.
const MAX_WARNINGS: usize = 1000;
/// How far a border may lie from a whole pixel and still count as being on it.
const ON_PIXEL: f32 = 1.0 / 4096.0;
/// Maximum zeroed isolated-group pixmaps kept ready for reuse on one device.
const MAX_RECYCLED_PIXMAPS: usize = 4;
/// Cumulative per-page edge/cell rasterization work budget.
///
/// Generous enough that real 1M-point scatter plots (~10M–25M units), CAD maps, and 1,500-command
/// database reports (~2M units) never approach it, while hostile vector floods abort cleanly.
const MAX_PAGE_RASTER_WORK: u64 = 60_000_000;
/// Cumulative pre-rasterizer device-space path/stroke complexity budget per page.
///
/// Checked in `O(segments)` float math before stroking, flattening, or cell allocation so a
/// 2M-line crossing-stroke `DoS` flood aborts in milliseconds instead of minutes, while 1M-point
/// scatter plots (~4M units) and heavy CAD maps (~10M units) stay well below the cap.
const MAX_PAGE_PATH_WORK: u64 = 50_000_000;
/// Minimum device-space segment span (in pixels) treated as a long stroke (weighted 4x for its
/// two stroke borders and scanline spans).
const LONG_STROKE_PX: f64 = 64.0;
/// Segment threshold above which [`RasterDevice::charge_path_work`] scans individual segments
/// upfront instead of using the `O(1)` transformed control-bounds perimeter.
const PRE_SCAN_SEGMENTS: usize = 32;
/// Consecutive identical opaque anti-aliased overdraws kept before deduplicating as saturated.
const OPAQUE_REPEAT_SATURATION: u32 = 16;
/// Maximum path segment count compared by value for consecutive opaque draw deduplication.
const MAX_DEDUP_SEGMENTS: usize = 16;

/// What all devices that draw one page have in common.
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) options: RenderOptions,
    pub(crate) cache: Arc<RenderCache>,
    warnings: Mutex<HashSet<String>>,
}

impl Shared {
    pub(crate) fn new(options: RenderOptions) -> Self {
        let cache = Arc::new(RenderCache::new(options.limits.max_cache));
        Self::with_cache(options, cache)
    }

    pub(crate) fn with_cache(options: RenderOptions, cache: Arc<RenderCache>) -> Self {
        Self {
            options,
            cache,
            warnings: Mutex::default(),
        }
    }

    /// Reports something that was left out. The same message is sent only once.
    pub(crate) fn warn(&self, message: impl Into<String>) {
        let message = message.into();
        let mut warnings = self.warnings.lock().expect("render warnings lock poisoned");
        if warnings.len() < MAX_WARNINGS && !warnings.contains(&message) {
            warnings.insert(message.clone());
            drop(warnings);
            self.options.diagnostics.warn(message);
        }
    }

    /// Colorants for drawing a mask in `space`.
    pub(crate) fn mask_inks(&self, space: &ColorSpace) -> Result<Arc<Inks>, DeviceError> {
        Inks::new(space, Separations::new())
            .map(Arc::new)
            .map_err(device_error)
    }
}

/// A transparency group whose backing pixel buffers are deferred until the first non-empty draw.
#[derive(Debug)]
struct PendingGroup {
    group: Arc<Group>,
    area: IntRect,
    inks: Arc<Inks>,
    kind: GroupKind,
}

/// Backing state of an open transparency group scope.
#[derive(Debug)]
enum GroupScope {
    /// Content draws directly onto the layer below (empty area, plain passthrough, or over depth).
    Passthrough,
    /// Backing [`Layer`] has not been allocated yet; allocates lazily on first non-empty draw.
    Pending(PendingGroup),
    /// Backing [`Layer`] is allocated and pushed onto `self.below`/`self.layer`.
    Materialized(Arc<Group>),
}

/// What ends when a scope ends.
#[derive(Debug)]
enum Scope {
    /// Holds the clip to return to.
    Clip(Clip),
    /// The mask is `None` when it lies outside the drawing.
    Mask(Clip, Option<Arc<Mask>>),
    /// A transparency group scope, lazily materialized only if painted into.
    Group(Clip, GroupScope),
}

/// One-slot device-local cache of the most recently used color conversion link.
#[derive(Debug)]
struct LinkSlot {
    source: ColorSpace,
    inks: Arc<Inks>,
    params: ColorParams,
    link: Link,
}

/// Kind of path draw remembered for consecutive identical opaque draw deduplication.
#[derive(Debug, PartialEq)]
enum LastDrawKind {
    Fill(FillRule),
    Stroke(StrokeStyle),
}

/// Borrowed view of [`LastDrawKind`] so cache hits avoid cloning [`StrokeStyle`].
#[derive(Clone, Copy)]
enum DrawKindRef<'a> {
    Fill(FillRule),
    Stroke(&'a StrokeStyle),
}

impl LastDrawKind {
    fn matches(&self, other: DrawKindRef<'_>) -> bool {
        match (self, other) {
            (Self::Fill(a), DrawKindRef::Fill(b)) => *a == b,
            (Self::Stroke(a), DrawKindRef::Stroke(b)) => a == b,
            _ => false,
        }
    }

    fn from_ref(other: DrawKindRef<'_>) -> Self {
        match other {
            DrawKindRef::Fill(rule) => Self::Fill(rule),
            DrawKindRef::Stroke(style) => Self::Stroke(style.clone()),
        }
    }
}

/// Signature of the most recent consecutive opaque path draw on a plain 8-bit surface.
#[derive(Debug)]
struct LastOpaqueDraw {
    path: Arc<Path>,
    transform: Matrix,
    kind: LastDrawKind,
    color: [u8; MAX_COLORANTS + 1],
    color_len: usize,
    written: ComponentMask,
    repeats: u32,
}

/// Reusable per-thread scratch buffers and L1 glyph cache shared across consecutive renders.
#[derive(Debug, Default)]
pub struct RenderScratch {
    glyph_l1: GlyphL1,
    cells: Vec<Cell>,
    dense_cells: Vec<(i64, i64)>,
    dense_alpha: Vec<u8>,
    brush: Brush,
    link_cache: Option<LinkSlot>,
}

impl RenderScratch {
    /// Creates an empty scratch workspace ready for reuse across pages.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// Draws page events into a [`Pixmap`].
///
/// Events must use the pixels of the pixmap as page space. Use [`Renderer`](crate::Renderer) to
/// scale a [`DisplayList`] and to draw it in parts.
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
///
/// use rupdf_color::ColorSpace;
/// use rupdf_core::{IntRect, Matrix, Path, Rect};
/// use rupdf_display::{Device, Event, FillRule, Paint};
/// use rupdf_render::{Background, PixelFormat, Pixmap, RasterDevice, RenderOptions};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// let format = PixelFormat::new(ColorSpace::device_gray());
/// let mut pixmap = Pixmap::new(IntRect::new(0, 0, 4, 1), format, 1024)?;
/// pixmap.clear(Background::Paper);
/// let mut device = RasterDevice::new(pixmap, RenderOptions::default())?;
/// let mut path = Path::new();
/// path.rect(Rect::new(0.5, 0.0, 3.0, 1.0));
/// device.event(&Event::FillPath {
///     path: Arc::new(path),
///     rule: FillRule::NonZero,
///     transform: Matrix::IDENTITY,
///     paint: Paint::gray(0.0),
/// })?;
/// device.finish()?;
/// let pixmap = device.into_pixmap();
/// assert_eq!(pixmap.row_8(0), Some(&[127, 0, 0, 255][..]));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct RasterDevice {
    pub(crate) shared: Arc<Shared>,
    /// The layer that receives paint now.
    pub(crate) layer: Layer,
    /// Layers under it, the page first.
    below: Vec<Layer>,
    pub(crate) clip: Clip,
    scopes: Vec<Scope>,
    pub(crate) hints: RenderHints,
    pub(crate) defaults: Option<Arc<DefaultColorSpaces>>,
    pub(crate) brush: Brush,
    pub(crate) glyph_l1: GlyphL1,
    cells: Vec<Cell>,
    dense_cells: Vec<(i64, i64)>,
    dense_alpha: Vec<u8>,
    link_cache: Option<LinkSlot>,
    page_transform: Matrix,
    recording: Option<Recording>,
    /// Glyph programs being drawn, outermost first.
    pub(crate) programs: Vec<(FontKey, u32)>,
    /// Set when a glyph program was left out; shared by everything drawn for one glyph.
    pub(crate) is_cut: Arc<AtomicBool>,
    /// Pattern cells around this drawing.
    pub(crate) nesting: usize,
    /// Pre-zeroed isolated transparency-group pixmaps recycled across sequential groups.
    recycled_pixmaps: Vec<Pixmap>,
    /// Number of [`GroupScope::Pending`] entries currently on [`Self::scopes`].
    pending_groups: usize,
    /// Cumulative edge/cell rasterization work performed on this page.
    raster_work: u64,
    /// Cumulative pre-rasterizer path/stroke complexity charged on this page.
    path_work: u64,
    /// Most recent consecutive opaque path draw, for O(1) deduplication of hostile repeat floods.
    last_opaque_draw: Option<LastOpaqueDraw>,
}

impl RasterDevice {
    /// Starts drawing on top of what `pixmap` already shows.
    ///
    /// The options for the area, format, background, transform, and splitting have no effect here.
    ///
    /// # Errors
    ///
    /// Fails if pages cannot be drawn in the color space of the pixmap, or if its spot colors are
    /// not those of `options.separations` that have a channel.
    pub fn new(pixmap: Pixmap, options: RenderOptions) -> Result<Self, PixmapError> {
        let inks = Inks::new(pixmap.color_space(), options.separations.clone())?;
        let format = pixmap.format();
        if inks.format(format.alpha, format.depth) != *format {
            return Err(PixmapError::FormatMismatch);
        }
        let layer = Layer::page(pixmap, Arc::new(inks));
        Ok(Self::with_layer(Arc::new(Shared::new(options)), layer))
    }

    pub(crate) fn with_layer(shared: Arc<Shared>, layer: Layer) -> Self {
        Self {
            shared,
            clip: Clip::new(layer.area()),
            layer,
            below: Vec::new(),
            scopes: Vec::new(),
            hints: RenderHints::default(),
            defaults: None,
            brush: Brush::new(),
            glyph_l1: GlyphL1::new(),
            cells: Vec::new(),
            dense_cells: Vec::new(),
            dense_alpha: Vec::new(),
            link_cache: None,
            page_transform: Matrix::IDENTITY,
            recording: None,
            programs: Vec::new(),
            is_cut: Arc::default(),
            nesting: 0,
            recycled_pixmaps: Vec::new(),
            pending_groups: 0,
            raster_work: 0,
            path_work: 0,
            last_opaque_draw: None,
        }
    }

    /// A device for a separate layer that is drawn with the same settings.
    pub(crate) fn child(&self, layer: Layer) -> Self {
        Self {
            hints: self.hints,
            defaults: self.defaults.clone(),
            programs: self.programs.clone(),
            is_cut: Arc::clone(&self.is_cut),
            nesting: self.nesting,
            raster_work: self.raster_work,
            path_work: self.path_work,
            ..Self::with_layer(Arc::clone(&self.shared), layer)
        }
    }

    /// Returns the drawing. Groups that are still open are left out unless
    /// [`Device::finish`] was called.
    #[must_use]
    pub fn into_pixmap(mut self) -> Pixmap {
        if self.below.is_empty() {
            self.layer.pixmap
        } else {
            self.below.swap_remove(0).pixmap
        }
    }

    /// Closes everything and returns the finished layer.
    pub(crate) fn into_layer(mut self) -> Result<Layer, DeviceError> {
        self.close()?;
        Ok(self.layer)
    }

    /// Ends all open scopes.
    fn close(&mut self) -> Result<(), DeviceError> {
        self.recording = None;
        while let Some(scope) = self.scopes.last() {
            let end = match scope {
                Scope::Clip(_) => Event::PopClip,
                Scope::Mask(..) => Event::EndMask,
                Scope::Group(..) => Event::EndGroup,
            };
            self.draw(&end)?;
        }
        Ok(())
    }

    /// Sets an affine transform applied to incoming [`Device::event`] calls after each event's own
    /// transform.
    pub(crate) const fn set_page_transform(&mut self, transform: Matrix) {
        self.page_transform = transform;
    }

    /// Swaps persistent scratch buffers and the L1 glyph cache into this device.
    pub(crate) fn attach_scratch(&mut self, scratch: &mut RenderScratch) {
        mem::swap(&mut self.glyph_l1, &mut scratch.glyph_l1);
        mem::swap(&mut self.cells, &mut scratch.cells);
        mem::swap(&mut self.dense_cells, &mut scratch.dense_cells);
        mem::swap(&mut self.dense_alpha, &mut scratch.dense_alpha);
        mem::swap(&mut self.brush, &mut scratch.brush);
        mem::swap(&mut self.link_cache, &mut scratch.link_cache);
    }

    /// Restores scratch buffers and the L1 glyph cache back into `scratch`, capping oversized
    /// temporary allocations.
    pub(crate) fn detach_scratch(&mut self, scratch: &mut RenderScratch) {
        if self.cells.capacity() > 65_536 {
            self.cells = Vec::new();
        }
        if self.dense_cells.capacity() > 16_384 {
            self.dense_cells = Vec::new();
        }
        if self.dense_alpha.capacity() > 8_192 {
            self.dense_alpha = Vec::new();
        }
        self.attach_scratch(scratch);
    }

    /// Draws a whole list, leaving out what cannot touch `area`.
    pub(crate) fn replay(
        &mut self,
        list: &DisplayList,
        transform: Matrix,
        area: Option<Rect>,
    ) -> Result<(), DeviceError> {
        let saved = mem::replace(&mut self.page_transform, Matrix::IDENTITY);
        let options = ReplayOptions {
            transform,
            area,
            cancel: self.shared.options.cancel.clone(),
        };
        let result = list.replay(self, &options);
        self.page_transform = saved;
        result
    }

    /// Bytes that new layers may take. The page itself does not count.
    pub(crate) fn layer_limit(&self) -> usize {
        let layers = self.below.iter().chain([&self.layer]).skip(1);
        let used = layers.map(Layer::bytes).sum();
        self.shared.options.limits.max_bitmap.saturating_sub(used)
    }

    /// Colorants of the active logical layer (including unmaterialized pending groups).
    fn active_inks(&self) -> &Arc<Inks> {
        if self.pending_groups > 0
            && let Some(inks) = self.scopes.iter().rev().find_map(|scope| match scope {
                Scope::Group(_, GroupScope::Pending(pending)) => Some(&pending.inks),
                _ => None,
            })
        {
            return inks;
        }
        &self.layer.inks
    }

    /// Whether the active logical layer is a knockout group.
    fn active_is_knockout(&self) -> bool {
        if self.pending_groups > 0
            && let Some(knockout) = self.scopes.iter().rev().find_map(|scope| match scope {
                Scope::Group(_, GroupScope::Pending(pending)) => Some(pending.kind.knockout),
                _ => None,
            })
        {
            return knockout;
        }
        self.layer.is_knockout()
    }

    /// Allocates backing pixel buffers for any deferred transparency groups on the scope stack.
    ///
    /// Called immediately before the first non-empty draw into a group (or before pushing a
    /// non-empty mask layer) so completely empty stacked layers allocate zero bytes and finish in
    /// `O(1)`.
    fn materialize_pending_groups(&mut self) -> Result<(), DeviceError> {
        if self.pending_groups == 0 {
            return Ok(());
        }
        for idx in 0..self.scopes.len() {
            let Some((area, inks, kind)) = (match &self.scopes[idx] {
                Scope::Group(_, GroupScope::Pending(pending)) => {
                    Some((pending.area, Arc::clone(&pending.inks), pending.kind))
                }
                _ => None,
            }) else {
                continue;
            };
            let recycled = if kind.isolated && !kind.knockout && !self.layer.tracks_shape() {
                let format = inks.format(AlphaChannel::Premultiplied, self.layer.depth());
                self.recycled_pixmaps
                    .iter()
                    .position(|pixmap| pixmap.area() == area && *pixmap.format() == format)
                    .map(|pos| self.recycled_pixmaps.swap_remove(pos))
            } else {
                None
            };
            let layer = match recycled {
                Some(pixmap) => Layer::from_recycled_isolated(pixmap, inks),
                None => {
                    // A group can need up to three bitmaps of the same size.
                    self.layer
                        .group(area, inks, kind, self.layer_limit() / 3)
                        .map_err(device_error)?
                }
            };
            self.push_layer(layer);
            if let Scope::Group(_, scope) = &mut self.scopes[idx] {
                let prev = mem::replace(scope, GroupScope::Passthrough);
                if let GroupScope::Pending(pending) = prev {
                    *scope = GroupScope::Materialized(pending.group);
                }
            }
            self.pending_groups -= 1;
            if self.pending_groups == 0 {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn all_colorants(&self) -> ComponentMask {
        ComponentMask::first(self.active_inks().colorants())
    }

    /// Replaces device color spaces by the defaults of the page, then applies opt-in pure-black
    /// `DeviceCMYK` substitution when no embedded/default CMYK ICC profile took precedence.
    pub(crate) fn resolve(&self, space: &ColorSpace) -> ColorSpace {
        let resolved = match &self.defaults {
            Some(defaults) => defaults.resolve(space),
            None => space.clone(),
        };
        if self.shared.options.pure_black_cmyk {
            static PURE_BLACK: std::sync::LazyLock<DefaultColorSpaces> =
                std::sync::LazyLock::new(|| DefaultColorSpaces {
                    cmyk: Some(ColorSpace::device_cmyk_pure_black()),
                    ..DefaultColorSpaces::default()
                });
            PURE_BLACK.resolve(&resolved)
        } else {
            resolved
        }
    }

    fn params(&self, params: ColorParams) -> ColorParams {
        match self.shared.options.overprint {
            OverprintMode::Follow => params,
            OverprintMode::Ignore => ColorParams {
                overprint: Overprint::Off,
                ..params
            },
        }
    }

    fn cached_link(
        &mut self,
        source: &ColorSpace,
        params: ColorParams,
    ) -> Result<Link, ColorError> {
        let inks = Arc::clone(self.active_inks());
        if let Some(slot) = &self.link_cache
            && slot.source == *source
            && Arc::ptr_eq(&slot.inks, &inks)
            && slot.params.intent == params.intent
            && slot.params.black_point == params.black_point
        {
            return Ok(slot.link.clone());
        }
        let link = inks.link(source, params)?;
        self.link_cache = Some(LinkSlot {
            source: source.clone(),
            inks,
            params,
            link: link.clone(),
        });
        Ok(link)
    }

    /// Converts a paint, or returns `None` when it would not be visible.
    pub(crate) fn solid(&mut self, paint: &Paint) -> Option<Solid> {
        if self.clip.area.is_empty() || paint.alpha <= 0.0 {
            return None;
        }
        let resolved;
        let space = if self.defaults.is_some() || self.shared.options.pure_black_cmyk {
            resolved = self.resolve(&paint.space);
            &resolved
        } else {
            &paint.space
        };
        let params = self.params(paint.params);
        let needed = space.components();
        let mut stack = [0.0_f32; MAX_COLORANTS];
        let mut heap = Vec::new();
        let components: &[f32] = if paint.components.len() == needed {
            &paint.components
        } else if needed <= MAX_COLORANTS {
            let copy = paint.components.len().min(needed);
            stack[..copy].copy_from_slice(&paint.components[..copy]);
            &stack[..needed]
        } else {
            heap.extend_from_slice(&paint.components);
            heap.resize(needed, 0.0);
            &heap
        };
        let depth = self.layer.depth();
        if let Some(solid) =
            self.active_inks()
                .solid_fast(space, components, paint.alpha, params.overprint, depth)
        {
            return (!solid.is_invisible()).then_some(solid);
        }
        let link = match self.cached_link(space, params) {
            Ok(link) => link,
            Err(error) => {
                self.shared.warn(format!("object left out: {error}"));
                return None;
            }
        };
        let solid = self.active_inks().solid_with_link(
            &link,
            space,
            components,
            paint.alpha,
            params.overprint,
            depth,
        );
        (!solid.is_invisible()).then_some(solid)
    }

    pub(crate) fn paint(
        &mut self,
        object: Option<Placed<'_>>,
        area: IntRect,
        source: &mut Source<'_>,
        mixing: Mixing,
    ) {
        self.brush
            .paint(&mut self.layer, &self.clip, object, area, source, mixing);
    }

    pub(crate) fn paint_solid(&mut self, solid: &Solid, object: Option<Placed<'_>>, area: IntRect) {
        let mixing = Mixing {
            mode: BlendMode::Normal,
            written: solid.written,
        };
        self.paint(object, area, &mut Source::Solid(solid), mixing);
    }

    fn remaining_raster_work(&self) -> u64 {
        MAX_PAGE_RASTER_WORK.saturating_sub(self.raster_work)
    }

    fn charge_raster_work(&mut self, units: u64) -> Result<(), DeviceError> {
        self.raster_work = self.raster_work.saturating_add(units);
        if self.raster_work > MAX_PAGE_RASTER_WORK {
            return Err(DeviceError::LimitExceeded("page drawing complexity"));
        }
        Ok(())
    }

    /// Charges a lightweight pre-rasterizer path/stroke complexity estimate before stroking,
    /// flattening, or allocating cells.
    ///
    /// Small paths charge their `O(1)` transformed control-bounds span; large multi-segment paths
    /// scan segments directly in device space and abort immediately if cumulative page complexity
    /// exceeds [`MAX_PAGE_PATH_WORK`].
    fn charge_path_work(
        &mut self,
        path: &Path,
        transform: Matrix,
        is_stroke: bool,
    ) -> Result<(), DeviceError> {
        if !transform.is_finite() || self.clip.area.is_empty() {
            return Ok(());
        }
        let clip_diag =
            (f64::from(self.clip.area.width()) + f64::from(self.clip.area.height())).max(1.0);
        let segments = path.segments();
        if segments.len() <= PRE_SCAN_SEGMENTS {
            let cb = path.control_bounds();
            if !cb.is_valid() {
                return Ok(());
            }
            let mapped = transform.transform_rect(cb);
            if !(mapped.x0.is_finite()
                && mapped.y0.is_finite()
                && mapped.x1.is_finite()
                && mapped.y1.is_finite())
            {
                return Ok(());
            }
            if !is_stroke
                && (mapped.x1 <= self.clip.area.x0 as f32
                    || mapped.x0 >= self.clip.area.x1 as f32
                    || mapped.y1 <= self.clip.area.y0 as f32
                    || mapped.y0 >= self.clip.area.y1 as f32)
            {
                return Ok(());
            }
            let span = (f64::from(mapped.width().max(0.0)) + f64::from(mapped.height().max(0.0)))
                .min(clip_diag);
            let weight = if is_stroke && span >= LONG_STROKE_PX {
                4.0
            } else {
                1.0
            };
            let units = (span * weight).ceil().max(1.0) as u64;
            self.path_work = self.path_work.saturating_add(units);
            if self.path_work > MAX_PAGE_PATH_WORK {
                return Err(DeviceError::LimitExceeded("page drawing complexity"));
            }
            return Ok(());
        }

        let affine = Affine::from(transform);
        let mut start = None;
        let mut current = None;
        let mut add_span = |span: f64| -> Result<(), DeviceError> {
            let clamped = if span.is_finite() {
                span.min(clip_diag)
            } else {
                clip_diag
            };
            let weight = if is_stroke && clamped >= LONG_STROKE_PX {
                4.0
            } else {
                1.0
            };
            let units = (clamped * weight).ceil().max(1.0) as u64;
            self.path_work = self.path_work.saturating_add(units);
            if self.path_work > MAX_PAGE_PATH_WORK {
                return Err(DeviceError::LimitExceeded("page drawing complexity"));
            }
            Ok(())
        };
        for segment in segments {
            match *segment {
                PathSegment::MoveTo(point) => {
                    let pt = affine.apply_point(point);
                    start = Some(pt);
                    current = Some(pt);
                }
                PathSegment::LineTo(point) => {
                    let end = affine.apply_point(point);
                    if let Some(prev) = current {
                        add_span((end.x - prev.x).abs() + (end.y - prev.y).abs())?;
                    } else {
                        start = Some(end);
                    }
                    current = Some(end);
                }
                PathSegment::CurveTo(c1, c2, end) => {
                    let [c1, c2, end] = [c1, c2, end].map(|p| affine.apply_point(p));
                    let prev = current.unwrap_or_else(|| {
                        start = Some(c1);
                        c1
                    });
                    let poly = (c1.x - prev.x).abs()
                        + (c1.y - prev.y).abs()
                        + (c2.x - c1.x).abs()
                        + (c2.y - c1.y).abs()
                        + (end.x - c2.x).abs()
                        + (end.y - c2.y).abs();
                    add_span(poly)?;
                    current = Some(end);
                }
                PathSegment::Close => {
                    if let (Some(prev), Some(first)) = (current, start) {
                        add_span((first.x - prev.x).abs() + (first.y - prev.y).abs())?;
                        current = Some(first);
                    }
                }
            }
        }
        Ok(())
    }

    /// Returns `true` when an identical consecutive opaque draw has already saturated every pixel
    /// it touches and can be skipped in `O(1)`.
    fn is_redundant_opaque_draw(
        &mut self,
        path: &Arc<Path>,
        transform: Matrix,
        kind: DrawKindRef<'_>,
        solid: &Solid,
    ) -> bool {
        let color = solid.pixel_8();
        if self.pending_groups > 0
            || !self.layer.is_plain_surface()
            || self.layer.depth() != Depth::Eight
            || color.len() > MAX_COLORANTS + 1
            || color.last().copied() != Some(255)
        {
            self.last_opaque_draw = None;
            return false;
        }
        if let Some(prev) = &mut self.last_opaque_draw
            && prev.transform == transform
            && prev.written == solid.written
            && prev.color_len == color.len()
            && prev.color[..prev.color_len] == *color
            && prev.kind.matches(kind)
            && (Arc::ptr_eq(&prev.path, path)
                || (prev.path.segments().len() <= MAX_DEDUP_SEGMENTS
                    && prev.path.segments() == path.segments()))
        {
            prev.repeats = prev.repeats.saturating_add(1);
            let binary_aa = !matches!(
                self.shared.options.anti_aliasing,
                AntiAliasing::Full | AntiAliasing::Bits(_)
            );
            return binary_aa || prev.repeats > OPAQUE_REPEAT_SATURATION;
        }
        let mut stored = [0_u8; MAX_COLORANTS + 1];
        stored[..color.len()].copy_from_slice(color);
        self.last_opaque_draw = Some(LastOpaqueDraw {
            path: Arc::clone(path),
            transform,
            kind: LastDrawKind::from_ref(kind),
            color: stored,
            color_len: color.len(),
            written: solid.written,
            repeats: 1,
        });
        false
    }

    fn paint_solid_uniform(&mut self, solid: &Solid, area: IntRect, cover: u8) {
        if cover == 0 {
            return;
        }
        if self.clip.is_unmasked()
            && self.layer.is_plain_surface()
            && self.layer.depth() == Depth::Eight
            && self.layer.pixmap.channels() == 3
            && self.layer.inks.colorants() == 3
        {
            let all = ComponentMask::first(3);
            let color = solid.pixel_8();
            if solid.written.bits() & all.bits() == all.bits() && color.len() == 4 {
                let alpha = color[3];
                if alpha == 0 {
                    return;
                }
                let dst = area.intersect(self.clip.area).intersect(self.layer.area());
                if dst.is_empty() {
                    return;
                }
                let pix_area = self.layer.pixmap.area();
                let stride = self.layer.pixmap.stride();
                if let Some(samples) = self.layer.pixmap.samples_8_mut() {
                    let x_off = dst.x0.abs_diff(pix_area.x0) as usize * 3;
                    let row_bytes = dst.width() as usize * 3;
                    let (r, g, b) = (
                        color[0].mul(cover),
                        color[1].mul(cover),
                        color[2].mul(cover),
                    );
                    let kept = 255 - alpha.mul(cover);
                    if kept == 0 {
                        if r == g && g == b {
                            for y in dst.y0..dst.y1 {
                                let start = y.abs_diff(pix_area.y0) as usize * stride + x_off;
                                if let Some(row) = samples.get_mut(start..start + row_bytes) {
                                    row.fill(r);
                                }
                            }
                        } else {
                            let tile: [u8; 48] = [
                                r, g, b, r, g, b, r, g, b, r, g, b, r, g, b, r, g, b, r, g, b, r,
                                g, b, r, g, b, r, g, b, r, g, b, r, g, b, r, g, b, r, g, b, r, g,
                                b, r, g, b,
                            ];
                            for y in dst.y0..dst.y1 {
                                let start = y.abs_diff(pix_area.y0) as usize * stride + x_off;
                                if let Some(row) = samples.get_mut(start..start + row_bytes) {
                                    let (blocks, tail) = row.as_chunks_mut::<48>();
                                    for block in blocks {
                                        *block = tile;
                                    }
                                    for p in tail.as_chunks_mut::<3>().0 {
                                        p[0] = r;
                                        p[1] = g;
                                        p[2] = b;
                                    }
                                }
                            }
                        }
                    } else {
                        for y in dst.y0..dst.y1 {
                            let start = y.abs_diff(pix_area.y0) as usize * stride + x_off;
                            if let Some(row) = samples.get_mut(start..start + row_bytes) {
                                for p in row.as_chunks_mut::<3>().0 {
                                    p[0] = r.saturating_add(p[0].mul(kept));
                                    p[1] = g.saturating_add(p[1].mul(kept));
                                    p[2] = b.saturating_add(p[2].mul(kept));
                                }
                            }
                        }
                    }
                    self.layer.mark_dirty(dst);
                    return;
                }
            }
        }
        let mixing = Mixing {
            mode: BlendMode::Normal,
            written: solid.written,
        };
        self.brush.paint_uniform(
            &mut self.layer,
            &self.clip,
            area,
            cover,
            &mut Source::Solid(solid),
            mixing,
        );
    }

    pub(crate) fn rasterizer_reusing(&mut self, window: IntRect, mode: AntiAliasing) -> Rasterizer {
        let options = &self.shared.options;
        let cells = mem::take(&mut self.cells);
        let mut rasterizer = Rasterizer::with_cells(
            window,
            mode,
            options.tolerance(),
            options.limits.max_bitmap,
            cells,
        );
        rasterizer.set_work_budget(self.remaining_raster_work());
        rasterizer
    }

    pub(crate) fn finish_rasterizer(
        &mut self,
        rasterizer: Rasterizer,
        rule: FillRule,
    ) -> Result<Coverage, DeviceError> {
        let work = rasterizer.work_units();
        let (result, cells) = rasterizer.finish_reuse(rule);
        if cells.capacity() <= 65_536 {
            self.cells = cells;
        }
        let coverage = result?;
        self.charge_raster_work(work)?;
        Ok(coverage)
    }

    pub(crate) fn rasterizer_dense(&mut self, window: IntRect, mode: AntiAliasing) -> Rasterizer {
        let tolerance = self.shared.options.tolerance();
        let dense_cells = mem::take(&mut self.dense_cells);
        let mut rasterizer = Rasterizer::with_dense(window, mode, tolerance, dense_cells);
        rasterizer.set_work_budget(self.remaining_raster_work());
        rasterizer
    }

    pub(crate) fn finish_dense_alpha(
        &mut self,
        rasterizer: Rasterizer,
        rule: FillRule,
    ) -> (IntRect, Box<[u8]>) {
        self.raster_work = self.raster_work.saturating_add(rasterizer.work_units());
        let (area, alpha, dense_cells) = rasterizer.finish_dense_alpha(rule, &mut self.dense_alpha);
        if dense_cells.capacity() <= 16_384 {
            self.dense_cells = dense_cells;
        }
        (area, alpha)
    }

    fn finish_dense_into(
        &mut self,
        rasterizer: Rasterizer,
        rule: FillRule,
    ) -> Result<IntRect, DeviceError> {
        let work = rasterizer.work_units();
        let overflowed = rasterizer.is_work_overflowed();
        let (area, dense_cells) = rasterizer.finish_dense_into(rule, &mut self.dense_alpha);
        if dense_cells.capacity() <= 16_384 {
            self.dense_cells = dense_cells;
        }
        if overflowed {
            return Err(DeviceError::LimitExceeded("page drawing complexity"));
        }
        self.charge_raster_work(work)?;
        Ok(area)
    }

    fn paint_dense_solid(&mut self, solid: &Solid, area: IntRect, alpha: &[u8]) {
        if area.is_empty() {
            return;
        }
        if self.clip.is_unmasked()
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
                if let Some(samples) = self.layer.pixmap.samples_8_mut() {
                    let rgb = [color[0], color[1], color[2]];
                    if rgb == [0, 0, 0] {
                        blit_dense_rgb8_black(samples, target, area, alpha, (0, 0));
                    } else {
                        blit_dense_rgb8_color(samples, target, area, alpha, (0, 0), rgb);
                    }
                    self.layer.mark_dirty(area.intersect(target.clip));
                    return;
                }
            }
        }
        self.paint_solid(solid, Some(Placed::dense(area, alpha, 0, 0)), area);
    }

    pub(crate) fn stroke_settings(&self) -> StrokeSettings {
        let options = &self.shared.options;
        StrokeSettings {
            min_width: f64::from(options.min_line_width.max(0.0)),
            tolerance: options.tolerance(),
        }
    }

    /// The pixels of a rectangle whose sides lie between pixels.
    fn whole_pixels(&self, path: &Path, transform: Matrix) -> Option<IntRect> {
        if !transform.is_rectilinear() {
            return None;
        }
        let rect = transform.transform_rect(path_rect(path)?);
        let sides = [rect.x0, rect.y0, rect.x1, rect.y1];
        if !sides.iter().all(|v| (v - v.round()).abs() < ON_PIXEL) {
            return None;
        }
        let [x0, y0, x1, y1] = sides.map(|v| v.round() as i32);
        // Empty rectangles still touch pixels in the mode for any part of a pixel.
        (x0 < x1 && y0 < y1).then_some(IntRect { x0, y0, x1, y1 })
    }

    /// Fast classification of an axis-aligned rectangular clip against `self.clip.area`:
    /// returns `Some(true)` if the rectangle completely covers the current clip (a no-op),
    /// `Some(false)` if it is completely disjoint (empties the clip), or `None` if it crosses
    /// inside the current clip with non-integer edges.
    fn classify_axis_aligned_rect_clip(&self, path: &Path, transform: Matrix) -> Option<bool> {
        if !transform.is_rectilinear() || !transform.is_finite() {
            return None;
        }
        let local = path_rect(path)?;
        let affine = Affine::from(transform);
        let p0 = affine.apply_point(Point::new(local.x0, local.y0));
        let p1 = affine.apply_point(Point::new(local.x1, local.y1));
        if !(p0.x.is_finite() && p0.y.is_finite() && p1.x.is_finite() && p1.y.is_finite()) {
            return None;
        }
        let (x0, x1) = (p0.x.min(p1.x), p0.x.max(p1.x));
        let (y0, y1) = (p0.y.min(p1.y), p0.y.max(p1.y));
        let clip = self.clip.area;
        if clip.is_empty()
            || x1 <= f64::from(clip.x0)
            || x0 >= f64::from(clip.x1)
            || y1 <= f64::from(clip.y0)
            || y0 >= f64::from(clip.y1)
        {
            return Some(false);
        }
        if x0 <= f64::from(clip.x0)
            && y0 <= f64::from(clip.y0)
            && x1 >= f64::from(clip.x1)
            && y1 >= f64::from(clip.y1)
        {
            return Some(true);
        }
        None
    }

    /// Analytical fast path for strictly axis-aligned rectangles with fractional coordinates.
    ///
    /// Matches [`Rasterizer`]'s `UNIT = 1024` quantization and [`shade_value`] bit-for-bit across
    /// `Full`, `Bits`, `Off`, and `CenterOfPixel`.
    fn fill_rect_fast(
        &mut self,
        path: &Path,
        rule: FillRule,
        transform: Matrix,
        solid: &Solid,
    ) -> Result<bool, DeviceError> {
        if !transform.is_finite() {
            return Ok(false);
        }
        let is_axis_aligned = (transform.b == 0.0 && transform.c == 0.0)
            || (transform.a == 0.0 && transform.d == 0.0);
        if !is_axis_aligned {
            return Ok(false);
        }
        let Some(local) = path_rect(path) else {
            return Ok(false);
        };
        let affine = Affine::from(transform);
        let p0 = affine.apply_point(Point::new(local.x0, local.y0));
        let p1 = affine.apply_point(Point::new(local.x1, local.y1));
        let (x0, x1) = (p0.x.min(p1.x), p0.x.max(p1.x));
        let (y0, y1) = (p0.y.min(p1.y), p0.y.max(p1.y));
        self.fill_axis_aligned_rect_coords(x0, y0, x1, y1, rule, solid)
    }

    /// Analytical fast path painting the device-space axis-aligned rectangle `[x0, x1] x [y0, y1]`.
    fn fill_axis_aligned_rect_coords(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        rule: FillRule,
        solid: &Solid,
    ) -> Result<bool, DeviceError> {
        let mode = self.shared.options.anti_aliasing;
        if mode == AntiAliasing::AnyPartOfPixel {
            return Ok(false);
        }
        if ![x0, x1, y0, y1]
            .iter()
            .all(|v| v.is_finite() && v.abs() < 1e8)
        {
            return Ok(false);
        }
        if x0 >= x1 || y0 >= y1 {
            return Ok(true);
        }
        let edge_work = ((x1 - x0) + (y1 - y0)).ceil().max(1.0) as u64;
        self.charge_raster_work(edge_work)?;
        let clip = self.clip.area;
        if x1 <= f64::from(clip.x0)
            || x0 >= f64::from(clip.x1)
            || y1 <= f64::from(clip.y0)
            || y0 >= f64::from(clip.y1)
        {
            return Ok(true);
        }
        if mode == AntiAliasing::CenterOfPixel {
            let area = IntRect {
                x0: (x0 - 0.5).ceil() as i32,
                y0: (y0 - 0.5).ceil() as i32,
                x1: (x1 - 0.5).ceil() as i32,
                y1: (y1 - 0.5).ceil() as i32,
            };
            if !area.intersect(clip).is_empty() {
                self.materialize_pending_groups()?;
                self.paint_solid_uniform(solid, area, 255);
            }
            return Ok(true);
        }
        self.materialize_pending_groups()?;
        let ix0 = x0.floor() as i32;
        let ix1 = x1.ceil() as i32;
        let iy0 = y0.floor() as i32;
        let iy1 = y1.ceil() as i32;
        let fx0 = steps(x0 - f64::from(ix0));
        let fy0 = steps(y0 - f64::from(iy0));

        let mut paint_band = |row_y0: i32, row_y1: i32, h: i32| {
            if h <= 0 || row_y0 >= row_y1 {
                return;
            }
            let h = i64::from(h);
            if ix0 + 1 == ix1 {
                let w = i64::from(steps(x1 - f64::from(ix0)) - fx0);
                let cov = shade_value(rule, mode, 2 * h * w);
                self.paint_solid_uniform(solid, IntRect::new(ix0, row_y0, ix1, row_y1), cov);
                return;
            }
            let w_left = i64::from(UNIT - fx0);
            let cov_left = shade_value(rule, mode, 2 * h * w_left);
            self.paint_solid_uniform(solid, IntRect::new(ix0, row_y0, ix0 + 1, row_y1), cov_left);
            if ix0 + 1 < ix1 - 1 {
                let cov_mid = shade_value(rule, mode, 2 * h * i64::from(UNIT));
                self.paint_solid_uniform(
                    solid,
                    IntRect::new(ix0 + 1, row_y0, ix1 - 1, row_y1),
                    cov_mid,
                );
            }
            let w_right = i64::from(steps(x1 - f64::from(ix1 - 1)));
            let cov_right = shade_value(rule, mode, 2 * h * w_right);
            self.paint_solid_uniform(solid, IntRect::new(ix1 - 1, row_y0, ix1, row_y1), cov_right);
        };

        if iy0 + 1 == iy1 {
            let h = steps(y1 - f64::from(iy0)) - fy0;
            paint_band(iy0, iy1, h);
        } else {
            paint_band(iy0, iy0 + 1, UNIT - fy0);
            if iy0 + 1 < iy1 - 1 {
                paint_band(iy0 + 1, iy1 - 1, UNIT);
            }
            paint_band(iy1 - 1, iy1, steps(y1 - f64::from(iy1 - 1)));
        }
        Ok(true)
    }

    /// Analytical fast path for a single un-dashed 2-point axis-aligned horizontal or vertical
    /// stroked rule with `Butt` or `Square` caps (e.g. table borders and report rules).
    ///
    /// Matches `stroke_path` bit-for-bit, including thin-line snapping (`style.adjust`) and
    /// `min_line_width`, without allocating a stroker outline or RLE coverage mask.
    fn stroke_axis_aligned_line_fast(
        &mut self,
        path: &Path,
        style: &StrokeStyle,
        transform: Matrix,
        solid: &Solid,
    ) -> Result<bool, DeviceError> {
        let mode = self.shared.options.anti_aliasing;
        if mode == AntiAliasing::AnyPartOfPixel
            || !style.dashes.is_empty()
            || !matches!(style.start_cap, LineCap::Butt | LineCap::Square)
            || !matches!(style.end_cap, LineCap::Butt | LineCap::Square)
            || !transform.is_finite()
        {
            return Ok(false);
        }
        let is_axis_aligned = (transform.b == 0.0 && transform.c == 0.0)
            || (transform.a == 0.0 && transform.d == 0.0);
        if !is_axis_aligned {
            return Ok(false);
        }
        let [PathSegment::MoveTo(p0), PathSegment::LineTo(p1)] = path.segments() else {
            return Ok(false);
        };
        let affine = Affine::from(transform);
        let q0 = affine.apply_point(*p0);
        let q1 = affine.apply_point(*p1);
        if !(q0.x.is_finite() && q0.y.is_finite() && q1.x.is_finite() && q1.y.is_finite()) {
            return Ok(false);
        }
        let is_horiz = q0.y == q1.y && (q0.x - q1.x).abs() >= 1e-3;
        let is_vert = q0.x == q1.x && (q0.y - q1.y).abs() >= 1e-3;
        if !is_horiz && !is_vert {
            return Ok(false);
        }
        let settings = self.stroke_settings();
        let average = affine.determinant().abs().sqrt();
        let width = f64::from(style.width).abs();
        let pixels = if width * average > 0.0 {
            (width * average).max(settings.min_width)
        } else if width > 0.0 {
            settings.min_width.max(0.0)
        } else {
            1.0
        };
        let adjusted = style.adjust && is_even_scale(&affine);
        let too_thin = width * average < pixels;
        let in_pixels = too_thin || adjusted || affine.invert().is_none();
        let (dx_scale, dy_scale) = if transform.b == 0.0 && transform.c == 0.0 {
            (affine.a.abs(), affine.d.abs())
        } else {
            (affine.c.abs(), affine.b.abs())
        };
        let (half_n, half_c) = if in_pixels {
            let px_w = if adjusted {
                pixels.round().max(1.0)
            } else {
                pixels
            };
            let half = px_w * 0.5;
            (half, half)
        } else {
            let half_user = width * 0.5;
            if is_horiz {
                (half_user * dy_scale, half_user * dx_scale)
            } else {
                (half_user * dx_scale, half_user * dy_scale)
            }
        };
        if !(half_n > 0.0 && half_n.is_finite() && half_c.is_finite()) {
            return Ok(true);
        }
        let snap_coord = |v: f64| -> f64 {
            if !adjusted {
                return v;
            }
            let is_odd = (half_n * 2.0).round() % 2.0 == 1.0;
            if is_odd { v.floor() + 0.5 } else { v.round() }
        };
        let cap_ext = |cap: LineCap| match cap {
            LineCap::Square => half_c,
            _ => 0.0,
        };
        let (x0, y0, x1, y1) = if is_horiz {
            let y = snap_coord(q0.y);
            let (xa, xb) = if q0.x <= q1.x {
                (
                    q0.x - cap_ext(style.start_cap),
                    q1.x + cap_ext(style.end_cap),
                )
            } else {
                (
                    q1.x - cap_ext(style.end_cap),
                    q0.x + cap_ext(style.start_cap),
                )
            };
            (xa, y - half_n, xb, y + half_n)
        } else {
            let x = snap_coord(q0.x);
            let (ya, yb) = if q0.y <= q1.y {
                (
                    q0.y - cap_ext(style.start_cap),
                    q1.y + cap_ext(style.end_cap),
                )
            } else {
                (
                    q1.y - cap_ext(style.end_cap),
                    q0.y + cap_ext(style.start_cap),
                )
            };
            (x - half_n, ya, x + half_n, yb)
        };
        self.fill_axis_aligned_rect_coords(x0, y0, x1, y1, FillRule::NonZero, solid)
    }

    fn stroke_path_event(
        &mut self,
        path: &Arc<Path>,
        style: &StrokeStyle,
        transform: Matrix,
        paint: &Paint,
    ) -> Result<(), DeviceError> {
        let Some(solid) = self.solid(paint) else {
            return Ok(());
        };
        if self.is_redundant_opaque_draw(path, transform, DrawKindRef::Stroke(style), &solid) {
            return Ok(());
        }
        self.charge_path_work(path, transform, true)?;
        if self.stroke_axis_aligned_line_fast(path, style, transform, &solid)? {
            return Ok(());
        }
        let mode = self.shared.options.anti_aliasing;
        if mode != AntiAliasing::AnyPartOfPixel && transform.is_finite() {
            let cb = path.control_bounds();
            if cb.is_valid() {
                let affine = Affine::from(transform);
                let largest = max_scale(&affine);
                let half_px = (f64::from(style.width).abs() * largest * 0.5)
                    .max(f64::from(self.shared.options.min_line_width).max(1.0) * 0.5);
                let miter = match style.join {
                    LineJoin::Miter | LineJoin::MiterClip => f64::from(style.miter_limit).max(1.0),
                    _ => 1.5,
                };
                let pad = (half_px * miter + 2.0) as f32;
                let mapped = transform.transform_rect(cb);
                if pad.is_finite()
                    && mapped.x0.is_finite()
                    && mapped.y0.is_finite()
                    && mapped.x1.is_finite()
                    && mapped.y1.is_finite()
                {
                    let window = mapped
                        .inset(-pad, -pad)
                        .round_out()
                        .intersect(self.clip.area);
                    if window.is_empty() {
                        return Ok(());
                    }
                    if (window.width() as usize)
                        .checked_mul(window.height() as usize)
                        .is_some_and(|n| n <= DENSE_MAX_PIXELS)
                    {
                        let settings = self.stroke_settings();
                        let mut rasterizer = self.rasterizer_dense(window, mode);
                        stroke_path(&mut rasterizer, path, style, &affine, settings);
                        let area = self.finish_dense_into(rasterizer, FillRule::NonZero)?;
                        if !area.is_empty() {
                            self.materialize_pending_groups()?;
                            let alpha = mem::take(&mut self.dense_alpha);
                            self.paint_dense_solid(&solid, area, &alpha);
                            if alpha.capacity() <= 8_192 {
                                self.dense_alpha = alpha;
                            }
                        }
                        return Ok(());
                    }
                }
            }
        }
        let shape = self.stroke_shape(path, style, transform)?;
        if !shape.area().is_empty() {
            self.materialize_pending_groups()?;
            self.paint_solid(&solid, Some(Placed::new(&shape)), shape.area());
        }
        Ok(())
    }

    fn path_shape(
        &mut self,
        path: &Path,
        rule: FillRule,
        transform: Matrix,
    ) -> Result<Coverage, DeviceError> {
        let mode = self.shared.options.anti_aliasing;
        let mut rasterizer = self.rasterizer_reusing(self.clip.area, mode);
        rasterizer.path(path, &Affine::from(transform));
        self.finish_rasterizer(rasterizer, rule)
    }

    fn stroke_shape(
        &mut self,
        path: &Path,
        style: &StrokeStyle,
        transform: Matrix,
    ) -> Result<Coverage, DeviceError> {
        let mode = self.shared.options.anti_aliasing;
        let settings = self.stroke_settings();
        let mut rasterizer = self.rasterizer_reusing(self.clip.area, mode);
        let matrix = Affine::from(transform);
        stroke_path(&mut rasterizer, path, style, &matrix, settings);
        self.finish_rasterizer(rasterizer, FillRule::NonZero)
    }

    /// The pixels of a transformed rectangle.
    fn rect_shape(
        &mut self,
        rect: Rect,
        matrix: &Affine,
        mode: AntiAliasing,
    ) -> Result<Coverage, DeviceError> {
        let mut rasterizer = self.rasterizer_reusing(self.clip.area, mode);
        rasterizer.polygon(&corners(rect, matrix));
        self.finish_rasterizer(rasterizer, FillRule::NonZero)
    }

    /// Starts a clip that lasts until its `PopClip`.
    fn clip_to(
        &mut self,
        shape: impl FnOnce(&mut Self) -> Result<Coverage, DeviceError>,
    ) -> Result<(), DeviceError> {
        let saved = self.clip.clone();
        if !self.clip.area.is_empty() {
            let shape = shape(self)?;
            self.clip.intersect_shape(shape);
        }
        self.scopes.push(Scope::Clip(saved));
        Ok(())
    }

    fn fill_path(
        &mut self,
        path: &Arc<Path>,
        rule: FillRule,
        transform: Matrix,
        paint: &Paint,
    ) -> Result<(), DeviceError> {
        let Some(solid) = self.solid(paint) else {
            return Ok(());
        };
        if self.is_redundant_opaque_draw(path, transform, DrawKindRef::Fill(rule), &solid) {
            return Ok(());
        }
        self.charge_path_work(path, transform, false)?;
        if let Some(area) = self.whole_pixels(path, transform) {
            let edge_work = (area.width() as u64).saturating_add(area.height() as u64);
            self.charge_raster_work(edge_work.max(1))?;
            if !area.intersect(self.clip.area).is_empty() {
                self.materialize_pending_groups()?;
                self.paint_solid_uniform(&solid, area, 255);
            }
            return Ok(());
        }
        if self.fill_rect_fast(path, rule, transform, &solid)? {
            return Ok(());
        }
        let mode = self.shared.options.anti_aliasing;
        if mode != AntiAliasing::AnyPartOfPixel && transform.is_finite() {
            let cb = path.control_bounds();
            if cb.is_valid() {
                let mapped = transform.transform_rect(cb);
                if mapped.x0.is_finite()
                    && mapped.y0.is_finite()
                    && mapped.x1.is_finite()
                    && mapped.y1.is_finite()
                {
                    let window = mapped
                        .inset(-1.0, -1.0)
                        .round_out()
                        .intersect(self.clip.area);
                    if window.is_empty() {
                        return Ok(());
                    }
                    if (window.width() as usize)
                        .checked_mul(window.height() as usize)
                        .is_some_and(|n| n <= DENSE_MAX_PIXELS)
                    {
                        let mut rasterizer = self.rasterizer_dense(window, mode);
                        rasterizer.path(path, &Affine::from(transform));
                        let area = self.finish_dense_into(rasterizer, rule)?;
                        if !area.is_empty() {
                            self.materialize_pending_groups()?;
                            let alpha = mem::take(&mut self.dense_alpha);
                            self.paint_dense_solid(&solid, area, &alpha);
                            if alpha.capacity() <= 8_192 {
                                self.dense_alpha = alpha;
                            }
                        }
                        return Ok(());
                    }
                }
            }
        }
        let shape = self.path_shape(path, rule, transform)?;
        if !shape.area().is_empty() {
            self.materialize_pending_groups()?;
            self.paint_solid(&solid, Some(Placed::new(&shape)), shape.area());
        }
        Ok(())
    }

    /// Where images go, or `None` when they are not visible.
    fn placement(&self, transform: Matrix, fit: Option<ImageFit>) -> Option<Placement> {
        // Images may grow by a pixel to fill whole ones.
        let clip = self.clip.area;
        let near = IntRect {
            x0: clip.x0.saturating_sub(1),
            y0: clip.y0.saturating_sub(1),
            x1: clip.x1.saturating_add(1),
            y1: clip.y1.saturating_add(1),
        };
        if clip.is_empty() || !transform.is_finite() {
            return None;
        }
        let bounds = transform.transform_rect(UNIT_SQUARE).round_out();
        let touches = bounds.x0 <= near.x1
            && bounds.x1 >= near.x0
            && bounds.y0 <= near.y1
            && bounds.y1 >= near.y0;
        if !touches {
            return None;
        }
        Placement::new(transform, fit)
            .filter(|placement| placement.rect.is_none_or(|r| !r.intersect(clip).is_empty()))
    }

    /// The pixels of an image that does not fill whole ones.
    fn image_shape(
        &mut self,
        placement: &Placement,
        transform: Matrix,
        fit: Option<ImageFit>,
    ) -> Result<Option<Coverage>, DeviceError> {
        if placement.rect.is_some() {
            return Ok(None);
        }
        let mode = match fit {
            // Neighbors must not both cover part of a pixel.
            Some(ImageFit::Tiled) => AntiAliasing::CenterOfPixel,
            _ => self.shared.options.anti_aliasing,
        };
        self.rect_shape(UNIT_SQUARE, &Affine::from(transform), mode)
            .map(Some)
    }

    /// The way images are placed now. Images in glyphs keep their exact place.
    fn image_fit(&self) -> Option<ImageFit> {
        self.programs.is_empty().then_some(self.hints.image_fit)
    }

    /// Passes on what must stop the drawing, and reports anything else as a warning.
    fn skip_image(&self, error: ImageSourceError) -> Result<(), DeviceError> {
        match error {
            ImageSourceError::Cancelled => Err(DeviceError::Cancelled),
            error => {
                self.shared.warn(format!("image left out: {error}"));
                Ok(())
            }
        }
    }

    pub(crate) fn draw_image(
        &mut self,
        image: &Image,
        transform: Matrix,
        fit: Option<ImageFit>,
        alpha: f32,
        params: ColorParams,
    ) -> Result<(), DeviceError> {
        let Some(placement) = self.placement(transform, fit) else {
            return Ok(());
        };
        let Some(space) = image.color_space() else {
            self.shared.warn("image left out: a stencil needs a color");
            return Ok(());
        };
        if alpha <= 0.0 {
            return Ok(());
        }
        let source = self.resolve(space);
        let params = self.params(params);
        let inks = Arc::clone(self.active_inks());
        let link = match self.cached_link(&source, params) {
            Ok(link) => link,
            Err(error) => {
                self.shared.warn(format!("image left out: {error}"));
                return Ok(());
            }
        };
        let written = inks.written_by_samples(&link, &source, params.overprint);
        if written.is_empty() {
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let loader = Loader {
            options: &shared.options,
            cache: &shared.cache,
            depth: self.layer.depth(),
        };
        let conversion = Conversion {
            inks: &inks,
            source,
            params,
            link,
        };
        let mut rows = match loader.colors(image, &placement, alpha, &conversion) {
            Ok(Some(rows)) => rows,
            Ok(None) => return Ok(()),
            Err(error) => return self.skip_image(error),
        };
        self.materialize_pending_groups()?;
        let all_rgb = ComponentMask::first(3);
        let dst_channels = self.layer.pixmap.channels();
        if let Some(rect) = placement.rect
            && self.clip.is_unmasked()
            && self.layer.is_plain_surface()
            && self.layer.depth() == Depth::Eight
            && matches!(dst_channels, 3 | 4)
            && self.layer.inks.colorants() == 3
            && written.bits() & all_rgb.bits() == all_rgb.bits()
            && rows.is_opaque_rgb8()
        {
            let dst = rect.intersect(self.clip.area).intersect(self.layer.area());
            if !dst.is_empty() {
                let area = self.layer.pixmap.area();
                let stride = self.layer.pixmap.stride();
                if let Some(samples) = self.layer.pixmap.samples_8_mut() {
                    let x_off = dst.x0.abs_diff(area.x0) as usize * dst_channels;
                    let row_bytes = dst.width() as usize * dst_channels;
                    if dst_channels == 3 {
                        for y in dst.y0..dst.y1 {
                            let start = y.abs_diff(area.y0) as usize * stride + x_off;
                            if let Some(out) = samples.get_mut(start..start + row_bytes) {
                                rows.sample_opaque_rgb8_row(y, dst.x0, out);
                            }
                        }
                    } else {
                        for y in dst.y0..dst.y1 {
                            let start = y.abs_diff(area.y0) as usize * stride + x_off;
                            if let Some(out) = samples.get_mut(start..start + row_bytes) {
                                rows.sample_opaque_rgba8_row(y, dst.x0, out);
                            }
                        }
                    }
                    self.layer.mark_dirty(dst);
                }
            }
            return Ok(());
        }
        let shape = self.image_shape(&placement, transform, fit)?;
        let mixing = Mixing {
            mode: BlendMode::Normal,
            written,
        };
        self.paint(
            shape.as_ref().map(Placed::new),
            placement.rect.unwrap_or(self.clip.area),
            &mut Source::Rows(&mut rows),
            mixing,
        );
        Ok(())
    }

    /// Paints a stencil directly onto an unmasked plain opaque RGB8 surface without encoding an
    /// intermediate RLE [`Coverage`], falling back to the general coverage path otherwise.
    fn fill_stencil(
        &mut self,
        image: &Image,
        transform: Matrix,
        paint: &Paint,
    ) -> Result<(), DeviceError> {
        let Some(solid) = self.solid(paint) else {
            return Ok(());
        };
        let fit = self.image_fit();
        let Some(placement) = self.placement(transform, fit) else {
            return Ok(());
        };
        let all_rgb = ComponentMask::first(3);
        let color = solid.pixel_8();
        if let Some(rect) = placement.rect
            && self.clip.is_unmasked()
            && self.pending_groups == 0
            && self.layer.is_plain_surface()
            && self.layer.depth() == Depth::Eight
            && self.layer.pixmap.channels() == 3
            && self.layer.inks.colorants() == 3
            && solid.written.bits() & all_rgb.bits() == all_rgb.bits()
            && color.len() == 4
            && color[3] == 255
        {
            let dst = rect.intersect(self.clip.area).intersect(self.layer.area());
            if dst.is_empty() {
                return Ok(());
            }
            let loader = Loader {
                options: &self.shared.options,
                cache: &self.shared.cache,
                depth: Depth::Eight,
            };
            let sampler = match loader.stencil_sampler(image, &placement) {
                Ok(Some(sampler)) => sampler,
                Ok(None) => return Ok(()),
                Err(error) => return self.skip_image(error),
            };
            let rgb = [color[0], color[1], color[2]];
            let is_black = rgb == [0, 0, 0];
            let target = Rgb8Target {
                area: self.layer.pixmap.area(),
                stride: self.layer.pixmap.stride(),
                clip: dst,
            };
            let width = dst.width() as usize;
            let mut row_buf = mem::take(&mut self.dense_alpha);
            if let Some(samples) = self.layer.pixmap.samples_8_mut() {
                for y in dst.y0..dst.y1 {
                    let row_rect = IntRect::new(dst.x0, y, dst.x1, y + 1);
                    if let Some(direct) = sampler.direct_row_8(y, dst.x0, width) {
                        if is_black {
                            blit_dense_rgb8_black(samples, target, row_rect, direct, (0, 0));
                        } else {
                            blit_dense_rgb8_color(samples, target, row_rect, direct, (0, 0), rgb);
                        }
                    } else {
                        if row_buf.len() < width {
                            row_buf.resize(width, 0);
                        }
                        let row = &mut row_buf[..width];
                        sampler.row_8(y, dst.x0, row);
                        if is_black {
                            blit_dense_rgb8_black(samples, target, row_rect, row, (0, 0));
                        } else {
                            blit_dense_rgb8_color(samples, target, row_rect, row, (0, 0), rgb);
                        }
                    }
                }
                self.layer.mark_dirty(dst);
            }
            if row_buf.capacity() <= 8_192 {
                self.dense_alpha = row_buf;
            }
            return Ok(());
        }
        let shape = self.stencil_shape(image, transform)?;
        if !shape.area().is_empty() {
            self.materialize_pending_groups()?;
            self.paint_solid(&solid, Some(Placed::new(&shape)), shape.area());
        }
        Ok(())
    }

    /// The coverage of a stencil, which is empty when it cannot be read.
    fn stencil_shape(&mut self, image: &Image, transform: Matrix) -> Result<Coverage, DeviceError> {
        let fit = self.image_fit();
        let Some(placement) = self.placement(transform, fit) else {
            return Ok(Coverage::default());
        };
        let edge = self.image_shape(&placement, transform, fit)?;
        let window = edge.as_ref().map_or(self.clip.area, Coverage::area);
        let loader = Loader {
            options: &self.shared.options,
            cache: &self.shared.cache,
            depth: Depth::Eight,
        };
        let stencil = match loader.stencil(image, &placement, window) {
            Ok(stencil) => stencil,
            Err(error) => {
                self.skip_image(error)?;
                return Ok(Coverage::default());
            }
        };
        Ok(match edge {
            Some(edge) => stencil.intersect(&edge),
            None => stencil,
        })
    }

    fn fill_shading(
        &mut self,
        shading: &Shading,
        transform: Matrix,
        alpha: f32,
        params: ColorParams,
    ) -> Result<(), DeviceError> {
        let matrix = shading.matrix.concat(transform);
        let area = pixel_bounds(shading.bounds(), transform, self.clip.area);
        if area.is_empty() || alpha <= 0.0 || !matrix.is_finite() {
            return Ok(());
        }
        let source = self.resolve(&shading.space);
        let params = self.params(params);
        let inks = Arc::clone(self.active_inks());
        let link = match self.cached_link(&source, params) {
            Ok(link) => link,
            Err(error) => {
                self.shared.warn(format!("shading left out: {error}"));
                return Ok(());
            }
        };
        let written = inks.written_by_samples(&link, &source, params.overprint);
        if written.is_empty() {
            return Ok(());
        }
        let matrix = Affine::from(matrix);
        let mode = self.shared.options.anti_aliasing;
        let mut shape = match shading.bbox {
            Some(bbox) => Some(self.rect_shape(bbox, &matrix, mode)?),
            None => None,
        };
        // The domain of a function has straight edges, which are cut like those of any path.
        if let (
            ShadingKind::Function {
                domain,
                matrix: own,
                ..
            },
            None,
        ) = (&shading.kind, &shading.background)
        {
            let edge = self.rect_shape(*domain, &Affine::from(*own).then(&matrix), mode)?;
            shape = Some(match shape {
                Some(shape) => shape.intersect(&edge),
                None => edge,
            });
        }
        let area = shape
            .as_ref()
            .map_or(area, |shape| area.intersect(shape.area()));
        if area.is_empty() {
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let pipe = ColorPipe {
            space: &source,
            link: &link,
            colorants: inks.colorants(),
        };
        let alpha = alpha.min(1.0);
        let rows = ShadingRows::new(shading, &matrix, pipe, alpha, area, &shared.options)?;
        if let Some(mut rows) = rows {
            self.materialize_pending_groups()?;
            let mixing = Mixing {
                mode: BlendMode::Normal,
                written,
            };
            let object = shape.as_ref().map(Placed::new);
            self.paint(object, area, &mut Source::Rows(&mut rows), mixing);
        }
        Ok(())
    }

    /// Makes `layer` the one that receives paint.
    fn push_layer(&mut self, layer: Layer) {
        self.below.push(mem::replace(&mut self.layer, layer));
    }

    /// Returns to the layer below and gives back the finished one.
    fn pop_layer(&mut self) -> Option<Layer> {
        let below = self.below.pop()?;
        Some(mem::replace(&mut self.layer, below))
    }

    fn begin_mask(&mut self, mask: &Arc<Mask>) -> Result<(), DeviceError> {
        let area = pixel_bounds(mask.area, mask.transform, self.clip.area);
        let saved = mem::replace(&mut self.clip, Clip::new(area));
        if area.is_empty() {
            self.scopes.push(Scope::Mask(saved, None));
            return Ok(());
        }
        self.materialize_pending_groups()?;
        let gray = ColorSpace::device_gray();
        let backdrop = match &mask.kind {
            MaskKind::Luminosity(backdrop) => backdrop.as_ref(),
            MaskKind::Alpha => None,
        };
        let space = backdrop
            .map(|backdrop| &backdrop.space)
            .filter(|space| can_draw_in(space))
            .unwrap_or(&gray);
        let inks = self.shared.mask_inks(space)?;
        let colorants = inks.colorants();
        let mut layer =
            Layer::transparent(area, Arc::clone(&inks), Depth::Eight, self.layer_limit())
                .map_err(device_error)?;
        if matches!(mask.kind, MaskKind::Luminosity(_)) {
            let mut pixel = vec![0.0; colorants + 1];
            pixel[colorants] = 1.0;
            let (from, color) = match backdrop {
                Some(backdrop) => (&backdrop.space, &backdrop.components[..]),
                None => (&gray, &[0.0][..]),
            };
            match inks.link(from, ColorParams::default()) {
                Ok(link) => link.convert(color, &mut pixel[..colorants]),
                Err(error) => self.shared.warn(format!("mask backdrop ignored: {error}")),
            }
            layer.pixmap.fill(&pixel);
        }
        self.push_layer(layer);
        self.scopes.push(Scope::Mask(saved, Some(Arc::clone(mask))));
        Ok(())
    }

    fn end_mask(&mut self, saved: Clip, mask: Option<&Mask>) {
        // Until its `PopClip`, a mask is a clip like any other.
        self.scopes.push(Scope::Clip(saved.clone()));
        let Some(mask) = mask else {
            self.clip = Clip::new(IntRect::default());
            return;
        };
        self.clip = saved;
        let Some(layer) = self.pop_layer() else {
            return;
        };
        let source = match mask.kind {
            MaskKind::Alpha => MaskSource::Alpha,
            MaskKind::Luminosity(_) => MaskSource::Luminosity,
        };
        let table: Option<[u8; 256]> = mask.transfer.as_ref().map(|transfer| {
            std::array::from_fn(|index| {
                let mut value = [0.0];
                transfer.eval(&[index as f32 / 255.0], &mut value);
                u8::from_unit(value[0])
            })
        });
        self.clip
            .intersect_opacity(layer.to_mask(source, table.as_ref()));
    }

    fn begin_group(&mut self, group: &Arc<Group>) -> Result<(), DeviceError> {
        let saved = self.clip.clone();
        let area = pixel_bounds(group.area, group.transform, saved.area);
        // The result is the same without a layer of its own.
        let is_plain = !group.isolated
            && !group.knockout
            && group.blend_mode == BlendMode::Normal
            && group.alpha >= 1.0
            && !self.active_is_knockout();
        let is_deep =
            self.below.len() + self.pending_groups >= self.shared.options.limits.max_depth;
        if is_deep && !is_plain {
            self.shared
                .warn("transparency group ignored: groups are nested too deeply");
        }
        if area.is_empty() || is_plain || is_deep {
            self.clip.intersect_area(area);
            self.scopes
                .push(Scope::Group(saved, GroupScope::Passthrough));
            return Ok(());
        }
        let own = self.active_inks();
        let inks = match &group.space {
            // Only isolated groups can have a space of their own.
            Some(space) if group.isolated && *space != own.space && can_draw_in(space) => {
                match own.with_space(space) {
                    Ok(inks) => Arc::new(inks),
                    Err(error) => {
                        self.shared
                            .warn(format!("group color space ignored: {error}"));
                        Arc::clone(own)
                    }
                }
            }
            _ => Arc::clone(own),
        };
        let kind = GroupKind {
            isolated: group.isolated,
            knockout: group.knockout,
        };
        self.clip = Clip::new(area);
        self.scopes.push(Scope::Group(
            saved,
            GroupScope::Pending(PendingGroup {
                group: Arc::clone(group),
                area,
                inks,
                kind,
            }),
        ));
        self.pending_groups += 1;
        Ok(())
    }

    fn end_group(&mut self, saved: Clip, scope: GroupScope) {
        self.clip = saved;
        match scope {
            GroupScope::Passthrough => {}
            GroupScope::Pending(_) => {
                self.pending_groups = self.pending_groups.saturating_sub(1);
            }
            GroupScope::Materialized(group) => {
                if let Some(layer) = self.pop_layer() {
                    if layer.dirty().is_some() {
                        self.composite(&layer, group.alpha, group.blend_mode);
                    }
                    if self.recycled_pixmaps.len() < MAX_RECYCLED_PIXMAPS
                        && let Some(pixmap) = layer.into_recycled_pixmap()
                    {
                        self.recycled_pixmaps.push(pixmap);
                    }
                }
            }
        }
    }

    /// Paints a finished layer on the current one, compositing only its painted dirty rectangle.
    pub(crate) fn composite(&mut self, group: &Layer, alpha: f32, mode: BlendMode) {
        let Some(dirty) = group.dirty() else {
            return;
        };
        let area = dirty.intersect(group.area());
        if area.is_empty() {
            return;
        }
        let link = if group.inks.space == self.layer.inks.space {
            None
        } else {
            let (from, to) = (&group.inks.space, &self.layer.inks.space);
            match Converter::new(from, to, ColorParams::default()) {
                Ok(converter) => Some(Link::Process(converter)),
                Err(error) => {
                    self.shared.warn(format!("group left out: {error}"));
                    return;
                }
            }
        };
        let mut rows = GroupRows {
            group,
            alpha: if alpha.is_nan() {
                1.0
            } else {
                alpha.clamp(0.0, 1.0)
            },
            link,
            colorants: self.layer.inks.colorants(),
        };
        let mixing = Mixing {
            mode,
            written: self.all_colorants(),
        };
        self.paint(None, area, &mut Source::Rows(&mut rows), mixing);
    }

    /// Ends the most recent scope if `event` fits it. Other ends have no matching start.
    fn end_scope(&mut self, event: &Event) {
        let fits = matches!(
            (self.scopes.last(), event),
            (Some(Scope::Clip(_)), Event::PopClip)
                | (Some(Scope::Mask(..)), Event::EndMask)
                | (Some(Scope::Group(..)), Event::EndGroup)
        );
        if !fits {
            self.shared
                .warn("end of a clip, mask, or group without a start");
            return;
        }
        match self.scopes.pop() {
            Some(Scope::Clip(saved)) => self.clip = saved,
            Some(Scope::Mask(saved, mask)) => self.end_mask(saved, mask.as_deref()),
            Some(Scope::Group(saved, group)) => self.end_group(saved, group),
            None => {}
        }
    }

    /// Draws one event.
    pub(crate) fn draw(&mut self, event: &Event) -> Result<(), DeviceError> {
        self.draw_with_transform(event, None)
    }

    /// Draws one event, optionally concatenating `page` after each event's own transform.
    fn draw_with_transform(
        &mut self,
        event: &Event,
        page: Option<Matrix>,
    ) -> Result<(), DeviceError> {
        if let Some(recording) = &mut self.recording {
            let finished = match page {
                Some(matrix) => recording.push(&event.transformed(matrix)),
                None => recording.push(event),
            };
            if finished
                && let Some(recording) = self.recording.take()
                && !self.clip.area.is_empty()
            {
                self.materialize_pending_groups()?;
                self.paint_pattern(&recording)?;
            }
            return Ok(());
        }
        let map = |transform: Matrix| match page {
            Some(matrix) => transform.concat(matrix),
            None => transform,
        };
        if !matches!(event, Event::FillPath { .. } | Event::StrokePath { .. }) {
            self.last_opaque_draw = None;
        }
        match event {
            Event::FillPath {
                path,
                rule,
                transform,
                paint,
            } => self.fill_path(path, *rule, map(*transform), paint)?,
            Event::StrokePath {
                path,
                style,
                transform,
                paint,
            } => self.stroke_path_event(path, style, map(*transform), paint)?,
            Event::ClipPath {
                path,
                rule,
                transform,
            } => {
                let transform = map(*transform);
                if let Some(area) = self.whole_pixels(path, transform) {
                    self.scopes.push(Scope::Clip(self.clip.clone()));
                    self.clip.intersect_area(area);
                } else if let Some(encloses) = self.classify_axis_aligned_rect_clip(path, transform)
                {
                    self.scopes.push(Scope::Clip(self.clip.clone()));
                    if !encloses {
                        self.clip.intersect_area(IntRect::default());
                    }
                } else {
                    self.charge_path_work(path, transform, false)?;
                    self.clip_to(|device| device.path_shape(path, *rule, transform))?;
                }
            }
            Event::ClipStrokePath {
                path,
                style,
                transform,
            } => {
                let transform = map(*transform);
                self.charge_path_work(path, transform, true)?;
                self.clip_to(|device| device.stroke_shape(path, style, transform))?;
            }
            Event::FillText {
                text,
                transform,
                paint,
            } => {
                if !text.spans.is_empty() && !self.clip.area.is_empty() {
                    self.materialize_pending_groups()?;
                    self.fill_text(text, map(*transform), paint)?;
                }
            }
            Event::StrokeText {
                text,
                style,
                transform,
                paint,
            } => {
                if !text.spans.is_empty() && !self.clip.area.is_empty() {
                    self.materialize_pending_groups()?;
                    self.stroke_text(text, style, map(*transform), paint)?;
                }
            }
            Event::ClipText { text, transform } => {
                let transform = map(*transform);
                self.clip_to(|device| device.text_shape(text, transform, None, Glyphs::All))?;
            }
            Event::ClipStrokeText {
                text,
                style,
                transform,
            } => {
                let transform = map(*transform);
                self.clip_to(|device| {
                    device.text_shape(text, transform, Some(style), Glyphs::All)
                })?;
            }
            Event::FillShading {
                shading,
                transform,
                alpha,
                params,
            } => self.fill_shading(shading, map(*transform), *alpha, *params)?,
            Event::FillImage {
                image,
                transform,
                alpha,
                params,
            } => {
                let fit = self.image_fit();
                self.draw_image(image, map(*transform), fit, *alpha, *params)?;
            }
            Event::FillStencil {
                image,
                transform,
                paint,
            } => self.fill_stencil(image, map(*transform), paint)?,
            Event::ClipStencil { image, transform } => {
                let transform = map(*transform);
                self.clip_to(|device| device.stencil_shape(image, transform))?;
            }
            Event::PopClip | Event::EndMask | Event::EndGroup => self.end_scope(event),
            Event::BeginMask(mask) => match page {
                Some(matrix) => {
                    let mut mapped = (**mask).clone();
                    mapped.transform = mapped.transform.concat(matrix);
                    self.begin_mask(&Arc::new(mapped))?;
                }
                None => self.begin_mask(mask)?,
            },
            Event::BeginGroup(group) => match page {
                Some(matrix) => {
                    let mut mapped = (**group).clone();
                    mapped.transform = mapped.transform.concat(matrix);
                    self.begin_group(&Arc::new(mapped))?;
                }
                None => self.begin_group(group)?,
            },
            Event::BeginTile(tile) => {
                let tile = match page {
                    Some(matrix) => {
                        let mut mapped = (**tile).clone();
                        mapped.transform = mapped.transform.concat(matrix);
                        Arc::new(mapped)
                    }
                    None => Arc::clone(tile),
                };
                self.recording = Some(Recording::new(tile));
            }
            Event::SetHints(hints) => self.hints = *hints,
            Event::SetDefaultColorSpaces(defaults) => self.defaults = Some(Arc::clone(defaults)),
            // Invisible text, and marks that say what the content means.
            _ => {}
        }
        Ok(())
    }
}

impl Device for RasterDevice {
    fn event(&mut self, event: &Event) -> Result<(), DeviceError> {
        self.shared.options.cancel.check()?;
        let page = (self.page_transform != Matrix::IDENTITY).then_some(self.page_transform);
        self.draw_with_transform(event, page)
    }

    fn finish(&mut self) -> Result<(), DeviceError> {
        self.close()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;

    use rupdf_core::CancelToken;
    use rupdf_display::{
        Backdrop, GlyphDrawing, GlyphProgram, ImageKind, ImageRequest, ImageSource, Raster,
        RasterSamples, Text, TextFont, TextSpan, Tile,
    };
    use rupdf_font::{GlyphId, WritingMode};

    use super::*;
    use crate::{Background, PixelFormat};

    fn rect(x0: f32, x1: f32) -> Arc<Path> {
        let mut path = Path::new();
        path.rect(Rect::new(x0, 0.0, x1, 1.0));
        Arc::new(path)
    }

    fn fill(x0: f32, x1: f32, paint: Paint) -> Event {
        Event::FillPath {
            path: rect(x0, x1),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint,
        }
    }

    /// Draws on one row of four white pixels.
    fn draw_with(options: RenderOptions, space: ColorSpace, events: &[Event]) -> Pixmap {
        let area = IntRect::new(0, 0, 4, 1);
        let mut pixmap = Pixmap::new(area, PixelFormat::new(space), 1024).expect("small");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, options).expect("same format");
        for event in events {
            device.event(event).expect("within limits");
        }
        device.finish().expect("within limits");
        device.into_pixmap()
    }

    fn draw(events: &[Event]) -> Vec<u8> {
        let gray = ColorSpace::device_gray();
        let pixmap = draw_with(RenderOptions::default(), gray, events);
        pixmap.row_8(0).expect("one row").to_vec()
    }

    fn group(alpha: f32, isolated: bool, blend_mode: BlendMode) -> Event {
        Event::BeginGroup(Arc::new(Group {
            area: Rect::new(0.0, 0.0, 3.0, 1.0),
            transform: Matrix::IDENTITY,
            space: None,
            isolated,
            knockout: false,
            blend_mode,
            alpha,
        }))
    }

    #[test]
    fn clips_end_where_they_should() {
        let clip = |x0, x1| Event::ClipPath {
            path: rect(x0, x1),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
        };
        let black = fill(0.0, 4.0, Paint::gray(0.0));
        let got = draw(&[
            clip(1.0, 4.0),
            clip(0.0, 2.5),
            black,
            Event::PopClip,
            Event::PopClip,
            // One end too many changes nothing.
            Event::PopClip,
            fill(3.0, 4.0, Paint::gray(0.5)),
        ]);
        assert_eq!(got, [255, 0, 127, 128]);
    }

    #[test]
    fn groups_are_blended_as_one_object() {
        let black = || Paint::gray(0.0);
        let got = draw(&[
            group(0.5, true, BlendMode::Normal),
            fill(0.0, 2.0, black()),
            fill(1.0, 4.0, black()),
            Event::EndGroup,
        ]);
        assert_eq!(got, [127, 127, 127, 255]);
        // The end of the page also ends groups.
        let gray = fill(0.0, 4.0, Paint::gray(0.5));
        let got = draw(&[
            gray.clone(),
            group(1.0, true, BlendMode::Multiply),
            gray.clone(),
        ]);
        assert_eq!(got, [64, 64, 64, 128]);
        let got = draw(&[
            gray,
            group(1.0, false, BlendMode::Normal),
            fill(0.0, 1.0, Paint::gray(0.0)),
            Event::EndGroup,
        ]);
        assert_eq!(got, [0, 128, 128, 128]);
    }

    #[test]
    fn groups_nested_too_deeply_are_flattened() {
        let mut options = RenderOptions::default();
        options.limits.max_depth = 2;
        let diagnostics = options.diagnostics.clone();
        let mut events = vec![group(1.0, true, BlendMode::Normal); 9];
        events.push(fill(0.0, 4.0, Paint::gray(0.0)));
        let pixmap = draw_with(options, ColorSpace::device_gray(), &events);
        assert_eq!(pixmap.row_8(0), Some(&[0, 0, 0, 255][..]));
        assert_eq!(diagnostics.take().len(), 1);
    }

    #[test]
    fn masks_hide_what_follows() {
        let mask = |kind| {
            Event::BeginMask(Arc::new(Mask {
                area: Rect::new(0.0, 0.0, 4.0, 1.0),
                transform: Matrix::IDENTITY,
                kind,
                transfer: None,
            }))
        };
        let content = [
            fill(0.0, 1.0, Paint::gray(1.0)),
            fill(1.0, 2.0, Paint::gray(0.5)),
            fill(2.0, 3.0, Paint::gray(1.0).with_alpha(0.5)),
        ];
        let draw_masked = |kind| {
            let mut events = vec![mask(kind)];
            events.extend(content.clone());
            events.extend([
                Event::EndMask,
                fill(0.0, 4.0, Paint::gray(0.0)),
                Event::PopClip,
            ]);
            draw(&events)
        };
        assert_eq!(draw_masked(MaskKind::Luminosity(None)), [0, 127, 127, 255]);
        assert_eq!(draw_masked(MaskKind::Alpha), [0, 0, 127, 255]);
        let white = Backdrop {
            space: ColorSpace::device_gray(),
            components: Arc::new([1.0]),
        };
        assert_eq!(
            draw_masked(MaskKind::Luminosity(Some(white))),
            [0, 127, 0, 0]
        );
    }

    #[test]
    fn overprinted_inks_stay() {
        let cmyk = |components: [f32; 4], overprint| {
            let mut paint = Paint::new(ColorSpace::device_cmyk(), components);
            paint.params.overprint = overprint;
            fill(0.0, 4.0, paint)
        };
        let events = [
            cmyk([1.0, 0.0, 0.0, 0.0], Overprint::Off),
            cmyk([0.0, 1.0, 0.0, 0.0], Overprint::OnPreserveZero),
        ];
        let first = |overprint| {
            let options = RenderOptions {
                overprint,
                ..RenderOptions::default()
            };
            let pixmap = draw_with(options, ColorSpace::device_cmyk(), &events);
            pixmap.row_8(0).map(|row| row[..4].to_vec())
        };
        assert_eq!(first(OverprintMode::Follow), Some(vec![255, 255, 0, 0]));
        assert_eq!(first(OverprintMode::Ignore), Some(vec![0, 255, 0, 0]));
    }

    #[test]
    fn small_patterns_repeat() {
        let tile = |x_step| {
            Event::BeginTile(Arc::new(Tile {
                area: Rect::new(0.0, 0.0, 4.0, 1.0),
                cell: Rect::new(0.0, 0.0, 2.0, 1.0),
                x_step,
                y_step: 1.0,
                transform: Matrix::IDENTITY,
                id: 7,
            }))
        };
        let black = || fill(0.0, 1.0, Paint::gray(0.0));
        assert_eq!(
            draw(&[tile(2.0), black(), Event::EndTile]),
            [0, 255, 0, 255]
        );
        // The content is cut at the cell, and cells may overlap.
        let wide = fill(0.0, 9.0, Paint::gray(0.0));
        assert_eq!(draw(&[tile(3.0), wide, Event::EndTile]), [0, 0, 255, 0]);
        assert_eq!(draw(&[tile(1.0), black(), Event::EndTile]), [0; 4]);
    }

    struct Stored(Result<Vec<u8>, &'static str>);

    impl ImageSource for Stored {
        fn decode(
            &self,
            _: ImageRequest,
            _: &CancelToken,
        ) -> Result<Arc<Raster>, ImageSourceError> {
            let samples = self.0.clone().map_err(ImageSourceError::Invalid)?;
            Ok(Arc::new(Raster {
                width: 4,
                height: 1,
                components: 1,
                has_alpha: false,
                samples: RasterSamples::Eight(samples),
            }))
        }
    }

    /// The unit square on the whole row.
    const ROW: Matrix = Matrix::new(4.0, 0.0, 0.0, -1.0, 0.0, 1.0);

    #[test]
    fn stencils_paint_and_clip() {
        let source = Arc::new(Stored(Ok(vec![255, 0, 128, 255])));
        let image = Image::new((4, 1), 8, ImageKind::Stencil, source);
        let painted = draw(&[Event::FillStencil {
            image: image.clone(),
            transform: ROW,
            paint: Paint::gray(0.0),
        }]);
        assert_eq!(painted, [0, 255, 127, 0]);
        let clipped = draw(&[
            Event::ClipStencil {
                image,
                transform: ROW,
            },
            fill(0.0, 3.0, Paint::gray(0.0)),
        ]);
        assert_eq!(clipped, [0, 255, 127, 255]);
    }

    #[test]
    fn broken_images_are_left_out_with_a_warning() {
        let kind = ImageKind::Color(ColorSpace::device_gray());
        let image = Image::new((4, 1), 8, kind, Arc::new(Stored(Err("no data"))));
        let options = RenderOptions::default();
        let diagnostics = options.diagnostics.clone();
        let event = Event::FillImage {
            image,
            transform: ROW,
            alpha: 1.0,
            params: ColorParams::default(),
        };
        let events = [event.clone(), event];
        let pixmap = draw_with(options, ColorSpace::device_gray(), &events);
        assert_eq!(pixmap.row_8(0), Some(&[255; 4][..]));
        // The same message is sent once.
        assert_eq!(diagnostics.take().len(), 1);
    }

    /// A font whose glyph draws a box, and then itself one em further.
    struct Endless {
        me: Weak<Self>,
        is_colored: bool,
    }

    impl GlyphProgram for Endless {
        fn name(&self) -> &str {
            "Endless"
        }

        fn glyph_bounds(&self, _: GlyphId) -> Rect {
            Rect::new(0.0, 0.0, 2.0, 1.0)
        }

        fn glyph(&self, _: GlyphId) -> Option<GlyphDrawing> {
            let mut list = DisplayList::builder(Rect::new(0.0, 0.0, 2.0, 1.0));
            list.push(fill(0.0, 1.0, Paint::gray(0.5)));
            list.push(text(self.me.upgrade()?, 1.0));
            let list = Arc::new(list.finish());
            Some(if self.is_colored {
                GlyphDrawing::Colored(list)
            } else {
                GlyphDrawing::Shape(list)
            })
        }
    }

    fn text(font: Arc<Endless>, x: f32) -> Event {
        let font = TextFont::Program(font);
        let mut span = TextSpan::new(font, Matrix::IDENTITY, WritingMode::Horizontal);
        span.push(Some(GlyphId(1)), Point::new(x, 0.0), 1.0, 0, "a");
        Event::FillText {
            text: Arc::new(Text { spans: vec![span] }),
            transform: Matrix::IDENTITY,
            paint: Paint::gray(0.0),
        }
    }

    #[test]
    fn glyph_programs_that_draw_themselves_stop() {
        for (is_colored, level) in [(false, 0), (true, 128)] {
            let font = Arc::new_cyclic(|me| Endless {
                me: Weak::clone(me),
                is_colored,
            });
            let options = RenderOptions::default();
            let diagnostics = options.diagnostics.clone();
            let pixmap = draw_with(options, ColorSpace::device_gray(), &[text(font, 1.0)]);
            assert_eq!(pixmap.row_8(0), Some(&[255, level, 255, 255][..]));
            assert_eq!(diagnostics.take().len(), 1);
        }
    }

    struct RawRgbImage {
        width: u32,
        height: u32,
        has_alpha: bool,
        samples: Vec<u8>,
    }

    impl ImageSource for RawRgbImage {
        fn decode(
            &self,
            _: ImageRequest,
            _: &CancelToken,
        ) -> Result<Arc<Raster>, ImageSourceError> {
            Ok(Arc::new(Raster {
                width: self.width,
                height: self.height,
                components: 3,
                has_alpha: self.has_alpha,
                samples: RasterSamples::Eight(self.samples.clone()),
            }))
        }
    }

    #[test]
    fn direct_opaque_rgb8_image_blit_matches_general_compositing_bit_for_bit() {
        use crate::coverage::CoverageBuilder;
        use crate::options::ImageFilter;

        let (src_w, src_h) = (6_u32, 4_u32);
        let mut rgb = Vec::with_capacity((src_w * src_h * 3) as usize);
        for y in 0..src_h {
            for x in 0..src_w {
                rgb.push(((x * 41 + y * 19 + 13) % 256) as u8);
                rgb.push(((x * 23 + y * 57 + 71) % 256) as u8);
                rgb.push(((x * 11 + y * 37 + 193) % 256) as u8);
            }
        }
        let image = Image::new(
            (src_w, src_h),
            8,
            ImageKind::Color(ColorSpace::device_rgb()),
            Arc::new(RawRgbImage {
                width: src_w,
                height: src_h,
                has_alpha: false,
                samples: rgb,
            }),
        );

        let area = IntRect::new(-2, -1, 18, 13);
        let mut full_builder = CoverageBuilder::new(area.y0);
        let full_row = vec![255_u8; area.width() as usize];
        for _ in area.y0..area.y1 {
            full_builder.dense(area.x0, &full_row);
            full_builder.end_row();
        }
        let full_shape = full_builder.finish();

        let transforms = [
            // 1:1 exact copy
            Matrix::new(6.0, 0.0, 0.0, -4.0, 2.0, 6.0),
            // Axis-aligned upscale partially clipped on left/top/right/bottom
            Matrix::new(15.0, 0.0, 0.0, -10.0, -4.0, 10.0),
            // Axis-aligned downscale
            Matrix::new(3.0, 0.0, 0.0, -2.0, 4.0, 7.0),
            // Horizontally and vertically flipped upscale
            Matrix::new(-12.0, 0.0, 0.0, 8.0, 14.0, 1.0),
            // 90-degree rotated rectilinear placement
            Matrix::new(0.0, 12.0, 8.0, 0.0, 3.0, 0.0),
        ];

        for filter in [
            ImageFilter::Nearest,
            ImageFilter::Linear,
            ImageFilter::Cubic,
        ] {
            for transform in transforms {
                let render_one = |force_general: bool| -> Pixmap {
                    let options = RenderOptions {
                        image_filter: filter,
                        ..RenderOptions::default()
                    };
                    let mut pixmap =
                        Pixmap::new(area, PixelFormat::new(ColorSpace::device_rgb()), 1 << 16)
                            .expect("small rgb8 pixmap");
                    pixmap.clear(Background::Paper);
                    let mut device = RasterDevice::new(pixmap, options).expect("same format");
                    if force_general {
                        device.clip.intersect_shape(full_shape.clone());
                    }
                    device
                        .event(&Event::FillImage {
                            image: image.clone(),
                            transform,
                            alpha: 1.0,
                            params: ColorParams::default(),
                        })
                        .expect("draw image");
                    device.finish().expect("finish");
                    device.into_pixmap()
                };

                let direct = render_one(false);
                let general = render_one(true);
                assert_eq!(
                    direct.samples(),
                    general.samples(),
                    "direct RGB8 blit differed from general path for filter={filter:?}, \
                     transform={transform:?}"
                );
            }
        }

        // Source images with decoded alpha must not bypass compositing.
        let translucent = Image::new(
            (2, 1),
            8,
            ImageKind::Color(ColorSpace::device_rgb()),
            Arc::new(RawRgbImage {
                width: 2,
                height: 1,
                has_alpha: true,
                samples: vec![0, 0, 0, 128, 255, 0, 0, 0],
            }),
        );
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 2, 1),
            PixelFormat::new(ColorSpace::device_rgb()),
            1024,
        )
        .expect("small pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        device
            .event(&Event::FillImage {
                image: translucent,
                transform: Matrix::new(2.0, 0.0, 0.0, -1.0, 0.0, 1.0),
                alpha: 1.0,
                params: ColorParams::default(),
            })
            .expect("draw translucent image");
        device.finish().expect("finish");
        let out = device.into_pixmap();
        assert_eq!(
            out.row_8(0),
            Some(&[127, 127, 127, 255, 255, 255][..]),
            "decoded alpha image must composite over paper"
        );
    }

    #[test]
    fn stacked_transparency_layers_use_dirty_rects_and_skip_empty_groups() {
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 256, 256),
            PixelFormat::new(ColorSpace::device_rgb()),
            16 << 20,
        )
        .expect("256x256 pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        let group = Arc::new(Group {
            area: Rect::new(0.0, 0.0, 256.0, 256.0),
            transform: Matrix::IDENTITY,
            space: None,
            isolated: true,
            knockout: false,
            blend_mode: BlendMode::Normal,
            alpha: 0.5,
        });
        let mut small = Path::new();
        small.rect(Rect::new(10.0, 10.0, 12.0, 12.0));
        let small = Arc::new(small);
        let fill = Event::FillPath {
            path: small,
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::rgb(0.0, 0.0, 0.0),
        };
        // 2,000 sequential full-page isolated transparency groups: 1,999 empty + 1 painting a
        // 2x2 rect. With dirty-rect compositing + pixmap recycling, this completes in milliseconds.
        for i in 0..2_000 {
            device
                .event(&Event::BeginGroup(Arc::clone(&group)))
                .expect("begin group");
            if i == 1_000 {
                device.event(&fill).expect("fill small rect");
            }
            device.event(&Event::EndGroup).expect("end group");
        }
        device.finish().expect("finish");
        let out = device.into_pixmap();
        // Pixel inside the painted 2x2 rect blended black at alpha 0.5 over white paper (~127).
        let row10 = out.row_8(10).expect("row 10");
        assert!(
            row10[10 * 3].abs_diff(127) <= 1,
            "inside {:?}",
            &row10[30..33]
        );
        // Pixel outside remains untouched white paper (255).
        assert_eq!(&row10[0..3], &[255, 255, 255]);
    }

    #[test]
    fn pure_black_cmyk_option_preserves_embedded_icc_precedence() {
        use rupdf_color::{IccVersion, ProfileModel, ProfileSpec, write_profile};

        let render_cmyk = |space: ColorSpace, pure_black_cmyk: bool| -> [u8; 3] {
            let mut pixmap = Pixmap::new(
                IntRect::new(0, 0, 2, 2),
                PixelFormat::new(ColorSpace::device_rgb()),
                1024,
            )
            .expect("2x2 pixmap");
            pixmap.clear(Background::Paper);
            let opts = RenderOptions {
                pure_black_cmyk,
                ..RenderOptions::default()
            };
            let mut device = RasterDevice::new(pixmap, opts).expect("same format");
            let mut path = Path::new();
            path.rect(Rect::new(0.0, 0.0, 2.0, 2.0));
            device
                .event(&Event::FillPath {
                    path: Arc::new(path),
                    rule: FillRule::NonZero,
                    transform: Matrix::IDENTITY,
                    paint: Paint::new(space, [0.0, 0.0, 0.0, 1.0]),
                })
                .expect("fill");
            device.finish().expect("finish");
            let out = device.into_pixmap();
            let row = out.row_8(0).expect("row 0");
            [row[0], row[1], row[2]]
        };

        // Default DeviceCMYK 100% K -> coated-paper dark charcoal (~32, 32, 32).
        let coated = render_cmyk(ColorSpace::device_cmyk(), false);
        assert!(coated[0] >= 25 && coated[0] <= 40, "coated {coated:?}");

        // Opt-in pure_black_cmyk -> pure (0, 0, 0).
        let pure = render_cmyk(ColorSpace::device_cmyk(), true);
        assert_eq!(pure, [0, 0, 0]);

        // Embedded CMYK ICC profile ALWAYS wins over pure_black_cmyk toggle.
        let icc_bytes = write_profile(&ProfileSpec {
            version: IccVersion::V2,
            description: "Test Coated CMYK",
            model: ProfileModel::Cmyk,
        });
        let icc_cmyk = ColorSpace::from_icc(&icc_bytes, 4).expect("valid CMYK ICC");
        let icc_default = render_cmyk(icc_cmyk.clone(), false);
        let icc_with_toggle = render_cmyk(icc_cmyk, true);
        assert_eq!(
            icc_with_toggle, icc_default,
            "pure_black_cmyk must not alter embedded CMYK ICC rendering"
        );
        assert!(
            icc_with_toggle[0] >= 25 && icc_with_toggle[0] <= 40,
            "embedded ICC must take precedence over pure_black_cmyk: {icc_with_toggle:?}"
        );
    }

    #[test]
    fn empty_stacked_transparency_groups_allocate_zero_bytes() {
        // Set `max_bitmap = 0` so ANY eager group pixmap allocation would immediately fail with
        // `LimitExceeded`. Completely empty sequential and nested transparency groups (isolated,
        // non-isolated, and knockout) must allocate zero bytes and finish in O(1).
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 512, 512),
            PixelFormat::new(ColorSpace::device_rgb()),
            16 << 20,
        )
        .expect("512x512 pixmap");
        pixmap.clear(Background::Paper);
        let mut limits = rupdf_core::Limits::default();
        limits.max_bitmap = 0;
        let opts = RenderOptions {
            limits,
            ..RenderOptions::default()
        };
        let mut device = RasterDevice::new(pixmap, opts).expect("same format");
        let groups = [
            Arc::new(Group {
                area: Rect::new(0.0, 0.0, 512.0, 512.0),
                transform: Matrix::IDENTITY,
                space: None,
                isolated: false,
                knockout: false,
                blend_mode: BlendMode::Normal,
                alpha: 0.5,
            }),
            Arc::new(Group {
                area: Rect::new(0.0, 0.0, 512.0, 512.0),
                transform: Matrix::IDENTITY,
                space: None,
                isolated: true,
                knockout: false,
                blend_mode: BlendMode::Multiply,
                alpha: 0.75,
            }),
            Arc::new(Group {
                area: Rect::new(0.0, 0.0, 512.0, 512.0),
                transform: Matrix::IDENTITY,
                space: None,
                isolated: true,
                knockout: true,
                blend_mode: BlendMode::Normal,
                alpha: 0.5,
            }),
        ];
        // 3,000 sequential empty transparency groups across all 3 group kinds.
        for i in 0..3_000 {
            device
                .event(&Event::BeginGroup(Arc::clone(&groups[i % groups.len()])))
                .expect("lazy empty group must not allocate");
            device.event(&Event::EndGroup).expect("end empty group");
        }
        // 32 deeply nested empty transparency groups.
        for i in 0..32 {
            device
                .event(&Event::BeginGroup(Arc::clone(&groups[i % groups.len()])))
                .expect("lazy nested empty group must not allocate");
        }
        for _ in 0..32 {
            device
                .event(&Event::EndGroup)
                .expect("end nested empty group");
        }
        device.finish().expect("finish");
        let out = device.into_pixmap();
        assert_eq!(&out.row_8(0).expect("row 0")[0..3], &[255, 255, 255]);
    }

    #[test]
    fn nested_pending_groups_materialize_in_order_on_first_draw() {
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 8, 8),
            PixelFormat::new(ColorSpace::device_rgb()),
            1 << 20,
        )
        .expect("8x8 pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        let outer = Arc::new(Group {
            area: Rect::new(0.0, 0.0, 8.0, 8.0),
            transform: Matrix::IDENTITY,
            space: None,
            isolated: false,
            knockout: false,
            blend_mode: BlendMode::Normal,
            alpha: 0.5,
        });
        let inner = Arc::new(Group {
            area: Rect::new(0.0, 0.0, 8.0, 8.0),
            transform: Matrix::IDENTITY,
            space: Some(ColorSpace::device_gray()),
            isolated: true,
            knockout: false,
            blend_mode: BlendMode::Normal,
            alpha: 0.5,
        });
        let mut rect = Path::new();
        rect.rect(Rect::new(0.0, 0.0, 4.0, 4.0));
        device.event(&Event::BeginGroup(outer)).expect("outer");
        device.event(&Event::BeginGroup(inner)).expect("inner");
        device
            .event(&Event::FillPath {
                path: Arc::new(rect),
                rule: FillRule::NonZero,
                transform: Matrix::IDENTITY,
                paint: Paint::gray(0.0),
            })
            .expect("fill inside nested pending groups");
        device.event(&Event::EndGroup).expect("end inner");
        device.event(&Event::EndGroup).expect("end outer");
        device.finish().expect("finish");
        let out = device.into_pixmap();
        // Black painted with alpha 0.5 into inner, then 0.5 into outer over white -> ~255 * 0.75 = 191.
        let px = &out.row_8(1).expect("row 1")[3..6];
        assert!(
            px[0].abs_diff(191) <= 2 && px[0] == px[1] && px[1] == px[2],
            "expected ~191 gray from 0.5 * 0.5 black over white, got {px:?}"
        );
        assert_eq!(&out.row_8(6).expect("row 6")[18..21], &[255, 255, 255]);
    }

    #[test]
    fn direct_opaque_rgba8_image_blit_matches_general_compositing_bit_for_bit() {
        use crate::coverage::CoverageBuilder;

        let (src_w, src_h) = (6_u32, 4_u32);
        let mut rgb = Vec::with_capacity((src_w * src_h * 3) as usize);
        for y in 0..src_h {
            for x in 0..src_w {
                rgb.push(((x * 37 + y * 13 + 7) % 256) as u8);
                rgb.push(((x * 19 + y * 47 + 83) % 256) as u8);
                rgb.push(((x * 29 + y * 11 + 173) % 256) as u8);
            }
        }
        let image = Image::new(
            (src_w, src_h),
            8,
            ImageKind::Color(ColorSpace::device_rgb()),
            Arc::new(RawRgbImage {
                width: src_w,
                height: src_h,
                has_alpha: false,
                samples: rgb,
            }),
        );
        let area = IntRect::new(0, 0, 12, 8);
        let mut full_builder = CoverageBuilder::new(area.y0);
        let full_row = vec![255_u8; area.width() as usize];
        for _ in area.y0..area.y1 {
            full_builder.dense(area.x0, &full_row);
            full_builder.end_row();
        }
        let full_shape = full_builder.finish();
        let transform = Matrix::new(6.0, 0.0, 0.0, -4.0, 2.0, 6.0);

        let render = |force_general: bool| -> Pixmap {
            let format =
                PixelFormat::new(ColorSpace::device_rgb()).with_alpha(AlphaChannel::Premultiplied);
            let mut pixmap = Pixmap::new(area, format, 1 << 16).expect("rgba8 pixmap");
            pixmap.clear(Background::Paper);
            let mut device =
                RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
            if force_general {
                device.clip.intersect_shape(full_shape.clone());
            }
            device
                .event(&Event::FillImage {
                    image: image.clone(),
                    transform,
                    alpha: 1.0,
                    params: ColorParams::default(),
                })
                .expect("draw rgba8 image");
            device.finish().expect("finish");
            device.into_pixmap()
        };

        assert_eq!(render(false).samples(), render(true).samples());
    }

    #[test]
    fn direct_stencil_rgb8_fast_path_matches_general_coverage_path_bit_for_bit() {
        use crate::coverage::CoverageBuilder;

        let mask = Arc::new(Stored(Ok(vec![255, 0, 128, 64])));
        let image = Image::new((4, 1), 8, ImageKind::Stencil, mask);
        let area = IntRect::new(0, 0, 10, 4);
        let mut full_builder = CoverageBuilder::new(area.y0);
        let full_row = vec![255_u8; area.width() as usize];
        for _ in area.y0..area.y1 {
            full_builder.dense(area.x0, &full_row);
            full_builder.end_row();
        }
        let full_shape = full_builder.finish();

        for (paint, transform) in [
            (
                Paint::rgb(0.0, 0.0, 0.0),
                Matrix::new(4.0, 0.0, 0.0, -1.0, 1.0, 2.0),
            ),
            (
                Paint::rgb(0.2, 0.5, 0.8),
                Matrix::new(8.0, 0.0, 0.0, -2.0, 1.0, 3.0),
            ),
        ] {
            let render = |force_general: bool| -> Pixmap {
                let mut pixmap =
                    Pixmap::new(area, PixelFormat::new(ColorSpace::device_rgb()), 1 << 16)
                        .expect("rgb8 pixmap");
                pixmap.clear(Background::Paper);
                let mut device =
                    RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
                if force_general {
                    device.clip.intersect_shape(full_shape.clone());
                }
                device
                    .event(&Event::FillStencil {
                        image: image.clone(),
                        transform,
                        paint: paint.clone(),
                    })
                    .expect("fill stencil");
                device.finish().expect("finish");
                device.into_pixmap()
            };
            assert_eq!(
                render(false).samples(),
                render(true).samples(),
                "direct stencil fast path diverged for transform={transform:?}"
            );
        }
    }

    #[test]
    fn stroke_axis_aligned_line_fast_matches_general_stroker_bit_for_bit() {
        let area = IntRect::new(0, 0, 24, 24);
        let cases = [
            // Horizontal fractional rule, Butt cap
            (
                Point::new(2.25, 6.3),
                Point::new(19.75, 6.3),
                StrokeStyle {
                    width: 1.5,
                    start_cap: LineCap::Butt,
                    end_cap: LineCap::Butt,
                    ..StrokeStyle::default()
                },
                Matrix::IDENTITY,
                Paint::rgb(0.1, 0.2, 0.3),
            ),
            // Vertical rule, Square cap, reversed direction, translucent paint
            (
                Point::new(11.4, 20.2),
                Point::new(11.4, 3.7),
                StrokeStyle {
                    width: 2.25,
                    start_cap: LineCap::Square,
                    end_cap: LineCap::Square,
                    ..StrokeStyle::default()
                },
                Matrix::IDENTITY,
                Paint::rgb(0.8, 0.1, 0.1).with_alpha(0.5),
            ),
            // Hairline (width 0.0) with stroke adjustment enabled
            (
                Point::new(1.5, 14.2),
                Point::new(22.5, 14.2),
                StrokeStyle {
                    width: 0.0,
                    adjust: true,
                    ..StrokeStyle::default()
                },
                Matrix::IDENTITY,
                Paint::rgb(0.0, 0.0, 0.0),
            ),
            // 90-degree rotated non-uniform axis-aligned transform with Square caps
            (
                Point::new(4.0, 1.0),
                Point::new(4.0, 7.0),
                StrokeStyle {
                    width: 1.0,
                    start_cap: LineCap::Square,
                    end_cap: LineCap::Butt,
                    ..StrokeStyle::default()
                },
                Matrix::new(0.0, 2.0, 3.0, 0.0, 1.0, 2.0),
                Paint::rgb(0.0, 0.4, 0.0),
            ),
        ];

        for (p0, p1, style, transform, paint) in cases {
            let mut path = Path::new();
            path.move_to(p0).line_to(p1);
            let path = Arc::new(path);
            let style = Arc::new(style);

            let mut fast_pixmap =
                Pixmap::new(area, PixelFormat::new(ColorSpace::device_rgb()), 1 << 16)
                    .expect("pixmap");
            fast_pixmap.clear(Background::Paper);
            let mut fast_dev =
                RasterDevice::new(fast_pixmap, RenderOptions::default()).expect("same format");
            fast_dev
                .event(&Event::StrokePath {
                    path: Arc::clone(&path),
                    style: Arc::clone(&style),
                    transform,
                    paint: paint.clone(),
                })
                .expect("fast stroke");
            fast_dev.finish().expect("finish");

            let mut ref_pixmap =
                Pixmap::new(area, PixelFormat::new(ColorSpace::device_rgb()), 1 << 16)
                    .expect("pixmap");
            ref_pixmap.clear(Background::Paper);
            let mut ref_dev =
                RasterDevice::new(ref_pixmap, RenderOptions::default()).expect("same format");
            let solid = ref_dev.solid(&paint).expect("visible paint");
            let shape = ref_dev
                .stroke_shape(&path, &style, transform)
                .expect("general stroke");
            ref_dev.paint_solid(&solid, Some(Placed::new(&shape)), shape.area());
            ref_dev.finish().expect("finish");

            assert_eq!(
                fast_dev.into_pixmap().samples(),
                ref_dev.into_pixmap().samples(),
                "axis-aligned stroke fast path diverged for ({p0:?} -> {p1:?}, {style:?})"
            );
        }
    }

    #[test]
    fn scatter_plot_100k_points_renders_cleanly_within_budget() {
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 200, 200),
            PixelFormat::new(ColorSpace::device_rgb()),
            1 << 20,
        )
        .expect("200x200 pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        let mut dot = Path::new();
        dot.rect(Rect::new(0.0, 0.0, 1.5, 1.5));
        let dot = Arc::new(dot);
        let paint = Paint::rgb(0.1, 0.3, 0.7);
        for i in 0..100_000_u32 {
            let x = ((i * 73) % 198) as f32;
            let y = ((i * 137) % 198) as f32;
            device
                .event(&Event::FillPath {
                    path: Arc::clone(&dot),
                    rule: FillRule::NonZero,
                    transform: Matrix::translate(x, y),
                    paint: paint.clone(),
                })
                .expect("100k-point scatter plot must fit comfortably within page budget");
        }
        device.finish().expect("finish");
        assert!(device.raster_work < MAX_PAGE_RASTER_WORK / 10);
        assert!(device.path_work < MAX_PAGE_PATH_WORK / 10);
    }

    #[test]
    fn hostile_crossing_line_floods_deduplicate_or_abort_cleanly() {
        // 1. Consecutive identical opaque crossing lines deduplicate in O(1) after saturation.
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 64, 64),
            PixelFormat::new(ColorSpace::device_rgb()),
            1 << 20,
        )
        .expect("64x64 pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        let mut diag = Path::new();
        diag.move_to(Point::new(0.0, 0.0))
            .line_to(Point::new(64.0, 64.0));
        let diag = Arc::new(diag);
        let style = Arc::new(StrokeStyle::default());
        let paint = Paint::rgb(0.0, 0.0, 0.0);
        for _ in 0..200_000 {
            device
                .event(&Event::StrokePath {
                    path: Arc::clone(&diag),
                    style: Arc::clone(&style),
                    transform: Matrix::IDENTITY,
                    paint: paint.clone(),
                })
                .expect("identical opaque repeats must deduplicate cleanly");
        }
        device.finish().expect("finish");

        // 2. Distinct crossing-line flood starting from a fresh device aborts cleanly via the
        //    pre-rasterizer path-work budget well before millions of strokes run.
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 1024, 1024),
            PixelFormat::new(ColorSpace::device_rgb()),
            8 << 20,
        )
        .expect("1024x1024 pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        let mut aborted_at = None;
        for i in 0..20_000 {
            let mut path = Path::new();
            let offset = ((i % 200) as f32) * 0.5;
            path.move_to(Point::new(0.0, offset))
                .line_to(Point::new(1024.0, 1024.0 - offset));
            match device.event(&Event::StrokePath {
                path: Arc::new(path),
                style: Arc::clone(&style),
                transform: Matrix::IDENTITY,
                paint: paint.clone(),
            }) {
                Ok(()) => {}
                Err(DeviceError::LimitExceeded(_)) => {
                    aborted_at = Some(i);
                    break;
                }
                Err(other) => panic!("unexpected error: {other:?}"),
            }
        }
        assert!(
            aborted_at.is_some_and(|n| n < 10_000),
            "distinct crossing-line flood must abort early cleanly, got {aborted_at:?}"
        );

        // 3. Single giant path containing 50,000 full-page crossing lines aborts upfront in
        //    milliseconds before stroking or rasterizing any cells.
        let mut pixmap = Pixmap::new(
            IntRect::new(0, 0, 1024, 1024),
            PixelFormat::new(ColorSpace::device_rgb()),
            8 << 20,
        )
        .expect("1024x1024 pixmap");
        pixmap.clear(Background::Paper);
        let mut device = RasterDevice::new(pixmap, RenderOptions::default()).expect("same format");
        let mut giant = Path::new();
        for i in 0..50_000 {
            let offset = ((i % 200) as f32) * 0.5;
            giant
                .move_to(Point::new(0.0, offset))
                .line_to(Point::new(1024.0, 1024.0 - offset));
        }
        let err = device
            .event(&Event::StrokePath {
                path: Arc::new(giant),
                style,
                transform: Matrix::IDENTITY,
                paint,
            })
            .expect_err("giant crossing-line path must abort upfront before stroking");
        assert!(matches!(err, DeviceError::LimitExceeded(_)));
        assert_eq!(
            device.raster_work, 0,
            "giant path bomb must abort during pre-scan before touching the rasterizer"
        );
    }
}
