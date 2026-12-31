//! Shared I/O channels, colorspace parsing, pixmap conversions, and JSON helpers.

use std::borrow::Cow;
use std::env;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use rupdf::{NotesPlacement, OfficeOptions, TrackedChanges};
use rupdf_codec::image::{AlphaMode, ImageData, SampleModel};
use rupdf_color::{ColorSpace, ColorSpaceKind, IccProfile};
use rupdf_core::{CancelToken, ColorRgba8, Limits};
use rupdf_display::{
    DEFAULT_MAX_EVENTS, Device, DeviceError, Event, Layout, PageError, PageOptions, PageParts,
    Usage,
};
use rupdf_font::cmap::{BundledCMaps, CMapSource};
use rupdf_font::{Font, FontLibrary};
use rupdf_ocr::OcrOutputFormat;
use rupdf_output::OutputFormat;
use rupdf_pdf::PdfDocument;
use rupdf_pdf::resource::LoaderOptions;
use rupdf_pdf::syntax::File as PdfFile;
use rupdf_pdf::syntax::write::{WriteOptions as PdfWriteOptions, save as save_pdf_file};
use rupdf_render::{AlphaChannel, Depth, Pixmap, Samples};
use rupdf_stext::{ReadingOrder, StextOptions, TextDevice, TextPage};

use crate::args::ParsedArgs;
use crate::error::{CliError, CliResult};

/// Output streams passed to every CLI command so tests can capture stdout/stderr without spawning
/// subprocesses.
pub struct RunIo<'a> {
    /// Standard output sink.
    pub stdout: &'a mut dyn Write,
    /// Standard error sink.
    pub stderr: &'a mut dyn Write,
    /// Program name reported in usage and error messages (e.g. `"rupdf"` or `"rupdf-raster"`).
    pub program: String,
    /// Global `--json` mode enabled before the subcommand.
    pub global_json: bool,
    /// Global `--strict-warnings` mode returning non-zero when any warning is emitted.
    pub strict_warnings: bool,
    /// Warnings collected during this CLI invocation.
    pub warnings: Vec<String>,
    /// Active cooperative cancellation token (armed by `--timeout <secs>` when specified).
    pub cancel: CancelToken,
    /// Global `--font-dir` directories specified before the subcommand.
    pub font_dirs: Vec<PathBuf>,
    /// Global `--cmap-dir` directories specified before the subcommand.
    pub cmap_dirs: Vec<PathBuf>,
    /// Optional per-page Form `XObject` expansion limit override (`--max-form-expansions`).
    pub max_form_expansions: Option<usize>,
}

impl<'a> RunIo<'a> {
    /// Creates an I/O bundle targeting `stdout` and `stderr`.
    #[must_use]
    pub fn new(
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
        program: impl Into<String>,
    ) -> Self {
        Self {
            stdout,
            stderr,
            program: program.into(),
            global_json: false,
            strict_warnings: false,
            warnings: Vec::new(),
            cancel: CancelToken::new(),
            font_dirs: Vec::new(),
            cmap_dirs: Vec::new(),
            max_form_expansions: None,
        }
    }

    /// Records a warning message for `--strict-warnings` tracking without duplicating identical entries.
    pub fn record_warning(&mut self, message: impl Into<String>) {
        let msg = message.into();
        if !self.warnings.iter().any(|existing| existing == &msg) {
            self.warnings.push(msg);
        }
    }

    /// Records a warning and writes `warning: <message>` to `stderr`.
    ///
    /// # Errors
    ///
    /// Returns [`std::io::Error`] if writing to `stderr` fails.
    pub fn emit_warning(&mut self, message: impl Into<String>) -> std::io::Result<()> {
        let msg = message.into();
        let is_new = !self.warnings.iter().any(|existing| existing == &msg);
        if is_new {
            self.warnings.push(msg.clone());
            writeln!(self.stderr, "warning: {msg}")?;
        }
        Ok(())
    }

    /// Returns `true` if at least one warning has been recorded during this invocation.
    #[must_use]
    pub fn has_warnings(&self) -> bool {
        !self.warnings.is_empty()
    }

    /// Returns all warnings recorded during this invocation.
    #[must_use]
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Returns a clone of the active [`CancelToken`] for this invocation.
    #[must_use]
    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    /// Writes a pretty-printed JSON payload to `stdout` followed by a newline.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Json`] or [`CliError::Io`] if writing fails.
    pub fn write_json(&mut self, value: &serde_json::Value) -> CliResult<()> {
        let text = serde_json::to_string_pretty(value)?;
        writeln!(self.stdout, "{text}")?;
        Ok(())
    }
}

/// Parsed color space + alpha selection from `-c <name>`.
#[derive(Debug, Clone)]
pub(crate) struct ParsedColorSpace {
    /// Target color space.
    pub(crate) space: ColorSpace,
    /// Whether an alpha channel was requested.
    pub(crate) alpha: AlphaChannel,
    /// Whether 1-bit monochrome halftoning was requested (`-c mono`).
    pub(crate) mono: bool,
}

