//! Images: decoding at a useful size, shrinking, converting, and placing on the pixel grid.

use std::borrow::Cow;
use std::sync::Arc;

use rupdf_codec::CodecError;
use rupdf_color::{ColorParams, ColorSpace, ColorSpaceKind};
use rupdf_core::{IntRect, Matrix, Rect};
use rupdf_display::{
    Image, ImageFit, ImageRequest, ImageSourceError, Interpolation, Raster, RasterSamples,
};

use crate::Depth;
use crate::cache::{ImageKey, RenderCache};
use crate::coverage::{Coverage, CoverageBuilder};
use crate::geom::{Affine, Vec2, floor_i32};
use crate::inks::{Inks, Link};
use crate::layer::{RowBuffer, RowSource};
use crate::options::{ImageFilter, RenderOptions};
use crate::sample::{Sample, Samples, premultiply, unpremultiply};

/// The area every image covers before its transform.
pub(crate) const UNIT_SQUARE: Rect = Rect {
    x0: 0.0,
    y0: 0.0,
    x1: 1.0,
    y1: 1.0,
};
/// Magnification at or above which images switch to sharp nearest sampling under
/// [`Interpolation::Automatic`], preserving crisp pixel boundaries at strong enlargement.
const SHARP_FROM: f64 = 6.0;
/// Most halvings asked of a decoder.
const MAX_REDUCE: u8 = 7;
/// Hard pixel-count cap for source images (256 megapixels) so hostile dimensions
/// (for example 60,000x60,000 headers) fail cleanly before decoding or downscaling.
const MAX_SOURCE_PIXELS: u64 = 256_000_000;
/// Fractional bits in the 32.32 fixed-point DDA used for axis-aligned 8-bit image rows.
const DDA_FRAC_BITS: u32 = 32;
/// Fixed-point 1.0 scale (`2^32`) for converting `f64` image coordinates into 32.32 `i64`.
const DDA_SCALE: f64 = (1_u64 << DDA_FRAC_BITS) as f64;
/// Maximum absolute per-pixel horizontal step accepted by the 32.32 fixed-point DDA path.
const DDA_MAX_STEP: f64 = 1e6;
/// Maximum absolute coordinate (in image pixels) accepted by the 32.32 fixed-point DDA and
/// inline `floor_i32` paths, keeping shifted `i64` intermediates well below `i64::MAX`.
const DDA_MAX_COORD: f64 = (1_i64 << 29) as f64;
/// Fixed-point half-pixel step (`0.5` in 32.32), below which nearest sampling upscales each
/// source pixel across multiple output pixels.
const DDA_HALF_STEP: i64 = 1_i64 << (DDA_FRAC_BITS - 1);
/// Subpixel weight precision bits for 8-bit bilinear interpolation (`1 / 2048` steps).
const LINEAR_SHIFT: u32 = 11;
/// Unit weight (`1 << LINEAR_SHIFT`) for 8-bit bilinear interpolation.
const LINEAR_ONE: u32 = 1 << LINEAR_SHIFT;
/// Rounding bias (`0.5` in `2 * LINEAR_SHIFT` fixed point) for 8-bit bilinear accumulation.
const LINEAR_HALF: u32 = 1 << (2 * LINEAR_SHIFT - 1);

/// An image resized and converted for one use.
pub(crate) struct Prepared {
    width: usize,
    height: usize,
    /// Samples per pixel: premultiplied colorants and alpha, or one coverage value.
    channels: usize,
    /// Whether every pixel in `samples` has full opacity (no decoded alpha channel).
    is_opaque: bool,
    samples: Samples,
    /// Keeps the image alive, whose address is part of the cache key.
    _image: Image,
}

/// Where an image lies on the pixel grid.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placement {
    /// The pixels it fills, when its sides follow the axes.
    pub(crate) rect: Option<IntRect>,
    /// Maps the unit square to pixels, moved to the borders of `rect`.
    matrix: Affine,
    /// Pixels along the width and the height of the image.
    lengths: (f64, f64),
}

impl Placement {
    /// Without a `fit`, the image keeps its exact place between pixels.
    ///
    /// Returns `None` when the image covers no pixel.
    pub(crate) fn new(matrix: Matrix, fit: Option<ImageFit>) -> Option<Self> {
        if !matrix.is_finite() {
            return None;
        }
        let exact = Affine::from(matrix);
        let Some(fit) = fit.filter(|_| matrix.is_rectilinear()) else {
            exact.invert()?;
            return Some(Self {
                rect: None,
                matrix: exact,
                lengths: (exact.a.hypot(exact.b), exact.c.hypot(exact.d)),
            });
        };
        let bounds = matrix.transform_rect(UNIT_SQUARE);
        let rect = match fit {
            ImageFit::Cover => {
                let rect = bounds.round_out_within(1e-3);
                IntRect {
                    x1: rect.x1.max(rect.x0.saturating_add(1)),
                    y1: rect.y1.max(rect.y0.saturating_add(1)),
                    ..rect
                }
            }
            ImageFit::Tiled => IntRect {
                x0: bounds.x0.round() as i32,
                y0: bounds.y0.round() as i32,
                x1: bounds.x1.round() as i32,
                y1: bounds.y1.round() as i32,
            },
        };
        if rect.is_empty() {
            return None;
        }
        let (width, height) = (f64::from(rect.width()), f64::from(rect.height()));
        let (left, top) = (f64::from(rect.x0), f64::from(rect.y0));
        let side = |negative: bool, start: f64, length: f64| {
            if negative {
                (-length, start + length)
            } else {
                (length, start)
            }
        };
        let is_turned = matrix.a.abs().max(matrix.d.abs()) < matrix.b.abs().max(matrix.c.abs());
        let (matrix, lengths) = if is_turned {
            let (c, e) = side(matrix.c < 0.0, left, width);
            let (b, f) = side(matrix.b < 0.0, top, height);
            let matrix = Affine {
                a: 0.0,
                b,
                c,
                d: 0.0,
                e,
                f,
            };
            (matrix, (height, width))
        } else {
            let (a, e) = side(matrix.a < 0.0, left, width);
            let (d, f) = side(matrix.d < 0.0, top, height);
            let matrix = Affine {
                a,
                b: 0.0,
                c: 0.0,
                d,
                e,
                f,
            };
            (matrix, (width, height))
        };
        Some(Self {
            rect: Some(rect),
            matrix,
            lengths,
        })
    }

    /// The size to which an image is shrunk; images are never enlarged beforehand.
    fn size(&self, image: &Image) -> (u32, u32) {
        let limit = |length: f64, own: u32| (length.ceil().max(1.0) as u32).min(own.max(1));
        (
            limit(self.lengths.0, image.width()),
            limit(self.lengths.1, image.height()),
        )
    }

    /// Maps pixels of the page to pixels of the prepared image.
    fn to_image(self, image: &Prepared) -> Option<Affine> {
        // The top row of an image is at y = 1.
        let (width, height) = (image.width as f64, image.height as f64);
        let from_unit = Affine {
            a: width,
            b: 0.0,
            c: 0.0,
            d: -height,
            e: 0.0,
            f: height,
        };
        if let (Some(rect), true) = (self.rect, self.matrix.b == 0.0 && self.matrix.c == 0.0) {
            // Written out so that an image of the same size maps with factors of exactly 1.
            let x = width / f64::from(rect.width());
            let y = height / f64::from(rect.height());
            let (left, right) = (f64::from(rect.x0), f64::from(rect.x1));
            let (top, bottom) = (f64::from(rect.y0), f64::from(rect.y1));
            let (a, e) = if self.matrix.a > 0.0 {
                (x, -left * x)
            } else {
                (-x, right * x)
            };
            // With y down, the usual image has a negative d.
            let (d, f) = if self.matrix.d < 0.0 {
                (y, -top * y)
            } else {
                (-y, bottom * y)
            };
            return Some(Affine {
                a,
                b: 0.0,
                c: 0.0,
                d,
                e,
                f,
            });
        }
        Some(self.matrix.invert()?.then(&from_unit))
    }

    fn sampler(
        &self,
        image: &Image,
        prepared: Arc<Prepared>,
        filter: ImageFilter,
    ) -> Option<Sampler> {
        let (width, height) = (prepared.width as f64, prepared.height as f64);
        let enlarged = (self.lengths.0 / width).max(self.lengths.1 / height);
        let is_exact = (self.rect.is_some() && self.lengths == (width, height))
            || (self.matrix.b == 0.0
                && self.matrix.c == 0.0
                && (self.lengths.0 - width).abs() <= 1e-3
                && (self.lengths.1 - height).abs() <= 1e-3
                && (self.matrix.e - self.matrix.e.round()).abs() <= 1e-3
                && (self.matrix.f - self.matrix.f.round()).abs() <= 1e-3);
        let filter = match (image.interpolation(), filter) {
            _ if is_exact => ImageFilter::Nearest,
            (Interpolation::Nearest, _) => ImageFilter::Nearest,
            (Interpolation::Smooth, ImageFilter::Nearest) => ImageFilter::Linear,
            (Interpolation::Automatic, _) if enlarged >= SHARP_FROM => ImageFilter::Nearest,
            (_, filter) => filter,
        };
        Some(Sampler {
            matrix: self.to_image(&prepared)?,
            image: prepared,
            filter,
        })
    }
}

/// Loads images through the cache.
pub(crate) struct Loader<'a> {
    pub(crate) options: &'a RenderOptions,
    pub(crate) cache: &'a RenderCache,
    pub(crate) depth: Depth,
}

/// The colors an image is converted from and to.
pub(crate) struct Conversion<'a> {
    pub(crate) inks: &'a Inks,
    pub(crate) source: ColorSpace,
    pub(crate) params: ColorParams,
    pub(crate) link: Link,
}

