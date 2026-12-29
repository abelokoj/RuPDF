//! Pure-Rust barcode encoding and decoding for `RuPDF` across all 21 ISO/IEC and SMPTE 1D and 2D symbologies.
//!
//! Supports encoding to resolution-independent vector [`DisplayList`]s, [`Pixmap`]s,
//! [`ImageData`], and SVG documents, as well as multi-barcode detection and decoding from
//! grayscale, RGB, CMYK, or arbitrary-space pixmaps, images, and rendered document pages.
//!
//! # Supported Symbologies
//!
//! - **1D linear (13):** `Codabar`, `Code39`, `Code93`, `Code128`, `DataBar` (Omnidirectional &
//!   Stacked), `DataBarExpanded` (Expanded & Expanded Stacked), `DataBarLimited`, `DxFilmEdge`
//!   (SMPTE 254M), `Ean8`, `Ean13`, `Itf`, `UpcA`, `UpcE`.
//! - **2D matrix & stacked (8):** `Aztec`, `DataMatrix`, `MaxiCode`, `Pdf417`, `MicroPdf417`,
//!   `QrCode`, `MicroQrCode`, `RmQrCode`.
//!
//! # Examples
//!
//! ```
//! use rupdf_barcode::{BarcodeFormat, DecodeOptions, EncodeOptions, decode_pixmap, encode};
//!
//! # fn main() -> Result<(), rupdf_barcode::BarcodeError> {
//! let symbol = encode(BarcodeFormat::QrCode, "HELLO RUPDF", &EncodeOptions::default())?;
//! let pixmap = symbol.to_pixmap(4)?;
//! let found = decode_pixmap(&pixmap, &DecodeOptions::default())?;
//! assert_eq!(found[0].text, "HELLO RUPDF");
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod eci;
mod error;
mod format;
mod gf;
mod gs1;
mod hri;
mod image;
mod oned;
mod options;
mod result;
mod rs;
mod symbol;
mod twod;

use rupdf_codec::image::ImageData;
use rupdf_core::{Point, Quad, Rect};
use rupdf_display::DisplayList;
use rupdf_render::{AntiAliasing, Pixmap, RenderOptions, Renderer};

pub use error::{BarcodeError, ParseFormatError};
pub use format::{BarcodeFamily, BarcodeFormat};
pub use options::{
    AsciiMode, AztecStyle, BarcodeColor, BinarizerMode, ChecksumMode, DataMatrixShape,
    DecodeOptions, EccLevel, EncodeOptions, Gs1Mode, HriMode, MaxiCodeMode, RotationMode,
    ScanEffort, StackedMode,
};
pub use result::{DecodedBarcode, SymbolOrientation};
pub use symbol::{BarcodeSymbol, SymbolGeometry};

use crate::image::{BitMatrix, GrayImage, unrotate_quad};

/// Encodes a UTF-8 string payload into a [`BarcodeSymbol`] for `format`.
///
/// # Errors
///
/// Returns [`BarcodeError::InvalidInput`] if `payload` violates symbology rules,
/// [`BarcodeError::CapacityExceeded`] if it exceeds maximum symbol capacity, or
/// [`BarcodeError::InvalidOptions`] for invalid options.
pub fn encode(
    format: BarcodeFormat,
    payload: &str,
    options: &EncodeOptions,
) -> Result<BarcodeSymbol, BarcodeError> {
    encode_bytes(format, payload.as_bytes(), options)
}

/// Encodes arbitrary payload bytes into a [`BarcodeSymbol`] for `format`.
///
/// Linear symbologies require valid UTF-8/ASCII payloads; 2D matrix and stacked
/// symbologies (`QrCode`, `MicroQrCode`, `RmQrCode`, `DataMatrix`, `Aztec`, `MaxiCode`, `Pdf417`,
/// `MicroPdf417`) accept arbitrary binary byte slices across all 21 supported symbologies.
///
/// # Errors
///
/// Returns [`BarcodeError::Unsupported`] if `format` is gated, [`BarcodeError::InvalidInput`]
/// or [`BarcodeError::CapacityExceeded`] if encoding fails.
pub fn encode_bytes(
    format: BarcodeFormat,
    payload: &[u8],
    options: &EncodeOptions,
) -> Result<BarcodeSymbol, BarcodeError> {
    if !format.is_supported() {
        return Err(BarcodeError::unsupported(format));
    }
    if format.is_linear() {
        oned::encode_linear(format, payload, options)
    } else {
        twod::encode_2d(format, payload, options)
    }
}

