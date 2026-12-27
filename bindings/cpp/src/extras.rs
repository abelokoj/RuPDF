//! Barcode (`rupdf_barcode`) and OCR (`rupdf_ocr_engine`, `rupdf_ocr_result`) C ABI.

use std::ffi::c_char;
use std::path::PathBuf;
use std::sync::Arc;

use rupdf_barcode::{
    BarcodeFormat, BarcodeSymbol, DecodeOptions, DecodedBarcode, EncodeOptions, decode_page,
    decode_pixmap, encode,
};
use rupdf_core::Rect;
use rupdf_ocr::{
    DEFAULT_DETECTION_MODEL_FILE, DEFAULT_RECOGNITION_MODEL_FILE, LanguageSpec, ModelStore,
    NeuralOcrEngine, OcrEngine, OcrError, OcrOptions, OcrResult, OcrsEngine, TemplateOcrEngine,
};

use crate::document::{RupdfDisplayList, RupdfPage};
use crate::error::{
    FfiError, RupdfError, cstr_to_str, ffi_catch, ffi_try_ptr, ffi_try_string, free_box,
    opt_cstr_to_str, require_ref,
};
use crate::pixmap::RupdfPixmap;
use crate::{RupdfQuad, RupdfRect};

/// Opaque encoded barcode symbol handle (all 20 1D & 2D symbologies).
#[derive(Debug, Clone)]
pub struct RupdfBarcode {
    pub(crate) symbol: BarcodeSymbol,
}

/// Opaque list of decoded barcodes from a pixmap or page.
#[derive(Debug, Clone)]
pub struct RupdfBarcodeResult {
    pub(crate) items: Vec<DecodedBarcode>,
}

/// Opaque thread-safe OCR engine handle (`OcrsEngine`, `NeuralOcrEngine`, or explicit `TemplateOcrEngine`).
pub struct RupdfOcrEngine {
    pub(crate) inner: Arc<dyn OcrEngine>,
}

/// Opaque structured OCR recognition result handle.
#[derive(Debug, Clone)]
pub struct RupdfOcrResult {
    pub(crate) inner: OcrResult,
}

// =========================================================================
// Barcode C ABI
// =========================================================================

/// Encodes `payload` using symbology `format_name` (e.g. `"qrcode"`, `"code128"`, `"ean13"`,
/// `"datamatrix"`, `"aztec"`, `"pdf417"`, `"maxicode"`).
///
/// # Safety
///
/// `format_name` and `payload` must be valid NUL-terminated UTF-8; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_encode(
    format_name: *const c_char,
    payload: *const c_char,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfBarcode {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let fmt_str = cstr_to_str(format_name, "format_name")?;
            let payload = cstr_to_str(payload, "payload")?;
            let fmt = BarcodeFormat::from_name(fmt_str).ok_or_else(|| {
                FfiError::invalid_arg(format!("unknown barcode format: {fmt_str}"))
            })?;
            let symbol = encode(fmt, payload, &EncodeOptions::default())?;
            Ok(RupdfBarcode { symbol })
        })
    }
}

/// Returns the module width (excluding quiet zones) of `barcode`.
///
/// # Safety
///
/// `barcode` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_width(barcode: *const RupdfBarcode) -> u32 {
    ffi_catch(0, || {
        // SAFETY: checked via `as_ref`.
        unsafe { barcode.as_ref() }.map_or(0, |b| b.symbol.width())
    })
}

/// Returns the module height (excluding quiet zones) of `barcode`.
///
/// # Safety
///
/// `barcode` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_height(barcode: *const RupdfBarcode) -> u32 {
    ffi_catch(0, || {
        // SAFETY: checked via `as_ref`.
        unsafe { barcode.as_ref() }.map_or(0, |b| b.symbol.height())
    })
}

/// Renders `barcode` to an sRGB [`RupdfPixmap`] at `scale` pixels per module (`0` = default).
///
/// # Safety
///
/// `barcode` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_to_pixmap(
    barcode: *const RupdfBarcode,
    scale: u32,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfPixmap {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let b = require_ref(barcode, "barcode")?;
            let pixmap = b.symbol.to_pixmap(scale)?;
            Ok(RupdfPixmap { inner: pixmap })
        })
    }
}

