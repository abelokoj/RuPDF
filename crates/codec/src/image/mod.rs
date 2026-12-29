//! Image decoders and encoders.
//!
//! [`decode_image`] reads any supported format into one simple layout, [`ImageData`].
//! [`encode`] writes that layout back out.
//!
//! # Sample layout
//!
//! Rows start every [`ImageData::stride`] bytes, top row first. Samples are interleaved with
//! alpha last, and 16-bit samples are big-endian. One-bit images hold gray only, most
//! significant bit first, and 0 is black. Palette images hold one byte per pixel, and the
//! palette has three RGB bytes per entry. In CMYK 0 means no ink. Lab stores L from 0 to the
//! largest value and a, b offset by half the range, the way TIFF's `ICCLab` does.

pub mod avif;
mod bmp;
mod bytes;
pub mod encode;
mod exif;
mod gif;
mod jbig2;
mod jpeg;
mod jpeg2000;
mod jxl;
mod jxr;
mod png;
mod pnm;
mod psd;
mod tiff;
mod webp;

use std::sync::Arc;

use crate::CodecError;

/// Largest decoded image accepted by default: 512 MiB.
const DEFAULT_LIMIT: usize = 512 << 20;
/// Hard pixel-count cap across image decoders (256 megapixels) to reject decompression
/// and scaling bombs (for example 60,000x60,000 headers) before allocating or scanning pixels.
const MAX_DECODE_PIXELS: u64 = 256_000_000;
/// Maximum uncompressed-to-compressed ratio tolerated for large images (`> RATIO_CHECK_MIN_BYTES`).
const MAX_COMPRESSION_RATIO: u64 = 4_096;
/// Minimum uncompressed byte size before [`MAX_COMPRESSION_RATIO`] is enforced, so small
/// solid-color images and 1-bit scans up to [`MAX_DECODE_PIXELS`] decode normally.
const RATIO_CHECK_MIN_BYTES: u64 = 32 * 1024 * 1024;

/// An image file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ImageFormat {
    /// `AV1` Image File Format (`AVIF`).
    Avif,
    /// Windows and OS/2 bitmaps.
    Bmp,
    /// GIF, still or animated.
    Gif,
    /// JBIG2 files with a file header.
    Jbig2,
    /// Baseline, progressive and lossless JPEG.
    Jpeg,
    /// JP2 files and bare JPEG 2000 codestreams.
    Jpeg2000,
    /// JPEG XL.
    JpegXl,
    /// JPEG XR, also called HD Photo.
    JpegXr,
    /// PNG.
    Png,
    /// PBM, PGM, PPM, PAM and PFM.
    Pnm,
    /// Photoshop documents.
    Psd,
    /// TIFF and `BigTIFF`.
    Tiff,
    /// WebP.
    WebP,
}

/// What the color samples of an image mean.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SampleModel {
    /// One gray sample; 0 is black.
    Gray,
    /// Red, green and blue.
    Rgb,
    /// Cyan, magenta, yellow and black; 0 is no ink.
    Cmyk,
    /// CIE L*a*b*.
    Lab,
    /// One byte per pixel, naming a palette entry.
    Indexed {
        /// Three RGB bytes per entry.
        palette: Arc<[u8]>,
    },
    /// This many samples with no standard meaning, such as spot colors.
    Other(u8),
}

impl SampleModel {
    /// Color samples per pixel, not counting alpha.
    #[must_use]
    pub fn components(&self) -> usize {
        match self {
            Self::Gray | Self::Indexed { .. } => 1,
            Self::Rgb | Self::Lab => 3,
            Self::Cmyk => 4,
            Self::Other(n) => usize::from(*n),
        }
    }
}

/// Whether an image has alpha, and how it was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlphaMode {
    /// No alpha sample.
    None,
    /// Colors are stored as they are.
    Straight,
    /// Colors are already multiplied by alpha.
    Premultiplied,
}