/// Detects and decodes all matching barcodes in a [`Pixmap`].
///
/// Returned [`DecodedBarcode::quad`] coordinates are in pixel space relative to the pixmap's
/// top-left origin `(0, 0)`.
///
/// # Errors
///
/// Returns [`BarcodeError::Cancelled`] if `options.cancel` fires, [`BarcodeError::LimitExceeded`]
/// if image conversion exceeds `options.limits.max_bitmap`, or [`BarcodeError::Pixmap`] /
/// [`BarcodeError::DecodeFailed`] on unusable pixel data.
pub fn decode_pixmap(
    pixmap: &Pixmap,
    options: &DecodeOptions,
) -> Result<Vec<DecodedBarcode>, BarcodeError> {
    options.cancel.check()?;
    validate_decode_formats(options)?;
    let gray = GrayImage::from_pixmap(pixmap, &options.limits)?;
    decode_gray(&gray, options)
}

/// Detects and decodes all matching barcodes in an [`ImageData`] buffer.
///
/// Returned [`DecodedBarcode::quad`] coordinates are in pixel space `(0..width, 0..height)`.
///
/// # Errors
///
/// Returns [`BarcodeError::Unsupported`] if an unsupported format is explicitly requested,
/// [`BarcodeError::Cancelled`], [`BarcodeError::LimitExceeded`], or
/// [`BarcodeError::DecodeFailed`] on unsupported sample formats.
pub fn decode_image(
    image: &ImageData,
    options: &DecodeOptions,
) -> Result<Vec<DecodedBarcode>, BarcodeError> {
    options.cancel.check()?;
    validate_decode_formats(options)?;
    let gray = GrayImage::from_image_data(image, &options.limits)?;
    decode_gray(&gray, options)
}

/// Renders a [`DisplayList`] and decodes all matching barcodes, mapping [`DecodedBarcode::quad`]
/// back into page coordinates (points, top-left origin, y pointing down).
///
/// # Errors
///
/// Returns [`BarcodeError::Unsupported`] if an unsupported format is explicitly requested,
/// [`BarcodeError::Render`] if rendering fails, [`BarcodeError::Cancelled`] if cancelled,
/// or [`BarcodeError::LimitExceeded`] if limits are exceeded.
pub fn decode_page(
    list: &DisplayList,
    options: &DecodeOptions,
) -> Result<Vec<DecodedBarcode>, BarcodeError> {
    options.cancel.check()?;
    validate_decode_formats(options)?;
    let dpi = if options.render_dpi.is_finite() && options.render_dpi >= 36.0 {
        options.render_dpi.min(1200.0)
    } else {
        200.0
    };
    let mut render_opts = RenderOptions::for_resolution(dpi);
    render_opts.anti_aliasing = AntiAliasing::Off;
    render_opts.limits = options.limits;
    render_opts.cancel = options.cancel.clone();
    render_opts.diagnostics = options.diagnostics.clone();

    let renderer = Renderer::new(render_opts);
    let pixmap = renderer.render(list)?;
    let area = pixmap.area();
    let inv_scale = 72.0 / dpi;

    let mut found = decode_pixmap(&pixmap, options)?;
    for item in &mut found {
        let map_pt = |p: Point| {
            Point::new(
                (p.x + area.x0 as f32) * inv_scale,
                (p.y + area.y0 as f32) * inv_scale,
            )
        };
        item.quad = Quad {
            ul: map_pt(item.quad.ul),
            ur: map_pt(item.quad.ur),
            ll: map_pt(item.quad.ll),
            lr: map_pt(item.quad.lr),
        };
    }
    Ok(found)
}

/// Alias for [`decode_page`].
///
/// # Errors
///
/// Same failure modes as [`decode_page`].
pub fn decode_display_list(
    list: &DisplayList,
    options: &DecodeOptions,
) -> Result<Vec<DecodedBarcode>, BarcodeError> {
    decode_page(list, options)
}

fn validate_decode_formats(options: &DecodeOptions) -> Result<(), BarcodeError> {
    if let Some(&unsupported) = options.formats.iter().find(|f| !f.is_supported()) {
        return Err(BarcodeError::unsupported(unsupported));
    }
    Ok(())
}