/// Parses a `-c` colorspace string (`mono`, `gray`, `grayalpha`, `rgb`,
/// `rgbalpha`, `bgr`, `bgralpha`, `cmyk`, `cmykalpha`, or `icc:<path>`).
///
/// # Errors
///
/// Returns [`CliError::Usage`] for unrecognized names or unreadable ICC profiles.
pub(crate) fn parse_colorspace(spec: &str) -> CliResult<ParsedColorSpace> {
    let trimmed = spec.trim();
    if let Some(icc_path) = trimmed
        .strip_prefix("icc:")
        .or_else(|| trimmed.strip_prefix("ICC:"))
    {
        let bytes = fs::read(icc_path).map_err(|err| {
            CliError::runtime(format!("cannot read ICC profile {icc_path:?}: {err}"))
        })?;
        let profile = IccProfile::parse(&bytes)?;
        let space = ColorSpace::from_icc(&bytes, profile.components())?;
        return Ok(ParsedColorSpace {
            space,
            alpha: AlphaChannel::None,
            mono: false,
        });
    }

    match trimmed.to_ascii_lowercase().as_str() {
        "m" | "mono" => Ok(ParsedColorSpace {
            space: ColorSpace::device_gray(),
            alpha: AlphaChannel::None,
            mono: true,
        }),
        "g" | "gray" | "grey" => Ok(ParsedColorSpace {
            space: ColorSpace::device_gray(),
            alpha: AlphaChannel::None,
            mono: false,
        }),
        "ga" | "grayalpha" | "greyalpha" => Ok(ParsedColorSpace {
            space: ColorSpace::device_gray(),
            alpha: AlphaChannel::Premultiplied,
            mono: false,
        }),
        "rgb" => Ok(ParsedColorSpace {
            space: ColorSpace::device_rgb(),
            alpha: AlphaChannel::None,
            mono: false,
        }),
        "rgba" | "rgbalpha" => Ok(ParsedColorSpace {
            space: ColorSpace::device_rgb(),
            alpha: AlphaChannel::Premultiplied,
            mono: false,
        }),
        "bgr" => Ok(ParsedColorSpace {
            space: ColorSpace::device_bgr(),
            alpha: AlphaChannel::None,
            mono: false,
        }),
        "bgra" | "bgralpha" => Ok(ParsedColorSpace {
            space: ColorSpace::device_bgr(),
            alpha: AlphaChannel::Premultiplied,
            mono: false,
        }),
        "cmyk" => Ok(ParsedColorSpace {
            space: ColorSpace::device_cmyk(),
            alpha: AlphaChannel::None,
            mono: false,
        }),
        "cmyka" | "cmykalpha" => Ok(ParsedColorSpace {
            space: ColorSpace::device_cmyk(),
            alpha: AlphaChannel::Premultiplied,
            mono: false,
        }),
        _ => Err(CliError::usage(format!(
            "unknown colorspace {spec:?}; expected mono, gray, grayalpha, rgb, rgbalpha, bgr, \
             bgralpha, cmyk, cmykalpha, or icc:<path>"
        ))),
    }
}

/// Parses a human-friendly byte limit (`655360`, `64M`, `1G`, `512K`).
///
/// # Errors
///
/// Returns [`CliError::Usage`] if the size string is malformed or overflows `usize`.
pub(crate) fn parse_byte_size(text: &str) -> CliResult<usize> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage("empty byte size"));
    }
    let (digits, mult) = match trimmed.as_bytes().last().copied() {
        Some(b'k' | b'K') => (&trimmed[..trimmed.len() - 1], 1024_usize),
        Some(b'm' | b'M') => (&trimmed[..trimmed.len() - 1], 1024 * 1024),
        Some(b'g' | b'G') => (&trimmed[..trimmed.len() - 1], 1024 * 1024 * 1024),
        _ => (trimmed, 1_usize),
    };
    let base: usize = digits
        .trim()
        .parse()
        .map_err(|_| CliError::usage(format!("invalid byte limit {text:?}")))?;
    base.checked_mul(mult)
        .ok_or_else(|| CliError::usage(format!("byte limit {text:?} overflows usize")))
}

/// Parses a positive `--max-form-expansions <N>` integer override (`>= 1`).
///
/// # Errors
///
/// Returns [`CliError::Usage`] if `raw` is not a positive `usize`.
pub(crate) fn parse_max_form_expansions(raw: &str) -> CliResult<usize> {
    let trimmed = raw.trim();
    let value: usize = trimmed.parse().map_err(|_| {
        CliError::usage(format!(
            "invalid '--max-form-expansions' value {raw:?}; expected a positive integer >= 1"
        ))
    })?;
    if value == 0 {
        return Err(CliError::usage(
            "invalid '--max-form-expansions' value \"0\"; expected a positive integer >= 1",
        ));
    }
    Ok(value)
}

/// Resolves the effective per-page Form `XObject` expansion override from command-local flags
/// (highest precedence) or global [`RunIo::max_form_expansions`].
///
/// # Errors
///
/// Returns [`CliError::Usage`] if the local `--max-form-expansions` value is invalid.
pub(crate) fn resolve_max_form_expansions(
    io: &RunIo<'_>,
    parsed: &ParsedArgs,
) -> CliResult<Option<usize>> {
    match parsed.long_value("max-form-expansions") {
        Some(raw) => Ok(Some(parse_max_form_expansions(raw)?)),
        None => Ok(io.max_form_expansions),
    }
}

/// Builds [`PageOptions`] configured with `cancel` and an optional `--max-form-expansions` cap
/// applied to both flat and nested Form `XObject` limits (with a scaled page-event ceiling).
#[must_use]
pub(crate) fn page_options_with_form_limit(
    cancel: CancelToken,
    max_form_expansions: Option<usize>,
) -> PageOptions {
    let mut page_opts = PageOptions::default();
    page_opts.usage = Usage::View;
    page_opts.parts = PageParts::All;
    page_opts.cancel = cancel;
    if let Some(limit) = max_form_expansions {
        page_opts.max_form_expansions = Some(limit);
        page_opts.max_nested_form_expansions = Some(limit);
        page_opts.max_events = Some(limit.saturating_mul(10).max(DEFAULT_MAX_EVENTS));
    }
    page_opts
}

/// Builds [`PageOptions`] tuned for pure-text extraction (`skip_system_fonts = true`,
/// `skip_images_and_clips = true`) with an optional `--max-form-expansions` cap.
#[must_use]
pub(crate) fn page_options_for_text(
    cancel: CancelToken,
    max_form_expansions: Option<usize>,
) -> PageOptions {
    let mut page_opts = page_options_with_form_limit(cancel, max_form_expansions);
    page_opts.skip_system_fonts = true;
    page_opts.skip_images_and_clips = true;
    page_opts
}

/// Returns `true` when `fmt` produces pure text or structured text without embedded images or
/// vector paths by default.
#[must_use]
pub(crate) const fn is_pure_text_format(fmt: OutputFormat) -> bool {
    matches!(
        fmt,
        OutputFormat::Text
            | OutputFormat::FlatText
            | OutputFormat::StextXml
            | OutputFormat::StextJson
    )
}

/// Builds [`PageOptions`] for `fmt`, enabling `skip_system_fonts` on all `rupdf-stext`-backed
/// formats and `skip_images_and_clips` on pure-text formats unless `extra_writer_opts` explicitly
/// requests outline- or graphics-dependent extraction flags.
#[must_use]
pub(crate) fn page_options_for_stext_format(
    fmt: OutputFormat,
    extra_writer_opts: &str,
    cancel: CancelToken,
    max_form_expansions: Option<usize>,
) -> PageOptions {
    let mut page_opts = page_options_with_form_limit(cancel, max_form_expansions);
    if is_stext_backed_format(fmt) && !stext_opts_need_font_outlines(extra_writer_opts) {
        page_opts.skip_system_fonts = true;
    }
    if is_pure_text_format(fmt) && !stext_opts_need_graphics(extra_writer_opts) {
        page_opts.skip_images_and_clips = true;
    }
    page_opts
}