impl Loader<'_> {
    /// Prepares an image with colors, and its soft mask.
    pub(crate) fn colors(
        &self,
        image: &Image,
        placement: &Placement,
        alpha: f32,
        conversion: &Conversion<'_>,
    ) -> Result<Option<ImageRows>, ImageSourceError> {
        let size = placement.size(image);
        let key = ImageKey {
            id: image.id(),
            size,
            colors: Some((
                conversion.source.clone(),
                conversion.inks.space.clone(),
                conversion.params,
            )),
            depth: self.depth,
        };
        let prepared = match self.cache.images.get(&key) {
            Some(prepared) => prepared,
            None => {
                let prepared = match self.depth {
                    Depth::Eight => self.convert::<u8>(image, size, conversion)?,
                    Depth::Sixteen => self.convert::<u16>(image, size, conversion)?,
                };
                let cost = prepared.bytes();
                self.cache.images.insert(key, Arc::new(prepared), cost)
            }
        };
        let filter = self.options.image_filter;
        let Some(colors) = placement.sampler(image, prepared, filter) else {
            return Ok(None);
        };
        let mask = match image.soft_mask() {
            Some(mask) => {
                let prepared = self.mask(mask, placement.size(mask))?;
                placement.sampler(mask, prepared, filter)
            }
            None => None,
        };
        Ok(Some(ImageRows {
            colors,
            mask,
            alpha,
            opacity: Vec::new(),
        }))
    }

    /// Prepares a row-sampling stencil mask without encoding it into an intermediate RLE
    /// [`Coverage`], enabling direct scanline blitting onto opaque surfaces.
    pub(crate) fn stencil_sampler(
        &self,
        image: &Image,
        placement: &Placement,
    ) -> Result<Option<StencilSampler>, ImageSourceError> {
        let prepared = self.mask(image, placement.size(image))?;
        let filter = self.options.image_filter;
        Ok(placement
            .sampler(image, prepared, filter)
            .map(StencilSampler))
    }

    /// Computes the coverage of a stencil for the pixels in `window`.
    pub(crate) fn stencil(
        &self,
        image: &Image,
        placement: &Placement,
        window: IntRect,
    ) -> Result<Coverage, ImageSourceError> {
        let Some(sampler) = self.stencil_sampler(image, placement)? else {
            return Ok(Coverage::default());
        };
        let window = placement.rect.map_or(window, |rect| window.intersect(rect));
        let mut builder = CoverageBuilder::new(window.y0);
        let mut row = vec![0_u8; window.width() as usize];
        for y in window.y0..window.y1 {
            sampler.row_8(y, window.x0, &mut row);
            builder.dense(window.x0, &row);
            builder.end_row();
        }
        Ok(builder.finish())
    }

    fn mask(&self, image: &Image, size: (u32, u32)) -> Result<Arc<Prepared>, ImageSourceError> {
        // Coverage has 8 bits, so masks do too.
        let key = ImageKey {
            id: image.id(),
            size,
            colors: None,
            depth: Depth::Eight,
        };
        if let Some(prepared) = self.cache.images.get(&key) {
            return Ok(prepared);
        }
        // Fast path for 1-bit monochrome scans/stencils: unpack 1:1 via LUT or box-downsample
        // directly from packed bit rows using 64-bit `count_ones()` without expanding first.
        if image.bits_per_component() == 1
            && size.0 <= image.width()
            && size.1 <= image.height()
            && self.validate_source_dimensions(image, 0).is_ok()
            && let Some(packed) =
                image.decode_packed_1bit(self.options.limits.max_bitmap, &self.options.cancel)?
        {
            let (width, height) = (packed.width as usize, packed.height as usize);
            let row_bytes = width.div_ceil(8);
            if width > 0
                && height > 0
                && row_bytes
                    .checked_mul(height)
                    .is_some_and(|need| need <= packed.data.len())
            {
                let target = shrunk_size((width, height), size);
                let samples = shrink_packed_1bit(&packed.data, (width, height), target);
                let prepared = Prepared {
                    width: target.0,
                    height: target.1,
                    channels: 1,
                    is_opaque: false,
                    samples: Samples::Eight(samples),
                    _image: image.clone(),
                };
                let cost = prepared.bytes();
                return Ok(self.cache.images.insert(key, Arc::new(prepared), cost));
            }
        }
        let raster = self.decode(image, reduction(image, size))?;
        if raster.components != 1 {
            return Err(ImageSourceError::Invalid("mask with several components"));
        }
        let mut samples = samples_as::<u8>(&raster, Scale::Fraction);
        if raster.has_alpha {
            samples = samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pixel| pixel[0])
                .collect();
        }
        let (width, height) = (raster.width as usize, raster.height as usize);
        let target = shrunk_size((width, height), size);
        let samples = shrink(samples, (width, height), 1, target);
        let prepared = Prepared {
            width: target.0,
            height: target.1,
            channels: 1,
            is_opaque: false,
            samples: Samples::Eight(samples.into_owned()),
            _image: image.clone(),
        };
        let cost = prepared.bytes();
        Ok(self.cache.images.insert(key, Arc::new(prepared), cost))
    }

    /// Validates claimed source dimensions against pixel-count and memory limits before
    /// invoking the decoder or downscaler.
    fn validate_source_dimensions(
        &self,
        image: &Image,
        reduce: u8,
    ) -> Result<(), ImageSourceError> {
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return Err(ImageSourceError::Invalid("image has no pixels"));
        }
        let pixels = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or(ImageSourceError::Codec(CodecError::LimitExceeded))?;
        if pixels > MAX_SOURCE_PIXELS {
            return Err(ImageSourceError::Codec(CodecError::LimitExceeded));
        }
        let components = image.color_space().map_or(1_u64, |space| {
            u64::try_from(space.components().max(1)).unwrap_or(1)
        });
        let bpc = u64::from(image.bits_per_component().max(1));
        let raw_bytes = u64::from(width)
            .checked_mul(components)
            .and_then(|n| n.checked_mul(bpc))
            .map(|bits| bits.div_ceil(8))
            .and_then(|row| row.checked_mul(u64::from(height)))
            .ok_or(ImageSourceError::Codec(CodecError::LimitExceeded))?;
        let max_bitmap = self.options.limits.max_bitmap as u64;
        if reduce == 0 {
            if raw_bytes > max_bitmap {
                return Err(ImageSourceError::Codec(CodecError::LimitExceeded));
            }
        } else {
            let factor = 1_u32 << u32::from(reduce.min(MAX_REDUCE));
            let out_w = width.div_ceil(factor);
            let out_h = height.div_ceil(factor);
            let sample_bytes = if bpc > 8 { 2_u64 } else { 1_u64 };
            let out_bytes = u64::from(out_w)
                .checked_mul(u64::from(out_h))
                .and_then(|n| n.checked_mul(components))
                .and_then(|n| n.checked_mul(sample_bytes))
                .ok_or(ImageSourceError::Codec(CodecError::LimitExceeded))?;
            if out_bytes > max_bitmap || raw_bytes > max_bitmap.saturating_mul(2) {
                return Err(ImageSourceError::Codec(CodecError::LimitExceeded));
            }
        }
        Ok(())
    }

    fn decode(&self, image: &Image, reduce: u8) -> Result<Arc<Raster>, ImageSourceError> {
        self.validate_source_dimensions(image, reduce)?;
        let request = ImageRequest {
            reduce,
            limit: self.options.limits.max_bitmap,
        };
        let raster = image.decode(request, &self.options.cancel)?;
        let channels = usize::from(raster.components) + usize::from(raster.has_alpha);
        let needed = (raster.width as usize)
            .checked_mul(raster.height as usize)
            .and_then(|pixels| pixels.checked_mul(channels));
        let found = match &raster.samples {
            RasterSamples::Eight(samples) => samples.len(),
            RasterSamples::Sixteen(samples) => samples.len(),
        };
        if raster.components == 0 || needed.is_none_or(|needed| needed == 0 || needed > found) {
            return Err(ImageSourceError::Invalid("missing samples"));
        }
        Ok(raster)
    }

    fn convert<S: Sample>(
        &self,
        image: &Image,
        size: (u32, u32),
        conversion: &Conversion<'_>,
    ) -> Result<Prepared, ImageSourceError> {
        let source = &conversion.source;
        let components = source.components();
        let colorants = conversion.inks.colorants();
        let is_index = source.kind() == ColorSpaceKind::Indexed;
        // Fast path for 1-bit monochrome scans (e.g. 300–400 DPI fax/JBIG2 pages drawn at
        // 150–300 DPI): unpack 1:1 via LUT or box-downsample packed bits directly with 64-bit
        // popcount, then color-convert via a 256-entry palette LUT (zero intermediate clone).
        if image.bits_per_component() == 1
            && components == 1
            && !is_index
            && image.matte().is_none()
            && size.0 <= image.width()
            && size.1 <= image.height()
            && self.validate_source_dimensions(image, 0).is_ok()
            && let Some(packed) =
                image.decode_packed_1bit(self.options.limits.max_bitmap, &self.options.cancel)?
        {
            let (width, height) = (packed.width as usize, packed.height as usize);
            let row_bytes = width.div_ceil(8);
            if width > 0
                && height > 0
                && row_bytes
                    .checked_mul(height)
                    .is_some_and(|need| need <= packed.data.len())
            {
                let target = shrunk_size((width, height), size);
                let bytes = target
                    .0
                    .checked_mul(target.1)
                    .and_then(|pixels| pixels.checked_mul(colorants + 1))
                    .and_then(|samples| samples.checked_mul(size_of::<S>()));
                if bytes.is_none_or(|bytes| bytes > self.options.limits.max_bitmap) {
                    return Err(ImageSourceError::Codec(CodecError::LimitExceeded));
                }
                let shrunk_u8 = shrink_packed_1bit(&packed.data, (width, height), target);
                let converted =
                    convert_gray8_via_lut::<S>(source, &conversion.link, colorants, &shrunk_u8);
                return Ok(Prepared {
                    width: target.0,
                    height: target.1,
                    channels: colorants + 1,
                    is_opaque: true,
                    samples: S::store(converted),
                    _image: image.clone(),
                });
            }
        }
        let reduce = reduction(image, size);
        let raster = self.decode(image, reduce)?;
        if usize::from(raster.components) != components {
            return Err(ImageSourceError::Invalid("wrong number of components"));
        }
        let (mut width, mut height) = (raster.width as usize, raster.height as usize);
        let target = shrunk_size((width, height), size);
        // Checked before anything of this size is allocated.
        let pixels = if is_index {
            width * height
        } else {
            target.0 * target.1
        };
        let bytes = pixels
            .checked_mul(colorants + 1)
            .and_then(|samples| samples.checked_mul(size_of::<S>()));
        if bytes.is_none_or(|bytes| bytes > self.options.limits.max_bitmap) {
            return Err(ImageSourceError::Codec(CodecError::LimitExceeded));
        }
        let channels = components + usize::from(raster.has_alpha);
        let scale = if is_index {
            Scale::Index
        } else {
            Scale::Fraction
        };
        let mut samples = samples_as::<S>(&raster, scale);
        if let (Some(matte), Some(mask)) = (image.matte(), image.soft_mask()) {
            let mask = self.decode(mask, reduce)?;
            remove_matte(
                samples.to_mut(),
                (width, height),
                channels,
                source,
                matte,
                &mask,
            );
        }
        if !is_index {
            if raster.has_alpha && target != (width, height) {
                for pixel in samples.to_mut().chunks_exact_mut(channels) {
                    premultiply(pixel, components);
                }
                samples = shrink(samples, (width, height), channels, target);
                for pixel in samples.to_mut().chunks_exact_mut(channels) {
                    unpremultiply(pixel, components);
                }
            } else {
                samples = shrink(samples, (width, height), channels, target);
            }
            (width, height) = target;
        }
        let mut converted = vec![S::default(); width * height * (colorants + 1)];
        if raster.has_alpha {
            conversion
                .link
                .convert_samples(source, &samples, &mut converted, colorants, true);
            for pixel in converted.chunks_exact_mut(colorants + 1) {
                premultiply(pixel, colorants);
            }
        } else {
            conversion
                .link
                .convert_samples_opaque(source, &samples, &mut converted, colorants);
        }
        let converted = shrink(
            Cow::Owned(converted),
            (width, height),
            colorants + 1,
            target,
        )
        .into_owned();
        Ok(Prepared {
            width: target.0,
            height: target.1,
            channels: colorants + 1,
            is_opaque: !raster.has_alpha,
            samples: S::store(converted),
            _image: image.clone(),
        })
    }
}

impl Prepared {
    fn bytes(&self) -> usize {
        self.samples.len() * self.samples.depth().bytes() + size_of::<Self>()
    }
}

/// How often the size can be halved without falling below the size wanted.
fn reduction(image: &Image, (width, height): (u32, u32)) -> u8 {
    (0..MAX_REDUCE)
        .take_while(|shift| {
            let factor = 1_u32 << (shift + 1);
            image.width().div_ceil(factor) >= width && image.height().div_ceil(factor) >= height
        })
        .count() as u8
}

/// The size after shrinking, which is never larger than what was decoded.
fn shrunk_size((width, height): (usize, usize), wanted: (u32, u32)) -> (usize, usize) {
    (
        width.min(wanted.0 as usize).max(1),
        height.min(wanted.1 as usize).max(1),
    )
}

/// What the samples of a raster mean.
#[derive(Clone, Copy, PartialEq)]
enum Scale {
    /// A share of the largest sample.
    Fraction,
    /// The number of a table entry.
    Index,
}

/// The samples in another depth, borrowed when it is the same.
fn samples_as<S: Sample>(raster: &Raster, scale: Scale) -> Cow<'_, [S]> {
    let own = S::of_raster(&raster.samples);
    if !own.is_empty() {
        return Cow::Borrowed(own);
    }
    Cow::Owned(match (&raster.samples, scale) {
        (RasterSamples::Eight(samples), Scale::Fraction) => {
            samples.iter().map(|v| S::from_u8(*v)).collect()
        }
        (RasterSamples::Sixteen(samples), Scale::Fraction) => {
            samples.iter().map(|v| S::from_u16(*v)).collect()
        }
        (RasterSamples::Eight(samples), Scale::Index) => {
            samples.iter().map(|v| S::from_index(*v)).collect()
        }
        (RasterSamples::Sixteen(samples), Scale::Index) => samples
            .iter()
            .map(|v| S::from_index(u8::try_from(*v).unwrap_or(u8::MAX)))
            .collect(),
    })
}