/// Core multi-pass grayscale decoder: binarizer selection, rotations, sub-region scanning,
/// despeckle/deskew fallbacks, and result deduplication.
fn decode_gray(
    gray: &GrayImage,
    options: &DecodeOptions,
) -> Result<Vec<DecodedBarcode>, BarcodeError> {
    validate_decode_formats(options)?;
    if options.max_results == 0 {
        return Ok(Vec::new());
    }
    let mut results: Vec<DecodedBarcode> = Vec::new();
    let binarizers: Vec<BitMatrix> = match options.binarizer {
        BinarizerMode::GlobalOtsu => vec![gray.binarize_otsu()],
        BinarizerMode::LocalAdaptive => vec![gray.binarize_adaptive()],
        BinarizerMode::Auto => {
            let otsu = gray.binarize_otsu();
            let adaptive = gray.binarize_adaptive();
            vec![otsu, adaptive]
        }
    };

    let rotations: &[SymbolOrientation] = match options.rotation {
        RotationMode::UprightOnly => &[SymbolOrientation::Deg0],
        RotationMode::Cardinal | RotationMode::Auto => &[
            SymbolOrientation::Deg0,
            SymbolOrientation::Deg90,
            SymbolOrientation::Deg180,
            SymbolOrientation::Deg270,
        ],
    };

    let orig_w = gray.width as f32;
    let orig_h = gray.height as f32;

    // Stage 1: Clean cardinal pass across binarizers (zero overhead on clean upright symbols).
    for (bin_idx, binary) in binarizers.iter().enumerate() {
        options.cancel.check()?;
        // In Fast/Normal mode, skip second binarizer once we already decoded symbols on the first pass.
        if bin_idx > 0 && options.effort != ScanEffort::TryHarder && !results.is_empty() {
            break;
        }

        // Pass 1: Whole-image scan across requested rotations.
        scan_matrix_rotations(binary, orig_w, orig_h, rotations, options, &mut results)?;

        // Pass 2: Multi-barcode connected-component sub-region scan so pages containing
        // multiple symbols (mixed 1D and 2D) locate every region cleanly.
        if results.len() < options.max_results {
            let regions = binary.candidate_regions(&options.cancel)?;
            if regions.len() > 1 {
                let mut fallback_regions_tried = 0_usize;
                for rect in regions {
                    options.cancel.check()?;
                    if results.len() >= options.max_results {
                        break;
                    }
                    // Skip regions already covered by an existing decoded barcode.
                    let already_covered = results.iter().any(|r| {
                        let b = r.quad.bounds();
                        rect_iou(b, rect) > 0.55
                    });
                    if already_covered {
                        continue;
                    }
                    let x0 = rect.x0.floor().max(0.0) as u32;
                    let y0 = rect.y0.floor().max(0.0) as u32;
                    let x1 = rect.x1.ceil().min(binary.width as f32) as u32;
                    let y1 = rect.y1.ceil().min(binary.height as f32) as u32;
                    if x1 <= x0 + 8 || y1 <= y0 + 8 {
                        continue;
                    }
                    let sub = binary.crop(x0, y0, x1, y1);
                    let mut sub_found = Vec::new();
                    scan_matrix_rotations(
                        &sub,
                        sub.width as f32,
                        sub.height as f32,
                        rotations,
                        options,
                        &mut sub_found,
                    )?;
                    // Per-region despeckle + tilted fallback for mixed pages containing a clean
                    // symbol alongside a noisy or tilted symbol.
                    let sub_area = u64::from(sub.width).saturating_mul(u64::from(sub.height));
                    if sub_found.is_empty() && sub_area <= 1_000_000 && fallback_regions_tried < 6 {
                        fallback_regions_tried += 1;
                        scan_matrix_fallbacks(&sub, rotations, options, &mut sub_found)?;
                    }
                    for mut item in sub_found {
                        item.quad = item.quad.translate(x0 as f32, y0 as f32);
                        push_dedup(&mut results, item, options.max_results);
                    }
                }
            }
        }
    }

    // Stage 2: Despeckle + tilted/deskew fallbacks when the clean pass returned empty.
    if results.is_empty() {
        for (bin_idx, binary) in binarizers.iter().enumerate() {
            options.cancel.check()?;
            if bin_idx > 0 && options.effort == ScanEffort::Fast {
                break;
            }
            scan_matrix_fallbacks(binary, rotations, options, &mut results)?;
            if !results.is_empty() {
                break;
            }
        }
    }

    // Stage 3 (TryHarder): Inverted polarity (white-on-black symbols).
    if options.effort == ScanEffort::TryHarder && results.is_empty() {
        for binary in &binarizers {
            options.cancel.check()?;
            let inverted = binary.inverted();
            scan_matrix_rotations(&inverted, orig_w, orig_h, rotations, options, &mut results)?;
            if results.is_empty() {
                scan_matrix_fallbacks(&inverted, rotations, options, &mut results)?;
            }
            if !results.is_empty() {
                break;
            }
        }
    }

    Ok(results)
}