/// A decoded image. See the [module documentation](self) for the sample layout.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageData {
    /// Pixels per row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// 1, 8 or 16.
    pub bits_per_component: u8,
    /// Meaning of the color samples.
    pub model: SampleModel,
    /// Meaning of the last sample, if it is alpha.
    pub alpha: AlphaMode,
    /// Bytes from one row to the next.
    pub stride: usize,
    /// The samples.
    pub data: Vec<u8>,
    /// Embedded ICC profile.
    pub icc: Option<Vec<u8>>,
    /// Pixels per inch, across and down.
    pub dpi: Option<(f32, f32)>,
    /// EXIF orientation, 1 to 8. The samples are not turned; 1 means nothing to do.
    pub orientation: u8,
}

impl ImageData {
    /// Creates an image with every sample 0.
    ///
    /// # Errors
    ///
    /// Fails if a side is 0, if the depth does not fit the model, or if the samples would take
    /// more than `limit` bytes.
    pub fn new(
        width: u32,
        height: u32,
        bits_per_component: u8,
        model: SampleModel,
        alpha: AlphaMode,
        limit: usize,
    ) -> Result<Self, CodecError> {
        if width == 0 || height == 0 {
            return Err(CodecError::Corrupt("image has no pixels"));
        }
        if !depth_fits(bits_per_component, &model, alpha) {
            return Err(CodecError::Unsupported("sample depth"));
        }
        let pixels = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or(CodecError::LimitExceeded)?;
        if pixels > MAX_DECODE_PIXELS {
            return Err(CodecError::LimitExceeded);
        }
        let samples = model.components() + usize::from(alpha != AlphaMode::None);
        let stride = packed_stride(width, samples, bits_per_component)?;
        let size = checked_size(stride, height, limit)?;
        Ok(Self {
            width,
            height,
            bits_per_component,
            model,
            alpha,
            stride,
            data: vec![0; size],
            icc: None,
            dpi: None,
            orientation: 1,
        })
    }

    /// Samples per pixel, including alpha.
    #[must_use]
    pub fn samples_per_pixel(&self) -> usize {
        self.model.components() + usize::from(self.alpha != AlphaMode::None)
    }

    /// Bytes of one row that hold samples.
    #[must_use]
    pub fn row_bytes(&self) -> usize {
        (self.width as usize)
            .saturating_mul(self.samples_per_pixel())
            .saturating_mul(usize::from(self.bits_per_component))
            .div_ceil(8)
    }

    /// The samples of row `y`, or `None` past the last row.
    #[must_use]
    pub fn row(&self, y: u32) -> Option<&[u8]> {
        if y >= self.height {
            return None;
        }
        let start = (y as usize).checked_mul(self.stride)?;
        self.data.get(start..start.checked_add(self.row_bytes())?)
    }
}

/// How to decode an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeOptions {
    /// Which image of a file that holds several, from 0.
    pub frame: usize,
    /// Draw at 1 / 2^`reduce` of the size.
    pub reduce: u8,
    /// Largest number of decoded bytes to accept.
    pub limit: usize,
    /// The PDF `ColorTransform` setting for JPEG. An Adobe marker in the file wins over it.
    pub color_transform: Option<bool>,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            frame: 0,
            reduce: 0,
            limit: DEFAULT_LIMIT,
            color_transform: None,
        }
    }
}

/// Facts about an image file that need no decoding of its pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageInfo {
    /// File format.
    pub format: ImageFormat,
    /// Width of the first image, in pixels.
    pub width: u32,
    /// Height of the first image, in pixels.
    pub height: u32,
    /// Images or animation frames in the file.
    pub frames: usize,
    /// Depth that [`decode_image`] returns: 1, 8 or 16.
    pub bits_per_component: u8,
    /// Colors that [`decode_image`] returns.
    pub model: SampleModel,
    /// Pixels per inch, across and down.
    pub dpi: Option<(f32, f32)>,
}

/// An image, plus the reason decoding stopped early, if it did.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedImage {
    /// The image at its full size. Pixels that could not be read are 0.
    pub image: ImageData,
    /// The error that ended decoding, or `None` when the file was sound.
    pub error: Option<CodecError>,
}

impl From<ImageData> for DecodedImage {
    fn from(image: ImageData) -> Self {
        Self { image, error: None }
    }
}

/// What the format decoders return.
type Outcome = Result<DecodedImage, CodecError>;