/// Undoes earlier blending with a matte color: `c = m + (c' - m) / alpha`.
fn remove_matte<S: Sample>(
    samples: &mut [S],
    (width, height): (usize, usize),
    channels: usize,
    source: &ColorSpace,
    matte: &[f32],
    mask: &Raster,
) {
    let matte: Vec<f32> = (0..source.components())
        .map(|component| {
            let (low, high) = source.component_range(component);
            let value = matte.get(component).copied().unwrap_or(0.0);
            ((value - low) / (high - low)).clamp(0.0, 1.0)
        })
        .collect();
    let opacity = samples_as::<u16>(mask, Scale::Fraction);
    let step = usize::from(mask.components) + usize::from(mask.has_alpha);
    let (mask_width, mask_height) = (mask.width as usize, mask.height as usize);
    for (y, row) in samples
        .chunks_exact_mut(width * channels)
        .take(height)
        .enumerate()
    {
        // The mask should have the size of the image; the nearest pixel serves when it does not.
        let start = y * mask_height / height * mask_width;
        for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
            let index = (start + x * mask_width / width) * step;
            let alpha = opacity.get(index).map_or(1.0, |v| v.to_unit());
            for (sample, matte) in pixel.iter_mut().zip(&matte) {
                let value = if alpha > 0.0 {
                    matte + (sample.to_unit() - matte) / alpha
                } else {
                    *matte
                };
                *sample = S::from_unit(value);
            }
        }
    }
}

/// The source pixels that one shrunk pixel covers, and how much of the first and last.
struct Reach {
    first: usize,
    end: usize,
    first_weight: f32,
    last_weight: f32,
}

impl Reach {
    fn all(from: usize, to: usize) -> Vec<Self> {
        let (from_f, to_f) = (from as u64, to as u64);
        (0..to_f)
            .map(|index| {
                // Exact in whole numbers of 1 / `to` source pixels.
                let (start, end) = (index * from_f, (index + 1) * from_f);
                let (first, last) = (start / to_f, (end - 1) / to_f);
                let share = |units: u64| units as f32 / to_f as f32;
                let (first_weight, last_weight) = if first == last {
                    (share(end - start), 0.0)
                } else {
                    (share((first + 1) * to_f - start), share(end - last * to_f))
                };
                Self {
                    first: first as usize,
                    end: last as usize + 1,
                    first_weight,
                    last_weight,
                }
            })
            .collect()
    }

    fn weight(&self, index: usize) -> f32 {
        if index == self.first {
            self.first_weight
        } else if index + 1 == self.end {
            self.last_weight
        } else {
            1.0
        }
    }
}

/// Converts 8-bit 1-component opaque grayscale pixels via a precomputed 256-entry color palette,
/// matching `link.convert_samples_opaque` bit-for-bit while running only 256 color conversions.
fn convert_gray8_via_lut<S: Sample>(
    source: &ColorSpace,
    link: &Link,
    colorants: usize,
    gray: &[u8],
) -> Vec<S> {
    let stride = colorants + 1;
    let ramp: [S; 256] = std::array::from_fn(|value| S::from_u8(value as u8));
    let mut lut = vec![S::default(); 256 * stride];
    link.convert_samples_opaque(source, &ramp, &mut lut, colorants);
    let mut converted = vec![S::default(); gray.len() * stride];
    if stride == 4 {
        let lut4: [[S; 4]; 256] = std::array::from_fn(|i| {
            let base = i * 4;
            [lut[base], lut[base + 1], lut[base + 2], lut[base + 3]]
        });
        for (&g, dst) in gray.iter().zip(converted.as_chunks_mut::<4>().0) {
            *dst = lut4[usize::from(g)];
        }
    } else if stride == 2 {
        let lut2: [[S; 2]; 256] = std::array::from_fn(|i| {
            let base = i * 2;
            [lut[base], lut[base + 1]]
        });
        for (&g, dst) in gray.iter().zip(converted.as_chunks_mut::<2>().0) {
            *dst = lut2[usize::from(g)];
        }
    } else {
        for (&g, dst) in gray.iter().zip(converted.chunks_exact_mut(stride)) {
            let base = usize::from(g) * stride;
            dst.copy_from_slice(&lut[base..base + stride]);
        }
    }
    converted
}

/// 256-entry lookup table expanding one MSB-first packed 1-bit byte into eight `0`/`255` bytes.
const UNPACK_1BIT_LUT: [[u8; 8]; 256] = {
    let mut table = [[0_u8; 8]; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut bit = 0;
        while bit < 8 {
            table[byte][bit] = if ((byte >> (7 - bit)) & 1) != 0 {
                255
            } else {
                0
            };
            bit += 1;
        }
        byte += 1;
    }
    table
};

/// Expands tightly packed MSB-first 1-bit rows 1:1 into `0`/`255` grayscale bytes via LUT.
fn unpack_packed_1bit(packed: &[u8], width: usize, height: usize) -> Vec<u8> {
    let row_bytes = width.div_ceil(8);
    let full_bytes = width / 8;
    let rem_bits = width % 8;
    let mut out = vec![0_u8; width * height];
    for y in 0..height {
        let src_start = y * row_bytes;
        let Some(src_row) = packed.get(src_start..src_start + row_bytes) else {
            break;
        };
        let dst_row = &mut out[y * width..(y + 1) * width];
        let (dst_chunks, dst_tail) = dst_row.as_chunks_mut::<8>();
        for (&byte, chunk) in src_row[..full_bytes].iter().zip(dst_chunks) {
            *chunk = UNPACK_1BIT_LUT[usize::from(byte)];
        }
        if rem_bits > 0
            && let Some(&last) = src_row.get(full_bytes)
        {
            dst_tail.copy_from_slice(&UNPACK_1BIT_LUT[usize::from(last)][..rem_bits]);
        }
    }
    out
}

/// Loads one MSB-first packed 1-bit row into big-endian `u64` words once per source row.
#[inline]
fn load_packed_row_words(row: &[u8], words: &mut [u64]) {
    let (chunks, tail) = row.as_chunks::<8>();
    let full = chunks.len().min(words.len());
    for (dst, &chunk) in words[..full].iter_mut().zip(&chunks[..full]) {
        *dst = u64::from_be_bytes(chunk);
    }
    if full < words.len() {
        let mut buf = [0_u8; 8];
        let avail = tail.len().min(8);
        buf[..avail].copy_from_slice(&tail[..avail]);
        words[full] = u64::from_be_bytes(buf);
        if full + 1 < words.len() {
            words[full + 1..].fill(0);
        }
    }
}

/// Counts `1` bits in bit range `start..end` (MSB-first, bit 0 is MSB of word 0) over preloaded
/// `u64` words using hardware `u64::count_ones()`.
#[inline]
fn count_ones_bit_range_words(words: &[u64], start: usize, end: usize) -> u32 {
    if start >= end {
        return 0;
    }
    let first_word = start >> 6;
    let last_word = (end - 1) >> 6;
    let start_bit = start & 63;
    let end_bit = ((end - 1) & 63) + 1;
    let lo_mask = if end_bit == 64 {
        u64::MAX
    } else {
        u64::MAX << (64 - end_bit)
    };
    let word_at = |idx: usize| words.get(idx).copied().unwrap_or(0);
    if first_word == last_word {
        let hi_mask = u64::MAX >> start_bit;
        return (word_at(first_word) & hi_mask & lo_mask).count_ones();
    }
    let mut total = (word_at(first_word) & (u64::MAX >> start_bit)).count_ones();
    for &word in words.get(first_word + 1..last_word).unwrap_or(&[]) {
        total += word.count_ones();
    }
    total += (word_at(last_word) & lo_mask).count_ones();
    total
}

/// Box-downsamples (or 1:1 unpacks) tightly packed MSB-first 1-bit rows (`width.div_ceil(8)`
/// bytes per row) directly to 8-bit grayscale (`0..=255`) using 64-bit popcount.
fn shrink_packed_1bit(
    packed: &[u8],
    (width, height): (usize, usize),
    (new_width, new_height): (usize, usize),
) -> Vec<u8> {
    if new_width == width && new_height == height {
        return unpack_packed_1bit(packed, width, height);
    }
    let row_bytes = width.div_ceil(8);
    let columns = Reach::all(width, new_width);
    let rows = Reach::all(height, new_height);
    let scale = (new_width as f32 / width as f32) * (new_height as f32 / height as f32) * 255.0;
    let mut out = Vec::with_capacity(new_width * new_height);
    let mut row_words = vec![0_u64; width.div_ceil(64)];
    let mut line = vec![0.0_f32; new_width];
    let mut sums = vec![0.0_f32; new_width];
    let mut loaded = None;
    for reach in &rows {
        sums.fill(0.0);
        for y in reach.first..reach.end {
            if loaded != Some(y) {
                let start = y * row_bytes;
                let row = packed.get(start..start + row_bytes).unwrap_or(&[]);
                load_packed_row_words(row, &mut row_words);
                average_packed_1bit_row_words(&row_words, &columns, &mut line);
                loaded = Some(y);
            }
            add_weighted_f32(&mut sums, &line, reach.weight(y));
        }
        out.extend(
            sums.iter()
                .map(|&sum| (sum * scale).clamp(0.0, 255.0).round() as u8),
        );
    }
    out
}

#[inline(always)]
fn bit_at_word(words: &[u64], x: usize) -> f32 {
    let word = words.get(x >> 6).copied().unwrap_or(0);
    f32::from(((word >> (63 - (x & 63))) & 1) as u8)
}

fn average_packed_1bit_row_words(words: &[u64], columns: &[Reach], line: &mut [f32]) {
    for (reach, dst) in columns.iter().zip(line.iter_mut()) {
        if reach.first + 1 >= reach.end {
            *dst = bit_at_word(words, reach.first) * reach.first_weight;
        } else if reach.first + 2 == reach.end {
            *dst = bit_at_word(words, reach.first) * reach.first_weight
                + bit_at_word(words, reach.end - 1) * reach.last_weight;
        } else {
            let interior = count_ones_bit_range_words(words, reach.first + 1, reach.end - 1) as f32;
            *dst = bit_at_word(words, reach.first) * reach.first_weight
                + interior
                + bit_at_word(words, reach.end - 1) * reach.last_weight;
        }
    }
}

/// Vectorization-friendly `sums[i] += weight * line[i]` over 8-float chunks (100% safe Rust).
#[inline]
fn add_weighted_f32(sums: &mut [f32], line: &[f32], weight: f32) {
    let (sum_chunks, sum_rem) = sums.as_chunks_mut::<8>();
    let (line_chunks, line_rem) = line.as_chunks::<8>();
    for (s, l) in sum_chunks.iter_mut().zip(line_chunks) {
        for i in 0..8 {
            s[i] += weight * l[i];
        }
    }
    for (s, l) in sum_rem.iter_mut().zip(line_rem) {
        *s += weight * *l;
    }
}

/// Shrinks interleaved pixels by averaging all source pixels under each new one.
fn shrink<S: Sample>(
    samples: Cow<'_, [S]>,
    (width, height): (usize, usize),
    channels: usize,
    (new_width, new_height): (usize, usize),
) -> Cow<'_, [S]> {
    if (width, height) == (new_width, new_height) {
        return samples;
    }
    let columns = Reach::all(width, new_width);
    let rows = Reach::all(height, new_height);
    let scale = (new_width as f32 / width as f32) * (new_height as f32 / height as f32);
    let mut out = Vec::with_capacity(new_width * new_height * channels);
    let mut line = vec![0.0_f32; new_width * channels];
    let mut sums = line.clone();
    let mut loaded = None;
    for reach in &rows {
        sums.fill(0.0);
        for y in reach.first..reach.end {
            if loaded != Some(y) {
                let start = y * width * channels;
                let row = samples.get(start..start + width * channels).unwrap_or(&[]);
                average_row(row, channels, &columns, &mut line);
                loaded = Some(y);
            }
            add_weighted_f32(&mut sums, &line, reach.weight(y));
        }
        out.extend(sums.iter().map(|sum| S::from_unit(sum * scale)));
    }
    Cow::Owned(out)
}