/// Runs morphological despeckling and arbitrary-angle deskew fallbacks on `matrix` when the
/// initial clean cardinal pass produced no decoded barcodes.
fn scan_matrix_fallbacks(
    matrix: &BitMatrix,
    rotations: &[SymbolOrientation],
    options: &DecodeOptions,
    results: &mut Vec<DecodedBarcode>,
) -> Result<(), BarcodeError> {
    const MAX_FULL_DESPECKLE_PIXELS: u64 = 2_000_000;

    let area = u64::from(matrix.width).saturating_mul(u64::from(matrix.height));
    let orig_w = matrix.width as f32;
    let orig_h = matrix.height as f32;

    // Despeckle pass 1 (isolated 1-2 px dots, preserves 2x2 modules) and pass 2 (3x3 median,
    // removes dense salt-and-pepper noise up to 2x2 dots and bar-edge glitches).
    let mut clean_iso: Option<BitMatrix> = None;
    let mut clean_med: Option<BitMatrix> = None;

    if area <= MAX_FULL_DESPECKLE_PIXELS {
        options.cancel.check()?;
        let iso = matrix.despeckle_isolated();
        scan_matrix_rotations(&iso, orig_w, orig_h, rotations, options, results)?;
        if !results.is_empty() {
            return Ok(());
        }
        clean_iso = Some(iso);

        options.cancel.check()?;
        let med = matrix.despeckle_median_3x3();
        scan_matrix_rotations(&med, orig_w, orig_h, rotations, options, results)?;
        if !results.is_empty() {
            return Ok(());
        }
        clean_med = Some(med);
    } else {
        // On huge full pages (> 2 MP), despeckle only the upright pass and candidate sub-regions
        // so non-barcode document pages stay fast.
        options.cancel.check()?;
        let med = matrix.despeckle_median_3x3();
        scan_matrix_rotations(
            &med,
            orig_w,
            orig_h,
            &[SymbolOrientation::Deg0],
            options,
            results,
        )?;
        if !results.is_empty() {
            return Ok(());
        }
        clean_med = Some(med);
    }

    // Tilted / deskew fallback (RotationMode::Auto only): try Radon-estimated skew angle plus
    // a small-angle bank on clean, isolated-despeckled, and 3x3-median-despeckled crops.
    if options.rotation == RotationMode::Auto && results.is_empty() {
        scan_tilted_matrix(matrix, options, results)?;
        if results.is_empty()
            && let Some(iso) = &clean_iso
        {
            scan_tilted_matrix(iso, options, results)?;
        }
        if results.is_empty()
            && let Some(med) = &clean_med
        {
            scan_tilted_matrix(med, options, results)?;
        }
    }

    Ok(())
}

/// Crops `matrix` to its dark bounding box (or candidate regions for large pages) and sweeps
/// Radon-estimated plus small-angle deskew rotations.
fn scan_tilted_matrix(
    matrix: &BitMatrix,
    options: &DecodeOptions,
    results: &mut Vec<DecodedBarcode>,
) -> Result<(), BarcodeError> {
    const MAX_DIRECT_TILT_PIXELS: u64 = 1_500_000;
    const MAX_REGION_TILT_PIXELS: u64 = 1_000_000;

    options.cancel.check()?;
    if let Some((x0, y0, x1, y1)) = matrix.tight_dark_bounds(8) {
        let bw = x1.saturating_sub(x0);
        let bh = y1.saturating_sub(y0);
        if bw > 12 && bh > 12 {
            let area = u64::from(bw).saturating_mul(u64::from(bh));
            if area <= MAX_DIRECT_TILT_PIXELS {
                let crop = matrix.crop(x0, y0, x1, y1);
                return scan_tilted_crop(&crop, x0, y0, options, results);
            }
        }
    }

    let regions = matrix.candidate_regions(&options.cancel)?;
    let mut tried = 0_usize;
    for rect in regions {
        options.cancel.check()?;
        if results.len() >= options.max_results || tried >= 6 {
            break;
        }
        let x0 = rect.x0.floor().max(0.0) as u32;
        let y0 = rect.y0.floor().max(0.0) as u32;
        let x1 = rect.x1.ceil().min(matrix.width as f32) as u32;
        let y1 = rect.y1.ceil().min(matrix.height as f32) as u32;
        if x1 <= x0 + 12 || y1 <= y0 + 12 {
            continue;
        }
        let area = u64::from(x1 - x0).saturating_mul(u64::from(y1 - y0));
        if area > MAX_REGION_TILT_PIXELS {
            continue;
        }
        tried += 1;
        let crop = matrix.crop(x0, y0, x1, y1);
        scan_tilted_crop(&crop, x0, y0, options, results)?;
        if !results.is_empty() && options.effort != ScanEffort::TryHarder {
            break;
        }
    }
    Ok(())
}