/// Finds the format of an image file from its first bytes.
#[must_use]
pub fn detect(data: &[u8]) -> Option<ImageFormat> {
    const JP2: &[u8] = b"\x00\x00\x00\x0CjP  \r\n\x87\n";
    const JXL: &[u8] = b"\x00\x00\x00\x0CJXL \r\n\x87\n";

    let starts = |magic: &[u8]| data.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if starts(b"\xff\xd8\xff") {
        Some(ImageFormat::Jpeg)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if starts(JP2) || starts(b"\xff\x4f\xff\x51") {
        Some(ImageFormat::Jpeg2000)
    } else if starts(JXL) || starts(b"\xff\x0a") {
        Some(ImageFormat::JpegXl)
    } else if starts(b"\x97JB2\r\n\x1a\n") {
        Some(ImageFormat::Jbig2)
    } else if starts(b"II\xbc") || starts(b"WMPHOTO\0") {
        Some(ImageFormat::JpegXr)
    } else if [&b"II\x2a\0"[..], b"MM\0\x2a", b"II\x2b\0", b"MM\0\x2b"]
        .iter()
        .any(|magic| starts(magic))
    {
        Some(ImageFormat::Tiff)
    } else if starts(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::WebP)
    } else if starts(b"8BPS") {
        Some(ImageFormat::Psd)
    } else if pnm::is_pnm(data) {
        Some(ImageFormat::Pnm)
    } else if avif::is_avif(data) {
        Some(ImageFormat::Avif)
    } else if bmp::is_bmp(data) {
        Some(ImageFormat::Bmp)
    } else {
        None
    }
}

/// Reads the headers of an image file.
///
/// # Errors
///
/// Fails if the format is unknown or its headers are damaged.
pub fn info(data: &[u8]) -> Result<ImageInfo, CodecError> {
    match detect(data).ok_or(CodecError::Unsupported("image format"))? {
        ImageFormat::Avif => avif::info(data),
        ImageFormat::Bmp => bmp::info(data),
        ImageFormat::Gif => gif::info(data),
        ImageFormat::Jbig2 => jbig2::info(data),
        ImageFormat::Jpeg => jpeg::info(data),
        ImageFormat::Jpeg2000 => jpeg2000::info(data),
        ImageFormat::JpegXl => jxl::info(data),
        ImageFormat::JpegXr => jxr::info(data),
        ImageFormat::Png => png::info(data),
        ImageFormat::Pnm => pnm::info(data),
        ImageFormat::Psd => psd::info(data),
        ImageFormat::Tiff => tiff::info(data),
        ImageFormat::WebP => webp::info(data),
    }
}

/// Decodes one image of a file.
///
/// A damaged file still gives every pixel read before the damage, with the rest 0. Use
/// [`decode_image_checked`] to learn whether that happened.
///
/// # Errors
///
/// Fails if the format is unknown, if the frame does not exist, if the image is larger than
/// `options.limit`, or if no pixel can be read.
pub fn decode_image(data: &[u8], options: &DecodeOptions) -> Result<ImageData, CodecError> {
    decode_image_checked(data, options).map(|decoded| decoded.image)
}

/// Decodes one image of a file and reports damage that did not stop it.
///
/// # Errors
///
/// The same as [`decode_image`].
pub fn decode_image_checked(
    data: &[u8],
    options: &DecodeOptions,
) -> Result<DecodedImage, CodecError> {
    let decoded = match detect(data).ok_or(CodecError::Unsupported("image format"))? {
        // These two shrink while decoding, which is faster.
        ImageFormat::Jpeg => return jpeg::decode(data, options),
        ImageFormat::Jpeg2000 => return jpeg2000::decode(data, options),
        ImageFormat::Avif => avif::decode(data, options),
        ImageFormat::Bmp => bmp::decode(data, options),
        ImageFormat::Gif => gif::decode(data, options),
        ImageFormat::Jbig2 => jbig2::decode(data, options),
        ImageFormat::JpegXl => jxl::decode(data, options),
        ImageFormat::JpegXr => jxr::decode(data, options),
        ImageFormat::Png => png::decode(data, options),
        ImageFormat::Pnm => pnm::decode(data, options),
        ImageFormat::Psd => psd::decode(data, options),
        ImageFormat::Tiff => tiff::decode(data, options),
        ImageFormat::WebP => webp::decode(data, options),
    }?;
    Ok(DecodedImage {
        image: shrink(decoded.image, options.reduce)?,
        error: decoded.error,
    })
}