fn average_row<S: Sample>(row: &[S], channels: usize, columns: &[Reach], line: &mut [f32]) {
    match channels {
        1 => {
            for (reach, out) in columns.iter().zip(line.iter_mut()) {
                let pixels = row.get(reach.first..reach.end).unwrap_or(&[]);
                let mut sum = 0.0_f32;
                if let Some((&first, rest)) = pixels.split_first() {
                    sum += reach.first_weight * first.to_unit();
                    if let Some((&last, middle)) = rest.split_last() {
                        for &sample in middle {
                            sum += sample.to_unit();
                        }
                        sum += reach.last_weight * last.to_unit();
                    }
                }
                *out = sum;
            }
        }
        3 => {
            for (reach, out) in columns.iter().zip(line.as_chunks_mut::<3>().0.iter_mut()) {
                let pixels = row
                    .get(reach.first * 3..reach.end * 3)
                    .unwrap_or(&[])
                    .as_chunks::<3>()
                    .0;
                let mut acc = [0.0_f32; 3];
                if let Some((first, rest)) = pixels.split_first() {
                    for c in 0..3 {
                        acc[c] += reach.first_weight * first[c].to_unit();
                    }
                    if let Some((last, middle)) = rest.split_last() {
                        for pixel in middle {
                            for c in 0..3 {
                                acc[c] += pixel[c].to_unit();
                            }
                        }
                        for c in 0..3 {
                            acc[c] += reach.last_weight * last[c].to_unit();
                        }
                    }
                }
                *out = acc;
            }
        }
        4 => {
            for (reach, out) in columns.iter().zip(line.as_chunks_mut::<4>().0.iter_mut()) {
                let pixels = row
                    .get(reach.first * 4..reach.end * 4)
                    .unwrap_or(&[])
                    .as_chunks::<4>()
                    .0;
                let mut acc = [0.0_f32; 4];
                if let Some((first, rest)) = pixels.split_first() {
                    for c in 0..4 {
                        acc[c] += reach.first_weight * first[c].to_unit();
                    }
                    if let Some((last, middle)) = rest.split_last() {
                        for pixel in middle {
                            for c in 0..4 {
                                acc[c] += pixel[c].to_unit();
                            }
                        }
                        for c in 0..4 {
                            acc[c] += reach.last_weight * last[c].to_unit();
                        }
                    }
                }
                *out = acc;
            }
        }
        _ => {
            for (reach, out) in columns.iter().zip(line.chunks_exact_mut(channels)) {
                out.fill(0.0);
                let pixels = row
                    .get(reach.first * channels..reach.end * channels)
                    .unwrap_or(&[]);
                for (index, pixel) in pixels.chunks_exact(channels).enumerate() {
                    let weight = reach.weight(reach.first + index);
                    for (sum, sample) in out.iter_mut().zip(pixel) {
                        *sum += weight * sample.to_unit();
                    }
                }
            }
        }
    }
}

/// 32.32 fixed-point horizontal stepper for axis-aligned 8-bit image rows.
#[derive(Clone, Copy)]
struct RowDda {
    u: i64,
    step: i64,
}

impl RowDda {
    /// Builds a 32.32 fixed-point stepper for `x0..x0 + count` when step and endpoints stay
    /// safely within `i32` range.
    #[inline(always)]
    fn new(x0: i32, count: usize, a: f64, e: f64, offset: f64, img_w: usize) -> Option<Self> {
        if !a.is_finite() || !e.is_finite() || a.abs() >= DDA_MAX_STEP || img_w > (1 << 29) {
            return None;
        }
        let u0 = (f64::from(x0) + 0.5) * a + e + offset;
        let u_end = (f64::from(x0) + count as f64 + 0.5) * a + e + offset;
        if !u0.is_finite()
            || !u_end.is_finite()
            || u0.abs() >= DDA_MAX_COORD
            || u_end.abs() >= DDA_MAX_COORD
        {
            return None;
        }
        Some(Self {
            u: (u0 * DDA_SCALE).round() as i64,
            step: (a * DDA_SCALE).round() as i64,
        })
    }
}

/// Returns `(v.floor() as usize).min(max)` without calling `libm::floor`.
#[inline(always)]
fn clamp_floor_index(v: f64, max: usize) -> usize {
    if v <= 0.0 || v.is_nan() {
        0
    } else if v >= max as f64 {
        max
    } else {
        v as usize
    }
}

/// Resolves bilinear vertical row indices `(y0, y1)` and 11-bit weight `wy` without `libm::floor`.
#[inline(always)]
fn linear_axis_y(py: f64, max_y: usize) -> (usize, usize, u32) {
    if !py.is_finite() || py <= -1.0 {
        (0, 0, 0)
    } else if py >= max_y as f64 {
        (max_y, max_y, 0)
    } else if max_y < (1 << 29) {
        let top = floor_i32(py);
        let ty = (py - f64::from(top)) as f32;
        let wy = ((ty * LINEAR_ONE as f32 + 0.5) as u32).min(LINEAR_ONE);
        let y0 = top.clamp(0, max_y as i32) as usize;
        let y1 = (top + 1).clamp(0, max_y as i32) as usize;
        (y0, y1, wy)
    } else {
        let top = py.floor();
        let ty = (py - top) as f32;
        let wy = ((ty * LINEAR_ONE as f32 + 0.5) as u32).min(LINEAR_ONE);
        (
            (top as usize).min(max_y),
            ((top + 1.0) as usize).min(max_y),
            wy,
        )
    }
}

/// Axis-aligned 8-bit nearest sampling using a 32.32 fixed-point DDA along `x`.
///
/// When upscaling (`|step| < 0.5`), each source pixel is loaded once and written across its
/// full horizontal run before advancing to the next source column.
#[inline]
fn nearest_row_fp<const DST: usize, const SRC: usize>(
    src_row: &[u8],
    max_x: usize,
    dda: RowDda,
    out: &mut [[u8; DST]],
) {
    let max_x_i64 = max_x as i64;
    let load = |sx: usize| -> [u8; DST] {
        let base = sx * SRC;
        let mut px = [0_u8; DST];
        px.copy_from_slice(&src_row[base..base + DST]);
        px
    };

    let mut u_fp = dda.u;
    let du_fp = dda.step;
    if max_x == 0 || du_fp == 0 {
        let sx = (u_fp >> DDA_FRAC_BITS).clamp(0, max_x_i64) as usize;
        out.fill(load(sx));
        return;
    }

    if du_fp > 0 && du_fp < DDA_HALF_STEP {
        let mut idx = 0;
        while idx < out.len() {
            let sx_i64 = u_fp >> DDA_FRAC_BITS;
            let px = load(sx_i64.clamp(0, max_x_i64) as usize);
            if sx_i64 >= max_x_i64 {
                out[idx..].fill(px);
                break;
            }
            let next_edge = if sx_i64 < 0 {
                1_i64 << DDA_FRAC_BITS
            } else {
                (sx_i64 + 1) << DDA_FRAC_BITS
            };
            while idx < out.len() && u_fp < next_edge {
                out[idx] = px;
                idx += 1;
                u_fp = u_fp.wrapping_add(du_fp);
            }
        }
        return;
    }

    if du_fp < 0 && du_fp > -DDA_HALF_STEP {
        let mut idx = 0;
        while idx < out.len() {
            let sx_i64 = u_fp >> DDA_FRAC_BITS;
            let px = load(sx_i64.clamp(0, max_x_i64) as usize);
            if sx_i64 <= 0 {
                out[idx..].fill(px);
                break;
            }
            let next_edge = sx_i64.min(max_x_i64) << DDA_FRAC_BITS;
            while idx < out.len() && u_fp >= next_edge {
                out[idx] = px;
                idx += 1;
                u_fp = u_fp.wrapping_add(du_fp);
            }
        }
        return;
    }

    for pixel in out {
        let sx = (u_fp >> DDA_FRAC_BITS).clamp(0, max_x_i64) as usize;
        u_fp = u_fp.wrapping_add(du_fp);
        let base = sx * SRC;
        pixel.copy_from_slice(&src_row[base..base + DST]);
    }
}

/// Axis-aligned 8-bit bilinear sampling using a 32.32 fixed-point DDA along `x`.
#[inline]
fn linear_row_fp<const DST: usize, const SRC: usize>(
    row0: &[u8],
    row1: &[u8],
    max_x: usize,
    (iy, wy): (u32, u32),
    dda: RowDda,
    out: &mut [[u8; DST]],
) {
    const FRAC_SHIFT: u32 = DDA_FRAC_BITS - LINEAR_SHIFT;
    const FRAC_ROUND: u64 = 1_u64 << (FRAC_SHIFT - 1);

    let max_x_i64 = max_x as i64;
    let mut u_fp = dda.u;
    let du_fp = dda.step;
    for pixel in out {
        let left = u_fp >> DDA_FRAC_BITS;
        let wx = ((u64::from(u_fp as u32) + FRAC_ROUND) >> FRAC_SHIFT) as u32;
        u_fp = u_fp.wrapping_add(du_fp);
        let ix = LINEAR_ONE - wx;
        let x0_idx = left.clamp(0, max_x_i64) as usize * SRC;
        let x1_idx = (left + 1).clamp(0, max_x_i64) as usize * SRC;
        let w00 = ix * iy;
        let w10 = wx * iy;
        let w01 = ix * wy;
        let w11 = wx * wy;
        let p00 = &row0[x0_idx..x0_idx + DST];
        let p10 = &row0[x1_idx..x1_idx + DST];
        let p01 = &row1[x0_idx..x0_idx + DST];
        let p11 = &row1[x1_idx..x1_idx + DST];
        for c in 0..DST {
            let sum = w00 * u32::from(p00[c])
                + w10 * u32::from(p10[c])
                + w01 * u32::from(p01[c])
                + w11 * u32::from(p11[c]);
            pixel[c] = ((sum + LINEAR_HALF) >> (2 * LINEAR_SHIFT)) as u8;
        }
    }
}

/// General (rotated or sheared) 8-bit bilinear sampling along one destination row.
#[inline]
fn linear_general_8<const DST: usize, const SRC: usize>(
    samples: &[u8],
    (max_x, max_y): (usize, usize),
    row_stride: usize,
    matrix: &Affine,
    (y, x0): (i32, i32),
    out: &mut [[u8; DST]],
) {
    let py_base = f64::from(y) + 0.5;
    for (offset, pixel) in out.iter_mut().enumerate() {
        let x = f64::from(x0) + offset as f64 + 0.5;
        let at = matrix.apply(Vec2::new(x, py_base));
        let (px, py) = (at.x - 0.5, at.y - 0.5);
        let (left, top) = if px.abs() < DDA_MAX_COORD && py.abs() < DDA_MAX_COORD {
            (f64::from(floor_i32(px)), f64::from(floor_i32(py)))
        } else {
            (px.floor(), py.floor())
        };
        let wx = ((((px - left) as f32) * LINEAR_ONE as f32 + 0.5) as u32).min(LINEAR_ONE);
        let wy = ((((py - top) as f32) * LINEAR_ONE as f32 + 0.5) as u32).min(LINEAR_ONE);
        let (ix, iy) = (LINEAR_ONE - wx, LINEAR_ONE - wy);
        let x0_idx = (left as usize).min(max_x) * SRC;
        let x1_idx = ((left + 1.0) as usize).min(max_x) * SRC;
        let y0_off = (top as usize).min(max_y) * row_stride;
        let y1_off = ((top + 1.0) as usize).min(max_y) * row_stride;
        let w00 = ix * iy;
        let w10 = wx * iy;
        let w01 = ix * wy;
        let w11 = wx * wy;
        let p00 = &samples[y0_off + x0_idx..y0_off + x0_idx + DST];
        let p10 = &samples[y0_off + x1_idx..y0_off + x1_idx + DST];
        let p01 = &samples[y1_off + x0_idx..y1_off + x0_idx + DST];
        let p11 = &samples[y1_off + x1_idx..y1_off + x1_idx + DST];
        for c in 0..DST {
            let sum = w00 * u32::from(p00[c])
                + w10 * u32::from(p10[c])
                + w01 * u32::from(p01[c])
                + w11 * u32::from(p11[c]);
            pixel[c] = ((sum + LINEAR_HALF) >> (2 * LINEAR_SHIFT)) as u8;
        }
    }
}