/// Deskews a cropped barcode ROI using Radon skew estimation followed by a deduplicated
/// small-angle rotation bank, unmapping decoded quads and orientations back to source coordinates.
fn scan_tilted_crop(
    crop: &BitMatrix,
    offset_x: u32,
    offset_y: u32,
    options: &DecodeOptions,
    results: &mut Vec<DecodedBarcode>,
) -> Result<(), BarcodeError> {
    const FAST_ANGLES: &[f64] = &[-5.0, 5.0, -3.0, 3.0, -8.0, 8.0, -12.0, 12.0];
    const NORMAL_ANGLES: &[f64] = &[
        -5.0, 5.0, -3.0, 3.0, -8.0, 8.0, -12.0, 12.0, -15.0, 15.0, -1.5, 1.5, -6.5, 6.5, -10.0,
        10.0,
    ];

    let mut angles: Vec<(f64, bool)> = Vec::with_capacity(20);
    let mut push_unique = |deg: f64, is_estimated: bool| {
        if deg.abs() < 0.4 || !deg.is_finite() {
            return;
        }
        if !angles
            .iter()
            .any(|&(existing, _)| (existing - deg).abs() < 0.45)
        {
            angles.push((deg, is_estimated));
        }
    };

    if let Some(est) = crop.estimate_skew_angle() {
        push_unique(-est, true);
        if est.abs() >= 1.0 {
            push_unique(est, false);
        }
    }
    let bank = if options.effort == ScanEffort::Fast {
        FAST_ANGLES
    } else {
        NORMAL_ANGLES
    };
    for &deg in bank {
        push_unique(deg, false);
    }

    let allows_stacked =
        options.allows(BarcodeFormat::Pdf417) || options.allows(BarcodeFormat::MicroPdf417);
    let initial_len = results.len();

    for (deskew_deg, is_estimated) in angles {
        options.cancel.check()?;
        let Some((rot_mat, rot_map)) = crop.rotated_angle(deskew_deg) else {
            continue;
        };
        let mut batch = twod::decode_matrix_2d(&rot_mat, options)?;
        if batch.is_empty() && results.len() < options.max_results {
            batch.extend(oned::decode_matrix_1d(&rot_mat, options)?);
        }
        if batch.is_empty() && allows_stacked {
            let extra_rots: &[SymbolOrientation] =
                if is_estimated && options.effort != ScanEffort::Fast {
                    &[
                        SymbolOrientation::Deg180,
                        SymbolOrientation::Deg90,
                        SymbolOrientation::Deg270,
                    ]
                } else {
                    &[SymbolOrientation::Deg180]
                };
            for &extra_rot in extra_rots {
                options.cancel.check()?;
                let oriented = rot_mat.rotated(extra_rot);
                let mut stacked = twod::decode_stacked_2d(&oriented, options)?;
                if !stacked.is_empty() {
                    let inv_extra = inverse_cardinal(extra_rot);
                    for item in &mut stacked {
                        item.quad = unrotate_quad(
                            item.quad,
                            rot_mat.width as f32,
                            rot_mat.height as f32,
                            extra_rot,
                        );
                        item.orientation = inv_extra.combine(item.orientation);
                    }
                    batch = stacked;
                    break;
                }
            }
        }
        if !batch.is_empty() {
            let inv_ori = orientation_from_degrees(-deskew_deg);
            for mut item in batch {
                item.quad = rot_map
                    .unmap_quad(item.quad)
                    .translate(offset_x as f32, offset_y as f32);
                item.orientation = inv_ori.combine(item.orientation);
                push_dedup(results, item, options.max_results);
            }
            if results.len() > initial_len {
                break;
            }
        }
    }
    Ok(())
}