fn option_flag_enabled(extra_writer_opts: &str, keys: &[&str]) -> bool {
    for raw_token in extra_writer_opts.split(',') {
        let token = raw_token.trim();
        if token.is_empty() {
            continue;
        }
        let (name, val) = match token.split_once('=') {
            Some((k, v)) => (k.trim(), Some(v.trim())),
            None => (token, None),
        };
        if keys.iter().any(|k| name.eq_ignore_ascii_case(k)) {
            let disabled = val.is_some_and(|v| {
                v.eq_ignore_ascii_case("no")
                    || v.eq_ignore_ascii_case("false")
                    || v.eq_ignore_ascii_case("off")
                    || v == "0"
            });
            if !disabled {
                return true;
            }
        }
    }
    false
}

fn stext_opts_need_font_outlines(extra_writer_opts: &str) -> bool {
    option_flag_enabled(
        extra_writer_opts,
        &[
            "accurate-bboxes",
            "accurate-ascenders",
            "accurate-side-bearings",
            "recover-text",
        ],
    )
}

fn stext_opts_need_graphics(extra_writer_opts: &str) -> bool {
    option_flag_enabled(
        extra_writer_opts,
        &[
            "preserve-images",
            "vectors",
            "fuzzy-vectors",
            "collect-styles",
            "table-hunt",
            "clip",
        ],
    )
}

struct CountingTextDevice {
    inner: TextDevice,
    events: usize,
    device_limit_hit: bool,
}

impl Device for CountingTextDevice {
    fn event(&mut self, event: &Event) -> Result<(), DeviceError> {
        self.events = self.events.saturating_add(1);
        match self.inner.event(event) {
            Ok(()) => Ok(()),
            Err(DeviceError::LimitExceeded(what)) => {
                self.device_limit_hit = true;
                Err(DeviceError::LimitExceeded(what))
            }
            Err(err) => Err(err),
        }
    }
}

/// Streams a `PDF` page directly into [`TextDevice`] without materializing an intermediate
/// [`rupdf_display::DisplayList`], returning `(TextPage, event_count)`.
///
/// # Errors
///
/// Returns [`CliError`] if the page cannot be read, hits an interpreter resource limit, or is
/// cancelled.
pub(crate) fn extract_pdf_text_page_direct(
    pdf: &PdfDocument,
    page_idx: usize,
    page_opts: &PageOptions,
    stext_opts: &StextOptions,
    cancel: &CancelToken,
) -> CliResult<(TextPage, usize)> {
    let file = pdf.file();
    let page = file.page(page_idx)?;
    let bounds = page.geometry(file).bounds();
    let mut dev = CountingTextDevice {
        inner: TextDevice::new(bounds, stext_opts.clone()).with_cancel(cancel.clone()),
        events: 0,
        device_limit_hit: false,
    };
    match pdf.interpret_into(page_idx, page_opts, &mut dev) {
        Ok(()) => {}
        Err(PageError::Document(_)) if dev.device_limit_hit => {}
        Err(PageError::Cancelled) => return Err(CliError::Device(DeviceError::Cancelled)),
        Err(PageError::LimitExceeded(what)) => {
            return Err(CliError::Device(DeviceError::LimitExceeded(what)));
        }
        Err(err) => {
            return Err(CliError::runtime(format!(
                "page {} failed: {err}",
                page_idx + 1
            )));
        }
    }
    let events = dev.events;
    let text_page = dev.inner.into_page()?;
    Ok((text_page, events))
}

/// Returns an actionable user hint when `error_text` indicates a resource or Form `XObject` cap.
#[must_use]
pub(crate) fn limit_exceeded_hint(error_text: &str) -> Option<&'static str> {
    if error_text.contains("nested form XObject")
        || error_text.contains("amplified form XObject")
        || error_text.contains("recursive form XObject")
    {
        Some(
            "this page exceeded the nested or amplified Form XObject expansion limit (deeply nested or exponentially repeated Form XObjects). Verify the file is safe; pass --max-form-expansions <N> to raise both flat and nested Form XObject limits (and scale the page event budget).",
        )
    } else if error_text.contains("form XObject expansions") {
        Some(
            "pass --max-form-expansions <N> (for example --max-form-expansions 2000000) to raise both flat and nested per-page Form XObject expansion limits (and scale the page event budget) for dense plots, maps, or CAD drawings.",
        )
    } else if error_text.contains("display-list events")
        || error_text.contains("drawing events")
        || error_text.contains("page events")
    {
        Some(
            "pass --max-form-expansions <N> (for example --max-form-expansions 2000000) to scale the per-page display-list event budget alongside Form XObject limits for very dense plots or CAD drawings.",
        )
    } else if error_text.contains("limit exceeded")
        && (error_text.contains("bitmap")
            || error_text.contains("decoded stream")
            || error_text.contains("memory"))
    {
        Some(
            "pass -m <bytes> (for example -m 1G) or -L (low-memory banded mode) to adjust memory limits.",
        )
    } else {
        None
    }
}

/// Formats a per-page error message for `-i` (`ignore_errors`) warnings, appending any actionable
/// limit hint.
#[must_use]
pub(crate) fn format_page_error_with_hint(page_idx: usize, err: &CliError) -> String {
    let msg = err.to_string();
    if let Some(hint) = limit_exceeded_hint(&msg) {
        format!("page {}: {msg} (hint: {hint})", page_idx + 1)
    } else {
        format!("page {}: {msg}", page_idx + 1)
    }
}

/// Parses an RGB hex color like `#112233` or `112233`.
///
/// # Errors
///
/// Returns [`CliError::Usage`] if `spec` is not 6 hex digits.
pub(crate) fn parse_hex_rgb(spec: &str) -> CliResult<ColorRgba8> {
    let hex = spec.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CliError::usage(format!(
            "expected 6-digit hex RGB color, got {spec:?}"
        )));
    }
    let r = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| CliError::usage(format!("invalid hex color {spec:?}")))?;
    let g = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| CliError::usage(format!("invalid hex color {spec:?}")))?;
    let b = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| CliError::usage(format!("invalid hex color {spec:?}")))?;
    Ok(ColorRgba8::rgb(r, g, b))
}

