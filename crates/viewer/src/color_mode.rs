//! Display color pipeline: photo-preserving dark mode, warm `NightLight` temperature filter,
//! `MarginAutoCrop`, invert, tint, gamma, ICC, and separations.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;

use rupdf::Document;
use rupdf_color::{ColorSpace, SeparationBehavior, Separations};
use rupdf_core::{CancelToken, ColorRgba8, IntRect, Matrix, Rect};
use rupdf_display::{DisplayList, Event, ImageKind};
use rupdf_render::{
    AlphaChannel, AntiAliasing, Background, Depth, OverprintMode, Pixmap, RenderOptions, Renderer,
    Samples, Splitting,
};

use crate::cli::{ColorFilterMode, DEFAULT_BLACK_TINT, DEFAULT_WHITE_TINT};

/// Minimum supported `NightLight` color temperature in Kelvin (`2700K` warm candle amber).
pub const MIN_NIGHT_LIGHT_KELVIN: u16 = 2700;

/// Maximum supported `NightLight` color temperature in Kelvin (`6500K` neutral daylight D65).
pub const MAX_NIGHT_LIGHT_KELVIN: u16 = 6500;

/// Default warm `NightLight` color temperature in Kelvin (`3400K`).
pub const DEFAULT_NIGHT_LIGHT_KELVIN: u16 = 3400;

/// Default per-channel ink threshold below white (`255`) for [`MarginAutoCrop`].
pub const DEFAULT_MARGIN_CROP_THRESHOLD: u8 = 245;

/// Warm amber color-temperature filter (`E-75`) scaling RGB channels along a blackbody ramp
/// between [`MIN_NIGHT_LIGHT_KELVIN`] (`2700K`) and [`MAX_NIGHT_LIGHT_KELVIN`] (`6500K`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NightLight {
    /// Whether the warm color-temperature filter is enabled.
    pub enabled: bool,
    /// Color temperature in Kelvin (`2700..=6500`).
    pub kelvin: u16,
}

impl Default for NightLight {
    fn default() -> Self {
        Self::off()
    }
}

impl NightLight {
    /// Returns a disabled `NightLight` filter initialized to [`DEFAULT_NIGHT_LIGHT_KELVIN`].
    #[must_use]
    pub const fn off() -> Self {
        Self {
            enabled: false,
            kelvin: DEFAULT_NIGHT_LIGHT_KELVIN,
        }
    }

    /// Returns an enabled `NightLight` filter clamped to `2700..=6500` Kelvin.
    #[must_use]
    pub const fn warm(kelvin: u16) -> Self {
        let clamped = if kelvin < MIN_NIGHT_LIGHT_KELVIN {
            MIN_NIGHT_LIGHT_KELVIN
        } else if kelvin > MAX_NIGHT_LIGHT_KELVIN {
            MAX_NIGHT_LIGHT_KELVIN
        } else {
            kelvin
        };
        Self {
            enabled: true,
            kelvin: clamped,
        }
    }

    /// Computes normalized `[r, g, b]` channel multipliers in `0.0..=1.0` for [`Self::kelvin`].
    ///
    /// At `6500K` returns `[1.0, 1.0, 1.0]`. Lower temperatures smoothly attenuate blue and
    /// slightly warm green to produce a comfortable amber reading tint.
    #[must_use]
    pub fn rgb_multipliers(self) -> [f32; 3] {
        if !self.enabled {
            return [1.0, 1.0, 1.0];
        }
        let k = self
            .kelvin
            .clamp(MIN_NIGHT_LIGHT_KELVIN, MAX_NIGHT_LIGHT_KELVIN);
        let temp = f32::from(k) / 100.0;
        let g = (99.470_8 * temp.ln() - 161.119_57).clamp(0.0, 255.0) / 255.0;
        let b = if temp <= 19.0 {
            0.0
        } else {
            (138.517_73 * (temp - 10.0).ln() - 305.044_8).clamp(0.0, 255.0) / 255.0
        };
        // Normalize against D65 (`6500K`) so `6500K` is strictly neutral `[1.0, 1.0, 1.0]`.
        let g65 = (99.470_8 * 65.0_f32.ln() - 161.119_57).clamp(0.0, 255.0) / 255.0;
        let b65 = (138.517_73 * 55.0_f32.ln() - 305.044_8).clamp(0.0, 255.0) / 255.0;
        [
            1.0,
            (g / g65.max(1e-4)).clamp(0.45, 1.0),
            (b / b65.max(1e-4)).clamp(0.20, 1.0),
        ]
    }
}

/// Automatic empty-margin cropping settings (`E-75`) for view mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MarginAutoCrop {
    /// Whether automatic margin cropping is enabled.
    pub enabled: bool,
    /// Per-channel ink threshold (`0..=255`); pixels with any RGB/gray channel below `threshold`
    /// count as page content.
    pub threshold: u8,
    /// Safety margin in pixels preserved around the detected content bounding box.
    pub padding_px: i32,
}

