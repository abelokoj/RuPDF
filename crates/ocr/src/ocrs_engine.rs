//! Pure-Rust [`OcrsEngine`] integrating `ocrs` and `rten` `.rten` text detection and recognition models.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use ocrs::TextItem as _;
use rupdf_color::ColorSpaceKind;
use rupdf_core::Rect;
use rupdf_font::WritingMode;
use rupdf_render::{Depth, Pixmap};

use crate::OcrError;
use crate::engine::{
    DeskewMode, OcrBlock, OcrChar, OcrEngine, OcrLine, OcrOptions, OcrResult, OcrWord,
    OrientationMode, map_deskewed_rect_to_original, pixel_rect_to_points,
};
use crate::lang::{
    LanguageCode, LanguageSpec, Script, WritingDirection, char_script, detect_script,
};
use crate::layout::{Orientation, detect_orientation};
use crate::nn::CtcDecodeMode;
use crate::preprocess::{GrayBuffer, binarize, estimate_skew};

/// Default `ocrs` text detection model filename.
pub const DEFAULT_DETECTION_MODEL_FILE: &str = "text-detection.rten";
/// Default `ocrs` text recognition model filename.
pub const DEFAULT_RECOGNITION_MODEL_FILE: &str = "text-recognition.rten";

/// Pure-Rust neural OCR engine backed by `ocrs` (`0.14`) and `rten` (`0.28`) `.rten` models.
///
/// Runs end-to-end text word detection, paragraph and line layout analysis, and `CTC` sequence
/// recognition entirely in safe Rust with zero C/C++ FFI and zero runtime downloads.
pub struct OcrsEngine {
    engine: ocrs::OcrEngine,
    primary_lang: LanguageCode,
    extra_engines: Vec<(LanguageCode, ocrs::OcrEngine)>,
    label: String,
}