/// Unified output target resolved from `-F <format>` and/or `-o <path>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetFormat {
    /// Standard document/image/print/text/office output format.
    Standard(OutputFormat),
    /// OCR output format (`ocr.txt`, `ocr.html`, `ocr.xhtml`, `ocr.stext`, `ocr.stext.json`,
    /// `ocr.trace`, `ocr.pdf`).
    Ocr(OcrOutputFormat),
}

impl TargetFormat {
    /// Resolves a target format from an explicit `-F` format name or inferred from an output path.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Usage`] if neither identifies a known format.
    pub(crate) fn resolve(
        explicit: Option<&str>,
        output_path: Option<&str>,
        default: OutputFormat,
    ) -> CliResult<Self> {
        if let Some(name) = explicit {
            if let Ok(ocr) = OcrOutputFormat::from_name(name) {
                return Ok(Self::Ocr(ocr));
            }
            if let Ok(std_fmt) = OutputFormat::from_name(name) {
                return Ok(Self::Standard(std_fmt));
            }
            return Err(CliError::usage(format!("unknown output format {name:?}")));
        }
        if let Some(path) = output_path
            && path != "-"
        {
            if let Ok(ocr) = OcrOutputFormat::from_path(path) {
                return Ok(Self::Ocr(ocr));
            }
            if let Ok(std_fmt) = OutputFormat::from_path(path) {
                return Ok(Self::Standard(std_fmt));
            }
        }
        Ok(Self::Standard(default))
    }

    /// Returns the canonical format name.
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Standard(fmt) => fmt.name(),
            Self::Ocr(fmt) => fmt.name(),
        }
    }
}

/// Formats a byte slice as lowercase hexadecimal.
#[must_use]
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0F)]));
    }
    out
}

/// Environment variable supplying external font search directories.
pub(crate) const ENV_FONT_DIR: &str = "RUPDF_FONT_DIR";
/// Environment variable supplying external `CMap` search directories.
pub(crate) const ENV_CMAP_DIR: &str = "RUPDF_CMAP_DIR";

/// Directory-backed [`CMapSource`] resolving named `CMap` files and `usecmap` dependencies across
/// configured search directories.
#[derive(Debug, Clone)]
pub(crate) struct DirCMapSource {
    /// Ordered list of directories searched for named `CMap` files.
    pub(crate) dirs: Vec<PathBuf>,
}

impl DirCMapSource {
    /// Creates a new directory-backed `CMap` source.
    #[must_use]
    pub(crate) fn new(dirs: Vec<PathBuf>) -> Self {
        Self { dirs }
    }
}

impl CMapSource for DirCMapSource {
    fn cmap(&self, name: &str) -> Option<Cow<'_, [u8]>> {
        if name.is_empty() || name.contains(['/', '\\', '\0']) || name.contains("..") {
            return None;
        }
        for dir in &self.dirs {
            let candidate = dir.join(name);
            if let Ok(bytes) = fs::read(&candidate) {
                return Some(Cow::Owned(bytes));
            }
            let with_ext = dir.join(format!("{name}.cmap"));
            if let Ok(bytes) = fs::read(&with_ext) {
                return Some(Cow::Owned(bytes));
            }
        }
        BundledCMaps.cmap(name)
    }
}

/// Collects validated explicit CLI directories followed by any existing directories from `env_var`.
pub(crate) fn resolve_search_dirs(
    explicit: &[String],
    env_var: &str,
    label: &str,
) -> CliResult<Vec<PathBuf>> {
    resolve_search_dirs_with_env(explicit, env::var_os(env_var).as_deref(), label)
}

/// Testable implementation of [`resolve_search_dirs`] accepting an explicit environment value.
pub(crate) fn resolve_search_dirs_with_env(
    explicit: &[String],
    env_val: Option<&std::ffi::OsStr>,
    label: &str,
) -> CliResult<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for raw in explicit {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let meta = fs::metadata(trimmed).map_err(|err| {
            CliError::runtime(format!("cannot read {label} directory {trimmed:?}: {err}"))
        })?;
        if !meta.is_dir() {
            return Err(CliError::runtime(format!(
                "{label} path {trimmed:?} is not a directory"
            )));
        }
        let pb = PathBuf::from(trimmed);
        if !dirs.contains(&pb) {
            dirs.push(pb);
        }
    }
    if let Some(os_val) = env_val
        && !os_val.is_empty()
    {
        for path in env::split_paths(os_val) {
            if !path.as_os_str().is_empty() && path.is_dir() && !dirs.contains(&path) {
                dirs.push(path);
            }
        }
    }
    Ok(dirs)
}

/// Loads all readable font faces from `dirs` into a [`FontLibrary`] backed by bundled and system fonts.
pub(crate) fn build_font_library(dirs: &[PathBuf]) -> CliResult<Arc<FontLibrary>> {
    let library = FontLibrary::bundled().with_system_fonts();
    for dir in dirs {
        load_fonts_in_dir(&library, dir)?;
    }
    Ok(Arc::new(library))
}

fn load_fonts_in_dir(library: &FontLibrary, dir: &Path) -> CliResult<()> {
    let entries = fs::read_dir(dir).map_err(|err| {
        CliError::runtime(format!(
            "cannot read font directory {:?}: {err}",
            dir.display()
        ))
    })?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();

    for path in paths {
        let Ok(raw) = fs::read(&path) else {
            continue;
        };
        let shared: Arc<[u8]> = raw.into();
        for face_index in 0..64_u32 {
            match Font::from_bytes(Arc::clone(&shared), face_index) {
                Ok(font) => library.add(font),
                Err(_) => break,
            }
        }
    }
    Ok(())
}

/// Applies `--font-dir`, `--cmap-dir`, `RUPDF_FONT_DIR`, and `RUPDF_CMAP_DIR` to [`rupdf::OpenOptions`].
pub(crate) fn apply_resource_dirs(
    mut opts: rupdf::OpenOptions,
    font_dirs: &[String],
    cmap_dirs: &[String],
) -> CliResult<rupdf::OpenOptions> {
    let resolved_fonts = resolve_search_dirs(font_dirs, ENV_FONT_DIR, "font")?;
    if !resolved_fonts.is_empty() {
        opts = opts.with_fonts(build_font_library(&resolved_fonts)?);
    }
    let resolved_cmaps = resolve_search_dirs(cmap_dirs, ENV_CMAP_DIR, "CMap")?;
    if !resolved_cmaps.is_empty() {
        opts.cmaps = Some(Arc::new(DirCMapSource::new(resolved_cmaps)));
    }
    Ok(opts)
}