impl Default for MarginAutoCrop {
    fn default() -> Self {
        Self::off()
    }
}

impl MarginAutoCrop {
    /// Returns a disabled [`MarginAutoCrop`] configuration with standard defaults.
    #[must_use]
    pub const fn off() -> Self {
        Self {
            enabled: false,
            threshold: DEFAULT_MARGIN_CROP_THRESHOLD,
            padding_px: 8,
        }
    }

    /// Returns an enabled [`MarginAutoCrop`] configuration with explicit `threshold` and
    /// `padding_px`.
    #[must_use]
    pub const fn enabled_with(threshold: u8, padding_px: i32) -> Self {
        Self {
            enabled: true,
            threshold,
            padding_px: if padding_px < 0 { 0 } else { padding_px },
        }
    }

    /// Computes the cropped pixel rectangle for `pixmap`, preserving [`Self::padding_px`] clamped
    /// inside `pixmap.area()`.
    #[must_use]
    pub fn crop_box(&self, pixmap: &Pixmap) -> IntRect {
        let full = pixmap.area();
        if !self.enabled {
            return full;
        }
        let tight = detect_content_crop_box(pixmap, self.threshold);
        let pad = self.padding_px.max(0);
        IntRect::new(
            (tight.x0 - pad).max(full.x0),
            (tight.y0 - pad).max(full.y0),
            (tight.x1 + pad).min(full.x1),
            (tight.y1 + pad).min(full.y1),
        )
    }
}

/// Applies a warm [`NightLight`] color-temperature ramp directly to an RGBA8 buffer.
pub fn apply_night_light_rgba8(rgba: &mut [u8], night_light: NightLight) {
    if !night_light.enabled {
        return;
    }
    let [mr, mg, mb] = night_light.rgb_multipliers();
    if (mr - 1.0).abs() < 1e-4 && (mg - 1.0).abs() < 1e-4 && (mb - 1.0).abs() < 1e-4 {
        return;
    }
    let lut_r: [u8; 256] =
        std::array::from_fn(|i| (f32::from(i as u8) * mr + 0.5).clamp(0.0, 255.0) as u8);
    let lut_g: [u8; 256] =
        std::array::from_fn(|i| (f32::from(i as u8) * mg + 0.5).clamp(0.0, 255.0) as u8);
    let lut_b: [u8; 256] =
        std::array::from_fn(|i| (f32::from(i as u8) * mb + 0.5).clamp(0.0, 255.0) as u8);
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = lut_r[usize::from(px[0])];
        px[1] = lut_g[usize::from(px[1])];
        px[2] = lut_b[usize::from(px[2])];
    }
}

/// Detects the tightest pixel rectangle containing non-margin content in `pixmap` (`E-75`).
///
/// Any pixel with an RGB or grayscale channel strictly below `threshold` (with `255` representing
/// bright white paper) is treated as content. If `pixmap` is blank or uses an unsupported sample
/// depth, returns `pixmap.area()` unchanged.
#[must_use]
pub fn detect_content_crop_box(pixmap: &Pixmap, threshold: u8) -> IntRect {
    let area = pixmap.area();
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    let channels = pixmap.channels();
    let color_channels = if pixmap.has_alpha() {
        channels.saturating_sub(1)
    } else {
        channels
    };
    if width == 0 || height == 0 || color_channels == 0 {
        return area;
    }
    let Samples::Eight(_) = pixmap.samples() else {
        return area;
    };

    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;

    for row_idx in 0..height {
        let py = area.y0 + row_idx as i32;
        let Some(row) = pixmap.row_8(py) else {
            continue;
        };
        for col_idx in 0..width {
            let base = col_idx * channels;
            let sample_count = color_channels.min(3);
            let is_ink =
                (0..sample_count).any(|ch| row.get(base + ch).copied().unwrap_or(255) < threshold);
            if is_ink {
                let px = area.x0 + col_idx as i32;
                min_x = min_x.min(px);
                min_y = min_y.min(py);
                max_x = max_x.max(px + 1);
                max_y = max_y.max(py + 1);
            }
        }
    }

    if min_x < max_x && min_y < max_y {
        IntRect::new(min_x, min_y, max_x, max_y)
    } else {
        area
    }
}