impl fmt::Debug for OcrsEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OcrsEngine")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl OcrsEngine {
    /// Loads an [`OcrsEngine`] from explicit `.rten` detection and recognition model file paths.
    ///
    /// # Errors
    ///
    /// Returns [`OcrError::ModelNotFound`] if either file does not exist,
    /// [`OcrError::InvalidModelFormat`] if either `.rten` model is malformed or incompatible with
    /// `ocrs`, or [`OcrError::Io`] on filesystem read failures.
    pub fn from_files(
        detection_model: impl AsRef<Path>,
        recognition_model: impl AsRef<Path>,
    ) -> Result<Self, OcrError> {
        let det_path = detection_model.as_ref();
        let rec_path = recognition_model.as_ref();

        let mut missing = Vec::new();
        if !det_path.is_file() {
            missing.push(file_name_or_display(det_path));
        }
        if !rec_path.is_file() {
            missing.push(file_name_or_display(rec_path));
        }
        if !missing.is_empty() {
            let dir = det_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf();
            return Err(OcrError::ModelNotFound {
                directory: dir,
                expected_files: missing,
            });
        }

        let det = load_rten_model_file(det_path, "detection")?;
        let rec = load_rten_model_file(rec_path, "recognition")?;
        Self::from_rten_models(
            det,
            rec,
            LanguageSpec::default().primary().clone(),
            "rupdf-ocrs".to_owned(),
        )
    }

    /// Loads an [`OcrsEngine`] directly from in-memory `.rten` detection and recognition bytes.
    ///
    /// # Errors
    ///
    /// Returns [`OcrError::InvalidModelFormat`] if either buffer is not a valid `ocrs`-compatible
    /// `.rten` model.
    pub fn from_bytes(
        detection_bytes: Vec<u8>,
        recognition_bytes: Vec<u8>,
    ) -> Result<Self, OcrError> {
        let det = rten::Model::load(detection_bytes).map_err(|err| {
            OcrError::InvalidModelFormat(format!("failed to load detection .rten bytes: {err}"))
        })?;
        let rec = rten::Model::load(recognition_bytes).map_err(|err| {
            OcrError::InvalidModelFormat(format!("failed to load recognition .rten bytes: {err}"))
        })?;
        Self::from_rten_models(
            det,
            rec,
            LanguageSpec::default().primary().clone(),
            "rupdf-ocrs(memory)".to_owned(),
        )
    }

    /// Loads an [`OcrsEngine`] from a local directory `dir` for `language`.
    ///
    /// Searches `dir` for `<lang>-detection.rten` or `text-detection.rten` and
    /// `<lang>-recognition.rten` (also checking `<dir>/<lang>/` subdirectories), falling back to
    /// the generic Latin `text-recognition.rten` only for languages supported by that model.
    ///
    /// # Errors
    ///
    /// Returns [`OcrError::UnsupportedLanguage`] when only the generic Latin
    /// `text-recognition.rten` model is present for a non-Latin or unsupported language,
    /// [`OcrError::ModelNotFound`] listing the expected `.rten` filenames when either model is
    /// missing, or [`OcrError::InvalidModelFormat`] if loading fails.
    pub fn from_dir(dir: impl AsRef<Path>, language: &LanguageSpec) -> Result<Self, OcrError> {
        let dir = dir.as_ref();
        let det_path = find_model_in_dir(dir, language, ModelRole::Detection);
        let shared_rec = dir.join(DEFAULT_RECOGNITION_MODEL_FILE);
        let has_shared_rec = shared_rec.is_file();

        let langs = language.languages();
        let mut resolved_recs: Vec<(LanguageCode, PathBuf)> = Vec::with_capacity(langs.len());
        let mut missing_recs: Vec<String> = Vec::new();

        for lang in langs {
            if let Some(specific) = find_single_lang_model_in_dir(dir, lang, ModelRole::Recognition)
            {
                resolved_recs.push((lang.clone(), specific));
            } else if is_generic_latin_rec_supported(lang) {
                if has_shared_rec {
                    resolved_recs.push((lang.clone(), shared_rec.clone()));
                } else {
                    missing_recs.push(format!("{}-recognition.rten", lang.canonical()));
                    if !missing_recs
                        .iter()
                        .any(|name| name == DEFAULT_RECOGNITION_MODEL_FILE)
                    {
                        missing_recs.push(DEFAULT_RECOGNITION_MODEL_FILE.to_owned());
                    }
                }
            } else if has_shared_rec {
                return Err(OcrError::UnsupportedLanguage(format!(
                    "language {:?} ({}) cannot be recognized by the generic Latin model '{}'; \
                     provide a dedicated '{}-recognition.rten' (or '{}-recognition.rten') model in {}",
                    lang.canonical(),
                    lang.script().iso15924(),
                    DEFAULT_RECOGNITION_MODEL_FILE,
                    lang.canonical(),
                    lang.script().model_family(),
                    dir.display()
                )));
            } else {
                missing_recs.push(format!("{}-recognition.rten", lang.canonical()));
            }
        }

        if det_path.is_none() || !missing_recs.is_empty() {
            let primary = language.primary().canonical();
            let mut expected_files = Vec::new();
            if det_path.is_none() {
                expected_files.push(format!("{primary}-detection.rten"));
                expected_files.push(DEFAULT_DETECTION_MODEL_FILE.to_owned());
            }
            expected_files.extend(missing_recs);
            return Err(OcrError::ModelNotFound {
                directory: dir.to_path_buf(),
                expected_files,
            });
        }

        let det_file = det_path.as_deref().expect("checked det_path.is_some()");
        let det = load_rten_model_file(det_file, "detection")?;
        let (primary_lang, first_rec_path) = resolved_recs[0].clone();
        let first_rec = load_rten_model_file(&first_rec_path, "recognition")?;
        let mut engine = Self::from_rten_models(
            det,
            first_rec,
            primary_lang,
            format!("rupdf-ocrs({})", language.canonical_string()),
        )?;

        let mut loaded_rec_paths: Vec<PathBuf> = vec![first_rec_path];
        for (extra_lang, extra_rec_path) in resolved_recs.into_iter().skip(1) {
            if loaded_rec_paths.contains(&extra_rec_path) {
                continue;
            }
            loaded_rec_paths.push(extra_rec_path.clone());
            let det_dup = load_rten_model_file(det_file, "detection")?;
            let rec_dup = load_rten_model_file(&extra_rec_path, "recognition")?;
            let extra = ocrs::OcrEngine::new(ocrs::OcrEngineParams {
                detection_model: Some(det_dup),
                recognition_model: Some(rec_dup),
                ..ocrs::OcrEngineParams::default()
            })
            .map_err(map_ocrs_error)?;
            engine.extra_engines.push((extra_lang, extra));
        }

        Ok(engine)
    }

    /// Returns `true` when `dir` contains any `.rten` model file or candidate for `language`.
    #[must_use]
    pub fn has_model_files(dir: impl AsRef<Path>, language: &LanguageSpec) -> bool {
        let dir = dir.as_ref();
        if find_model_in_dir(dir, language, ModelRole::Detection).is_some()
            || find_model_in_dir(dir, language, ModelRole::Recognition).is_some()
        {
            return true;
        }
        fs::read_dir(dir).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.path().is_file()
                    && entry
                        .path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rten"))
            })
        })
    }

    fn from_rten_models(
        detection_model: rten::Model,
        recognition_model: rten::Model,
        primary_lang: LanguageCode,
        label: String,
    ) -> Result<Self, OcrError> {
        let params = ocrs::OcrEngineParams {
            detection_model: Some(detection_model),
            recognition_model: Some(recognition_model),
            ..ocrs::OcrEngineParams::default()
        };
        let engine = ocrs::OcrEngine::new(params).map_err(map_ocrs_error)?;
        Ok(Self {
            engine,
            primary_lang,
            extra_engines: Vec::new(),
            label,
        })
    }
}

impl OcrEngine for OcrsEngine {
    fn name(&self) -> &str {
        &self.label
    }

    fn recognize_pixmap(
        &self,
        pixmap: &Pixmap,
        options: &OcrOptions,
    ) -> Result<OcrResult, OcrError> {
        options.cancel.check()?;
        if let CtcDecodeMode::BeamSearch { beam_width } = options.ctc_decode
            && beam_width > 1
        {
            return Err(OcrError::InvalidOptions(format!(
                "--ctc-beam {beam_width} is not supported by OcrsEngine (its built-in decoder uses greedy CTC decoding); omit --ctc-beam or use --ocr-engine neural"
            )));
        }
        let raw_gray = GrayBuffer::from_pixmap(pixmap, &options.limits)?;
        let (orig_w, orig_h) = (raw_gray.width() as f32, raw_gray.height() as f32);
        let dpi = raw_gray.dpi();
        let origin = raw_gray.origin();

        let (deskewed, skew_degrees) = match options.deskew {
            DeskewMode::Auto => {
                let deg = estimate_skew(&raw_gray);
                (raw_gray.deskew_by_degrees(deg), deg)
            }
            DeskewMode::Off => (raw_gray, 0.0),
        };

        options.cancel.check()?;
        let writing_mode = options.language.primary().direction().writing_mode();
        let orientation = match options.orientation {
            OrientationMode::Auto if writing_mode != WritingMode::Vertical => {
                let mut bin = binarize(&deskewed, options.binarize);
                bin.normalize_polarity();
                detect_orientation(&bin).0
            }
            OrientationMode::Auto | OrientationMode::Keep => Orientation::Deg0,
        };
        let upright_gray = orientation.straighten_gray(&deskewed);
        let (up_w, up_h) = (upright_gray.width(), upright_gray.height());

        // Guard against u32 overflow inside `ocrs::ImageSource::from_bytes`.
        let _ = up_w
            .checked_mul(up_h)
            .ok_or(OcrError::LimitExceeded("image pixel count overflow"))?;

        // Feed native RGB bytes directly when the upright un-deskewed pixmap is opaque 8-bit RGB,
        // otherwise feed the preprocessed upright 8-bit grayscale buffer.
        let rgb_backing: Option<Vec<u8>> = if skew_degrees.abs() < 0.08
            && orientation == Orientation::Deg0
            && !pixmap.has_alpha()
            && pixmap.format().spots.is_empty()
            && pixmap.format().depth == Depth::Eight
            && pixmap.color_space().kind() == ColorSpaceKind::Rgb
        {
            let area = pixmap.area();
            let mut rgb = Vec::with_capacity(up_w as usize * up_h as usize * 3);
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_8(y) {
                    rgb.extend_from_slice(row);
                }
            }
            (rgb.len() == up_w as usize * up_h as usize * 3).then_some(rgb)
        } else {
            None
        };