/// Decodes a JPEG file and returns its samples as they are stored, for PDF's `DCTDecode`.
///
/// [`decode_image`] turns the inks of CMYK files by Adobe programs over, so that 0 means no ink.
/// A PDF file does that itself with the `Decode` array of the image. This function converts from
/// `YCbCr` and YCCK where the file or `options` say so, and changes nothing else.
///
/// # Errors
///
/// The same as [`decode_image`].
pub fn decode_dct(data: &[u8], options: &DecodeOptions) -> Result<DecodedImage, CodecError> {
    only_frame(options)?;
    jpeg::decode_as(
        data,
        options,
        jpeg::Transform::FromFile,
        jpeg::Inks::AsStored,
    )
}

/// Validates claimed image dimensions against pixel-count, memory, and compression-ratio
/// caps before allocating buffers or scaling pixels.
fn validate_decode_dimensions(
    width: u32,
    height: u32,
    samples: usize,
    bits: u8,
    input_len: usize,
    limit: usize,
    reduce: u8,
) -> Result<(), CodecError> {
    if width == 0 || height == 0 {
        return Err(CodecError::Corrupt("image has no pixels"));
    }
    if samples == 0 || bits == 0 {
        return Err(CodecError::Corrupt("image has no samples"));
    }
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(CodecError::LimitExceeded)?;
    if pixels > MAX_DECODE_PIXELS {
        return Err(CodecError::LimitExceeded);
    }
    let row_bits = u64::from(width)
        .checked_mul(samples as u64)
        .and_then(|n| n.checked_mul(u64::from(bits)))
        .ok_or(CodecError::LimitExceeded)?;
    let raw_bytes = row_bits
        .div_ceil(8)
        .checked_mul(u64::from(height))
        .ok_or(CodecError::LimitExceeded)?;
    let limit_u64 = limit as u64;
    if reduce == 0 {
        if raw_bytes > limit_u64 {
            return Err(CodecError::LimitExceeded);
        }
    } else {
        let factor = 1_u32 << u32::from(reduce.min(15));
        let out_w = width.div_ceil(factor);
        let out_h = height.div_ceil(factor);
        let out_row_bits = u64::from(out_w)
            .checked_mul(samples as u64)
            .and_then(|n| n.checked_mul(u64::from(bits)))
            .ok_or(CodecError::LimitExceeded)?;
        let out_bytes = out_row_bits
            .div_ceil(8)
            .checked_mul(u64::from(out_h))
            .ok_or(CodecError::LimitExceeded)?;
        if out_bytes > limit_u64 || raw_bytes > limit_u64.saturating_mul(2) {
            return Err(CodecError::LimitExceeded);
        }
    }
    if raw_bytes > RATIO_CHECK_MIN_BYTES {
        let max_by_ratio = (input_len.max(1) as u64).saturating_mul(MAX_COMPRESSION_RATIO);
        if raw_bytes > max_by_ratio {
            return Err(CodecError::LimitExceeded);
        }
    }
    Ok(())
}

/// Rejects any frame but the first, for formats that hold one image.
fn only_frame(options: &DecodeOptions) -> Result<(), CodecError> {
    if options.frame == 0 {
        Ok(())
    } else {
        Err(CodecError::Corrupt("no such frame"))
    }
}

/// Whether [`ImageData`] can hold samples of this kind.
fn depth_fits(bits: u8, model: &SampleModel, alpha: AlphaMode) -> bool {
    match bits {
        1 => *model == SampleModel::Gray && alpha == AlphaMode::None,
        8 => model.components() > 0,
        16 => model.components() > 0 && !matches!(model, SampleModel::Indexed { .. }),
        _ => false,
    }
}

/// Bytes in a row of `width` pixels of packed samples.
fn packed_stride(width: u32, samples: usize, bits: u8) -> Result<usize, CodecError> {
    (width as usize)
        .checked_mul(samples)
        .and_then(|n| n.checked_mul(usize::from(bits)))
        .map(|n| n.div_ceil(8))
        .ok_or(CodecError::LimitExceeded)
}