/// Merges global resource directories stored on [`RunIo`] with command-local flag values.
pub(crate) fn merged_resource_dirs(global: &[PathBuf], local: &[String]) -> Vec<String> {
    let mut combined = Vec::with_capacity(global.len() + local.len());
    for p in global {
        combined.push(p.to_string_lossy().into_owned());
    }
    combined.extend(local.iter().cloned());
    combined
}

/// Applies `--font-dir` and `--cmap-dir` from global [`RunIo`] and command `parsed` (plus env vars)
/// to `opts`.
pub(crate) fn apply_parsed_resource_dirs(
    opts: rupdf::OpenOptions,
    io: &RunIo<'_>,
    parsed: &ParsedArgs,
) -> CliResult<rupdf::OpenOptions> {
    let fonts = merged_resource_dirs(&io.font_dirs, parsed.long_values("font-dir"));
    let cmaps = merged_resource_dirs(&io.cmap_dirs, parsed.long_values("cmap-dir"));
    apply_resource_dirs(opts, &fonts, &cmaps)
}

/// Builds [`LoaderOptions`] configured with global [`RunIo`] and command-local `--font-dir`,
/// `--cmap-dir`, and environment variables.
pub(crate) fn build_loader_options(
    io: &RunIo<'_>,
    parsed: &ParsedArgs,
) -> CliResult<LoaderOptions> {
    static DEFAULT_FONTS: LazyLock<Arc<FontLibrary>> =
        LazyLock::new(|| Arc::new(FontLibrary::bundled().with_system_fonts()));
    let mut opts = LoaderOptions::default();
    let font_specs = merged_resource_dirs(&io.font_dirs, parsed.long_values("font-dir"));
    let resolved_fonts = resolve_search_dirs(&font_specs, ENV_FONT_DIR, "font")?;
    if !resolved_fonts.is_empty() {
        opts.fonts = build_font_library(&resolved_fonts)?;
    } else {
        opts.fonts = Arc::clone(&DEFAULT_FONTS);
    }
    let cmap_specs = merged_resource_dirs(&io.cmap_dirs, parsed.long_values("cmap-dir"));
    let resolved_cmaps = resolve_search_dirs(&cmap_specs, ENV_CMAP_DIR, "CMap")?;
    if !resolved_cmaps.is_empty() {
        opts.cmaps = Arc::new(DirCMapSource::new(resolved_cmaps));
    }
    Ok(opts)
}

/// Common CLI flags controlling document opening (`-p`, `-W`, `-H`, `-S`, `-U`, `-X`, `-L`, `-m`,
/// `--font-dir`, `--cmap-dir`, `--notes`, `--tracked-changes`, `--include-comments`,
/// `--include-hidden`).
#[derive(Default)]
pub(crate) struct OpenOptionFlags<'a> {
    pub(crate) password: Option<&'a str>,
    pub(crate) width: Option<f32>,
    pub(crate) height: Option<f32>,
    pub(crate) font_size: Option<f32>,
    pub(crate) user_css_path: Option<&'a str>,
    pub(crate) disable_doc_css: bool,
    pub(crate) low_memory: bool,
    pub(crate) memory_limit: Option<usize>,
    pub(crate) font_dirs: &'a [String],
    pub(crate) cmap_dirs: &'a [String],
    pub(crate) notes: Option<&'a str>,
    pub(crate) tracked_changes: Option<&'a str>,
    pub(crate) include_comments: bool,
    pub(crate) include_hidden: bool,
    pub(crate) cancel: Option<CancelToken>,
}

/// Parses `--notes`, `--tracked-changes`, `--include-comments`, and `--include-hidden` into
/// [`OfficeOptions`].
pub(crate) fn parse_office_options(flags: &OpenOptionFlags<'_>) -> CliResult<OfficeOptions> {
    let mut office = OfficeOptions::default();
    if let Some(notes_raw) = flags.notes {
        office.notes = match notes_raw.trim().to_ascii_lowercase().as_str() {
            "after" | "end" => NotesPlacement::AfterPresentation,
            "slide" | "below" | "inline" => NotesPlacement::AfterEachSlide,
            "omit" | "none" | "off" | "no" => NotesPlacement::Omit,
            other => {
                return Err(CliError::usage(format!(
                    "invalid --notes {other:?}; expected after, slide, or omit"
                )));
            }
        };
    }
    if let Some(tc_raw) = flags.tracked_changes {
        office.tracked_changes = match tc_raw.trim().to_ascii_lowercase().as_str() {
            "accept" | "accepted" | "final" => TrackedChanges::Accept,
            "reject" | "rejected" | "original" => TrackedChanges::Reject,
            "markup" | "all" | "show" => TrackedChanges::ShowMarkup,
            other => {
                return Err(CliError::usage(format!(
                    "invalid --tracked-changes {other:?}; expected accept, reject, or markup"
                )));
            }
        };
    }
    office.include_comments = flags.include_comments;
    office.include_hidden = flags.include_hidden;
    Ok(office)
}

/// Builds a [`rupdf::OpenOptions`] from common CLI flags (`-p`, `-W`, `-H`, `-S`, `-U`, `-X`,
/// `-L`, `-m`, `--font-dir`, `--cmap-dir`, `--notes`, `--tracked-changes`, `--include-comments`,
/// `--include-hidden`) and `RUPDF_FONT_DIR` / `RUPDF_CMAP_DIR`.
///
/// # Errors
///
/// Returns [`CliError`] if a user CSS file, Office option, or resource directory is invalid.
pub(crate) fn build_open_options(flags: &OpenOptionFlags<'_>) -> CliResult<rupdf::OpenOptions> {
    let mut layout = Layout::default();
    if let Some(w) = flags.width {
        layout.width = w;
    }
    if let Some(h) = flags.height {
        layout.height = h;
    }
    if let Some(s) = flags.font_size {
        layout.font_size = s;
    }
    if let Some(css_path) = flags.user_css_path {
        layout.user_css = fs::read_to_string(css_path).map_err(|err| {
            CliError::runtime(format!("cannot read user CSS {css_path:?}: {err}"))
        })?;
    }
    if flags.disable_doc_css {
        layout.document_css = false;
    }

    let mut limits = Limits::default();
    if flags.low_memory {
        limits.max_cache = 8 << 20;
    }
    if let Some(mem) = flags.memory_limit {
        limits.max_bitmap = mem;
        limits.max_cache = limits.max_cache.min(mem);
    }

    let office = parse_office_options(flags)?;
    let mut opts = rupdf::OpenOptions::default()
        .with_layout(layout)
        .with_limits(limits)
        .with_office(office);
    if let Some(pw) = flags.password {
        opts = opts.with_password(pw);
    }
    if let Some(cancel) = flags.cancel.clone() {
        opts = opts.with_cancel(cancel);
    }
    apply_resource_dirs(opts, flags.font_dirs, flags.cmap_dirs)
}