        let pixel_slice: &[u8] = rgb_backing
            .as_deref()
            .unwrap_or_else(|| upright_gray.pixels());
        let img_source = ocrs::ImageSource::from_bytes(pixel_slice, (up_w, up_h))
            .map_err(|_| OcrError::InvalidInput("unsupported image dimensions or channels"))?;

        options.cancel.check()?;
        let ocr_input = self
            .engine
            .prepare_input(img_source)
            .map_err(map_ocrs_error)?;

        options.cancel.check()?;
        let word_rects = self
            .engine
            .detect_words(&ocr_input)
            .map_err(map_ocrs_error)?;

        options.cancel.check()?;
        let line_rects = self.engine.find_text_lines(&ocr_input, &word_rects);

        options.cancel.check()?;
        let mut recognized_lines = self
            .engine
            .recognize_text(&ocr_input, &line_rects)
            .map_err(map_ocrs_error)?;
        let mut line_langs: Vec<LanguageCode> =
            vec![self.primary_lang.clone(); recognized_lines.len()];
        for (extra_lang, extra_engine) in &self.extra_engines {
            options.cancel.check()?;
            let alt_lines = extra_engine
                .recognize_text(&ocr_input, &line_rects)
                .map_err(map_ocrs_error)?;
            for ((slot, slot_lang), alt) in recognized_lines
                .iter_mut()
                .zip(line_langs.iter_mut())
                .zip(alt_lines)
            {
                let cur_score = slot.as_ref().map_or(f32::NEG_INFINITY, |line| {
                    score_recognized_line(&line.to_string(), slot_lang)
                });
                let alt_score = alt.as_ref().map_or(f32::NEG_INFINITY, |line| {
                    score_recognized_line(&line.to_string(), extra_lang)
                });
                if alt_score > cur_score {
                    *slot = alt;
                    *slot_lang = extra_lang.clone();
                }
            }
        }

        options.cancel.check()?;
        let up_w_f = up_w as f32;
        let up_h_f = up_h as f32;
        let mut raw_lines = Vec::with_capacity(recognized_lines.len());
        for (opt_line, line_lang) in recognized_lines.into_iter().zip(line_langs) {
            let Some(text_line) = opt_line else {
                continue;
            };
            let target_script = line_lang.script();
            let mut words = Vec::new();
            for text_word in text_line.words() {
                let text = text_word.to_string();
                if text.is_empty() {
                    continue;
                }
                let chars: Vec<RawRecognizedChar> = text_word
                    .chars()
                    .iter()
                    .map(|tc| {
                        let upright_rect = Rect::new(
                            (tc.rect.left() as f32).clamp(0.0, up_w_f),
                            (tc.rect.top() as f32).clamp(0.0, up_h_f),
                            (tc.rect.right() as f32).clamp(0.0, up_w_f),
                            (tc.rect.bottom() as f32).clamp(0.0, up_h_f),
                        );
                        let confidence = estimate_char_confidence(
                            &upright_gray,
                            upright_rect,
                            tc.char,
                            target_script,
                        );
                        RawRecognizedChar {
                            ch: tc.char,
                            upright_rect,
                            confidence,
                        }
                    })
                    .collect();
                if !chars.is_empty() {
                    words.push(RawRecognizedWord { text, chars });
                }
            }
            if !words.is_empty() {
                raw_lines.push(RawRecognizedLine {
                    words,
                    language: line_lang,
                });
            }
        }

        let mut result = assemble_ocr_result(
            raw_lines,
            PageGeometry {
                orig_width: orig_w,
                orig_height: orig_h,
                origin,
                dpi,
                orientation,
                skew_degrees,
            },
            options,
        );
        if options.min_confidence > 0.0 {
            result.warnings.push(
                "OcrsEngine does not expose raw neural softmax probabilities; --min-confidence filtering uses uncalibrated image-contrast and geometry heuristics".to_owned(),
            );
        }
        Ok(result)
    }
}

#[derive(Clone, Copy)]
enum ModelRole {
    Detection,
    Recognition,
}

impl ModelRole {
    const fn suffix(self) -> &'static str {
        match self {
            Self::Detection => "detection.rten",
            Self::Recognition => "recognition.rten",
        }
    }

    const fn default_filename(self) -> &'static str {
        match self {
            Self::Detection => DEFAULT_DETECTION_MODEL_FILE,
            Self::Recognition => DEFAULT_RECOGNITION_MODEL_FILE,
        }
    }
}