/// `stride * height`, if it is within `limit`.
fn checked_size(stride: usize, height: u32, limit: usize) -> Result<usize, CodecError> {
    stride
        .checked_mul(height as usize)
        .filter(|&size| size <= limit)
        .ok_or(CodecError::LimitExceeded)
}

/// Averages blocks of 2^`shift` pixels square. Palette and 1-bit images become RGB and 8-bit.
fn shrink(image: ImageData, shift: u8) -> Result<ImageData, CodecError> {
    if shift == 0 {
        return Ok(image);
    }
    let block = 1_usize << shift.min(15);
    let (model, bits) = match &image.model {
        SampleModel::Indexed { .. } => (SampleModel::Rgb, 8),
        model => (model.clone(), image.bits_per_component.max(8)),
    };
    let block_side = u32::try_from(block).map_err(|_| CodecError::LimitExceeded)?;
    let mut small = ImageData::new(
        image.width.div_ceil(block_side),
        image.height.div_ceil(block_side),
        bits,
        model,
        image.alpha,
        usize::MAX,
    )?;
    let samples = small.samples_per_pixel();
    let colors = small.model.components();
    let weighted = image.alpha == AlphaMode::Straight;
    let width = image.width as usize;
    let small_width = small.width as usize;
    let mut row = vec![0_u16; width * samples];
    // The largest sum is 65535 * 65535 * 2^30, which fits in 64 bits.
    let mut sums = vec![0_u64; small_width * samples];
    let mut weights = vec![0_u64; small_width];
    for small_y in 0..small.height as usize {
        sums.fill(0);
        weights.fill(0);
        let mut rows = 0_u64;
        for y in (small_y * block)..((small_y + 1) * block).min(image.height as usize) {
            let source = u32::try_from(y).ok().and_then(|y| image.row(y));
            wide_row(&image, source.unwrap_or_default(), &mut row);
            rows += 1;
            for (x, pixel) in row.chunks_exact(samples).enumerate() {
                let target = x / block;
                let weight = match pixel.last() {
                    Some(&alpha) if weighted => u64::from(alpha),
                    _ => 1,
                };
                weights[target] += weight;
                let sums = &mut sums[target * samples..(target + 1) * samples];
                for (i, (sum, &value)) in sums.iter_mut().zip(pixel).enumerate() {
                    *sum += u64::from(value) * if i < colors { weight } else { 1 };
                }
            }
        }
        for x in 0..small_width {
            let columns = block.min(width - x * block) as u64;
            for i in 0..samples {
                let count = if i < colors {
                    weights[x]
                } else {
                    rows * columns
                };
                let sum = sums[x * samples + i];
                let value = (sum + count / 2).checked_div(count).unwrap_or(0);
                let at = small_y * small.stride + (x * samples + i) * usize::from(bits / 8);
                if bits == 16 {
                    small.data[at..at + 2].copy_from_slice(&(value as u16).to_be_bytes());
                } else {
                    small.data[at] = value as u8;
                }
            }
        }
    }
    let scale = |n: f32| n / block as f32;
    small.dpi = image.dpi.map(|(x, y)| (scale(x), scale(y)));
    small.icc = image.icc;
    small.orientation = image.orientation;
    Ok(small)
}