/// Reads an image at any position.
#[derive(Clone)]
struct Sampler {
    image: Arc<Prepared>,
    /// Maps pixels of the page to pixels of the image.
    matrix: Affine,
    filter: ImageFilter,
}

impl Sampler {
    /// Writes 8-bit pixels from `x0` on, with specialized 32.32 fixed-point DDA axis-aligned and
    /// 2x2 bilinear paths.
    fn row_8(&self, y: i32, x0: i32, channels: usize, out: &mut [u8]) {
        if channels == 0 || out.is_empty() {
            return;
        }
        let samples = u8::of(&self.image.samples);
        let img_w = self.image.width;
        let img_h = self.image.height;
        let img_ch = self.image.channels;
        let row_stride = img_w.saturating_mul(img_ch);
        if samples.is_empty()
            || img_w == 0
            || img_h == 0
            || row_stride == 0
            || samples.len() < img_h.saturating_mul(row_stride)
        {
            out.fill(0);
            return;
        }
        let n_px = out.len() / channels;
        if n_px == 0 {
            return;
        }
        let center = |x: i32| {
            self.matrix
                .apply(Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5))
        };
        if self.filter == ImageFilter::Nearest && self.matrix.a == 1.0 && self.matrix.b == 0.0 {
            let start = center(x0);
            if start.x >= 0.0 && start.y >= 0.0 && start.y < img_h as f64 {
                let sx = start.x as usize;
                let sy = start.y as usize;
                if sx + n_px <= img_w {
                    if channels == img_ch {
                        let first = (sy * img_w + sx) * channels;
                        if let Some(source) = samples.get(first..first + out.len()) {
                            out.copy_from_slice(source);
                            return;
                        }
                    } else if channels == 3 && img_ch == 4 {
                        let first = (sy * img_w + sx) * 4;
                        if let Some(source) = samples.get(first..first + n_px * 4) {
                            for (dst, src) in out
                                .as_chunks_mut::<3>()
                                .0
                                .iter_mut()
                                .zip(source.as_chunks::<4>().0)
                            {
                                dst[0] = src[0];
                                dst[1] = src[1];
                                dst[2] = src[2];
                            }
                            return;
                        }
                    }
                }
            }
        }
        let axis_aligned = self.matrix.b == 0.0 && self.matrix.c == 0.0;
        let max_x = img_w - 1;
        let max_y = img_h - 1;

        if axis_aligned {
            let at_y = (f64::from(y) + 0.5) * self.matrix.d + self.matrix.f;
            let a = self.matrix.a;
            let e = self.matrix.e;
            match self.filter {
                ImageFilter::Nearest => {
                    let sy = clamp_floor_index(at_y, max_y);
                    let src_row = &samples[sy * row_stride..(sy + 1) * row_stride];
                    if let Some(dda) = RowDda::new(x0, n_px, a, e, 0.0, img_w) {
                        match (channels, img_ch) {
                            (4, 4) => nearest_row_fp::<4, 4>(
                                src_row,
                                max_x,
                                dda,
                                out.as_chunks_mut::<4>().0,
                            ),
                            (3, 4) => nearest_row_fp::<3, 4>(
                                src_row,
                                max_x,
                                dda,
                                out.as_chunks_mut::<3>().0,
                            ),
                            (3, 3) => nearest_row_fp::<3, 3>(
                                src_row,
                                max_x,
                                dda,
                                out.as_chunks_mut::<3>().0,
                            ),
                            (1, 1) => nearest_row_fp::<1, 1>(
                                src_row,
                                max_x,
                                dda,
                                out.as_chunks_mut::<1>().0,
                            ),
                            _ => {
                                let max_x_i64 = max_x as i64;
                                let copy_ch = channels.min(img_ch);
                                let mut u_fp = dda.u;
                                for pixel in out.chunks_exact_mut(channels) {
                                    let sx = (u_fp >> DDA_FRAC_BITS).clamp(0, max_x_i64) as usize;
                                    u_fp = u_fp.wrapping_add(dda.step);
                                    let base = sx * img_ch;
                                    pixel[..copy_ch]
                                        .copy_from_slice(&src_row[base..base + copy_ch]);
                                    if copy_ch < channels {
                                        pixel[copy_ch..].fill(0);
                                    }
                                }
                            }
                        }
                        return;
                    }
                    let copy_ch = channels.min(img_ch);
                    for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
                        let sx = clamp_floor_index((f64::from(x) + 0.5) * a + e, max_x);
                        let base = sx * img_ch;
                        pixel[..copy_ch].copy_from_slice(&src_row[base..base + copy_ch]);
                        if copy_ch < channels {
                            pixel[copy_ch..].fill(0);
                        }
                    }
                    return;
                }
                ImageFilter::Linear => {
                    let (y0, y1, wy) = linear_axis_y(at_y - 0.5, max_y);
                    let iy = LINEAR_ONE - wy;
                    let row0 = &samples[y0 * row_stride..(y0 + 1) * row_stride];
                    let row1 = &samples[y1 * row_stride..(y1 + 1) * row_stride];
                    if let Some(dda) = RowDda::new(x0, n_px, a, e, -0.5, img_w) {
                        match (channels, img_ch) {
                            (4, 4) => linear_row_fp::<4, 4>(
                                row0,
                                row1,
                                max_x,
                                (iy, wy),
                                dda,
                                out.as_chunks_mut::<4>().0,
                            ),
                            (3, 4) => linear_row_fp::<3, 4>(
                                row0,
                                row1,
                                max_x,
                                (iy, wy),
                                dda,
                                out.as_chunks_mut::<3>().0,
                            ),
                            (3, 3) => linear_row_fp::<3, 3>(
                                row0,
                                row1,
                                max_x,
                                (iy, wy),
                                dda,
                                out.as_chunks_mut::<3>().0,
                            ),
                            (1, 1) => linear_row_fp::<1, 1>(
                                row0,
                                row1,
                                max_x,
                                (iy, wy),
                                dda,
                                out.as_chunks_mut::<1>().0,
                            ),
                            _ => {
                                const FRAC_SHIFT: u32 = DDA_FRAC_BITS - LINEAR_SHIFT;
                                const FRAC_ROUND: u64 = 1_u64 << (FRAC_SHIFT - 1);
                                let max_x_i64 = max_x as i64;
                                let copy_ch = channels.min(img_ch);
                                let mut u_fp = dda.u;
                                for pixel in out.chunks_exact_mut(channels) {
                                    let left = u_fp >> DDA_FRAC_BITS;
                                    let wx = ((u64::from(u_fp as u32) + FRAC_ROUND) >> FRAC_SHIFT)
                                        as u32;
                                    u_fp = u_fp.wrapping_add(dda.step);
                                    let ix = LINEAR_ONE - wx;
                                    let x0_idx = left.clamp(0, max_x_i64) as usize * img_ch;
                                    let x1_idx = (left + 1).clamp(0, max_x_i64) as usize * img_ch;
                                    let w00 = ix * iy;
                                    let w10 = wx * iy;
                                    let w01 = ix * wy;
                                    let w11 = wx * wy;
                                    let p00 = &row0[x0_idx..x0_idx + copy_ch];
                                    let p10 = &row0[x1_idx..x1_idx + copy_ch];
                                    let p01 = &row1[x0_idx..x0_idx + copy_ch];
                                    let p11 = &row1[x1_idx..x1_idx + copy_ch];
                                    for (c, sample) in pixel.iter_mut().take(copy_ch).enumerate() {
                                        let sum = w00 * u32::from(p00[c])
                                            + w10 * u32::from(p10[c])
                                            + w01 * u32::from(p01[c])
                                            + w11 * u32::from(p11[c]);
                                        *sample = ((sum + LINEAR_HALF) >> (2 * LINEAR_SHIFT)) as u8;
                                    }
                                    if copy_ch < channels {
                                        pixel[copy_ch..].fill(0);
                                    }
                                }
                            }
                        }
                        return;
                    }
                    let copy_ch = channels.min(img_ch);
                    for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
                        let px = (f64::from(x) + 0.5) * a + e - 0.5;
                        let left = px.floor();
                        let wx = ((((px - left) as f32) * LINEAR_ONE as f32 + 0.5) as u32)
                            .min(LINEAR_ONE);
                        let ix = LINEAR_ONE - wx;
                        let x0_idx = (left as usize).min(max_x) * img_ch;
                        let x1_idx = ((left + 1.0) as usize).min(max_x) * img_ch;
                        let w00 = ix * iy;
                        let w10 = wx * iy;
                        let w01 = ix * wy;
                        let w11 = wx * wy;
                        let p00 = &row0[x0_idx..x0_idx + copy_ch];
                        let p10 = &row0[x1_idx..x1_idx + copy_ch];
                        let p01 = &row1[x0_idx..x0_idx + copy_ch];
                        let p11 = &row1[x1_idx..x1_idx + copy_ch];
                        for (c, sample) in pixel.iter_mut().take(copy_ch).enumerate() {
                            let sum = w00 * u32::from(p00[c])
                                + w10 * u32::from(p10[c])
                                + w01 * u32::from(p01[c])
                                + w11 * u32::from(p11[c]);
                            *sample = ((sum + LINEAR_HALF) >> (2 * LINEAR_SHIFT)) as u8;
                        }
                        if copy_ch < channels {
                            pixel[copy_ch..].fill(0);
                        }
                    }
                    return;
                }
                ImageFilter::Cubic => {}
            }
        }

        if self.filter == ImageFilter::Linear {
            match (channels, img_ch) {
                (4, 4) => {
                    linear_general_8::<4, 4>(
                        samples,
                        (max_x, max_y),
                        row_stride,
                        &self.matrix,
                        (y, x0),
                        out.as_chunks_mut::<4>().0,
                    );
                    return;
                }
                (3, 4) => {
                    linear_general_8::<3, 4>(
                        samples,
                        (max_x, max_y),
                        row_stride,
                        &self.matrix,
                        (y, x0),
                        out.as_chunks_mut::<3>().0,
                    );
                    return;
                }
                (3, 3) => {
                    linear_general_8::<3, 3>(
                        samples,
                        (max_x, max_y),
                        row_stride,
                        &self.matrix,
                        (y, x0),
                        out.as_chunks_mut::<3>().0,
                    );
                    return;
                }
                _ => {}
            }
        }
        self.row(y, x0, channels, out);
    }

    /// Writes the pixels from `x0` on; only the first `channels` samples of each are written.
    fn row<S: Sample>(&self, y: i32, x0: i32, channels: usize, out: &mut [S]) {
        if channels == 0 || out.is_empty() {
            return;
        }
        let samples = S::of(&self.image.samples);
        if samples.is_empty() || self.image.width == 0 || self.image.height == 0 {
            out.fill(S::default());
            return;
        }
        let center = |x: i32| {
            self.matrix
                .apply(Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5))
        };
        let is_copy = self.filter == ImageFilter::Nearest
            && self.matrix.a == 1.0
            && self.matrix.b == 0.0
            && channels == self.image.channels;
        if is_copy {
            let start = center(x0);
            if start.x >= 0.0 && start.y >= 0.0 && start.y < self.image.height as f64 {
                let first = start.y as usize * self.image.width + start.x as usize;
                let source = samples.get(first * channels..first * channels + out.len());
                let fits = start.x as usize + out.len() / channels <= self.image.width;
                if let (Some(source), true) = (source, fits) {
                    out.copy_from_slice(source);
                    return;
                }
            }
        }
        if self.filter == ImageFilter::Nearest
            && self.matrix.b == 0.0
            && self.matrix.c == 0.0
            && samples.len() >= self.image.width * self.image.height * self.image.channels
        {
            let at_y = (f64::from(y) + 0.5) * self.matrix.d + self.matrix.f;
            let sy = clamp_floor_index(at_y, self.image.height - 1);
            let img_ch = self.image.channels;
            let row_stride = self.image.width * img_ch;
            let src_row = &samples[sy * row_stride..(sy + 1) * row_stride];
            let max_x = self.image.width - 1;
            let copy_ch = channels.min(img_ch);
            for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
                let sx =
                    clamp_floor_index((f64::from(x) + 0.5) * self.matrix.a + self.matrix.e, max_x);
                let base = sx * img_ch;
                pixel[..copy_ch].copy_from_slice(&src_row[base..base + copy_ch]);
                if copy_ch < channels {
                    pixel[copy_ch..].fill(S::default());
                }
            }
            return;
        }
        for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
            let at = center(x);
            match self.filter {
                ImageFilter::Nearest => {
                    let from = self.pixel(samples, at.x.floor(), at.y.floor());
                    let copy_ch = pixel.len().min(from.len());
                    pixel[..copy_ch].copy_from_slice(&from[..copy_ch]);
                    if copy_ch < pixel.len() {
                        pixel[copy_ch..].fill(S::default());
                    }
                }
                ImageFilter::Linear => self.mix_linear(samples, at, pixel),
                ImageFilter::Cubic => self.mix(samples, at, pixel, -1.0, cubic_weights),
            }
        }
    }

    /// 2x2 bilinear interpolation for arbitrary depth and channel count.
    fn mix_linear<S: Sample>(&self, samples: &[S], at: Vec2, out: &mut [S]) {
        let (x, y) = (at.x - 0.5, at.y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let tx = (x - left) as f32;
        let ty = (y - top) as f32;
        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;
        let p00 = self.pixel(samples, left, top);
        let p10 = self.pixel(samples, left + 1.0, top);
        let p01 = self.pixel(samples, left, top + 1.0);
        let p11 = self.pixel(samples, left + 1.0, top + 1.0);
        let count = p00.len().min(p10.len()).min(p01.len()).min(p11.len());
        for (channel, sample) in out.iter_mut().take(count).enumerate() {
            let sum = p00[channel].to_unit() * w00
                + p10[channel].to_unit() * w10
                + p01[channel].to_unit() * w01
                + p11[channel].to_unit() * w11;
            *sample = S::from_unit(sum);
        }
        if out.len() == self.image.channels
            && let Some((alpha, colors)) = out.split_last_mut()
        {
            for color in colors {
                if color.to_u16() > alpha.to_u16() {
                    *color = *alpha;
                }
            }
        }
    }

    /// The nearest pixel to a position in whole pixels.
    fn pixel<'a, S>(&self, samples: &'a [S], x: f64, y: f64) -> &'a [S] {
        // Casts turn negative numbers into 0.
        let x = (x as usize).min(self.image.width - 1);
        let y = (y as usize).min(self.image.height - 1);
        let start = (y * self.image.width + x) * self.image.channels;
        samples
            .get(start..start + self.image.channels)
            .unwrap_or(&[])
    }

    /// Mixes the pixels around a position, starting `offset` pixels from the one before it.
    fn mix<S: Sample>(
        &self,
        samples: &[S],
        at: Vec2,
        out: &mut [S],
        offset: f64,
        weights: impl Fn(f32) -> [f32; 4],
    ) {
        let (x, y) = (at.x - 0.5, at.y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let across = weights((x - left) as f32);
        let down = weights((y - top) as f32);
        let mut row_index = offset;
        // Colors may not exceed alpha, which is the last sample.
        let mut pixels: [&[S]; 16] = [&[]; 16];
        let mut factors = [0.0_f32; 16];
        for (row, down) in down.into_iter().enumerate() {
            let mut column_index = offset;
            for (column, across) in across.into_iter().enumerate() {
                let factor = across * down;
                if factor != 0.0 {
                    let index = row * 4 + column;
                    pixels[index] = self.pixel(samples, left + column_index, top + row_index);
                    factors[index] = factor;
                }
                column_index += 1.0;
            }
            row_index += 1.0;
        }
        for (channel, sample) in out.iter_mut().enumerate() {
            let mut sum = 0.0;
            for (pixel, factor) in pixels.iter().zip(factors) {
                if let Some(value) = pixel.get(channel) {
                    sum += value.to_unit() * factor;
                }
            }
            *sample = S::from_unit(sum);
        }
        if out.len() == self.image.channels
            && let Some((alpha, colors)) = out.split_last_mut()
        {
            for color in colors {
                if color.to_u16() > alpha.to_u16() {
                    *color = *alpha;
                }
            }
        }
    }
}