fn is_generic_latin_rec_supported(lang: &LanguageCode) -> bool {
    let script_ok = matches!(lang.script(), Script::Latin | Script::Unknown);
    let canonical = lang.canonical();
    let base = canonical.strip_suffix("_vert").unwrap_or(canonical);
    script_ok && base != "vie"
}

/// Scores a recognized text line for multi-language selection using script consistency, printable
/// character quality, and repetition penalties rather than raw string length.
fn score_recognized_line(text: &str, target_lang: &LanguageCode) -> f32 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return f32::NEG_INFINITY;
    }

    let target_script = target_lang.script();
    let mut non_space_count = 0_u32;
    let mut script_match = 0_u32;
    let mut script_mismatch = 0_u32;
    let mut alphanumeric = 0_u32;
    let mut garbage = 0_u32;
    let mut max_repeat_run = 1_u32;
    let mut current_run = 1_u32;
    let mut prev_ch: Option<char> = None;

    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            prev_ch = None;
            current_run = 1;
            continue;
        }
        non_space_count += 1;
        if prev_ch == Some(ch) {
            current_run += 1;
            if current_run > max_repeat_run {
                max_repeat_run = current_run;
            }
        } else {
            current_run = 1;
            prev_ch = Some(ch);
        }

        if ch == '\u{FFFD}' || ch.is_control() {
            garbage += 1;
            continue;
        }
        if ch.is_alphanumeric() {
            alphanumeric += 1;
        }
        let s = char_script(ch);
        if s != Script::Unknown && target_script != Script::Unknown {
            if s == target_script || (target_script == Script::Japanese && s == Script::Han) {
                script_match += 1;
            } else {
                script_mismatch += 1;
            }
        }
    }

    if non_space_count == 0 {
        return f32::NEG_INFINITY;
    }

    let total = non_space_count as f32;
    let script_total = script_match + script_mismatch;
    let script_score = if script_total > 0 {
        let ratio = (script_match as f32 - script_mismatch as f32) / (script_total as f32);
        ratio * 3.0
    } else {
        0.0
    };
    let alnum_ratio = alphanumeric as f32 / total;
    let garbage_penalty = (garbage as f32 / total) * 4.0;
    let repeat_penalty = if max_repeat_run >= 4 && non_space_count > 0 {
        ((max_repeat_run - 3) as f32 / total) * 2.5
    } else {
        0.0
    };
    let len_tiebreak = (1.0 + total).ln() * 0.15;

    script_score + alnum_ratio * 1.5 - garbage_penalty - repeat_penalty + len_tiebreak
}

/// Estimates an honest, image-grounded character confidence in `[0.05, 0.95]` from local pixel
/// contrast, ink fill ratio, box geometry, and script consistency.
fn estimate_char_confidence(gray: &GrayBuffer, rect: Rect, ch: char, target_script: Script) -> f32 {
    if ch.is_whitespace() {
        return 0.85;
    }
    if ch == '\u{FFFD}' || ch.is_control() {
        return 0.10;
    }
    let w = gray.width();
    let h = gray.height();
    if w == 0 || h == 0 || !rect.is_valid() {
        return 0.25;
    }

    let x0 = (rect.x0.floor().max(0.0) as u32).min(w.saturating_sub(1));
    let y0 = (rect.y0.floor().max(0.0) as u32).min(h.saturating_sub(1));
    let x1 = (rect.x1.ceil().max(1.0) as u32).clamp(x0 + 1, w);
    let y1 = (rect.y1.ceil().max(1.0) as u32).clamp(y0 + 1, h);

    let mut min_v = 255_u8;
    let mut max_v = 0_u8;
    let mut sum: u64 = 0;
    let mut count: u64 = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(v) = gray.get(x, y) {
                if v < min_v {
                    min_v = v;
                }
                if v > max_v {
                    max_v = v;
                }
                sum += u64::from(v);
                count += 1;
            }
        }
    }
    if count == 0 {
        return 0.25;
    }

    let contrast = f32::from(max_v.saturating_sub(min_v)) / 255.0;
    let threshold = u16::from(min_v) + u16::from(max_v.saturating_sub(min_v)) / 2;
    let mut dark_count: u64 = 0;
    if max_v > min_v {
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(v) = gray.get(x, y)
                    && u16::from(v) <= threshold
                {
                    dark_count += 1;
                }
            }
        }
    }
    let ink_ratio = dark_count as f32 / count as f32;
    let mean_luma = (sum as f32 / count as f32) / 255.0;

    let mut score = 0.25 + contrast * 0.58;
    if (0.03..=0.92).contains(&ink_ratio) {
        score += 0.08;
    } else if contrast < 0.08 || mean_luma > 0.98 {
        score -= 0.20;
    }
    if rect.width() < 1.0 || rect.height() < 2.0 {
        score *= 0.6;
    }
    let ch_script = char_script(ch);
    if target_script != Script::Unknown
        && ch_script != Script::Unknown
        && ch_script != target_script
        && !(target_script == Script::Japanese && ch_script == Script::Han)
    {
        score -= 0.20;
    }

    score.clamp(0.05, 0.95)
}

fn find_single_lang_model_in_dir(
    dir: &Path,
    lang: &LanguageCode,
    role: ModelRole,
) -> Option<PathBuf> {
    let suffix = role.suffix();
    let default_name = role.default_filename();
    let canonical = lang.canonical();
    let mut candidates = vec![dir.join(format!("{canonical}-{suffix}"))];
    let bcp47 = lang.bcp47();
    if bcp47 != canonical {
        candidates.push(dir.join(format!("{bcp47}-{suffix}")));
    }
    let family = lang.script().model_family();
    if family != canonical {
        candidates.push(dir.join(format!("{family}-{suffix}")));
    }
    candidates.push(dir.join(canonical).join(default_name));
    candidates.into_iter().find(|p| p.is_file())
}