/// Computes the cropped page-space content bounds for `list` when `crop.enabled` is true.
///
/// Renders a fast low-resolution grayscale raster of `list`, runs [`MarginAutoCrop::crop_box`],
/// and maps the resulting pixel rectangle back into page-space points clamped inside
/// `page_bounds`. Returns `page_bounds` unchanged when disabled, blank, or on render error.
#[must_use]
pub fn compute_page_crop_rect(
    document: &Document,
    list: &DisplayList,
    page_bounds: Rect,
    crop: MarginAutoCrop,
    cancel: &CancelToken,
) -> Rect {
    if !crop.enabled || !page_bounds.is_valid() || page_bounds.is_empty() {
        return page_bounds;
    }
    let scale = 0.5_f32; // 36 DPI fast margin probe.
    let w = (page_bounds.width() * scale).ceil().max(1.0) as i32;
    let h = (page_bounds.height() * scale).ceil().max(1.0) as i32;
    let transform = Matrix::scale(scale, scale).concat(Matrix::translate(
        -page_bounds.x0 * scale,
        -page_bounds.y0 * scale,
    ));
    let mut opts = RenderOptions::default();
    opts.transform = transform;
    opts.area = Some(IntRect::new(0, 0, w, h));
    opts.space = ColorSpace::device_gray();
    opts.depth = Depth::Eight;
    opts.alpha = AlphaChannel::None;
    opts.background = Background::Paper;
    opts.anti_aliasing = AntiAliasing::Off;
    opts.text_anti_aliasing = AntiAliasing::Off;
    opts.splitting = Splitting::Whole;
    opts.resolution = (36.0, 36.0);
    opts.limits = document.limits();
    opts.cancel = cancel.clone();
    opts.diagnostics = document.diagnostics().clone();

    let Ok(pixmap) = Renderer::new(opts).render(list) else {
        return page_bounds;
    };
    let box_px = crop.crop_box(&pixmap);
    let x0 = (page_bounds.x0 + box_px.x0 as f32 / scale).clamp(page_bounds.x0, page_bounds.x1);
    let y0 = (page_bounds.y0 + box_px.y0 as f32 / scale).clamp(page_bounds.y0, page_bounds.y1);
    let x1 = (page_bounds.x0 + box_px.x1 as f32 / scale).clamp(page_bounds.x0, page_bounds.x1);
    let y1 = (page_bounds.y0 + box_px.y1 as f32 / scale).clamp(page_bounds.y0, page_bounds.y1);
    if x1 - x0 >= 4.0 && y1 - y0 >= 4.0 {
        Rect::new(x0, y0, x1, y1)
    } else {
        page_bounds
    }
}

/// Comfortable dark paper background color for photo-preserving dark mode (`#181A1F`).
const DARK_PAPER_RGB: [f32; 3] = [24.0 / 255.0, 26.0 / 255.0, 31.0 / 255.0];

/// High-contrast off-white ink target for photo-preserving dark mode (`#E8EAED`).
const DARK_INK_RGB: [f32; 3] = [232.0 / 255.0, 234.0 / 255.0, 237.0 / 255.0];

/// Minimum image dimension in pixels to be considered a photographic raster rather than a tiny icon
/// or rule bitmap.
const MIN_PHOTO_DIMENSION: u32 = 24;

/// Active rendering & display color configuration for a document tab.
#[derive(Debug, Clone)]
pub struct DisplayColorSettings {
    /// Post-render color transformation (`Normal`, `Invert`, `DarkPhotoPreserving`, `Tint`).
    pub filter_mode: ColorFilterMode,
    /// Black-end color when [`ColorFilterMode::Tint`] is active (`-B`).
    pub black_tint: ColorRgba8,
    /// White-end color when [`ColorFilterMode::Tint`] is active (`-C`).
    pub white_tint: ColorRgba8,
    /// Display gamma power (`-G`, default `1.0`).
    pub gamma: f32,
    /// Whether ICC display color management is enabled (`E`).
    pub icc_enabled: bool,
    /// Optional loaded display ICC profile (`-c`).
    pub display_icc: Option<ColorSpace>,
    /// Warnings reported while parsing a user-supplied ICC profile.
    pub icc_warnings: Vec<String>,
    /// Whether CMYK overprint & spot-color proof emulation is enabled (`e`).
    pub overprint_emulation: bool,
    /// Active anti-aliasing level (`A` / `-A`).
    pub anti_aliasing: AntiAliasing,
    /// Per-spot-color separation overrides.
    pub separations: Separations,
    /// Warm color-temperature filter (`2700K..=6500K`).
    pub night_light: NightLight,
    /// Automatic empty-margin cropping settings for view mode.
    pub margin_auto_crop: MarginAutoCrop,
}

impl Default for DisplayColorSettings {
    fn default() -> Self {
        Self {
            filter_mode: ColorFilterMode::Normal,
            black_tint: DEFAULT_BLACK_TINT,
            white_tint: DEFAULT_WHITE_TINT,
            gamma: 1.0,
            icc_enabled: true,
            display_icc: None,
            icc_warnings: Vec::new(),
            overprint_emulation: false,
            anti_aliasing: AntiAliasing::Full,
            separations: Separations::new(),
            night_light: NightLight::off(),
            margin_auto_crop: MarginAutoCrop::off(),
        }
    }
}