/// Builds an [`ImageData`] header describing `pixmap` without copying pixel data.
#[must_use]
pub(crate) fn pixmap_image_header(pixmap: &Pixmap) -> ImageData {
    let model = match pixmap.color_space().kind() {
        ColorSpaceKind::Gray | ColorSpaceKind::CalGray => SampleModel::Gray,
        ColorSpaceKind::Rgb | ColorSpaceKind::CalRgb => SampleModel::Rgb,
        ColorSpaceKind::Cmyk => SampleModel::Cmyk,
        ColorSpaceKind::Lab => SampleModel::Lab,
        _ => SampleModel::Other(pixmap.format().colorants().min(255) as u8),
    };
    let alpha = if pixmap.has_alpha() {
        AlphaMode::Premultiplied
    } else {
        AlphaMode::None
    };
    let width = pixmap.width();
    let height = pixmap.height();
    let channels = pixmap.channels();
    let depth = pixmap.format().depth;
    let bits_per_component = match depth {
        Depth::Eight => 8_u8,
        Depth::Sixteen => 16_u8,
    };
    let stride = (width as usize)
        .saturating_mul(channels)
        .saturating_mul(depth.bytes());
    ImageData {
        width,
        height,
        bits_per_component,
        model,
        alpha,
        stride,
        data: Vec::new(),
        icc: None,
        dpi: Some(pixmap.resolution()),
        orientation: 1,
    }
}

/// Converts an 8-bit or 16-bit [`Pixmap`] into [`ImageData`] for image encoders.
///
/// # Errors
///
/// Returns [`CliError::Runtime`] if the pixmap color space cannot be represented directly.
pub(crate) fn pixmap_to_image_data(pixmap: &Pixmap) -> CliResult<ImageData> {
    let mut header = pixmap_image_header(pixmap);
    let height = pixmap.height() as usize;
    let stride = header.stride;
    let area = pixmap.area();
    header.data = match pixmap.samples() {
        Samples::Eight(samples) => {
            let total = stride.saturating_mul(height);
            if pixmap.stride() == stride && samples.len() >= total {
                samples[..total].to_vec()
            } else {
                let mut buf = Vec::with_capacity(total);
                for y in area.y0..area.y1 {
                    if let Some(row) = pixmap.row_8(y) {
                        buf.extend_from_slice(row);
                    }
                }
                buf
            }
        }
        Samples::Sixteen(_) => {
            let mut buf = Vec::with_capacity(stride.saturating_mul(height));
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_16(y) {
                    for &sample in row {
                        buf.extend_from_slice(&sample.to_be_bytes());
                    }
                }
            }
            buf
        }
    };
    Ok(header)
}

/// Consumes a [`Pixmap`] into [`ImageData`], moving contiguous 8-bit sample storage zero-copy.
///
/// # Errors
///
/// Returns [`CliError::Runtime`] if the pixmap color space cannot be represented directly.
pub(crate) fn pixmap_into_image_data(pixmap: Pixmap) -> CliResult<ImageData> {
    let mut header = pixmap_image_header(&pixmap);
    let height = pixmap.height() as usize;
    let stride = header.stride;
    if pixmap.format().depth == Depth::Eight && pixmap.stride() == stride {
        let total = stride.saturating_mul(height);
        if let Samples::Eight(mut buf) = pixmap.into_samples()
            && buf.len() >= total
        {
            buf.truncate(total);
            header.data = buf;
            return Ok(header);
        }
        return Err(CliError::runtime("unexpected pixmap sample storage"));
    }
    pixmap_to_image_data(&pixmap)
}

/// Monotonic per-process counter ensuring sibling staging paths never collide across threads.
static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Staging-path guard that writes to a sibling temporary file (`<dir>/.<name>.rupdf-tmp-<pid>-<seq>`)
/// and atomically renames it into `final_path` only when [`Self::commit`] is called.
///
/// Dropping an uncommitted guard removes the temporary file automatically so failed or refused
/// operations (such as a refused `--pdfua` or `--pdfa` conversion) never leave a partial or broken
/// file at the destination path.
pub(crate) struct AtomicOutputPath {
    final_path: PathBuf,
    temp_path: PathBuf,
    committed: bool,
}

impl AtomicOutputPath {
    /// Prepares parent directories and returns a fresh sibling staging path for `final_path`.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Io`] if parent directories cannot be created.
    pub(crate) fn new(final_path: impl AsRef<Path>) -> CliResult<Self> {
        let final_path = final_path.as_ref().to_path_buf();
        if let Some(parent) = final_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let base_name = final_path
            .file_name()
            .map_or_else(|| "output".to_owned(), |n| n.to_string_lossy().into_owned());
        let tmp_name = format!(".{base_name}.rupdf-tmp-{pid}-{seq}");
        let temp_path = match final_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
            _ => PathBuf::from(tmp_name),
        };
        Ok(Self {
            final_path,
            temp_path,
            committed: false,
        })
    }

    /// Returns the sibling staging path to write output bytes into before [`Self::commit`].
    #[must_use]
    pub(crate) fn temp_path(&self) -> &Path {
        &self.temp_path
    }

    /// Atomically moves the staged file into its final destination path.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Io`] if the rename fails (the staging file is removed on drop).
    pub(crate) fn commit(mut self) -> CliResult<()> {
        if let Err(err) = fs::rename(&self.temp_path, &self.final_path) {
            if matches!(
                err.kind(),
                ErrorKind::AlreadyExists | ErrorKind::PermissionDenied
            ) && self.final_path.exists()
            {
                fs::remove_file(&self.final_path)?;
                fs::rename(&self.temp_path, &self.final_path)?;
            } else {
                return Err(err.into());
            }
        }
        self.committed = true;
        Ok(())
    }
}