/// Renders `barcode` into a standalone SVG XML string. Caller frees with
/// [`crate::rupdf_string_free`].
///
/// # Safety
///
/// `barcode` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_to_svg(
    barcode: *const RupdfBarcode,
    module_px: f32,
    out_err: *mut *mut RupdfError,
) -> *mut c_char {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_string(out_err, || {
            let b = require_ref(barcode, "barcode")?;
            Ok(Some(b.symbol.to_svg(module_px)))
        })
    }
}

/// Converts `barcode` into a resolution-independent vector [`RupdfDisplayList`] inside `rect`.
///
/// # Safety
///
/// `barcode` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_to_display_list(
    barcode: *const RupdfBarcode,
    rect: RupdfRect,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfDisplayList {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let b = require_ref(barcode, "barcode")?;
            let list = b.symbol.to_display_list(Rect::from(rect));
            Ok(RupdfDisplayList {
                inner: Arc::new(list),
            })
        })
    }
}

/// Decodes all barcodes detected in `pixmap`.
///
/// # Safety
///
/// `pixmap` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_decode_pixmap(
    pixmap: *const RupdfPixmap,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfBarcodeResult {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let p = require_ref(pixmap, "pixmap")?;
            let items = decode_pixmap(&p.inner, &DecodeOptions::default())?;
            Ok(RupdfBarcodeResult { items })
        })
    }
}

/// Decodes all barcodes detected on `page`.
///
/// # Safety
///
/// `page` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_decode_page(
    page: *const RupdfPage,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfBarcodeResult {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let p = require_ref(page, "page")?;
            let list = p.inner.display_list()?;
            let items = decode_page(&list, &DecodeOptions::default())?;
            Ok(RupdfBarcodeResult { items })
        })
    }
}

/// Returns the number of decoded barcodes in `result`.
///
/// # Safety
///
/// `result` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_result_count(result: *const RupdfBarcodeResult) -> usize {
    ffi_catch(0, || {
        // SAFETY: checked via `as_ref`.
        unsafe { result.as_ref() }.map_or(0, |r| r.items.len())
    })
}

/// Returns the canonical format name of decoded barcode `index`. Caller frees with
/// [`crate::rupdf_string_free`].
///
/// # Safety
///
/// `result` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_result_format(
    result: *const RupdfBarcodeResult,
    index: usize,
    out_err: *mut *mut RupdfError,
) -> *mut c_char {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_string(out_err, || {
            let r = require_ref(result, "result")?;
            let item = r.items.get(index).ok_or_else(|| {
                FfiError::invalid_arg(format!("barcode result index {index} out of range"))
            })?;
            Ok(Some(item.format.mutool_name().to_owned()))
        })
    }
}

/// Returns the UTF-8 payload text of decoded barcode `index`. Caller frees with
/// [`crate::rupdf_string_free`].
///
/// # Safety
///
/// `result` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_result_text(
    result: *const RupdfBarcodeResult,
    index: usize,
    out_err: *mut *mut RupdfError,
) -> *mut c_char {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_string(out_err, || {
            let r = require_ref(result, "result")?;
            let item = r.items.get(index).ok_or_else(|| {
                FfiError::invalid_arg(format!("barcode result index {index} out of range"))
            })?;
            Ok(Some(item.text.clone()))
        })
    }
}

/// Returns the quadrilateral location of decoded barcode `index`.
///
/// # Safety
///
/// `result` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_result_quad(
    result: *const RupdfBarcodeResult,
    index: usize,
) -> RupdfQuad {
    ffi_catch(RupdfQuad::default(), || {
        // SAFETY: checked via `as_ref`.
        unsafe { result.as_ref() }
            .and_then(|r| r.items.get(index))
            .map_or_else(RupdfQuad::default, |item| item.quad.into())
    })
}

/// Frees a [`RupdfBarcode`] handle. Passing `NULL` is a safe no-op.
///
/// # Safety
///
/// `barcode` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_free(barcode: *mut RupdfBarcode) {
    // SAFETY: delegated to `free_box`.
    unsafe { free_box(barcode) };
}

/// Frees a [`RupdfBarcodeResult`] handle. Passing `NULL` is a safe no-op.
///
/// # Safety
///
/// `result` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_barcode_result_free(result: *mut RupdfBarcodeResult) {
    // SAFETY: delegated to `free_box`.
    unsafe { free_box(result) };
}

// =========================================================================
// OCR Engine (`rupdf_ocr_engine`, `rupdf_ocr_result`) C ABI
// =========================================================================