fn inverse_cardinal(rot: SymbolOrientation) -> SymbolOrientation {
    match rot {
        SymbolOrientation::Deg90 => SymbolOrientation::Deg270,
        SymbolOrientation::Deg180 => SymbolOrientation::Deg180,
        SymbolOrientation::Deg270 => SymbolOrientation::Deg90,
        other => other,
    }
}

fn orientation_from_degrees(degrees_cw: f64) -> SymbolOrientation {
    let deg = (degrees_cw.round() as i32).rem_euclid(360);
    match deg {
        0 => SymbolOrientation::Deg0,
        90 => SymbolOrientation::Deg90,
        180 => SymbolOrientation::Deg180,
        270 => SymbolOrientation::Deg270,
        other => SymbolOrientation::Angle(other as i16),
    }
}

fn scan_matrix_rotations(
    matrix: &BitMatrix,
    orig_w: f32,
    orig_h: f32,
    rotations: &[SymbolOrientation],
    options: &DecodeOptions,
    results: &mut Vec<DecodedBarcode>,
) -> Result<(), BarcodeError> {
    for &rot in rotations {
        options.cancel.check()?;
        if results.len() >= options.max_results {
            break;
        }
        let work = if rot == SymbolOrientation::Deg0 {
            matrix.clone()
        } else {
            matrix.rotated(rot)
        };
        let mut batch = twod::decode_matrix_2d(&work, options)?;
        if results.len() + batch.len() < options.max_results {
            batch.extend(oned::decode_matrix_1d(&work, options)?);
        }
        for mut item in batch {
            if rot != SymbolOrientation::Deg0 {
                item.quad = unrotate_quad(item.quad, orig_w, orig_h, rot);
                // Rotating the image clockwise by `rot` to make the symbol upright means the
                // original symbol was rotated by `-rot` (inverse).
                item.orientation = inverse_cardinal(rot).combine(item.orientation);
            }
            push_dedup(results, item, options.max_results);
        }
        // In Fast mode, stop rotating once a symbol is found.
        if options.effort == ScanEffort::Fast && !results.is_empty() {
            break;
        }
    }
    Ok(())
}

fn push_dedup(results: &mut Vec<DecodedBarcode>, candidate: DecodedBarcode, max_results: usize) {
    if results.len() >= max_results {
        return;
    }
    let cand_bounds = candidate.quad.bounds();
    let is_dup = results.iter().any(|existing| {
        if existing.format == candidate.format && existing.text == candidate.text {
            let ex_bounds = existing.quad.bounds();
            rect_iou(ex_bounds, cand_bounds) > 0.25 || !ex_bounds.intersect(cand_bounds).is_empty()
        } else {
            false
        }
    });
    if !is_dup {
        results.push(candidate);
    }
}

fn rect_iou(a: Rect, b: Rect) -> f32 {
    let inter = a.intersect(b);
    if inter.is_empty() {
        return 0.0;
    }
    let ia = inter.width() * inter.height();
    let ua = a.width() * a.height() + b.width() * b.height() - ia;
    if ua <= 0.0 { 0.0 } else { ia / ua }
}

const _: () = {
    const fn assert_send_sync_static<T: Send + Sync + 'static>() {}
    assert_send_sync_static::<AsciiMode>();
    assert_send_sync_static::<AztecStyle>();
    assert_send_sync_static::<BarcodeColor>();
    assert_send_sync_static::<BarcodeError>();
    assert_send_sync_static::<BarcodeFamily>();
    assert_send_sync_static::<BarcodeFormat>();
    assert_send_sync_static::<BarcodeSymbol>();
    assert_send_sync_static::<BinarizerMode>();
    assert_send_sync_static::<ChecksumMode>();
    assert_send_sync_static::<DataMatrixShape>();
    assert_send_sync_static::<DecodeOptions>();
    assert_send_sync_static::<DecodedBarcode>();
    assert_send_sync_static::<EccLevel>();
    assert_send_sync_static::<EncodeOptions>();
    assert_send_sync_static::<Gs1Mode>();
    assert_send_sync_static::<HriMode>();
    assert_send_sync_static::<MaxiCodeMode>();
    assert_send_sync_static::<ParseFormatError>();
    assert_send_sync_static::<RotationMode>();
    assert_send_sync_static::<ScanEffort>();
    assert_send_sync_static::<StackedMode>();
    assert_send_sync_static::<SymbolGeometry>();
    assert_send_sync_static::<SymbolOrientation>();
};