impl DisplayColorSettings {
    /// Loads a display ICC profile from raw bytes using `rupdf_color::ColorSpace::from_icc_or_device`,
    /// recording any warnings cleanly without failing the viewer.
    pub fn load_icc_bytes(&mut self, bytes: &[u8]) {
        self.icc_warnings.clear();
        match ColorSpace::from_icc_or_device(bytes, 3) {
            Ok((space, warnings)) => {
                self.display_icc = Some(space);
                self.icc_warnings = warnings;
            }
            Err(err) => {
                self.display_icc = None;
                self.icc_warnings
                    .push(format!("ICC profile fallback to sRGB: {err}"));
            }
        }
    }

    /// Returns the output [`ColorSpace`] to hand to `RenderConfig::space`.
    #[must_use]
    pub fn target_color_space(&self) -> ColorSpace {
        if self.icc_enabled
            && let Some(space) = &self.display_icc
        {
            return space.clone();
        }
        ColorSpace::device_rgb()
    }

    /// Returns the optional CMYK proofing space when overprint emulation (`e`) is active.
    #[must_use]
    pub fn proof_space(&self) -> Option<ColorSpace> {
        self.overprint_emulation.then(ColorSpace::device_cmyk)
    }

    /// Returns the renderer [`OverprintMode`] matching [`Self::overprint_emulation`].
    #[must_use]
    pub const fn overprint_mode(&self) -> OverprintMode {
        if self.overprint_emulation {
            OverprintMode::Follow
        } else {
            OverprintMode::Ignore
        }
    }

    /// Cycles [`Self::anti_aliasing`] live (`A` key).
    pub fn cycle_anti_aliasing(&mut self) {
        self.anti_aliasing = match self.anti_aliasing {
            AntiAliasing::Full => AntiAliasing::Off,
            AntiAliasing::Off => AntiAliasing::Bits(4),
            AntiAliasing::Bits(_) => AntiAliasing::CenterOfPixel,
            AntiAliasing::CenterOfPixel => AntiAliasing::AnyPartOfPixel,
            AntiAliasing::AnyPartOfPixel => AntiAliasing::Full,
        };
    }

    /// Toggles a named spot separation between [`SeparationBehavior::Composite`] and
    /// [`SeparationBehavior::Disabled`].
    pub fn toggle_separation(&mut self, name: &str) -> Option<SeparationBehavior> {
        let next = match self.separations.get(name)?.behavior() {
            SeparationBehavior::Disabled => SeparationBehavior::Composite,
            SeparationBehavior::Composite | SeparationBehavior::Spot => {
                SeparationBehavior::Disabled
            }
        };
        self.separations.set_behavior(name, next)
    }

    /// Computes a deterministic hash for tile cache invalidation whenever any color/AA setting
    /// changes.
    #[must_use]
    pub fn cache_fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.filter_mode.hash(&mut h);
        self.black_tint.hash(&mut h);
        self.white_tint.hash(&mut h);
        self.gamma.to_bits().hash(&mut h);
        self.icc_enabled.hash(&mut h);
        self.display_icc.is_some().hash(&mut h);
        self.overprint_emulation.hash(&mut h);
        self.anti_aliasing.hash(&mut h);
        self.night_light.hash(&mut h);
        self.margin_auto_crop.hash(&mut h);
        for sep in self.separations.iter() {
            sep.name().hash(&mut h);
            sep.behavior().hash(&mut h);
        }
        h.finish()
    }
}

/// Extracts page-space rectangles of photographic raster images from a [`DisplayList`].
///
/// Color `FillImage` events whose decoded pixel dimensions meet [`MIN_PHOTO_DIMENSION`] are
/// treated as photographic/illustrative images to preserve during photo-preserving dark mode;
/// 1-bit stencil masks (`FillStencil`) and tiny glyphs/rules still invert with page text.
#[must_use]
pub fn detect_photo_regions(list: &DisplayList) -> Vec<Rect> {
    let unit = Rect::new(0.0, 0.0, 1.0, 1.0);
    let mut regions = Vec::new();
    for event in list.events() {
        if let Event::FillImage {
            image, transform, ..
        } = event
            && matches!(image.kind(), ImageKind::Color(_))
            && image.width() >= MIN_PHOTO_DIMENSION
            && image.height() >= MIN_PHOTO_DIMENSION
        {
            let rect = transform.transform_rect(unit);
            if rect.is_valid() && !rect.is_empty() {
                regions.push(rect);
            }
        }
    }
    regions
}