fn resolve_ocr_model_dir(explicit: Option<&str>) -> Result<PathBuf, OcrError> {
    if let Some(dir) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Ok(env_dir) = std::env::var("RUPDF_OCR_MODEL_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    Err(OcrError::ModelNotFound {
        directory: PathBuf::from("."),
        expected_files: vec![
            DEFAULT_DETECTION_MODEL_FILE.to_owned(),
            DEFAULT_RECOGNITION_MODEL_FILE.to_owned(),
        ],
    })
}

/// Creates an [`OcrsEngine`] loading `.rten` text detection and recognition models from `model_dir`
/// (or the `RUPDF_OCR_MODEL_DIR` environment variable when `model_dir` is `NULL` or empty).
///
/// Returns `NULL` with [`RupdfErrorCode::Ocr`] (`ModelNotFound`) when required `.rten` model files
/// are missing; never silently falls back to the 40-glyph template engine.
///
/// # Safety
///
/// `model_dir`, `language`, and `out_err` may be `NULL` or valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_engine_new_ocrs(
    model_dir: *const c_char,
    language: *const c_char,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfOcrEngine {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let dir = resolve_ocr_model_dir(opt_cstr_to_str(model_dir, "model_dir")?)?;
            let lang = match opt_cstr_to_str(language, "language")? {
                Some(spec) if !spec.trim().is_empty() => LanguageSpec::parse(spec)?,
                _ => LanguageSpec::english(),
            };
            let engine = OcrsEngine::from_dir(&dir, &lang)?;
            Ok(RupdfOcrEngine {
                inner: Arc::new(engine),
            })
        })
    }
}

/// Creates an [`OcrsEngine`] directly from in-memory `.rten` detection and recognition model bytes.
///
/// # Safety
///
/// `detection_data` must point to `detection_len` bytes, `recognition_data` must point to
/// `recognition_len` bytes, and `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_engine_new_ocrs_from_bytes(
    detection_data: *const u8,
    detection_len: usize,
    recognition_data: *const u8,
    recognition_len: usize,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfOcrEngine {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            if detection_data.is_null() || detection_len == 0 {
                return Err(FfiError::invalid_arg(
                    "detection_data must be non-null and non-empty",
                ));
            }
            if recognition_data.is_null() || recognition_len == 0 {
                return Err(FfiError::invalid_arg(
                    "recognition_data must be non-null and non-empty",
                ));
            }
            // SAFETY: caller guarantees valid slices of `detection_len` and `recognition_len` bytes.
            let det = std::slice::from_raw_parts(detection_data, detection_len).to_vec();
            // SAFETY: caller guarantees valid slice of `recognition_len` bytes.
            let rec = std::slice::from_raw_parts(recognition_data, recognition_len).to_vec();
            let engine = OcrsEngine::from_bytes(det, rec)?;
            Ok(RupdfOcrEngine {
                inner: Arc::new(engine),
            })
        })
    }
}

/// Creates the explicit 40-glyph Latin/ASCII template OCR engine (intended only when explicitly
/// requested for synthetic tests or constrained ASCII tasks).
#[unsafe(no_mangle)]
pub extern "C" fn rupdf_ocr_engine_new_template() -> *mut RupdfOcrEngine {
    ffi_catch(std::ptr::null_mut(), || {
        Box::into_raw(Box::new(RupdfOcrEngine {
            inner: Arc::new(TemplateOcrEngine::builtin_latin()),
        }))
    })
}

/// Creates the explicit 40-glyph Latin/ASCII template OCR engine.
///
/// Prefer [`rupdf_ocr_engine_new_ocrs`] or [`rupdf_ocr_engine_new_ocrs_from_bytes`] for real
/// document recognition.
#[unsafe(no_mangle)]
pub extern "C" fn rupdf_ocr_engine_new_builtin() -> *mut RupdfOcrEngine {
    rupdf_ocr_engine_new_template()
}