#[cfg(test)]
mod tests {
    use rupdf_color::ColorSpace;
    use rupdf_core::IntRect;
    use rupdf_render::{PixelFormat, Samples};

    use super::*;
    use crate::image::rotate_pixmap_for_test;

    /// Adds deterministic salt-and-pepper (or dark-only) speckle noise to an 8-bit RGB/Gray
    /// pixmap using a fixed-seed xorshift64 PRNG so unit tests are 100% reproducible.
    fn add_speckle_noise(pixmap: &Pixmap, seed: u64, permille: u64, dark_only: bool) -> Pixmap {
        let w = pixmap.width() as usize;
        let h = pixmap.height() as usize;
        let ch = pixmap.channels();
        let area = pixmap.area();
        let mut out = vec![255_u8; w * h * 3];
        let mut state = seed.max(1);
        let mut next_u64 = || -> u64 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        for y in 0..h {
            let src_row = pixmap
                .row_8(area.y0 + y as i32)
                .expect("pixmap test row must exist");
            for x in 0..w {
                let sbase = x * ch;
                let dbase = (y * w + x) * 3;
                let mut r = src_row[sbase];
                let mut g = src_row.get(sbase + 1).copied().unwrap_or(r);
                let mut b = src_row.get(sbase + 2).copied().unwrap_or(r);
                let rnd = next_u64() % 1_000;
                if rnd < permille {
                    let val = if dark_only {
                        0_u8
                    } else if next_u64() & 1 == 0 {
                        0_u8
                    } else {
                        255_u8
                    };
                    r = val;
                    g = val;
                    b = val;
                }
                out[dbase] = r;
                out[dbase + 1] = g;
                out[dbase + 2] = b;
            }
        }
        Pixmap::from_samples(
            IntRect::new(0, 0, pixmap.width() as i32, pixmap.height() as i32),
            PixelFormat::new(ColorSpace::device_rgb()),
            w * 3,
            Samples::Eight(out),
        )
        .expect("valid noisy test pixmap")
    }

    #[test]
    fn tilted_and_noisy_pdf417_decodes_cleanly() {
        let payload = "RUPDF-PDF417-TILT-AND-NOISE-2026";
        let sym = encode(BarcodeFormat::Pdf417, payload, &EncodeOptions::default())
            .expect("encode PDF417");
        let base = sym.to_pixmap(3).expect("rasterize PDF417");
        let opts = DecodeOptions {
            formats: vec![BarcodeFormat::Pdf417],
            ..DecodeOptions::default()
        };

        // +5 deg, -5 deg, and non-grid +6.5 deg tilts.
        for angle in [5.0_f64, -5.0, 6.5] {
            let tilted = rotate_pixmap_for_test(&base, angle);
            let found = decode_pixmap(&tilted, &opts).expect("decode tilted PDF417");
            assert_eq!(
                found.len(),
                1,
                "expected 1 PDF417 decoded at {angle} deg, got {found:?}"
            );
            assert_eq!(found[0].format, BarcodeFormat::Pdf417);
            assert_eq!(found[0].text, payload);
        }

        // Upright with deterministic random dark dots and salt-and-pepper noise (1.5%).
        let dots = add_speckle_noise(&base, 0xCAFE_0417, 15, true);
        let found_dots = decode_pixmap(&dots, &opts).expect("decode dark-dot noisy PDF417");
        assert_eq!(found_dots.len(), 1);
        assert_eq!(found_dots[0].text, payload);

        let sp = add_speckle_noise(&base, 0xBEEF_0417, 15, false);
        let found_sp = decode_pixmap(&sp, &opts).expect("decode salt-and-pepper PDF417");
        assert_eq!(found_sp.len(), 1);
        assert_eq!(found_sp[0].text, payload);

        // Combined +5 deg tilt AND 1.2% salt-and-pepper noise.
        let tilted_noisy =
            add_speckle_noise(&rotate_pixmap_for_test(&base, 5.0), 0xABCD_0417, 12, false);
        let found_both = decode_pixmap(&tilted_noisy, &opts).expect("decode tilted+noisy PDF417");
        assert_eq!(found_both.len(), 1);
        assert_eq!(found_both[0].text, payload);
    }