fn find_model_in_dir(dir: &Path, language: &LanguageSpec, role: ModelRole) -> Option<PathBuf> {
    let suffix = role.suffix();
    let default_name = role.default_filename();
    let mut candidates: Vec<PathBuf> = Vec::new();

    for lang in language.languages() {
        let canonical = lang.canonical();
        candidates.push(dir.join(format!("{canonical}-{suffix}")));
        let bcp47 = lang.bcp47();
        if bcp47 != canonical {
            candidates.push(dir.join(format!("{bcp47}-{suffix}")));
        }
        let family = lang.script().model_family();
        if family != canonical {
            candidates.push(dir.join(format!("{family}-{suffix}")));
        }
    }
    candidates.push(dir.join(default_name));
    for lang in language.languages() {
        candidates.push(dir.join(lang.canonical()).join(default_name));
    }

    candidates.into_iter().find(|path| path.is_file())
}

fn file_name_or_display(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn load_rten_model_file(path: &Path, role: &str) -> Result<rten::Model, OcrError> {
    match rten::Model::load_file(path) {
        Ok(model) => Ok(model),
        Err(err) if err.kind() == rten::LoadErrorKind::UnknownFileType => {
            let bytes = fs::read(path)?;
            rten::Model::load(bytes).map_err(|load_err| {
                OcrError::InvalidModelFormat(format!(
                    "failed to load {role} model {}: {load_err}",
                    path.display()
                ))
            })
        }
        Err(err) => Err(OcrError::InvalidModelFormat(format!(
            "failed to load {role} model {}: {err}",
            path.display()
        ))),
    }
}

fn map_ocrs_error(err: ocrs::OcrError) -> OcrError {
    OcrError::InvalidModelFormat(format!("ocrs engine error: {err:#}"))
}

#[derive(Debug, Clone)]
struct RawRecognizedChar {
    ch: char,
    upright_rect: Rect,
    confidence: f32,
}

#[derive(Debug, Clone)]
struct RawRecognizedWord {
    text: String,
    chars: Vec<RawRecognizedChar>,
}

#[derive(Debug, Clone)]
struct RawRecognizedLine {
    words: Vec<RawRecognizedWord>,
    language: LanguageCode,
}

#[derive(Debug, Clone, Copy)]
struct PageGeometry {
    orig_width: f32,
    orig_height: f32,
    origin: (i32, i32),
    dpi: (f32, f32),
    orientation: Orientation,
    skew_degrees: f32,
}

fn assemble_ocr_result(
    raw_lines: Vec<RawRecognizedLine>,
    geom: PageGeometry,
    options: &OcrOptions,
) -> OcrResult {
    let bcp47 = options.language.primary().bcp47().to_owned();
    let mut ocr_lines: Vec<OcrLine> = Vec::new();
    let mut full_text = String::new();

    let map_upright_to_points = |upright_rect: Rect| -> Rect {
        let deskewed_px =
            geom.orientation
                .map_rect_to_original(upright_rect, geom.orig_width, geom.orig_height);
        let orig_px = map_deskewed_rect_to_original(
            deskewed_px,
            geom.skew_degrees,
            geom.orig_width,
            geom.orig_height,
        );
        pixel_rect_to_points(orig_px, geom.origin, geom.dpi)
    };

    for raw_line in raw_lines {
        let line_lang_bcp47 = raw_line.language.bcp47().to_owned();
        let line_writing_mode = raw_line.language.direction().writing_mode();
        let mut word_entries: Vec<(f32, OcrWord)> = Vec::new();
        for raw_word in raw_line.words {
            if raw_word.text.is_empty() || raw_word.chars.is_empty() {
                continue;
            }
            let mut conf_sum = 0.0_f32;
            let mut upright_word_x1 = f32::NEG_INFINITY;
            let mut word_bounds = Rect::INVALID;
            let mut chars = Vec::with_capacity(raw_word.chars.len());
            for rc in raw_word.chars {
                upright_word_x1 = upright_word_x1.max(rc.upright_rect.x1);
                let pt_bounds = map_upright_to_points(rc.upright_rect);
                let conf = rc.confidence.clamp(0.0, 1.0);
                conf_sum += conf;
                word_bounds = enclose_rect(word_bounds, pt_bounds);
                chars.push(OcrChar {
                    ch: rc.ch,
                    bounds: pt_bounds,
                    confidence: conf,
                });
            }
            let word_conf = conf_sum / chars.len() as f32;
            if word_conf < options.min_confidence {
                continue;
            }
            let baseline = word_bounds.y0 + word_bounds.height() * 0.82;
            word_entries.push((
                upright_word_x1,
                OcrWord {
                    text: raw_word.text,
                    bounds: word_bounds,
                    baseline: Some(baseline),
                    confidence: word_conf,
                    chars,
                },
            ));
        }

        if !word_entries.is_empty() {
            let line_str_probe: String =
                word_entries.iter().map(|(_, w)| w.text.as_str()).collect();
            let script = detect_script(&line_str_probe);
            if line_writing_mode == WritingMode::Horizontal
                && (raw_line.language.direction() == WritingDirection::RightToLeft
                    || options.language.primary().direction() == WritingDirection::RightToLeft
                    || script.direction() == WritingDirection::RightToLeft)
            {
                // Sort in upright space before orientation mapping so 90/180/270 deg rotated
                // RTL pages preserve true right-to-left reading order.
                word_entries.sort_by(|a, b| b.0.total_cmp(&a.0));
            }
            let ocr_words: Vec<OcrWord> = word_entries.into_iter().map(|(_, w)| w).collect();
            for w in &ocr_words {
                if !full_text.is_empty() {
                    full_text.push(' ');
                }
                full_text.push_str(&w.text);
            }
            let line_bounds = ocr_words
                .iter()
                .fold(Rect::INVALID, |acc, w| enclose_rect(acc, w.bounds));
            let line_conf =
                ocr_words.iter().map(|w| w.confidence).sum::<f32>() / ocr_words.len() as f32;
            let baseline = line_bounds.y0 + line_bounds.height() * 0.82;
            ocr_lines.push(OcrLine {
                words: ocr_words,
                bounds: line_bounds,
                baseline,
                confidence: line_conf,
                language: Some(line_lang_bcp47),
                script,
                writing_mode: line_writing_mode,
            });
        }
    }

    let detected_script = detect_script(&full_text);
    let blocks = group_lines_into_blocks(ocr_lines, detected_script);
    let page_bounds = pixel_rect_to_points(
        Rect::new(0.0, 0.0, geom.orig_width, geom.orig_height),
        geom.origin,
        geom.dpi,
    );

    OcrResult {
        blocks,
        page_bounds,
        dpi: geom.dpi,
        orientation: geom.orientation,
        skew_degrees: geom.skew_degrees,
        detected_script,
        language: Some(bcp47),
        warnings: Vec::new(),
    }
}

fn enclose_rect(acc: Rect, next: Rect) -> Rect {
    if !next.is_valid() {
        return acc;
    }
    if !acc.is_valid() {
        return next;
    }
    Rect::new(
        acc.x0.min(next.x0),
        acc.y0.min(next.y0),
        acc.x1.max(next.x1),
        acc.y1.max(next.y1),
    )
}

fn group_lines_into_blocks(lines: Vec<OcrLine>, fallback_script: Script) -> Vec<OcrBlock> {
    let mut blocks: Vec<OcrBlock> = Vec::new();
    let mut current_lines: Vec<OcrLine> = Vec::new();

    for line in lines {
        let belongs_to_current = current_lines.last().is_some_and(|prev| {
            let h_overlap = prev.bounds.x1.min(line.bounds.x1) > prev.bounds.x0.max(line.bounds.x0);
            let max_h = prev.bounds.height().max(line.bounds.height()).max(1.0);
            let v_gap = line.bounds.y0 - prev.bounds.y1;
            line.bounds.y0 >= prev.bounds.y0 && h_overlap && v_gap <= max_h * 1.75
        });

        if !belongs_to_current && !current_lines.is_empty() {
            blocks.push(finish_block(
                std::mem::take(&mut current_lines),
                fallback_script,
            ));
        }
        current_lines.push(line);
    }
    if !current_lines.is_empty() {
        blocks.push(finish_block(current_lines, fallback_script));
    }
    blocks
}

fn finish_block(lines: Vec<OcrLine>, fallback_script: Script) -> OcrBlock {
    let bounds = lines
        .iter()
        .fold(Rect::INVALID, |acc, l| enclose_rect(acc, l.bounds));
    let mut block_text = String::new();
    for line in &lines {
        block_text.push_str(&line.text());
    }
    let script = {
        let detected = detect_script(&block_text);
        if detected == Script::Unknown {
            fallback_script
        } else {
            detected
        }
    };
    OcrBlock {
        lines,
        bounds,
        script,
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::lang::Script;

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!(
                "rupdf_ocr_ocrs_test_{label}_{}_{}",
                std::process::id(),
                id
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn ocrs_engine_is_send_and_sync() {
        const fn assert_send_sync<T: Send + Sync + 'static>() {}
        assert_send_sync::<OcrsEngine>();
    }

    #[test]
    fn from_dir_reports_missing_rten_filenames() {
        let tmp = TempDir::new("missing_dir");
        let lang = LanguageSpec::parse("deu").expect("parse deu");

        let err = OcrsEngine::from_dir(&tmp.path, &lang).expect_err("empty dir must fail");
        match err {
            OcrError::ModelNotFound {
                ref directory,
                ref expected_files,
            } => {
                assert_eq!(directory, &tmp.path);
                assert!(expected_files.contains(&"deu-detection.rten".to_owned()));
                assert!(expected_files.contains(&"text-detection.rten".to_owned()));
                assert!(expected_files.contains(&"deu-recognition.rten".to_owned()));
                assert!(expected_files.contains(&"text-recognition.rten".to_owned()));
            }
            other => panic!("expected ModelNotFound, got {other:?}"),
        }

        // When detection file exists, only the missing recognition filenames are reported.
        fs::write(tmp.path.join("text-detection.rten"), b"not-a-valid-model")
            .expect("write dummy det");
        assert!(OcrsEngine::has_model_files(&tmp.path, &lang));
        let partial_err =
            OcrsEngine::from_dir(&tmp.path, &lang).expect_err("missing recognition must fail");
        match partial_err {
            OcrError::ModelNotFound {
                ref expected_files, ..
            } => {
                assert!(!expected_files.contains(&"text-detection.rten".to_owned()));
                assert!(expected_files.contains(&"deu-recognition.rten".to_owned()));
                assert!(expected_files.contains(&"text-recognition.rten".to_owned()));
            }
            other => panic!("expected ModelNotFound for recognition, got {other:?}"),
        }

        // When both files exist (even with invalid payloads), `from_dir` resolves them and returns
        // InvalidModelFormat instead of ModelNotFound.
        fs::write(tmp.path.join("deu-recognition.rten"), b"not-a-valid-model")
            .expect("write dummy rec");
        let fmt_err = OcrsEngine::from_dir(&tmp.path, &lang).expect_err("corrupt rten must fail");
        assert!(
            matches!(fmt_err, OcrError::InvalidModelFormat(_)),
            "expected InvalidModelFormat, got {fmt_err:?}"
        );
    }

    #[test]
    fn from_files_and_from_bytes_validate_inputs() {
        let tmp = TempDir::new("from_files");
        let det = tmp.path.join("missing-det.rten");
        let rec = tmp.path.join("missing-rec.rten");

        let err = OcrsEngine::from_files(&det, &rec).expect_err("missing files");
        assert!(matches!(err, OcrError::ModelNotFound { .. }));

        let bytes_err =
            OcrsEngine::from_bytes(b"bad-det".to_vec(), b"bad-rec".to_vec()).expect_err("bad rten");
        assert!(matches!(bytes_err, OcrError::InvalidModelFormat(_)));
    }

    #[test]
    fn assemble_result_maps_orientation_deskew_points_and_filters_confidence() {
        // Original image is 200x100 at 144 DPI (so 1 px = 0.5 pt), rotated 90 degrees CW.
        // Upright straightened image is therefore 100x200.
        let eng_lang = LanguageCode::parse("eng").expect("parse eng");
        let line1 = RawRecognizedLine {
            language: eng_lang.clone(),
            words: vec![
                RawRecognizedWord {
                    text: "HIGH".to_owned(),
                    chars: vec![
                        RawRecognizedChar {
                            ch: 'H',
                            upright_rect: Rect::new(10.0, 20.0, 20.0, 40.0),
                            confidence: 0.95,
                        },
                        RawRecognizedChar {
                            ch: 'I',
                            upright_rect: Rect::new(20.0, 20.0, 28.0, 40.0),
                            confidence: 0.95,
                        },
                        RawRecognizedChar {
                            ch: 'G',
                            upright_rect: Rect::new(28.0, 20.0, 38.0, 40.0),
                            confidence: 0.95,
                        },
                        RawRecognizedChar {
                            ch: 'H',
                            upright_rect: Rect::new(38.0, 20.0, 48.0, 40.0),
                            confidence: 0.95,
                        },
                    ],
                },
                RawRecognizedWord {
                    text: "LOW".to_owned(),
                    chars: vec![RawRecognizedChar {
                        ch: 'L',
                        upright_rect: Rect::new(60.0, 20.0, 70.0, 40.0),
                        confidence: 0.30,
                    }],
                },
            ],
        };
        let line2_second_paragraph = RawRecognizedLine {
            language: eng_lang,
            words: vec![RawRecognizedWord {
                text: "NEXT".to_owned(),
                chars: vec![RawRecognizedChar {
                    ch: 'N',
                    upright_rect: Rect::new(10.0, 140.0, 30.0, 160.0),
                    confidence: 0.90,
                }],
            }],
        };

        let opts = OcrOptions {
            min_confidence: 0.5,
            ..OcrOptions::default()
        };

        let res = assemble_ocr_result(
            vec![line1, line2_second_paragraph],
            PageGeometry {
                orig_width: 200.0,
                orig_height: 100.0,
                origin: (0, 0),
                dpi: (144.0, 144.0),
                orientation: Orientation::Deg90,
                skew_degrees: 0.0,
            },
            &opts,
        );

        // Low-confidence word "LOW" was dropped; "HIGH" and "NEXT" remain in 2 separate blocks
        // (because in Deg90 coordinates they sit at disjoint X positions: x=[80..90] vs x=[20..30]).
        assert_eq!(res.plain_text(), "HIGH\nNEXT");
        assert_eq!(res.blocks.len(), 2);
        assert_eq!(res.detected_script, Script::Latin);
        assert_eq!(res.page_bounds, Rect::new(0.0, 0.0, 100.0, 50.0));
        // For Deg90: upright [10..48, 20..40] maps to original [200-40..200-20, 10..48] = [160..180, 10..48] px
        // At 144 DPI (0.5 pt/px), that equals [80..90, 5..24] pt.
        let high_word = &res.blocks[0].lines[0].words[0];
        assert_eq!(high_word.bounds, Rect::new(80.0, 5.0, 90.0, 24.0));
    }

    #[test]
    fn from_dir_rejects_non_latin_language_with_only_generic_latin_model() {
        let tmp = TempDir::new("non_latin_generic");
        fs::write(tmp.path.join("text-detection.rten"), b"dummy-det").expect("write det");
        fs::write(tmp.path.join("text-recognition.rten"), b"dummy-rec").expect("write rec");

        for code in [
            "ara", "chi_sim", "chi_tra", "jpn", "kor", "rus", "heb", "hin", "tha", "ell", "ukr",
            "fas", "ben", "tam", "vie", "eng+ara",
        ] {
            let spec = LanguageSpec::parse(code).expect("parse language code");
            let err = OcrsEngine::from_dir(&tmp.path, &spec)
                .expect_err("non-Latin language must not silently use generic Latin model");
            assert!(
                matches!(err, OcrError::UnsupportedLanguage(_)),
                "expected UnsupportedLanguage for {code}, got {err:?}"
            );
        }

        // Latin language resolves the generic model and reaches format validation.
        let eng = LanguageSpec::parse("eng").expect("parse eng");
        let eng_err = OcrsEngine::from_dir(&tmp.path, &eng).expect_err("dummy rten bytes");
        assert!(
            matches!(eng_err, OcrError::InvalidModelFormat(_)),
            "expected InvalidModelFormat for eng with generic model, got {eng_err:?}"
        );
    }

    #[test]
    fn model_not_found_display_includes_download_instructions() {
        let err = OcrError::ModelNotFound {
            directory: PathBuf::from("/models"),
            expected_files: vec![
                "text-detection.rten".to_owned(),
                "text-recognition.rten".to_owned(),
            ],
        };
        let msg = err.to_string();
        assert!(msg.contains("https://github.com/robertknight/ocrs"));
        assert!(msg.contains("text-detection.rten"));
        assert!(msg.contains("text-recognition.rten"));
    }

    #[test]
    fn score_recognized_line_prefers_script_fit_over_raw_length() {
        let rus = LanguageCode::parse("rus").expect("parse rus");
        let eng = LanguageCode::parse("eng").expect("parse eng");
        let good_rus = score_recognized_line("Привет", &rus);
        let long_latin_noise = score_recognized_line("||||||||||||||", &eng);
        let wrong_script_long = score_recognized_line("abcdefghijklmno", &rus);
        assert!(
            good_rus > wrong_script_long,
            "script-matching Cyrillic ({good_rus}) must beat longer Latin ({wrong_script_long})"
        );
        assert!(
            score_recognized_line("Hi", &eng) > long_latin_noise,
            "valid short word must beat longer repeated-bar garbage"
        );
    }

    #[test]
    fn estimate_char_confidence_reflects_contrast_and_stays_below_one() {
        let mut pixels = vec![255_u8; 40 * 20];
        for y in 4..16 {
            for x in 4..12 {
                pixels[y * 40 + x] = 10;
            }
        }
        let gray = GrayBuffer::from_pixels(
            40,
            20,
            pixels,
            (150.0, 150.0),
            &rupdf_core::Limits::default(),
        )
        .expect("build gray buffer");
        let crisp =
            estimate_char_confidence(&gray, Rect::new(2.0, 2.0, 14.0, 18.0), 'A', Script::Latin);
        let blank =
            estimate_char_confidence(&gray, Rect::new(20.0, 2.0, 34.0, 18.0), 'A', Script::Latin);
        assert!(crisp > blank, "crisp ({crisp}) must exceed blank ({blank})");
        assert!(crisp < 1.0, "heuristic confidence must not claim 1.0");
    }

    #[test]
    fn assemble_result_preserves_per_line_winning_language_tag() {
        let eng = LanguageCode::parse("eng").expect("parse eng");
        let deu = LanguageCode::parse("deu").expect("parse deu");
        let line_en = RawRecognizedLine {
            language: eng,
            words: vec![RawRecognizedWord {
                text: "Hello".to_owned(),
                chars: vec![RawRecognizedChar {
                    ch: 'H',
                    upright_rect: Rect::new(10.0, 10.0, 50.0, 24.0),
                    confidence: 0.9,
                }],
            }],
        };
        let line_de = RawRecognizedLine {
            language: deu,
            words: vec![RawRecognizedWord {
                text: "Hallo".to_owned(),
                chars: vec![RawRecognizedChar {
                    ch: 'H',
                    upright_rect: Rect::new(10.0, 80.0, 50.0, 94.0),
                    confidence: 0.9,
                }],
            }],
        };
        let opts = OcrOptions {
            language: LanguageSpec::parse("eng+deu").expect("parse eng+deu"),
            ..Default::default()
        };
        let res = assemble_ocr_result(
            vec![line_en, line_de],
            PageGeometry {
                orig_width: 200.0,
                orig_height: 200.0,
                origin: (0, 0),
                dpi: (72.0, 72.0),
                orientation: Orientation::Deg0,
                skew_degrees: 0.0,
            },
            &opts,
        );
        let langs: Vec<Option<&str>> = res
            .blocks
            .iter()
            .flat_map(|b| b.lines.iter())
            .map(|l| l.language.as_deref())
            .collect();
        assert_eq!(langs, vec![Some("en"), Some("de")]);
    }

    #[test]
    fn assemble_result_sorts_rtl_words_in_upright_space_across_rotations() {
        let ara = LanguageCode::parse("ara").expect("parse ara");
        let opts = OcrOptions {
            language: LanguageSpec::parse("ara").expect("parse ara"),
            ..Default::default()
        };

        // In upright space, "FIRST" sits on the right (x=60..90) and "SECOND" sits on the left
        // (x=10..40). RTL reading order must always place the rightmost upright word first,
        // regardless of whether the source scan was rotated 90, 180, or 270 degrees.
        for orientation in [
            Orientation::Deg0,
            Orientation::Deg90,
            Orientation::Deg180,
            Orientation::Deg270,
        ] {
            let rtl_line = RawRecognizedLine {
                language: ara.clone(),
                words: vec![
                    RawRecognizedWord {
                        text: "يسار".to_owned(),
                        chars: vec![RawRecognizedChar {
                            ch: 'ي',
                            upright_rect: Rect::new(10.0, 20.0, 40.0, 36.0),
                            confidence: 0.9,
                        }],
                    },
                    RawRecognizedWord {
                        text: "يمين".to_owned(),
                        chars: vec![RawRecognizedChar {
                            ch: 'ي',
                            upright_rect: Rect::new(60.0, 20.0, 90.0, 36.0),
                            confidence: 0.9,
                        }],
                    },
                ],
            };
            let res = assemble_ocr_result(
                vec![rtl_line],
                PageGeometry {
                    orig_width: 120.0,
                    orig_height: 120.0,
                    origin: (0, 0),
                    dpi: (72.0, 72.0),
                    orientation,
                    skew_degrees: 0.0,
                },
                &opts,
            );
            let line = &res.blocks[0].lines[0];
            let texts: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
            assert_eq!(
                texts,
                vec!["يمين", "يسار"],
                "RTL word order failed under orientation {orientation:?}"
            );
            assert_eq!(line.language.as_deref(), Some("ar"));
        }
    }
}