/// Creates a neural OCR engine loading `.rten` (`OcrsEngine`) or local `Safetensors` manifest
/// models from `model_dir` (or `RUPDF_OCR_MODEL_DIR` when `model_dir` is `NULL` or empty).
///
/// Fails with `ModelNotFound` when no models are present in the directory.
///
/// # Safety
///
/// `model_dir` and `out_err` may be `NULL` or valid NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_engine_new_neural(
    model_dir: *const c_char,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfOcrEngine {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let dir = resolve_ocr_model_dir(opt_cstr_to_str(model_dir, "model_dir")?)?;
            let lang = LanguageSpec::english();
            if OcrsEngine::has_model_files(&dir, &lang) {
                let engine = OcrsEngine::from_dir(&dir, &lang)?;
                return Ok(RupdfOcrEngine {
                    inner: Arc::new(engine),
                });
            }
            let mut store = ModelStore::new();
            store.add_directory(dir.clone());
            match store.load_bundle(&lang, &rupdf_core::Limits::default()) {
                Ok(_) => Ok(RupdfOcrEngine {
                    inner: Arc::new(NeuralOcrEngine::new(store)),
                }),
                Err(OcrError::ModelNotInstalled { .. }) => Err(OcrError::ModelNotFound {
                    directory: dir,
                    expected_files: vec![
                        DEFAULT_DETECTION_MODEL_FILE.to_owned(),
                        DEFAULT_RECOGNITION_MODEL_FILE.to_owned(),
                    ],
                }
                .into()),
                Err(err) => Err(err.into()),
            }
        })
    }
}

/// Returns the human-readable name of `engine`. Caller frees with [`crate::rupdf_string_free`].
///
/// # Safety
///
/// `engine` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_engine_name(
    engine: *const RupdfOcrEngine,
    out_err: *mut *mut RupdfError,
) -> *mut c_char {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_string(out_err, || {
            let e = require_ref(engine, "engine")?;
            Ok(Some(e.inner.name().to_owned()))
        })
    }
}

/// Recognizes text in `pixmap` using optional `language` (e.g. `"eng"`, `"eng+deu"`).
///
/// # Safety
///
/// `engine` and `pixmap` must be valid; `language` and `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_recognize_pixmap(
    engine: *const RupdfOcrEngine,
    pixmap: *const RupdfPixmap,
    language: *const c_char,
    out_err: *mut *mut RupdfError,
) -> *mut RupdfOcrResult {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_ptr(out_err, || {
            let e = require_ref(engine, "engine")?;
            let p = require_ref(pixmap, "pixmap")?;
            let opts = match opt_cstr_to_str(language, "language")? {
                Some(lang) if !lang.trim().is_empty() => OcrOptions::for_language(lang)?,
                _ => OcrOptions::default(),
            };
            let res = e.inner.recognize_pixmap(&p.inner, &opts)?;
            Ok(RupdfOcrResult { inner: res })
        })
    }
}

/// Returns the concatenated plain text of `result`. Caller frees with
/// [`crate::rupdf_string_free`].
///
/// # Safety
///
/// `result` must be valid; `out_err` may be `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_result_text(
    result: *const RupdfOcrResult,
    out_err: *mut *mut RupdfError,
) -> *mut c_char {
    // SAFETY: contracts validated below.
    unsafe {
        ffi_try_string(out_err, || {
            let r = require_ref(result, "result")?;
            Ok(Some(r.inner.plain_text()))
        })
    }
}

/// Returns the mean word confidence in `[0.0, 1.0]` of `result`.
///
/// # Safety
///
/// `result` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_result_confidence(result: *const RupdfOcrResult) -> f32 {
    ffi_catch(0.0, || {
        // SAFETY: checked via `as_ref`.
        unsafe { result.as_ref() }.map_or(0.0, |r| r.inner.mean_confidence())
    })
}

/// Returns the number of recognized text blocks in `result`.
///
/// # Safety
///
/// `result` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_result_block_count(result: *const RupdfOcrResult) -> usize {
    ffi_catch(0, || {
        // SAFETY: checked via `as_ref`.
        unsafe { result.as_ref() }.map_or(0, |r| r.inner.blocks.len())
    })
}

/// Frees a [`RupdfOcrEngine`] handle. Passing `NULL` is a safe no-op.
///
/// # Safety
///
/// `engine` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_engine_free(engine: *mut RupdfOcrEngine) {
    // SAFETY: delegated to `free_box`.
    unsafe { free_box(engine) };
}

/// Frees a [`RupdfOcrResult`] handle. Passing `NULL` is a safe no-op.
///
/// # Safety
///
/// `result` must be `NULL` or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rupdf_ocr_result_free(result: *mut RupdfOcrResult) {
    // SAFETY: delegated to `free_box`.
    unsafe { free_box(result) };
}