impl Drop for AtomicOutputPath {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

/// Saves a `PDF` [`PdfFile`] to `output_path` atomically via a sibling temporary file so any write
/// failure never leaves a partial file at `output_path`.
///
/// # Errors
///
/// Returns [`CliError`] if serialization or atomic rename fails.
pub(crate) fn save_pdf_atomic(
    file: &PdfFile,
    output_path: &str,
    opts: &PdfWriteOptions,
) -> CliResult<()> {
    if is_null_output(output_path) {
        return Ok(());
    }
    let staging = AtomicOutputPath::new(output_path)?;
    save_pdf_file(file, staging.temp_path(), opts)?;
    staging.commit()
}

/// Writes `bytes` to `path` (atomically via a sibling staging file), discarding for null sinks or
/// streaming to `io.stdout` when `path` is `None` or `"-"`.
///
/// # Errors
///
/// Returns [`CliError::Io`] if creating directories, writing, or renaming fails.
pub(crate) fn write_output_bytes(
    io: &mut RunIo<'_>,
    path: Option<&str>,
    bytes: &[u8],
) -> CliResult<()> {
    match path {
        None | Some("-") => {
            io.stdout.write_all(bytes)?;
            io.stdout.flush()?;
            Ok(())
        }
        Some(dest) if is_null_output(dest) => Ok(()),
        Some(dest) => {
            let staging = AtomicOutputPath::new(dest)?;
            fs::write(staging.temp_path(), bytes)?;
            staging.commit()
        }
    }
}

/// Checks whether `path` is a null discard sink (`/dev/null` or `NUL`).
#[must_use]
pub(crate) fn is_null_output(path: &str) -> bool {
    path == "/dev/null" || path.eq_ignore_ascii_case("nul") || path.eq_ignore_ascii_case("null:")
}

/// Parses a CLI `--order <auto|stream|layout|visual|tags>` value into the canonical option token
/// and [`ReadingOrder`] enum variant.
///
/// # Errors
///
/// Returns [`CliError::Usage`] for unrecognized ordering names.
pub(crate) fn parse_reading_order_arg(raw: &str) -> CliResult<(&'static str, ReadingOrder)> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" | "automatic" => Ok(("auto", ReadingOrder::Automatic)),
        "stream" => Ok(("stream", ReadingOrder::Stream)),
        "layout" | "visual" => Ok(("layout", ReadingOrder::Layout)),
        "tags" => Ok(("tags", ReadingOrder::Tags)),
        other => Err(CliError::usage(format!(
            "invalid --order {other:?}; expected auto, stream, layout, visual, or tags"
        ))),
    }
}

/// Returns `true` when `fmt` uses `rupdf-stext` extraction options (including `reading-order`).
#[must_use]
pub(crate) const fn is_stext_backed_format(fmt: OutputFormat) -> bool {
    matches!(
        fmt,
        OutputFormat::Text
            | OutputFormat::FlatText
            | OutputFormat::Html
            | OutputFormat::Xhtml
            | OutputFormat::StextXml
            | OutputFormat::StextJson
            | OutputFormat::Markdown
            | OutputFormat::Csv
            | OutputFormat::Docx
            | OutputFormat::Odt
            | OutputFormat::Xlsx
            | OutputFormat::Ods
            | OutputFormat::Pptx
            | OutputFormat::Epub
    )
}

/// Returns `true` when `fmt` always writes all selected pages into a single output file (never
/// fanning out into per-page numbered filenames), making atomic sibling staging safe.
#[must_use]
pub(crate) const fn is_single_file_output_format(fmt: OutputFormat) -> bool {
    matches!(
        fmt,
        OutputFormat::Pdf
            | OutputFormat::Cbz
            | OutputFormat::Pcl
            | OutputFormat::Pclm
            | OutputFormat::PostScript
            | OutputFormat::Pwg
            | OutputFormat::Urf
            | OutputFormat::Text
            | OutputFormat::FlatText
            | OutputFormat::Html
            | OutputFormat::Xhtml
            | OutputFormat::StextXml
            | OutputFormat::StextJson
            | OutputFormat::Markdown
            | OutputFormat::Csv
            | OutputFormat::Trace
            | OutputFormat::Docx
            | OutputFormat::Odt
            | OutputFormat::Xlsx
            | OutputFormat::Ods
            | OutputFormat::Pptx
            | OutputFormat::Epub
    )
}

/// Peeks the first bytes of `path` to determine whether it is an `AVIF` (`ISOBMFF` `avif`/`avis`)
/// container whose still-picture pixels cannot be decoded in the pure-Rust build.
#[must_use]
pub(crate) fn is_avif_file(path: &str) -> bool {
    use std::io::Read;

    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut head = [0_u8; 64];
    let Ok(n) = file.read(&mut head) else {
        return false;
    };
    rupdf_codec::image::avif::is_avif(&head[..n])
}