/// Catmull-Rom weights for the pixels at -1, 0, 1, and 2.
fn cubic_weights(t: f32) -> [f32; 4] {
    [
        ((-0.5 * t + 1.0) * t - 0.5) * t,
        (1.5 * t - 2.5) * t * t + 1.0,
        ((-1.5 * t + 2.0) * t + 0.5) * t,
        (0.5 * t - 0.5) * t * t,
    ]
}

/// Row-level sampler for 8-bit stencil masks without RLE coverage encoding.
pub(crate) struct StencilSampler(Sampler);

impl StencilSampler {
    /// Returns a zero-copy slice directly into the prepared 8-bit stencil when placement is
    /// exact 1:1 axis-aligned, avoiding a per-row copy.
    #[inline]
    pub(crate) fn direct_row_8(&self, y: i32, x0: i32, len: usize) -> Option<&[u8]> {
        let s = &self.0;
        if s.filter != ImageFilter::Nearest
            || s.matrix.a != 1.0
            || s.matrix.b != 0.0
            || s.image.channels != 1
        {
            return None;
        }
        let samples = u8::of(&s.image.samples);
        let start = s
            .matrix
            .apply(Vec2::new(f64::from(x0) + 0.5, f64::from(y) + 0.5));
        if start.x < 0.0 || start.y < 0.0 || start.y >= s.image.height as f64 {
            return None;
        }
        let sx = start.x as usize;
        let sy = start.y as usize;
        if sx + len > s.image.width {
            return None;
        }
        let first = sy * s.image.width + sx;
        samples.get(first..first + len)
    }

    /// Writes one 8-bit coverage row starting at `x0`.
    #[inline]
    pub(crate) fn row_8(&self, y: i32, x0: i32, out: &mut [u8]) {
        self.0.row_8(y, x0, 1, out);
    }
}

/// Paints an image with colors.
pub(crate) struct ImageRows {
    colors: Sampler,
    mask: Option<Sampler>,
    alpha: f32,
    opacity: Vec<u8>,
}

impl RowSource for ImageRows {
    fn fill(&mut self, y: i32, x0: i32, _x1: i32, out: &mut RowBuffer) {
        match &mut out.samples {
            Samples::Eight(samples) => self.fill_in_8(y, x0, samples),
            Samples::Sixteen(samples) => self.fill_in_16(y, x0, samples),
        }
    }
}

impl ImageRows {
    /// Whether this image produces fully opaque 8-bit RGB pixels with no soft mask or global
    /// alpha attenuation, allowing direct writes into an opaque 3-channel RGB8 pixmap.
    pub(crate) fn is_opaque_rgb8(&self) -> bool {
        self.mask.is_none()
            && u8::from_unit(self.alpha) == u8::MAX
            && self.colors.image.is_opaque
            && self.colors.image.channels == 4
            && self.colors.image.samples.depth() == Depth::Eight
    }

    /// Writes one opaque 8-bit RGB row directly into `out`, starting at `x0`.
    pub(crate) fn sample_opaque_rgb8_row(&self, y: i32, x0: i32, out: &mut [u8]) {
        self.colors.row_8(y, x0, 3, out);
    }

    /// Writes one opaque 8-bit RGBA row (`[R, G, B, 255]`) directly into `out`, starting at `x0`.
    pub(crate) fn sample_opaque_rgba8_row(&self, y: i32, x0: i32, out: &mut [u8]) {
        self.colors.row_8(y, x0, 4, out);
    }

    fn fill_in_8(&mut self, y: i32, x0: i32, out: &mut [u8]) {
        let channels = self.colors.image.channels;
        self.colors.row_8(y, x0, channels, out);
        self.apply_mask_and_alpha(y, x0, channels, out);
    }

    fn fill_in_16(&mut self, y: i32, x0: i32, out: &mut [u16]) {
        let channels = self.colors.image.channels;
        self.colors.row(y, x0, channels, out);
        self.apply_mask_and_alpha(y, x0, channels, out);
    }