/// Copies one row of samples into 16-bit values, looking palettes up.
fn wide_row(image: &ImageData, source: &[u8], out: &mut [u16]) {
    out.fill(0);
    match (&image.model, image.bits_per_component) {
        (SampleModel::Indexed { palette }, _) => {
            let samples = 3 + usize::from(image.alpha != AlphaMode::None);
            let step = image.samples_per_pixel();
            for (pixel, from) in out.chunks_exact_mut(samples).zip(source.chunks_exact(step)) {
                let entry = usize::from(from[0]) * 3;
                if let Some(rgb) = palette.get(entry..entry + 3) {
                    for (to, &value) in pixel.iter_mut().zip(rgb) {
                        *to = u16::from(value);
                    }
                }
                if step == 2 {
                    pixel[3] = u16::from(from[1]);
                }
            }
        }
        (_, 1) => {
            for (x, to) in out.iter_mut().enumerate() {
                let byte = source.get(x / 8).copied().unwrap_or(0);
                *to = if byte & (0x80 >> (x % 8)) != 0 {
                    255
                } else {
                    0
                };
            }
        }
        (_, 16) => {
            for (to, &from) in out.iter_mut().zip(source.as_chunks::<2>().0) {
                *to = u16::from_be_bytes(from);
            }
        }
        _ => {
            for (to, &from) in out.iter_mut().zip(source) {
                *to = u16::from(from);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(
        width: u32,
        height: u32,
        model: SampleModel,
        alpha: AlphaMode,
        data: &[u8],
    ) -> ImageData {
        let mut image = ImageData::new(width, height, 8, model, alpha, 1 << 20).unwrap();
        image.data.copy_from_slice(data);
        image
    }

    #[test]
    fn types_can_be_shared_between_threads() {
        fn check<T: Send + Sync>() {}
        check::<ImageData>();
        check::<ImageInfo>();
        check::<DecodedImage>();
    }

    #[test]
    fn unknown_data_is_refused() {
        assert_eq!(detect(b"%PDF-1.7"), None);
        assert_eq!(detect(b""), None);
        assert!(info(b"hello").is_err());
        assert!(decode_image(b"hello", &DecodeOptions::default()).is_err());
    }

    #[test]
    fn a_huge_image_is_refused_before_allocating() {
        let huge = ImageData::new(
            65_535,
            65_535,
            8,
            SampleModel::Rgb,
            AlphaMode::None,
            DEFAULT_LIMIT,
        );
        assert_eq!(huge, Err(CodecError::LimitExceeded));

        // Even 1-bit gray at 60,000x60,000 fits under 512 MiB in bytes (450 MiB)
        // but exceeds MAX_DECODE_PIXELS and must fail immediately.
        let huge_bilevel = ImageData::new(
            60_000,
            60_000,
            1,
            SampleModel::Gray,
            AlphaMode::None,
            DEFAULT_LIMIT,
        );
        assert_eq!(huge_bilevel, Err(CodecError::LimitExceeded));
    }

    #[test]
    fn validate_decode_dimensions_rejects_pixel_and_ratio_bombs() {
        // 60,000x60,000 rejected even with high reduction factor.
        assert_eq!(
            validate_decode_dimensions(60_000, 60_000, 3, 8, 1_000_000, DEFAULT_LIMIT, 3),
            Err(CodecError::LimitExceeded)
        );
        // 15,000x15,000 RGB (225M pixels, 675 MiB raw) from a 1 KiB payload is a ratio bomb.
        assert_eq!(
            validate_decode_dimensions(15_000, 15_000, 3, 8, 1_024, DEFAULT_LIMIT, 3),
            Err(CodecError::LimitExceeded)
        );
        // Legitimate 600 DPI 1-bit scan (5,100x6,600 = 33.7M px, 4.2 MiB) passes even if tiny.
        assert_eq!(
            validate_decode_dimensions(5_100, 6_600, 1, 1, 256, DEFAULT_LIMIT, 0),
            Ok(())
        );
        // Legitimate 4,000x3,000 RGB photo (36 MiB raw) with realistic compressed size (50 KiB) passes.
        assert_eq!(
            validate_decode_dimensions(4_000, 3_000, 3, 8, 50 * 1024, DEFAULT_LIMIT, 0),
            Ok(())
        );
    }

    #[test]
    fn forged_60000_square_jpeg_header_is_rejected_before_scaling() {
        // Minimal JPEG: SOI + SOF0 claiming 60,000x60,000 8-bit 3-component image + SOS + EOI.
        let mut jpeg = Vec::new();
        jpeg.extend_from_slice(&[0xff, 0xd8]); // SOI
        jpeg.extend_from_slice(&[
            0xff, 0xc0, // SOF0
            0x00, 0x11, // length = 17
            0x08, // precision = 8
            0xea, 0x60, // height = 60,000
            0xea, 0x60, // width = 60,000
            0x03, // 3 components
            1, 0x11, 0, // Y
            2, 0x11, 0, // Cb
            3, 0x11, 0, // Cr
        ]);
        jpeg.extend_from_slice(&[0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00]);
        jpeg.extend_from_slice(&[0xff, 0xd9]); // EOI

        for reduce in [0_u8, 3_u8, 7_u8] {
            let opts = DecodeOptions {
                reduce,
                ..DecodeOptions::default()
            };
            assert_eq!(
                decode_image(&jpeg, &opts),
                Err(CodecError::LimitExceeded),
                "60,000x60,000 JPEG with reduce={reduce} must fail with LimitExceeded"
            );
            assert_eq!(
                decode_dct(&jpeg, &opts),
                Err(CodecError::LimitExceeded),
                "60,000x60,000 DCTDecode with reduce={reduce} must fail with LimitExceeded"
            );
        }
    }

    #[test]
    fn forged_15000_square_jpeg_ratio_bomb_is_rejected() {
        // 15,000x15,000 RGB = 225M pixels (below 256M cap) and 675 MiB raw (below 2x512 MiB with reduce=3),
        // but 675 MiB from a ~30 byte payload exceeds MAX_COMPRESSION_RATIO.
        let mut jpeg = Vec::new();
        jpeg.extend_from_slice(&[0xff, 0xd8]);
        jpeg.extend_from_slice(&[
            0xff, 0xc0, 0x00, 0x11, 0x08, // SOF0, len 17, 8-bit
            0x3a, 0x98, // height = 15,000
            0x3a, 0x98, // width = 15,000
            0x03, // 3 components
            1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0,
        ]);
        jpeg.extend_from_slice(&[0xff, 0xd9]);

        let opts = DecodeOptions {
            reduce: 3,
            ..DecodeOptions::default()
        };
        assert_eq!(decode_image(&jpeg, &opts), Err(CodecError::LimitExceeded));
    }

    #[test]
    fn forged_60000_square_png_header_is_rejected_before_allocating() {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFF_u32;
            for &byte in data {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        (crc >> 1) ^ 0xEDB8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }

        // Valid-CRC 1-bit grayscale 60,000x60,000 PNG header (450 MiB raw < 512 MiB limit,
        // but 3.6B pixels > MAX_DECODE_PIXELS).
        let mut ihdr = Vec::with_capacity(17);
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&60_000_u32.to_be_bytes());
        ihdr.extend_from_slice(&60_000_u32.to_be_bytes());
        ihdr.extend_from_slice(&[1, 0, 0, 0, 0]);
        let ihdr_crc = crc32(&ihdr);

        let idat_chunk: &[u8] = b"IDAT\x78\x9c\x03\x00\x00\x00\x00\x01";
        let idat_crc = crc32(idat_chunk);

        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13_u32.to_be_bytes());
        png.extend_from_slice(&ihdr);
        png.extend_from_slice(&ihdr_crc.to_be_bytes());
        png.extend_from_slice(&8_u32.to_be_bytes());
        png.extend_from_slice(idat_chunk);
        png.extend_from_slice(&idat_crc.to_be_bytes());
        png.extend_from_slice(&0_u32.to_be_bytes());
        png.extend_from_slice(b"IEND");
        png.extend_from_slice(&0xAE42_6082_u32.to_be_bytes());

        assert_eq!(
            decode_image(&png, &DecodeOptions::default()),
            Err(CodecError::LimitExceeded)
        );
    }

    #[test]
    fn shrinking_averages_blocks_and_keeps_partial_edges() {
        let gray = image(
            3,
            2,
            SampleModel::Gray,
            AlphaMode::None,
            &[0, 100, 7, 100, 200, 9],
        );
        let small = shrink(gray, 1).unwrap();
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.data, [100, 8]);
    }

    #[test]
    fn shrinking_ignores_the_color_of_clear_pixels() {
        let pixels = [200, 200, 200, 255, 0, 0, 0, 0];
        let rgba = image(2, 1, SampleModel::Rgb, AlphaMode::Straight, &pixels);
        assert_eq!(shrink(rgba, 1).unwrap().data, [200, 200, 200, 128]);
    }

    #[test]
    fn shrinking_a_palette_image_gives_rgb() {
        let palette: Arc<[u8]> = Arc::from(&[0, 0, 0, 255, 255, 255][..]);
        let indexed = image(
            2,
            1,
            SampleModel::Indexed { palette },
            AlphaMode::None,
            &[0, 1],
        );
        let small = shrink(indexed, 1).unwrap();
        assert_eq!(small.model, SampleModel::Rgb);
        assert_eq!(small.data, [128, 128, 128]);
    }
}