/// Returns `true` when every pixel in `pixmap` matches blank paper (or full transparency).
#[must_use]
pub(crate) fn is_pixmap_blank(pixmap: &Pixmap) -> bool {
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    if width == 0 || height == 0 {
        return true;
    }
    let channels = pixmap.channels();
    if channels == 0 {
        return true;
    }
    let has_alpha = pixmap.has_alpha();
    let is_cmyk = pixmap.color_space().kind() == ColorSpaceKind::Cmyk;
    let area = pixmap.area();
    match pixmap.samples() {
        Samples::Eight(_) => {
            let paper = if is_cmyk { 0_u8 } else { 255_u8 };
            let color_comps = channels - usize::from(has_alpha);
            for y in area.y0..area.y1 {
                let Some(row) = pixmap.row_8(y) else {
                    continue;
                };
                for px in row.chunks_exact(channels).take(width) {
                    if has_alpha {
                        let a = px[color_comps];
                        if a != 0 && !(a == 255 && px[..color_comps].iter().all(|&c| c == paper)) {
                            return false;
                        }
                    } else if px.iter().any(|&c| c != paper) {
                        return false;
                    }
                }
            }
            true
        }
        Samples::Sixteen(_) => {
            let paper = if is_cmyk { 0_u16 } else { u16::MAX };
            let color_comps = channels - usize::from(has_alpha);
            for y in area.y0..area.y1 {
                let Some(row) = pixmap.row_16(y) else {
                    continue;
                };
                for px in row.chunks_exact(channels).take(width) {
                    if has_alpha {
                        let a = px[color_comps];
                        if a != 0
                            && !(a == u16::MAX && px[..color_comps].iter().all(|&c| c == paper))
                        {
                            return false;
                        }
                    } else if px.iter().any(|&c| c != paper) {
                        return false;
                    }
                }
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beta4_u01_page_options_sets_both_flat_and_nested_and_scales_events() {
        let cancel = CancelToken::new();

        let default_opts = page_options_with_form_limit(cancel.clone(), None);
        assert!(!default_opts.skip_system_fonts);
        assert!(!default_opts.skip_images_and_clips);

        let small = page_options_with_form_limit(cancel.clone(), Some(3));
        assert_eq!(small.max_form_expansions, Some(3));
        assert_eq!(small.max_nested_form_expansions, Some(3));
        assert_eq!(small.max_events, Some(DEFAULT_MAX_EVENTS));

        let large = page_options_with_form_limit(cancel, Some(2_000_000));
        assert_eq!(large.max_form_expansions, Some(2_000_000));
        assert_eq!(large.max_nested_form_expansions, Some(2_000_000));
        assert_eq!(large.max_events, Some(20_000_000));

        for msg in [
            "limit exceeded: form XObject expansions",
            "limit exceeded: nested form XObject expansions",
            "limit exceeded: amplified form XObject expansions",
            "limit exceeded: page display-list events",
            "limit exceeded: drawing events per page",
        ] {
            let hint = limit_exceeded_hint(msg).expect("expected actionable hint");
            assert!(
                hint.contains("--max-form-expansions"),
                "hint for {msg:?} must mention --max-form-expansions: {hint}"
            );
        }
        assert!(
            limit_exceeded_hint("limit exceeded: bitmap allocation")
                .expect("bitmap hint")
                .contains("-m <bytes>")
        );
        assert!(limit_exceeded_hint("file not found").is_none());
    }

    #[test]
    fn beta4_u07_text_page_options_skip_system_fonts_and_images_and_clips() {
        let cancel = CancelToken::new();

        let text_opts = page_options_for_text(cancel.clone(), Some(500_000));
        assert!(text_opts.skip_system_fonts);
        assert!(text_opts.skip_images_and_clips);
        assert_eq!(text_opts.max_form_expansions, Some(500_000));
        assert_eq!(text_opts.max_nested_form_expansions, Some(500_000));
        assert_eq!(text_opts.max_events, Some(DEFAULT_MAX_EVENTS));

        for pure_fmt in [
            OutputFormat::Text,
            OutputFormat::FlatText,
            OutputFormat::StextXml,
            OutputFormat::StextJson,
        ] {
            let opts = page_options_for_stext_format(pure_fmt, "", cancel.clone(), None);
            assert!(
                opts.skip_system_fonts,
                "{pure_fmt:?} must set skip_system_fonts"
            );
            assert!(
                opts.skip_images_and_clips,
                "{pure_fmt:?} must set skip_images_and_clips"
            );
        }

        // Rich stext formats skip host system fonts while preserving images/tables.
        for rich_fmt in [
            OutputFormat::Markdown,
            OutputFormat::Html,
            OutputFormat::Xhtml,
            OutputFormat::Csv,
            OutputFormat::Docx,
            OutputFormat::Xlsx,
        ] {
            let opts = page_options_for_stext_format(rich_fmt, "", cancel.clone(), None);
            assert!(
                opts.skip_system_fonts,
                "{rich_fmt:?} must set skip_system_fonts"
            );
            assert!(
                !opts.skip_images_and_clips,
                "{rich_fmt:?} must preserve images/rules"
            );
        }

        // Explicit `-O` graphics/outline flags override skipping cleanly.
        let with_images = page_options_for_stext_format(
            OutputFormat::StextJson,
            "preserve-images=yes",
            cancel.clone(),
            None,
        );
        assert!(with_images.skip_system_fonts);
        assert!(!with_images.skip_images_and_clips);

        let without_images = page_options_for_stext_format(
            OutputFormat::StextJson,
            "preserve-images=no",
            cancel.clone(),
            None,
        );
        assert!(without_images.skip_system_fonts);
        assert!(without_images.skip_images_and_clips);

        let with_outlines = page_options_for_stext_format(
            OutputFormat::Text,
            "accurate-bboxes=yes",
            cancel.clone(),
            None,
        );
        assert!(!with_outlines.skip_system_fonts);
        assert!(with_outlines.skip_images_and_clips);

        // Raster and vector outputs never skip system fonts or images/clips.
        for visual_fmt in [OutputFormat::Png, OutputFormat::Pdf, OutputFormat::Svg] {
            let opts = page_options_for_stext_format(visual_fmt, "", cancel.clone(), None);
            assert!(!opts.skip_system_fonts);
            assert!(!opts.skip_images_and_clips);
        }
    }

    #[test]
    fn beta5_atomic_output_path_cleans_up_on_drop_and_commits_on_success() {
        let dir = env::temp_dir().join(format!(
            "rupdf-atomic-out-test-{}-{}",
            std::process::id(),
            ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");

        // 1. Uncommitted drop deletes staging file and leaves no destination file behind.
        let aborted_dst = dir.join("refused.pdf");
        let staged_tmp = {
            let guard = AtomicOutputPath::new(&aborted_dst).expect("create guard");
            let tmp = guard.temp_path().to_path_buf();
            fs::write(&tmp, b"%PDF-1.7 partial").expect("write staged partial");
            assert!(tmp.exists());
            assert!(!aborted_dst.exists());
            tmp
        };
        assert!(
            !staged_tmp.exists(),
            "dropping uncommitted guard must remove staging temp file"
        );
        assert!(
            !aborted_dst.exists(),
            "aborted conversion must not create destination file"
        );

        // 2. Committed guard moves staged bytes atomically into place and overwrites cleanly.
        let ok_dst = dir.join("ok.pdf");
        let guard1 = AtomicOutputPath::new(&ok_dst).expect("create commit guard 1");
        let tmp1 = guard1.temp_path().to_path_buf();
        fs::write(&tmp1, b"first-version").expect("write first version");
        guard1.commit().expect("commit first version");
        assert!(!tmp1.exists());
        assert_eq!(fs::read(&ok_dst).expect("read first"), b"first-version");

        let guard2 = AtomicOutputPath::new(&ok_dst).expect("create commit guard 2");
        let tmp2 = guard2.temp_path().to_path_buf();
        fs::write(&tmp2, b"second-version").expect("write second version");
        guard2.commit().expect("commit second version");
        assert!(!tmp2.exists());
        assert_eq!(fs::read(&ok_dst).expect("read second"), b"second-version");

        let _ = fs::remove_dir_all(&dir);
    }
}