    fn apply_mask_and_alpha<S: Sample>(&mut self, y: i32, x0: i32, channels: usize, out: &mut [S]) {
        let alpha = S::from_unit(self.alpha);
        if let Some(mask) = &self.mask {
            self.opacity.resize(out.len() / channels, 0);
            mask.row_8(y, x0, 1, &mut self.opacity);
            for (pixel, &opacity) in out.chunks_exact_mut(channels).zip(&self.opacity) {
                let opacity = S::from_u8(opacity).mul(alpha);
                for sample in pixel {
                    *sample = sample.mul(opacity);
                }
            }
        } else if alpha != S::MAX {
            for sample in out {
                *sample = sample.mul(alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rupdf_color::Separations;
    use rupdf_core::CancelToken;
    use rupdf_display::{ImageKind, ImageSource};

    use super::*;

    struct Fixed(Raster);

    impl ImageSource for Fixed {
        fn decode(
            &self,
            _: ImageRequest,
            _: &CancelToken,
        ) -> Result<Arc<Raster>, ImageSourceError> {
            Ok(Arc::new(self.0.clone()))
        }
    }

    fn gray(width: u32, height: u32, samples: &[u8]) -> Image {
        let raster = Raster {
            width,
            height,
            components: 1,
            has_alpha: false,
            samples: RasterSamples::Eight(samples.to_vec()),
        };
        let kind = ImageKind::Color(ColorSpace::device_gray());
        Image::new((width, height), 8, kind, Arc::new(Fixed(raster)))
    }

    fn draw(image: &Image, matrix: Matrix, window: IntRect) -> Vec<u8> {
        let options = RenderOptions::default();
        let cache = RenderCache::new(1 << 20);
        let loader = Loader {
            options: &options,
            cache: &cache,
            depth: Depth::Eight,
        };
        let space = ColorSpace::device_gray();
        let inks = Inks::new(&space, Separations::new()).expect("gray");
        let params = ColorParams::default();
        let conversion = Conversion {
            inks: &inks,
            source: space.clone(),
            params,
            link: inks.link(&space, params).expect("gray"),
        };
        let placement = Placement::new(matrix, Some(ImageFit::Cover)).expect("visible");
        let mut rows = loader
            .colors(image, &placement, 1.0, &conversion)
            .expect("decodes")
            .expect("not flat");
        let mut out = Vec::new();
        for y in window.y0..window.y1 {
            let mut buffer = RowBuffer::new(Depth::Eight);
            buffer.samples.ensure_len(window.width() as usize * 2);
            rows.fill(y, window.x0, window.x1, &mut buffer);
            out.extend(
                u8::of(&buffer.samples)
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pixel| pixel[0]),
            );
        }
        out
    }

    /// Draws upright into `width` by `height` pixels.
    fn upright(width: f32, height: f32) -> Matrix {
        Matrix::new(width, 0.0, 0.0, -height, 0.0, height)
    }

    #[test]
    fn images_of_the_same_size_are_copied() {
        let image = gray(2, 2, &[1, 2, 3, 4]);
        let window = IntRect::new(0, 0, 2, 2);
        assert_eq!(draw(&image, upright(2.0, 2.0), window), [1, 2, 3, 4]);
        let mirrored = Matrix::new(-2.0, 0.0, 0.0, -2.0, 2.0, 2.0);
        assert_eq!(draw(&image, mirrored, window), [2, 1, 4, 3]);
        let flipped = Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0);
        assert_eq!(draw(&image, flipped, window), [3, 4, 1, 2]);
        // A quarter turn clockwise: the left column becomes the top row.
        let turned = Matrix::new(0.0, 2.0, 2.0, 0.0, 0.0, 0.0);
        assert_eq!(draw(&image, turned, window), [3, 1, 4, 2]);
    }

    #[test]
    fn shrinking_averages_every_pixel() {
        let image = gray(4, 2, &[0, 100, 10, 30, 200, 100, 50, 70]);
        assert_eq!(
            draw(&image, upright(2.0, 1.0), IntRect::new(0, 0, 2, 1)),
            [100, 40]
        );
        let uneven = gray(3, 1, &[30, 60, 90]);
        assert_eq!(
            draw(&uneven, upright(2.0, 1.0), IntRect::new(0, 0, 2, 1)),
            [40, 80]
        );
    }

    #[test]
    fn enlarging_is_smooth_up_to_a_point() {
        let image = gray(2, 1, &[0, 100]);
        assert_eq!(
            draw(&image, upright(4.0, 1.0), IntRect::new(0, 0, 4, 1)),
            [0, 25, 75, 100]
        );
        let sharp = image.with_interpolation(Interpolation::Nearest);
        assert_eq!(
            draw(&sharp, upright(4.0, 1.0), IntRect::new(0, 0, 4, 1)),
            [0, 0, 100, 100]
        );
    }

    #[test]
    fn cubic_weights_add_up_to_one() {
        for step in 0..=10_u8 {
            let sum: f32 = cubic_weights(f32::from(step) / 10.0).iter().sum();
            assert!((sum - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_matte_is_taken_out() {
        let mask = gray(1, 1, &[128]);
        // Color 200 blended with a matte of 0 at half opacity.
        let image = gray(1, 1, &[100]).with_soft_mask(mask, Some(Arc::new([0.0])));
        let got = draw(&image, upright(1.0, 1.0), IntRect::new(0, 0, 1, 1));
        // The result is premultiplied again.
        assert!(got[0].abs_diff(100) <= 1, "{got:?}");
    }

    #[test]
    fn tiled_images_share_their_borders() {
        let place = |x0: f32, x1: f32| {
            let matrix = Matrix::new(x1 - x0, 0.0, 0.0, 5.0, x0, 0.0);
            Placement::new(matrix, Some(ImageFit::Tiled))
                .and_then(|placement| placement.rect)
                .map(|rect| (rect.x0, rect.x1))
        };
        assert_eq!(place(0.0, 3.4), Some((0, 3)));
        assert_eq!(place(3.4, 6.7), Some((3, 7)));
        assert_eq!(place(3.1, 3.2), None);
    }

    #[test]
    fn missing_samples_are_an_error() {
        let options = RenderOptions::default();
        let cache = RenderCache::new(0);
        let loader = Loader {
            options: &options,
            cache: &cache,
            depth: Depth::Eight,
        };
        assert!(loader.mask(&gray(9, 9, &[1, 2]), (9, 9)).is_err());
    }

    #[test]
    fn oversized_source_dimensions_are_rejected_before_decoding_or_scaling() {
        struct PanicOnDecode;

        impl ImageSource for PanicOnDecode {
            fn decode(
                &self,
                _: ImageRequest,
                _: &CancelToken,
            ) -> Result<Arc<Raster>, ImageSourceError> {
                panic!("decoder must not be called for a 60,000x60,000 image bomb");
            }
        }

        let options = RenderOptions::default();
        let cache = RenderCache::new(0);
        let loader = Loader {
            options: &options,
            cache: &cache,
            depth: Depth::Eight,
        };

        // 1-bit 60,000x60,000 stencil (3.6B pixels) even when downscaled to 64x64.
        let stencil_bomb = Image::new(
            (60_000, 60_000),
            1,
            ImageKind::Stencil,
            Arc::new(PanicOnDecode),
        );
        assert_eq!(
            loader.mask(&stencil_bomb, (64, 64)).err(),
            Some(ImageSourceError::Codec(CodecError::LimitExceeded))
        );

        // 8-bit RGB 60,000x60,000 image even when rendered at a small size (high reduce).
        let rgb_bomb = Image::new(
            (60_000, 60_000),
            8,
            ImageKind::Color(ColorSpace::device_rgb()),
            Arc::new(PanicOnDecode),
        );
        let err = loader
            .decode(&rgb_bomb, MAX_REDUCE)
            .expect_err("60,000x60,000 RGB image must fail before decode");
        assert_eq!(err, ImageSourceError::Codec(CodecError::LimitExceeded));

        // Respects tightened limits.max_bitmap on smaller pixel counts too.
        let mut tight_options = RenderOptions::default();
        tight_options.limits.max_bitmap = 1 << 20; // 1 MiB
        let tight_loader = Loader {
            options: &tight_options,
            cache: &cache,
            depth: Depth::Eight,
        };
        let medium_rgb = Image::new(
            (2_000, 2_000), // 12 MiB raw > 2 * 1 MiB limit even with reduction
            8,
            ImageKind::Color(ColorSpace::device_rgb()),
            Arc::new(PanicOnDecode),
        );
        let err = tight_loader
            .decode(&medium_rgb, 3)
            .expect_err("image exceeding 2x max_bitmap must fail before decode");
        assert_eq!(err, ImageSourceError::Codec(CodecError::LimitExceeded));
    }

    #[test]
    fn automatic_interpolation_switches_to_nearest_at_sharp_threshold() {
        let continuous = gray(2, 1, &[0, 100]);
        // 4x enlargement is below SHARP_FROM (6.0), so Automatic stays smooth.
        let smooth_4x = draw(&continuous, upright(8.0, 1.0), IntRect::new(0, 0, 8, 1));
        assert!(
            smooth_4x.iter().any(|&v| v > 0 && v < 100),
            "expected smooth interpolation at 4x, got {smooth_4x:?}"
        );
        // 7x enlargement meets SHARP_FROM (6.0) and switches to Nearest.
        let sharp_7x = draw(&continuous, upright(14.0, 1.0), IntRect::new(0, 0, 14, 1));
        assert!(
            sharp_7x.iter().all(|&v| v == 0 || v == 100),
            "expected nearest interpolation at 7x, got {sharp_7x:?}"
        );

        // 1-bit bilevel image also switches to Nearest at 7x (>= SHARP_FROM = 6.0).
        let bilevel_raster = Raster {
            width: 2,
            height: 1,
            components: 1,
            has_alpha: false,
            samples: RasterSamples::Eight(vec![0, 255]),
        };
        let bilevel = Image::new(
            (2, 1),
            1,
            ImageKind::Color(ColorSpace::device_gray()),
            Arc::new(Fixed(bilevel_raster)),
        );
        let sharp_bilevel_7x = draw(&bilevel, upright(14.0, 1.0), IntRect::new(0, 0, 14, 1));
        assert!(
            sharp_bilevel_7x.iter().all(|&v| v == 0 || v == 255),
            "expected nearest interpolation for 1-bit image at 7x, got {sharp_bilevel_7x:?}"
        );

        // Explicit Interpolation::Nearest and Interpolation::Smooth override automatic thresholds.
        let explicit_nearest = continuous
            .clone()
            .with_interpolation(Interpolation::Nearest);
        let nearest_4x = draw(
            &explicit_nearest,
            upright(8.0, 1.0),
            IntRect::new(0, 0, 8, 1),
        );
        assert!(nearest_4x.iter().all(|&v| v == 0 || v == 100));

        let explicit_smooth = continuous.with_interpolation(Interpolation::Smooth);
        let smooth_7x = draw(
            &explicit_smooth,
            upright(14.0, 1.0),
            IntRect::new(0, 0, 14, 1),
        );
        assert!(smooth_7x.iter().any(|&v| v > 0 && v < 100));
    }

    fn ref_nearest_row_8(
        samples: &[u8],
        (img_w, img_h, img_ch): (usize, usize, usize),
        matrix: Affine,
        (y, x0): (i32, i32),
        channels: usize,
        out: &mut [u8],
    ) {
        let row_stride = img_w * img_ch;
        let max_x = img_w - 1;
        let max_y = img_h - 1;
        let at_y = (f64::from(y) + 0.5) * matrix.d + matrix.f;
        let sy = (at_y.floor() as usize).min(max_y);
        let src_row = &samples[sy * row_stride..(sy + 1) * row_stride];
        let copy_ch = channels.min(img_ch);
        for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
            let sx = (((f64::from(x) + 0.5) * matrix.a + matrix.e).floor() as usize).min(max_x);
            let base = sx * img_ch;
            pixel[..copy_ch].copy_from_slice(&src_row[base..base + copy_ch]);
        }
    }

    fn ref_linear_row_8(
        samples: &[u8],
        (img_w, img_h, img_ch): (usize, usize, usize),
        matrix: Affine,
        (y, x0): (i32, i32),
        channels: usize,
        out: &mut [u8],
    ) {
        let row_stride = img_w * img_ch;
        let max_x = img_w - 1;
        let max_y = img_h - 1;
        let at_y = (f64::from(y) + 0.5) * matrix.d + matrix.f;
        let py = at_y - 0.5;
        let top = py.floor();
        let wy = ((((py - top) as f32) * LINEAR_ONE as f32 + 0.5) as u32).min(LINEAR_ONE);
        let iy = LINEAR_ONE - wy;
        let y0 = (top as usize).min(max_y);
        let y1 = ((top + 1.0) as usize).min(max_y);
        let row0 = &samples[y0 * row_stride..(y0 + 1) * row_stride];
        let row1 = &samples[y1 * row_stride..(y1 + 1) * row_stride];
        let copy_ch = channels.min(img_ch);
        for (x, pixel) in (x0..).zip(out.chunks_exact_mut(channels)) {
            let px = (f64::from(x) + 0.5) * matrix.a + matrix.e - 0.5;
            let left = px.floor();
            let wx = ((((px - left) as f32) * LINEAR_ONE as f32 + 0.5) as u32).min(LINEAR_ONE);
            let ix = LINEAR_ONE - wx;
            let x0_idx = (left as usize).min(max_x) * img_ch;
            let x1_idx = ((left + 1.0) as usize).min(max_x) * img_ch;
            let w00 = ix * iy;
            let w10 = wx * iy;
            let w01 = ix * wy;
            let w11 = wx * wy;
            let p00 = &row0[x0_idx..x0_idx + copy_ch];
            let p10 = &row0[x1_idx..x1_idx + copy_ch];
            let p01 = &row1[x0_idx..x0_idx + copy_ch];
            let p11 = &row1[x1_idx..x1_idx + copy_ch];
            for (c, sample) in pixel.iter_mut().take(copy_ch).enumerate() {
                let sum = w00 * u32::from(p00[c])
                    + w10 * u32::from(p10[c])
                    + w01 * u32::from(p01[c])
                    + w11 * u32::from(p11[c]);
                *sample = ((sum + LINEAR_HALF) >> (2 * LINEAR_SHIFT)) as u8;
            }
        }
    }

    #[test]
    fn dda_row_8_matches_f64_reference_across_scales_flips_and_offsets() {
        let (img_w, img_h) = (16_usize, 8_usize);
        let cases = [
            // (a, e, d, f, x0, y)
            (1.0, 0.0, 1.0, 0.0, 0, 2),         // 1:1 copy
            (0.25, 0.0, 0.5, 0.0, 0, 3),        // dyadic upscale
            (0.125, 0.375, 0.25, 0.125, -4, 5), // upscale + fractional offset + negative x0
            (0.3, 0.0, 0.7, 0.25, 0, 1),        // non-dyadic upscale
            (1.5, 0.25, 1.25, 0.5, 0, 2),       // dyadic downscale + fractional offset
            (2.3, 0.125, 1.7, 0.375, -2, 1),    // non-dyadic downscale + negative x0
            (-0.25, 12.5, -0.5, 6.25, -3, 2),   // flipped upscale + clamping
            (-0.3, 10.125, -0.7, 5.5, 0, 1),    // flipped non-dyadic upscale
            (-1.75, 20.375, -1.25, 9.0, -2, 2), // flipped downscale + fractional offset
            (0.0, 3.25, 0.0, 2.75, 0, 0),       // degenerate zero step
        ];
        let dummy = gray(1, 1, &[0]);

        for (channels, img_ch) in [(4_usize, 4_usize), (3, 4), (3, 3), (1, 1), (2, 2)] {
            let mut raw = Vec::with_capacity(img_w * img_h * img_ch);
            for y in 0..img_h {
                for x in 0..img_w {
                    for c in 0..img_ch {
                        let v = if c + 1 == img_ch && img_ch == 4 {
                            255_u8
                        } else {
                            ((x * 17 + y * 31 + c * 53 + 7) % 256) as u8
                        };
                        raw.push(v);
                    }
                }
            }
            let prepared = Arc::new(Prepared {
                width: img_w,
                height: img_h,
                channels: img_ch,
                is_opaque: true,
                samples: Samples::Eight(raw.clone()),
                _image: dummy.clone(),
            });

            for filter in [ImageFilter::Nearest, ImageFilter::Linear] {
                for &(a, e, d, f, x0, y) in &cases {
                    let matrix = Affine {
                        a,
                        b: 0.0,
                        c: 0.0,
                        d,
                        e,
                        f,
                    };
                    let sampler = Sampler {
                        image: Arc::clone(&prepared),
                        matrix,
                        filter,
                    };
                    let width = if a == 1.0 && e == 0.0 {
                        img_w - 2
                    } else {
                        40_usize
                    };
                    let mut got = vec![0xCC_u8; width * channels];
                    let mut want = vec![0_u8; width * channels];
                    sampler.row_8(y, x0, channels, &mut got);
                    match filter {
                        ImageFilter::Nearest => {
                            ref_nearest_row_8(
                                &raw,
                                (img_w, img_h, img_ch),
                                matrix,
                                (y, x0),
                                channels,
                                &mut want,
                            );
                        }
                        ImageFilter::Linear => {
                            ref_linear_row_8(
                                &raw,
                                (img_w, img_h, img_ch),
                                matrix,
                                (y, x0),
                                channels,
                                &mut want,
                            );
                        }
                        ImageFilter::Cubic => unreachable!(),
                    }
                    assert_eq!(
                        got, want,
                        "mismatch for filter={filter:?}, ch=({channels},{img_ch}), \
                         a={a}, e={e}, d={d}, f={f}, x0={x0}, y={y}"
                    );
                }
            }
        }
    }

    #[test]
    fn shrink_packed_1bit_matches_expanded_byte_shrink_across_ratios() {
        let cases: [((usize, usize), (usize, usize)); 4] = [
            ((400, 300), (150, 113)),
            ((257, 193), (64, 48)),
            ((128, 64), (17, 13)),
            ((65, 33), (20, 11)),
        ];
        for ((w, h), (nw, nh)) in cases {
            let row_bytes = w.div_ceil(8);
            let mut packed = vec![0_u8; row_bytes * h];
            let mut expanded = vec![0_u8; w * h];
            for y in 0..h {
                for x in 0..w {
                    // Deterministic high-frequency + block pattern crossing 64-bit word boundaries.
                    let bit = ((x * 7 + y * 13 + (x / 19) * (y / 11)) % 5) < 2;
                    if bit {
                        packed[y * row_bytes + (x >> 3)] |= 1_u8 << (7 - (x & 7));
                        expanded[y * w + x] = 255;
                    }
                }
            }
            let fast = shrink_packed_1bit(&packed, (w, h), (nw, nh));
            let reference = shrink(Cow::Borrowed(&expanded), (w, h), 1, (nw, nh));
            assert_eq!(fast.len(), reference.len());
            for (idx, (&a, &b)) in fast.iter().zip(reference.iter()).enumerate() {
                assert!(
                    a.abs_diff(b) <= 1,
                    "({w}x{h} -> {nw}x{nh}) px {idx}: packed={a} vs ref={b}"
                );
            }
        }
    }

    #[test]
    fn loader_uses_packed_1bit_fast_path_without_calling_byte_decode() {
        use rupdf_display::PackedBitmap;

        struct PackedOnly {
            width: u32,
            height: u32,
            data: Vec<u8>,
        }

        impl ImageSource for PackedOnly {
            fn decode(
                &self,
                _: ImageRequest,
                _: &CancelToken,
            ) -> Result<Arc<Raster>, ImageSourceError> {
                panic!("byte decode should be bypassed when decode_packed_1bit succeeds");
            }

            fn decode_packed_1bit(
                &self,
                _: usize,
                _: &CancelToken,
            ) -> Result<Option<PackedBitmap>, ImageSourceError> {
                Ok(Some(PackedBitmap {
                    width: self.width,
                    height: self.height,
                    data: self.data.clone(),
                }))
            }
        }

        let (w, h) = (320_u32, 240_u32);
        let row_bytes = (w as usize).div_ceil(8);
        let data = vec![0xAA_u8; row_bytes * h as usize];
        let image = Image::new(
            (w, h),
            1,
            ImageKind::Stencil,
            Arc::new(PackedOnly {
                width: w,
                height: h,
                data,
            }),
        );
        let options = RenderOptions::default();
        let cache = RenderCache::new(0);
        let loader = Loader {
            options: &options,
            cache: &cache,
            depth: Depth::Eight,
        };
        // 4:1 exact box shrink of 0xAA (10101010) averages every 4 bits to exact 50% (128).
        let exact = loader.mask(&image, (80, 60)).expect("packed 1-bit 4:1");
        assert_eq!((exact.width, exact.height), (80, 60));
        let Samples::Eight(exact_bytes) = &exact.samples else {
            panic!("expected 8-bit mask");
        };
        assert!(
            exact_bytes.iter().all(|&b| b.abs_diff(128) <= 1),
            "{:?}",
            &exact_bytes[..16]
        );

        // Fractional 8:3 shrink (320 -> 120) against period-2 0xAA produces exact repeating
        // box averages (5/8, 4/8, 3/8) * 255 = [159, 128, 96].
        let prepared = loader.mask(&image, (120, 90)).expect("packed 1-bit shrink");
        assert_eq!((prepared.width, prepared.height), (120, 90));
        let Samples::Eight(bytes) = &prepared.samples else {
            panic!("expected 8-bit mask");
        };
        let expected_phase = [159_u8, 128, 96];
        for (idx, &b) in bytes.iter().enumerate() {
            let want = expected_phase[(idx % 120) % 3];
            assert!(
                b.abs_diff(want) <= 1,
                "px {idx}: got {b}, want ~{want} (row head: {:?})",
                &bytes[..12]
            );
        }

        // 1:1 unpack also stays on the packed 1-bit fast path without calling byte decode.
        let one_to_one = loader.mask(&image, (w, h)).expect("packed 1-bit 1:1");
        assert_eq!(
            (one_to_one.width, one_to_one.height),
            (w as usize, h as usize)
        );
        let Samples::Eight(unpacked) = &one_to_one.samples else {
            panic!("expected 8-bit mask");
        };
        for (idx, &b) in unpacked.iter().enumerate() {
            let want = if idx.is_multiple_of(2) { 255 } else { 0 };
            assert_eq!(b, want, "1:1 pixel {idx}");
        }
    }

    #[test]
    fn shrink_packed_1bit_1to1_unpack_handles_unaligned_widths() {
        for (w, h) in [(13_usize, 7_usize), (65, 5), (257, 3)] {
            let row_bytes = w.div_ceil(8);
            let mut packed = vec![0_u8; row_bytes * h];
            let mut want = vec![0_u8; w * h];
            for y in 0..h {
                for x in 0..w {
                    if (x * 5 + y * 3) % 7 < 3 {
                        packed[y * row_bytes + (x >> 3)] |= 1_u8 << (7 - (x & 7));
                        want[y * w + x] = 255;
                    }
                }
            }
            assert_eq!(shrink_packed_1bit(&packed, (w, h), (w, h)), want);
        }
    }

    #[test]
    fn packed_1bit_gray_color_lut_matches_expanded_decode_bit_for_bit() {
        use rupdf_display::PackedBitmap;

        struct DualSource {
            width: u32,
            height: u32,
            packed: Vec<u8>,
            expanded: Vec<u8>,
            allow_packed: bool,
        }

        impl ImageSource for DualSource {
            fn decode(
                &self,
                _: ImageRequest,
                _: &CancelToken,
            ) -> Result<Arc<Raster>, ImageSourceError> {
                assert!(
                    !self.allow_packed,
                    "packed path should bypass byte decode for 1-bit grayscale"
                );
                Ok(Arc::new(Raster {
                    width: self.width,
                    height: self.height,
                    components: 1,
                    has_alpha: false,
                    samples: RasterSamples::Eight(self.expanded.clone()),
                }))
            }

            fn decode_packed_1bit(
                &self,
                _: usize,
                _: &CancelToken,
            ) -> Result<Option<PackedBitmap>, ImageSourceError> {
                Ok(self.allow_packed.then(|| PackedBitmap {
                    width: self.width,
                    height: self.height,
                    data: self.packed.clone(),
                }))
            }
        }

        let (w, h) = (97_u32, 41_u32);
        let row_bytes = (w as usize).div_ceil(8);
        let mut packed = vec![0_u8; row_bytes * h as usize];
        let mut expanded = vec![0_u8; (w * h) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                if (x * 11 + y * 17) % 5 < 2 {
                    packed[y * row_bytes + (x >> 3)] |= 1_u8 << (7 - (x & 7));
                    expanded[y * w as usize + x] = 255;
                }
            }
        }
        let make = |allow_packed: bool| {
            Image::new(
                (w, h),
                1,
                ImageKind::Color(ColorSpace::device_gray()),
                Arc::new(DualSource {
                    width: w,
                    height: h,
                    packed: packed.clone(),
                    expanded: expanded.clone(),
                    allow_packed,
                }),
            )
        };
        let options = RenderOptions::default();
        let cache = RenderCache::new(0);
        let loader = Loader {
            options: &options,
            cache: &cache,
            depth: Depth::Eight,
        };
        let dst_space = ColorSpace::device_rgb();
        let inks = Inks::new(&dst_space, Separations::new()).expect("rgb");
        let src_space = ColorSpace::device_gray();
        let params = ColorParams::default();
        let conversion = Conversion {
            inks: &inks,
            source: src_space.clone(),
            params,
            link: inks.link(&src_space, params).expect("gray->rgb"),
        };

        for target in [(w, h), (48, 21), (32, 13)] {
            let fast = loader
                .convert::<u8>(&make(true), target, &conversion)
                .expect("packed convert");
            let slow = loader
                .convert::<u8>(&make(false), target, &conversion)
                .expect("expanded convert");
            let Samples::Eight(a) = &fast.samples else {
                panic!("expected 8-bit");
            };
            let Samples::Eight(b) = &slow.samples else {
                panic!("expected 8-bit");
            };
            assert_eq!(a.len(), b.len());
            for (idx, (&x, &y)) in a.iter().zip(b.iter()).enumerate() {
                assert!(
                    x.abs_diff(y) <= 1,
                    "target {target:?} sample {idx}: fast={x} vs slow={y}"
                );
            }
        }
    }
}