/// Precomputed 256-entry gray fast-path LUT for photo-preserving dark mode (`r == g == b`).
static DARK_GRAY_LUT: LazyLock<[[u8; 3]; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        let mapped = dark_mode_invert_luminance([v, v, v]);
        [
            (mapped[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (mapped[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            (mapped[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        ]
    })
});

/// Precomputed 92% highlight-glare cap table matching `((u16::from(c) * 235) / 255) as u8`.
const PHOTO_GLARE_LUT: [u8; 256] = {
    let mut lut = [0_u8; 256];
    let mut i = 0_usize;
    while i < 256 {
        lut[i] = ((i * 235) / 255) as u8;
        i += 1;
    }
    lut
};

/// Fuses optional gamma, per-channel filter (`Normal`/`Invert`/`Tint`), and `NightLight` into
/// three 256-entry channel LUTs, or returns `None` when the combined transform is identity.
fn build_fused_channel_luts(
    settings: &DisplayColorSettings,
    include_filter_and_night: bool,
) -> Option<[[u8; 256]; 3]> {
    let has_gamma =
        settings.gamma.is_finite() && settings.gamma > 0.0 && (settings.gamma - 1.0).abs() > 1e-4;
    let has_filter = include_filter_and_night
        && matches!(
            settings.filter_mode,
            ColorFilterMode::Invert | ColorFilterMode::Tint
        );
    let night_m = if include_filter_and_night && settings.night_light.enabled {
        let m = settings.night_light.rgb_multipliers();
        if (m[0] - 1.0).abs() < 1e-4 && (m[1] - 1.0).abs() < 1e-4 && (m[2] - 1.0).abs() < 1e-4 {
            None
        } else {
            Some(m)
        }
    } else {
        None
    };
    if !has_gamma && !has_filter && night_m.is_none() {
        return None;
    }

    let b_tint = [
        f32::from(settings.black_tint.r),
        f32::from(settings.black_tint.g),
        f32::from(settings.black_tint.b),
    ];
    let w_tint = [
        f32::from(settings.white_tint.r),
        f32::from(settings.white_tint.g),
        f32::from(settings.white_tint.b),
    ];
    let mut luts = [[0_u8; 256]; 3];
    for (ch, lut) in luts.iter_mut().enumerate() {
        for (i, slot) in lut.iter_mut().enumerate() {
            let g_val = if has_gamma {
                let v = (i as f32 / 255.0).powf(settings.gamma);
                (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
            } else {
                i as u8
            };
            let after_filter = if include_filter_and_night {
                match settings.filter_mode {
                    ColorFilterMode::Normal | ColorFilterMode::DarkPhotoPreserving => g_val,
                    ColorFilterMode::Invert => 255 - g_val,
                    ColorFilterMode::Tint => {
                        let t = f32::from(g_val) / 255.0;
                        (b_tint[ch] + (w_tint[ch] - b_tint[ch]) * t).clamp(0.0, 255.0) as u8
                    }
                }
            } else {
                g_val
            };
            *slot = if let Some(m) = night_m {
                (f32::from(after_filter) * m[ch] + 0.5).clamp(0.0, 255.0) as u8
            } else {
                after_filter
            };
        }
    }
    Some(luts)
}

/// Converts a rendered 8-bit RGB/RGBA/Gray [`Pixmap`] into a tightly packed RGBA8 buffer (`w * h * 4`)
/// and applies the active [`DisplayColorSettings`] (gamma, invert, tint, or photo-preserving dark
/// mode).
///
/// `photo_regions_page_space` contains photographic bounds in page space, mapped into `pixmap`'s
/// pixel grid using `page_to_pixel`.
#[must_use]
pub fn postprocess_pixmap_to_rgba8(
    pixmap: &Pixmap,
    settings: &DisplayColorSettings,
    photo_regions_page_space: &[Rect],
    page_to_pixel: Matrix,
) -> Vec<u8> {
    postprocess_pixmap_subrect_to_rgba8(
        pixmap,
        pixmap.area(),
        settings,
        photo_regions_page_space,
        page_to_pixel,
    )
}

/// Extracts and post-processes pixel sub-rectangle `sub_area` (which must lie inside
/// `pixmap.area()`) into a tightly packed RGBA8 buffer in a single fused unpack + LUT pass.
#[must_use]
pub(crate) fn postprocess_pixmap_subrect_to_rgba8(
    pixmap: &Pixmap,
    sub_area: IntRect,
    settings: &DisplayColorSettings,
    photo_regions_page_space: &[Rect],
    page_to_pixel: Matrix,
) -> Vec<u8> {
    let pm_area = pixmap.area();
    let area = sub_area.intersect(pm_area);
    let width = area.width() as usize;
    let height = area.height() as usize;
    let channels = pixmap.channels();
    let has_alpha = pixmap.has_alpha();
    let mut rgba = vec![255_u8; width.saturating_mul(height).saturating_mul(4)];
    if width == 0 || height == 0 {
        return rgba;
    }

    let Samples::Eight(_) = pixmap.samples() else {
        return rgba;
    };

    let is_dark = settings.filter_mode == ColorFilterMode::DarkPhotoPreserving;
    let fused_luts = build_fused_channel_luts(settings, !is_dark);
    let x_off = (area.x0 - pm_area.x0) as usize;

    for row_idx in 0..height {
        let y = area.y0 + row_idx as i32;
        let Some(full_row) = pixmap.row_8(y) else {
            continue;
        };
        let src_start = x_off * channels;
        let src_end = (src_start + width * channels).min(full_row.len());
        let src_row = &full_row[src_start..src_end];
        let dst_row = &mut rgba[row_idx * width * 4..(row_idx + 1) * width * 4];
        let dst_pixels = dst_row.as_chunks_mut::<4>().0;

        match (channels, has_alpha, &fused_luts) {
            (3, false, None) => {
                for (src_px, dst_px) in src_row.as_chunks::<3>().0.iter().zip(dst_pixels) {
                    *dst_px = [src_px[0], src_px[1], src_px[2], 255];
                }
            }
            (3, false, Some([lr, lg, lb])) => {
                for (src_px, dst_px) in src_row.as_chunks::<3>().0.iter().zip(dst_pixels) {
                    *dst_px = [
                        lr[usize::from(src_px[0])],
                        lg[usize::from(src_px[1])],
                        lb[usize::from(src_px[2])],
                        255,
                    ];
                }
            }
            (1, false, None) => {
                for (&g, dst_px) in src_row.iter().zip(dst_pixels) {
                    *dst_px = [g, g, g, 255];
                }
            }
            (1, false, Some([lr, lg, lb])) => {
                for (&g, dst_px) in src_row.iter().zip(dst_pixels) {
                    let i = usize::from(g);
                    *dst_px = [lr[i], lg[i], lb[i], 255];
                }
            }
            (2, true, None) => {
                for (src_px, dst_px) in src_row.as_chunks::<2>().0.iter().zip(dst_pixels) {
                    *dst_px = [src_px[0], src_px[0], src_px[0], src_px[1]];
                }
            }
            (2, true, Some([lr, lg, lb])) => {
                for (src_px, dst_px) in src_row.as_chunks::<2>().0.iter().zip(dst_pixels) {
                    let i = usize::from(src_px[0]);
                    *dst_px = [lr[i], lg[i], lb[i], src_px[1]];
                }
            }
            (4, true, None) => {
                for (src_px, dst_px) in src_row.as_chunks::<4>().0.iter().zip(dst_pixels) {
                    *dst_px = *src_px;
                }
            }
            (4, true, Some([lr, lg, lb])) => {
                for (src_px, dst_px) in src_row.as_chunks::<4>().0.iter().zip(dst_pixels) {
                    *dst_px = [
                        lr[usize::from(src_px[0])],
                        lg[usize::from(src_px[1])],
                        lb[usize::from(src_px[2])],
                        src_px[3],
                    ];
                }
            }
            _ => {
                for (x, dst_px) in dst_pixels.iter_mut().enumerate() {
                    let base = x * channels;
                    let r = src_row.get(base).copied().unwrap_or(255);
                    let g = src_row.get(base + 1).copied().unwrap_or(255);
                    let b = src_row.get(base + 2).copied().unwrap_or(255);
                    let a = if has_alpha && channels >= 4 {
                        src_row.get(base + channels - 1).copied().unwrap_or(255)
                    } else {
                        255
                    };
                    if let Some([lr, lg, lb]) = &fused_luts {
                        *dst_px = [
                            lr[usize::from(r)],
                            lg[usize::from(g)],
                            lb[usize::from(b)],
                            a,
                        ];
                    } else {
                        *dst_px = [r, g, b, a];
                    }
                }
            }
        }
    }

    if is_dark {
        let photo_pixel_rects: Vec<IntRect> = photo_regions_page_space
            .iter()
            .map(|rect| {
                page_to_pixel
                    .transform_rect(*rect)
                    .round_out()
                    .intersect(area)
            })
            .filter(|rect| !rect.is_empty())
            .collect();
        apply_photo_preserving_dark_mode(&mut rgba, area, &photo_pixel_rects);
        apply_night_light_rgba8(&mut rgba, settings.night_light);
    }

    rgba
}

/// Applies gamma and the active [`ColorFilterMode`] directly to a tightly packed RGBA8 buffer
/// representing pixel rectangle `area`.
pub fn apply_color_settings_rgba8(
    rgba: &mut [u8],
    area: IntRect,
    settings: &DisplayColorSettings,
    photo_pixel_rects: &[IntRect],
) {
    let width = area.width() as usize;
    let height = area.height() as usize;
    if rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return;
    }

    let is_dark = settings.filter_mode == ColorFilterMode::DarkPhotoPreserving;
    if let Some([lr, lg, lb]) = build_fused_channel_luts(settings, !is_dark) {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = lr[usize::from(px[0])];
            px[1] = lg[usize::from(px[1])];
            px[2] = lb[usize::from(px[2])];
        }
    }
    if is_dark {
        apply_photo_preserving_dark_mode(rgba, area, photo_pixel_rects);
        apply_night_light_rgba8(rgba, settings.night_light);
    }
}

/// Transforms a contiguous slice of non-photo RGBA8 pixels using the `DARK_GRAY_LUT` fast path
/// for neutral pixels (`r == g == b`) and full luminance inversion for chromatic pixels.
#[inline]
fn apply_dark_non_photo_slice(pixels: &mut [[u8; 4]], gray_lut: &[[u8; 3]; 256]) {
    for px in pixels {
        let r = px[0];
        let g = px[1];
        let b = px[2];
        if r == g && g == b {
            let mapped = gray_lut[usize::from(r)];
            px[0] = mapped[0];
            px[1] = mapped[1];
            px[2] = mapped[2];
        } else {
            let rgb = [
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
            ];
            let mapped = dark_mode_invert_luminance(rgb);
            px[0] = (mapped[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            px[1] = (mapped[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            px[2] = (mapped[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
}

/// Applies photo-preserving dark mode: transforms paper, text, and line art via hue-preserving
/// luminance inversion onto dark paper while preserving raster photographic regions with natural
/// hues (applying only a gentle 92% highlight cap so bright photo whites stay comfortable).
pub fn apply_photo_preserving_dark_mode(
    rgba: &mut [u8],
    area: IntRect,
    photo_pixel_rects: &[IntRect],
) {
    let width = area.width() as usize;
    let height = area.height() as usize;
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return;
    }

    let gray_lut = &*DARK_GRAY_LUT;
    let clipped: Vec<IntRect> = photo_pixel_rects
        .iter()
        .map(|rect| rect.intersect(area))
        .filter(|rect| !rect.is_empty())
        .collect();

    if clipped.is_empty() {
        let total_px = width * height;
        apply_dark_non_photo_slice(&mut rgba.as_chunks_mut::<4>().0[..total_px], gray_lut);
        return;
    }

    let mut row_intervals: Vec<(usize, usize)> = Vec::with_capacity(clipped.len());
    for row in 0..height {
        let py = area.y0 + row as i32;
        row_intervals.clear();
        for rect in &clipped {
            if py >= rect.y0 && py < rect.y1 {
                let x0 = (rect.x0 - area.x0) as usize;
                let x1 = (rect.x1 - area.x0) as usize;
                if x0 < x1 {
                    row_intervals.push((x0, x1));
                }
            }
        }
        let row_pixels = rgba[row * width * 4..(row + 1) * width * 4]
            .as_chunks_mut::<4>()
            .0;
        if row_intervals.is_empty() {
            apply_dark_non_photo_slice(row_pixels, gray_lut);
            continue;
        }
        if row_intervals.len() > 1 {
            row_intervals.sort_unstable_by_key(|&(s, _)| s);
        }
        let mut cursor = 0_usize;
        for &(raw_s, raw_e) in &row_intervals {
            let s = raw_s.max(cursor).min(width);
            let e = raw_e.max(s).min(width);
            if s > cursor {
                apply_dark_non_photo_slice(&mut row_pixels[cursor..s], gray_lut);
            }
            for px in &mut row_pixels[s..e] {
                px[0] = PHOTO_GLARE_LUT[usize::from(px[0])];
                px[1] = PHOTO_GLARE_LUT[usize::from(px[1])];
                px[2] = PHOTO_GLARE_LUT[usize::from(px[2])];
            }
            cursor = e;
        }
        if cursor < width {
            apply_dark_non_photo_slice(&mut row_pixels[cursor..width], gray_lut);
        }
    }
}

/// Hue-preserving luminance inversion mapped smoothly onto dark paper (`#181A1F` .. `#E8EAED`).
#[must_use]
pub fn dark_mode_invert_luminance(rgb: [f32; 3]) -> [f32; 3] {
    let lum = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
    let target_lum = 1.0 - lum;
    let delta = target_lum - lum;
    let mut shifted = [rgb[0] + delta, rgb[1] + delta, rgb[2] + delta];
    let min_c = shifted[0].min(shifted[1]).min(shifted[2]);
    let max_c = shifted[0].max(shifted[1]).max(shifted[2]);
    if min_c < 0.0 && (target_lum - min_c).abs() > 1e-6 {
        for c in &mut shifted {
            *c = target_lum + ((*c - target_lum) * target_lum) / (target_lum - min_c);
        }
    }
    if max_c > 1.0 && (max_c - target_lum).abs() > 1e-6 {
        for c in &mut shifted {
            *c = target_lum + ((*c - target_lum) * (1.0 - target_lum)) / (max_c - target_lum);
        }
    }
    [
        DARK_PAPER_RGB[0] + (DARK_INK_RGB[0] - DARK_PAPER_RGB[0]) * shifted[0].clamp(0.0, 1.0),
        DARK_PAPER_RGB[1] + (DARK_INK_RGB[1] - DARK_PAPER_RGB[1]) * shifted[1].clamp(0.0, 1.0),
        DARK_PAPER_RGB[2] + (DARK_INK_RGB[2] - DARK_PAPER_RGB[2]) * shifted[2].clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_preserving_dark_mode_inverts_paper_and_text_while_preserving_photos() {
        let area = IntRect::new(0, 0, 4, 1);
        // Pixel 0: white paper; Pixel 1: black text; Pixel 2: red photo pixel; Pixel 3: blue photo
        let mut rgba = vec![
            255, 255, 255, 255, // paper
            0, 0, 0, 255, // text
            220, 40, 30, 255, // red photo
            30, 80, 220, 255, // blue photo
        ];
        let photo_rect = IntRect::new(2, 0, 4, 1);
        apply_photo_preserving_dark_mode(&mut rgba, area, &[photo_rect]);

        // White paper becomes dark (~#181A1F).
        assert!(rgba[0] < 40 && rgba[1] < 40 && rgba[2] < 45);
        // Black text becomes crisp light (~#E8EAED).
        assert!(rgba[4] > 210 && rgba[5] > 210 && rgba[6] > 210);
        // Photo pixels retain their natural dominant hue (red > green/blue; blue > red/green).
        assert!(rgba[8] > 180 && rgba[9] < 60 && rgba[10] < 60);
        assert!(rgba[14] > 180 && rgba[12] < 60 && rgba[13] < 90);
    }

    #[test]
    fn raw_invert_and_tint_and_gamma_work() {
        let area = IntRect::new(0, 0, 2, 1);
        let mut settings = DisplayColorSettings {
            filter_mode: ColorFilterMode::Invert,
            ..DisplayColorSettings::default()
        };
        let mut buf = vec![0, 0, 0, 255, 255, 255, 255, 255];
        apply_color_settings_rgba8(&mut buf, area, &settings, &[]);
        assert_eq!(buf, vec![255, 255, 255, 255, 0, 0, 0, 255]);

        settings.filter_mode = ColorFilterMode::Tint;
        settings.black_tint = ColorRgba8::rgb(0x30, 0x30, 0x30);
        settings.white_tint = ColorRgba8::rgb(0xFF, 0xFF, 0xF0);
        let mut tint_buf = vec![0, 0, 0, 255, 255, 255, 255, 255];
        apply_color_settings_rgba8(&mut tint_buf, area, &settings, &[]);
        assert_eq!(&tint_buf[0..3], &[0x30, 0x30, 0x30]);
        assert_eq!(&tint_buf[4..7], &[0xFF, 0xFF, 0xF0]);
    }

    #[test]
    fn night_light_applies_warm_amber_ramp_and_6500k_is_neutral() {
        let neutral = NightLight::warm(6500).rgb_multipliers();
        assert!((neutral[0] - 1.0).abs() < 1e-3);
        assert!((neutral[1] - 1.0).abs() < 1e-3);
        assert!((neutral[2] - 1.0).abs() < 1e-3);

        let warm = NightLight::warm(2700);
        let mut rgba = vec![255, 255, 255, 255];
        apply_night_light_rgba8(&mut rgba, warm);
        // Red stays strongest, green moderately warm, blue strongly reduced.
        assert_eq!(rgba[0], 255);
        assert!(rgba[1] < 230 && rgba[1] > 140);
        assert!(rgba[2] < rgba[1] && rgba[2] < 160);
    }

    #[test]
    fn margin_auto_crop_detects_tight_content_box() {
        use rupdf_render::{PixelFormat, Pixmap};

        let area = IntRect::new(0, 0, 20, 20);
        let fmt = PixelFormat::new(ColorSpace::device_rgb());
        let mut samples = vec![255_u8; 20 * 20 * 3];
        // Draw dark ink block inside x=[4..12), y=[6..15).
        for y in 6..15 {
            for x in 4..12 {
                let idx = (y * 20 + x) * 3;
                samples[idx] = 20;
                samples[idx + 1] = 20;
                samples[idx + 2] = 20;
            }
        }
        let pixmap =
            Pixmap::from_samples(area, fmt, 20 * 3, Samples::Eight(samples)).expect("build pixmap");

        let tight = detect_content_crop_box(&pixmap, 245);
        assert_eq!(tight, IntRect::new(4, 6, 12, 15));

        let cropper = MarginAutoCrop::enabled_with(245, 2);
        assert_eq!(cropper.crop_box(&pixmap), IntRect::new(2, 4, 14, 17));
    }
}