    #[test]
    fn tilted_and_noisy_aztec_compact_and_full_decode_cleanly() {
        let cases = [
            (AztecStyle::Compact, "AZTEC-COMPACT-5DEG"),
            (
                AztecStyle::FullRange,
                "AZTEC-FULL-RANGE-TILT-AND-SPECKLE-TEST-2026-RUPDF",
            ),
        ];
        let opts = DecodeOptions {
            formats: vec![BarcodeFormat::Aztec],
            ..DecodeOptions::default()
        };

        for (style, payload) in cases {
            let enc = EncodeOptions {
                aztec_style: style,
                ..EncodeOptions::default()
            };
            let sym = encode(BarcodeFormat::Aztec, payload, &enc).expect("encode Aztec");
            let base = sym.to_pixmap(4).expect("rasterize Aztec");

            for angle in [5.0_f64, -5.0, 6.5] {
                let tilted = rotate_pixmap_for_test(&base, angle);
                let found = decode_pixmap(&tilted, &opts).expect("decode tilted Aztec");
                assert_eq!(
                    found.len(),
                    1,
                    "expected 1 Aztec ({style:?}) decoded at {angle} deg, got {found:?}"
                );
                assert_eq!(found[0].format, BarcodeFormat::Aztec);
                assert_eq!(found[0].text, payload);
            }

            let noisy = add_speckle_noise(&base, 0x1234_A2EC, 15, false);
            let found_noisy = decode_pixmap(&noisy, &opts).expect("decode noisy Aztec");
            assert_eq!(found_noisy.len(), 1);
            assert_eq!(found_noisy[0].text, payload);

            let tilted_noisy =
                add_speckle_noise(&rotate_pixmap_for_test(&base, -5.0), 0x5678_A2EC, 12, false);
            let found_both =
                decode_pixmap(&tilted_noisy, &opts).expect("decode tilted+noisy Aztec");
            assert_eq!(found_both.len(), 1);
            assert_eq!(found_both[0].text, payload);
        }
    }

    #[test]
    fn tilted_and_noisy_datamatrix_decodes_cleanly() {
        let payload = "DATAMATRIX-NOISE-AND-TILT-2026";
        let sym = encode(
            BarcodeFormat::DataMatrix,
            payload,
            &EncodeOptions::default(),
        )
        .expect("encode DataMatrix");
        let base = sym.to_pixmap(4).expect("rasterize DataMatrix");
        let opts = DecodeOptions {
            formats: vec![BarcodeFormat::DataMatrix],
            ..DecodeOptions::default()
        };

        // Upright with random dark dots (including quiet zone) and salt-and-pepper noise (2%).
        let dots = add_speckle_noise(&base, 0xDEAD_DA7A, 20, true);
        let found_dots = decode_pixmap(&dots, &opts).expect("decode dark-dot noisy DataMatrix");
        assert_eq!(found_dots.len(), 1);
        assert_eq!(found_dots[0].format, BarcodeFormat::DataMatrix);
        assert_eq!(found_dots[0].text, payload);

        let sp = add_speckle_noise(&base, 0xFACE_DA7A, 20, false);
        let found_sp = decode_pixmap(&sp, &opts).expect("decode salt-and-pepper DataMatrix");
        assert_eq!(found_sp.len(), 1);
        assert_eq!(found_sp[0].text, payload);

        // +5 deg and -5 deg tilts.
        for angle in [5.0_f64, -5.0] {
            let tilted = rotate_pixmap_for_test(&base, angle);
            let found = decode_pixmap(&tilted, &opts).expect("decode tilted DataMatrix");
            assert_eq!(
                found.len(),
                1,
                "expected 1 DataMatrix decoded at {angle} deg, got {found:?}"
            );
            assert_eq!(found[0].text, payload);
        }

        // Combined +5 deg tilt AND 1.5% salt-and-pepper noise.
        let tilted_noisy =
            add_speckle_noise(&rotate_pixmap_for_test(&base, 5.0), 0x9999_DA7A, 15, false);
        let found_both =
            decode_pixmap(&tilted_noisy, &opts).expect("decode tilted+noisy DataMatrix");
        assert_eq!(found_both.len(), 1);
        assert_eq!(found_both[0].text, payload);
    }
}
