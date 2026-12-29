//! Pure-Rust Office document engine (`RuOffice`).
//!
//! `ruoffice` provides a focused, `Send + Sync`, `#![forbid(unsafe_code)]` facade over the shared
//! `RuPDF` rendering, layout, structured text, and output crates for Office formats without
//! pulling in JavaScript, OCR, or barcode dependencies:
//!
//! - [`OfficeDocument`] and [`OfficePage`] open, paginate, render, extract text/tables from,
//!   search, and convert `DOCX`, `XLSX`, `PPTX`, `ODT`, `ODS`, `ODP`, `HWPX`, legacy `.doc`,
//!   `.xls`, `.ppt`, and `RTF` files.
//! - [`OfficeOptions`], [`TrackedChanges`], and [`NotesPlacement`] control revision rendering,
//!   speaker notes placement, comments, and hidden slides/sheets.
//! - [`render_docx_template`] and [`render_html_template`] evaluate mustache-style data-driven
//!   templates directly over `DOCX` and `HTML`.
//! - [`OfficeDocument::convert_to`] exports to any [`OutputFormat`], and when the `pdf-export`
//!   feature (enabled by default) is active, [`OfficeDocument::to_pdf`] produces searchable `PDF`
//!   and `PDF/A` output.

#![forbid(unsafe_code)]

use std::error::Error as StdError;
#[cfg(feature = "pdf-export")]
use std::fs::File as FsFile;
#[cfg(feature = "pdf-export")]
use std::io::BufWriter;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, OnceLock};
use std::{fmt, io};

use rupdf_codec::CodecError;
use rupdf_core::archive::{Archive, FolderArchive};
use rupdf_core::{Cancelled, DocumentFormat};
use rupdf_display::{Destination, DeviceError, DisplayList, PageError, PageOptions};
use rupdf_font::{Font, GlyphId};
use rupdf_output::{OutputError, Sink as OutputSink, create_writer};
#[cfg(feature = "pdf-export")]
use rupdf_pdf::writer::{WritePdfError, convert_document_pages};
use rupdf_reflow::fixed::svg::{GlyphPainter, Rasterizer};
use rupdf_reflow::{OpenOptions as ReflowOpenOptions, ReflowError, books};
use rupdf_render::{RenderError, RenderOptions, Renderer, Samples, Splitting, SvgGlyphs};
use rupdf_stext::{SearchError, Searcher};

pub use rupdf_color::ColorSpace;
pub use rupdf_core::{
    BUILD_VERSION, CancelToken, Diagnostics, IntRect, Limits, Matrix, RELEASE_DATE, Rect,
    version_banner,
};
pub use rupdf_display::{Layout, Link, MetadataKey, OutlineItem, PagedDocument};
pub use rupdf_font::FontLibrary;
pub use rupdf_output::{DocumentInfo, OutputFormat, PageExtras, SharedBuffer, WriterOptions};
#[cfg(feature = "pdf-export")]
pub use rupdf_pdf::writer::{Conformance, PdfALevel, PdfUaLevel, PdfWriteOptions};
pub use rupdf_reflow::{
    NotesPlacement, OfficeOptions, TemplateError, TemplateValue, TrackedChanges,
    render_docx_template, render_docx_template_value, render_html_template,
    render_html_template_value,
};
pub use rupdf_render::{AlphaChannel, AntiAliasing, Background, Depth, Pixmap};
pub use rupdf_stext::{SearchHit, SearchOptions, StextOptions, Table, TextPage};

/// Destination for [`OfficeDocument::convert_to_with`].
pub struct Sink(SinkKind);

enum SinkKind {
    Stream(Box<dyn Write + Send>),
    Path(PathBuf),
}

impl fmt::Debug for Sink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            SinkKind::Stream(_) => f.write_str("Sink::Stream"),
            SinkKind::Path(path) => f.debug_tuple("Sink::Path").field(path).finish(),
        }
    }
}

impl Sink {
    /// Directs output to a single writer stream.
    #[must_use]
    pub fn stream(out: impl Write + Send + 'static) -> Self {
        Self(SinkKind::Stream(Box::new(out)))
    }

    /// Directs output to a filesystem path (or per-page `%d` pattern for single-page formats).
    #[must_use]
    pub fn path(path: impl Into<PathBuf>) -> Self {
        Self(SinkKind::Path(path.into()))
    }

    /// Collects output in an in-memory [`SharedBuffer`].
    #[must_use]
    pub fn memory() -> (Self, SharedBuffer) {
        let buffer = SharedBuffer::default();
        (Self::stream(buffer.clone()), buffer)
    }

    fn into_output_sink(self) -> OutputSink {
        match self.0 {
            SinkKind::Stream(out) => OutputSink::stream(out),
            SinkKind::Path(path) => OutputSink::path(path),
        }
    }

    #[cfg(feature = "pdf-export")]
    fn into_single_writer(self) -> io::Result<Box<dyn Write + Send>> {
        match self.0 {
            SinkKind::Stream(out) => Ok(out),
            SinkKind::Path(path) => Ok(Box::new(BufWriter::new(FsFile::create(path)?))),
        }
    }
}

/// Office document formats supported by [`OfficeDocument`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OfficeFormat {
    /// Microsoft Word (`OOXML`, `.docx`).
    Docx,
    /// Microsoft Excel (`OOXML`, `.xlsx`).
    Xlsx,
    /// Microsoft `PowerPoint` (`OOXML`, `.pptx`).
    Pptx,
    /// `OpenDocument` Text (`ODF`, `.odt`).
    Odt,
    /// `OpenDocument` Spreadsheet (`ODF`, `.ods`).
    Ods,
    /// `OpenDocument` Presentation (`ODF`, `.odp`).
    Odp,
    /// Hancom Office (`OWPML`, `.hwpx`).
    Hwpx,
    /// Legacy binary Microsoft Word (`CFB`, `.doc`).
    Doc,
    /// Legacy binary Microsoft Excel (`CFB` / `BIFF8`, `.xls`).
    Xls,
    /// Legacy binary Microsoft `PowerPoint` (`CFB`, `.ppt`).
    Ppt,
    /// Rich Text Format (`.rtf`).
    Rtf,
}

impl OfficeFormat {
    /// Detects an Office document format from bytes and an optional filename, extension, or MIME
    /// `hint`.
    #[must_use]
    pub fn detect(bytes: &[u8], hint: Option<&str>) -> Option<Self> {
        let format = DocumentFormat::detect(bytes, hint)?;
        Self::try_from(format).ok()
    }

    /// Resolves an Office format from a file extension, filename, or MIME type.
    #[must_use]
    pub fn from_hint(hint: &str) -> Option<Self> {
        let format = DocumentFormat::from_hint(hint)?;
        Self::try_from(format).ok()
    }

    /// Returns the short uppercase name of this format (for example `"DOCX"`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Docx => "DOCX",
            Self::Xlsx => "XLSX",
            Self::Pptx => "PPTX",
            Self::Odt => "ODT",
            Self::Ods => "ODS",
            Self::Odp => "ODP",
            Self::Hwpx => "HWPX",
            Self::Doc => "DOC",
            Self::Xls => "XLS",
            Self::Ppt => "PPT",
            Self::Rtf => "RTF",
        }
    }

    /// Returns the canonical lowercase file extension without leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Odt => "odt",
            Self::Ods => "ods",
            Self::Odp => "odp",
            Self::Hwpx => "hwpx",
            Self::Doc => "doc",
            Self::Xls => "xls",
            Self::Ppt => "ppt",
            Self::Rtf => "rtf",
        }
    }

    /// Converts this format into the underlying [`DocumentFormat`].
    #[must_use]
    pub const fn into_document_format(self) -> DocumentFormat {
        match self {
            Self::Docx => DocumentFormat::Docx,
            Self::Xlsx => DocumentFormat::Xlsx,
            Self::Pptx => DocumentFormat::Pptx,
            Self::Odt => DocumentFormat::Odt,
            Self::Ods => DocumentFormat::Ods,
            Self::Odp => DocumentFormat::Odp,
            Self::Hwpx => DocumentFormat::Hwpx,
            Self::Doc => DocumentFormat::Doc,
            Self::Xls => DocumentFormat::Xls,
            Self::Ppt => DocumentFormat::Ppt,
            Self::Rtf => DocumentFormat::Rtf,
        }
    }
}

impl fmt::Display for OfficeFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl From<OfficeFormat> for DocumentFormat {
    fn from(value: OfficeFormat) -> Self {
        value.into_document_format()
    }
}

impl TryFrom<DocumentFormat> for OfficeFormat {
    type Error = OfficeError;

    fn try_from(value: DocumentFormat) -> Result<Self, Self::Error> {
        match value {
            DocumentFormat::Docx => Ok(Self::Docx),
            DocumentFormat::Xlsx => Ok(Self::Xlsx),
            DocumentFormat::Pptx => Ok(Self::Pptx),
            DocumentFormat::Odt => Ok(Self::Odt),
            DocumentFormat::Ods => Ok(Self::Ods),
            DocumentFormat::Odp => Ok(Self::Odp),
            DocumentFormat::Hwpx => Ok(Self::Hwpx),
            DocumentFormat::Doc => Ok(Self::Doc),
            DocumentFormat::Xls => Ok(Self::Xls),
            DocumentFormat::Ppt => Ok(Self::Ppt),
            DocumentFormat::Rtf => Ok(Self::Rtf),
            _ => Err(OfficeError::UnsupportedFormat),
        }
    }
}

/// Error returned by operations in `ruoffice`.
#[derive(Debug)]
#[non_exhaustive]
pub enum OfficeError {
    /// Filesystem or stream I/O failure.
    Io(io::Error),
    /// Input does not match any supported Office document format.
    UnsupportedFormat,
    /// Requested 0-based page index is out of range.
    PageOutOfRange {
        /// Requested 0-based page index.
        index: usize,
        /// Total page count of the document.
        page_count: usize,
    },
    /// Operation was stopped via [`CancelToken`].
    Cancelled,
    /// Configured memory, stream, or nesting limit was exceeded.
    LimitExceeded(&'static str),
    /// Operation requires an optional Cargo feature that is not enabled.
    FeatureDisabled(&'static str),
    /// Office reader or layout failure.
    Reflow(ReflowError),
    /// Page display list or query failure.
    Page(PageError),
    /// Display list replay or drawing device failure.
    Device(DeviceError),
    /// Page rasterization failure.
    Render(RenderError),
    /// Output format writer failure.
    Output(OutputError),
    /// Search pattern error.
    Search(SearchError),
    /// Template parsing or expansion error.
    Template(TemplateError),
    /// Image or stream codec error.
    Codec(CodecError),
    /// PDF export failure.
    #[cfg(feature = "pdf-export")]
    WritePdf(WritePdfError),
}

impl fmt::Display for OfficeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::UnsupportedFormat => f.write_str("unsupported or non-office document format"),
            Self::PageOutOfRange { index, page_count } => {
                write!(
                    f,
                    "page index {index} out of range for {page_count} page(s)"
                )
            }
            Self::Cancelled => f.write_str("operation cancelled"),
            Self::LimitExceeded(what) => write!(f, "limit exceeded: {what}"),
            Self::FeatureDisabled(feat) => {
                write!(f, "operation requires the `{feat}` Cargo feature")
            }
            Self::Reflow(err) => write!(f, "office reader error: {err}"),
            Self::Page(err) => write!(f, "page error: {err}"),
            Self::Device(err) => write!(f, "device error: {err}"),
            Self::Render(err) => write!(f, "render error: {err}"),
            Self::Output(err) => write!(f, "output error: {err}"),
            Self::Search(err) => write!(f, "search error: {err}"),
            Self::Template(err) => write!(f, "template error: {err}"),
            Self::Codec(err) => write!(f, "codec error: {err}"),
            #[cfg(feature = "pdf-export")]
            Self::WritePdf(err) => write!(f, "PDF export error: {err}"),
        }
    }
}

impl StdError for OfficeError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Reflow(err) => Some(err),
            Self::Page(err) => Some(err),
            Self::Device(err) => Some(err),
            Self::Render(err) => Some(err),
            Self::Output(err) => Some(err),
            Self::Search(err) => Some(err),
            Self::Template(err) => Some(err),
            Self::Codec(err) => Some(err),
            #[cfg(feature = "pdf-export")]
            Self::WritePdf(err) => Some(err),
            Self::UnsupportedFormat
            | Self::PageOutOfRange { .. }
            | Self::Cancelled
            | Self::LimitExceeded(_)
            | Self::FeatureDisabled(_) => None,
        }
    }
}

impl From<io::Error> for OfficeError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<Cancelled> for OfficeError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<ReflowError> for OfficeError {
    fn from(value: ReflowError) -> Self {
        match value {
            ReflowError::Cancelled => Self::Cancelled,
            ReflowError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::Reflow(other),
        }
    }
}

impl From<PageError> for OfficeError {
    fn from(value: PageError) -> Self {
        match value {
            PageError::Cancelled => Self::Cancelled,
            PageError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::Page(other),
        }
    }
}

impl From<DeviceError> for OfficeError {
    fn from(value: DeviceError) -> Self {
        match value {
            DeviceError::Cancelled => Self::Cancelled,
            DeviceError::Io(err) => Self::Io(err),
            DeviceError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::Device(other),
        }
    }
}

impl From<RenderError> for OfficeError {
    fn from(value: RenderError) -> Self {
        match value {
            RenderError::Cancelled => Self::Cancelled,
            RenderError::Device(err) => err.into(),
            other => Self::Render(other),
        }
    }
}

impl From<OutputError> for OfficeError {
    fn from(value: OutputError) -> Self {
        match value {
            OutputError::Cancelled => Self::Cancelled,
            OutputError::Io(err) => Self::Io(err),
            OutputError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::Output(other),
        }
    }
}

impl From<SearchError> for OfficeError {
    fn from(value: SearchError) -> Self {
        Self::Search(value)
    }
}

impl From<TemplateError> for OfficeError {
    fn from(value: TemplateError) -> Self {
        Self::Template(value)
    }
}

impl From<CodecError> for OfficeError {
    fn from(value: CodecError) -> Self {
        Self::Codec(value)
    }
}

#[cfg(feature = "pdf-export")]
impl From<WritePdfError> for OfficeError {
    fn from(value: WritePdfError) -> Self {
        match value {
            WritePdfError::Cancelled => Self::Cancelled,
            WritePdfError::Io(err) => Self::Io(err),
            WritePdfError::LimitExceeded(what) => Self::LimitExceeded(what),
            other => Self::WritePdf(other),
        }
    }
}

/// Settings controlling how an [`OfficeDocument`] is opened and paginated.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct OfficeOpenOptions {
    /// Memory, stream, bitmap, and nesting limits.
    pub limits: Limits,
    /// Cooperative cancellation token.
    pub cancel: CancelToken,
    /// Shared warning collector.
    pub diagnostics: Diagnostics,
    /// Page geometry, default font size, and CSS configuration.
    pub layout: Layout,
    /// Office-specific options (tracked changes, speaker notes, comments, hidden sheets/slides).
    pub office: OfficeOptions,
    /// Optional font library; `None` shares the lazily initialized bundled + system library.
    pub fonts: Option<Arc<FontLibrary>>,
    /// Optional archive for resolving external relative assets.
    pub resources: Option<Arc<dyn Archive>>,
}

impl OfficeOpenOptions {
    /// Creates default open options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets Office rendering options (tracked changes, notes placement, comments, hidden items).
    #[must_use]
    pub const fn with_office(mut self, office: OfficeOptions) -> Self {
        self.office = office;
        self
    }

    /// Sets the target page layout.
    #[must_use]
    pub fn with_layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    /// Sets resource limits.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Sets the cooperative cancellation token.
    #[must_use]
    pub fn with_cancel(mut self, cancel: CancelToken) -> Self {
        self.cancel = cancel;
        self
    }

    /// Sets a custom font library.
    #[must_use]
    pub fn with_fonts(mut self, fonts: Arc<FontLibrary>) -> Self {
        self.fonts = Some(fonts);
        self
    }

    /// Sets a custom resource archive.
    #[must_use]
    pub fn with_resources(mut self, resources: Arc<dyn Archive>) -> Self {
        self.resources = Some(resources);
        self
    }

    fn to_reflow_options(&self, svg_glyphs: &Arc<dyn SvgGlyphs>) -> ReflowOpenOptions {
        let mut opts = ReflowOpenOptions::default();
        opts.limits = self.limits;
        opts.fonts = self.fonts.clone().unwrap_or_else(default_fonts);
        opts.resources = self.resources.clone();
        opts.layout = self.layout.clone();
        opts.office = self.office;
        opts.diagnostics = self.diagnostics.clone();
        opts.rasterizer = Some(Arc::new(OfficeFilterRasterizer {
            limits: self.limits,
            diagnostics: self.diagnostics.clone(),
            svg_glyphs: Arc::clone(svg_glyphs),
        }));
        opts
    }
}

impl fmt::Debug for OfficeOpenOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfficeOpenOptions")
            .field("limits", &self.limits)
            .field("layout", &self.layout)
            .field("office", &self.office)
            .field("has_fonts", &self.fonts.is_some())
            .field("has_resources", &self.resources.is_some())
            .finish_non_exhaustive()
    }
}

/// Rasterization settings for [`OfficePage::render`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct OfficeRenderConfig {
    /// Target resolution in dots per inch (default `96.0`).
    pub dpi: f32,
    /// Clockwise rotation in degrees (default `0.0`).
    pub rotation: f32,
    /// Output color space (default `sRGB`).
    pub space: ColorSpace,
    /// Alpha channel mode.
    pub alpha: AlphaChannel,
    /// Backdrop fill mode.
    pub background: Background,
    /// Sample bit depth.
    pub depth: Depth,
    /// Anti-aliasing quality.
    pub anti_aliasing: AntiAliasing,
    /// Optional sub-area restriction in pixel coordinates.
    pub area: Option<IntRect>,
    /// Optional cancellation override.
    pub cancel: Option<CancelToken>,
}

impl Default for OfficeRenderConfig {
    fn default() -> Self {
        let defaults = RenderOptions::default();
        Self {
            dpi: 96.0,
            rotation: 0.0,
            space: defaults.space,
            alpha: defaults.alpha,
            background: defaults.background,
            depth: defaults.depth,
            anti_aliasing: defaults.anti_aliasing,
            area: None,
            cancel: None,
        }
    }
}

impl OfficeRenderConfig {
    /// Creates default render settings (96 DPI opaque `sRGB` on white paper).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates settings targeting `dpi` dots per inch.
    #[must_use]
    pub fn for_dpi(dpi: f32) -> Self {
        Self {
            dpi,
            ..Self::default()
        }
    }

    /// Creates settings targeting magnification `scale` (`1.0` = 72 DPI, `2.0` = 144 DPI).
    #[must_use]
    pub fn for_scale(scale: f32) -> Self {
        Self::for_dpi(scale * 72.0)
    }

    /// Sets the target resolution in dots per inch.
    #[must_use]
    pub const fn with_dpi(mut self, dpi: f32) -> Self {
        self.dpi = dpi;
        self
    }

    /// Sets clockwise rotation in degrees.
    #[must_use]
    pub const fn with_rotation(mut self, degrees: f32) -> Self {
        self.rotation = degrees;
        self
    }

    /// Sets the output color space.
    #[must_use]
    pub fn with_color_space(mut self, space: ColorSpace) -> Self {
        self.space = space;
        self
    }

    /// Sets the alpha channel mode.
    #[must_use]
    pub const fn with_alpha(mut self, alpha: AlphaChannel) -> Self {
        self.alpha = alpha;
        self
    }

    /// Sets the background fill mode.
    #[must_use]
    pub const fn with_background(mut self, background: Background) -> Self {
        self.background = background;
        self
    }

    fn to_render_options(
        &self,
        page_bounds: Rect,
        limits: Limits,
        cancel: &CancelToken,
        diagnostics: &Diagnostics,
        svg_glyphs: &Arc<dyn SvgGlyphs>,
    ) -> RenderOptions {
        let dpi = if self.dpi.is_finite() && self.dpi > 0.0 {
            self.dpi
        } else {
            96.0
        };
        let scale = dpi / 72.0;
        let base = Matrix::scale(scale, scale);
        let turn = if self.rotation.is_finite() {
            self.rotation.rem_euclid(360.0)
        } else {
            0.0
        };
        let transform = if turn == 0.0 || turn == 360.0 {
            base
        } else {
            let rotated = base.concat(Matrix::rotate(turn));
            let rect = rotated.transform_rect(page_bounds);
            if rect.is_valid() && !rect.is_infinite() {
                rotated.concat(Matrix::translate(-rect.x0, -rect.y0))
            } else {
                rotated
            }
        };
        let mut opts = RenderOptions::default();
        opts.transform = transform;
        opts.area = self.area;
        opts.space = self.space.clone();
        opts.depth = self.depth;
        opts.alpha = self.alpha;
        opts.background = self.background;
        opts.anti_aliasing = self.anti_aliasing;
        opts.text_anti_aliasing = self.anti_aliasing;
        opts.resolution = (dpi, dpi);
        opts.limits = limits;
        opts.cancel = cancel.clone();
        opts.diagnostics = diagnostics.clone();
        opts.svg_glyphs = Some(Arc::clone(svg_glyphs));
        opts
    }
}

/// Thread-safe handle to an opened Office document (`DOCX`, `XLSX`, `PPTX`, `ODT`, `ODS`, `ODP`,
/// `HWPX`, legacy `.doc`, `.xls`, `.ppt`, or `RTF`).
///
/// Cloning is cheap (reference-counted) and safe to share across threads.
#[derive(Clone)]
pub struct OfficeDocument {
    format: OfficeFormat,
    inner: Arc<dyn PagedDocument>,
    limits: Limits,
    cancel: CancelToken,
    diagnostics: Diagnostics,
    layout: Layout,
    svg_glyphs: Arc<dyn SvgGlyphs>,
}

impl fmt::Debug for OfficeDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfficeDocument")
            .field("format", &self.format)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl OfficeDocument {
    /// Opens an Office document from a filesystem `path` using default [`OfficeOpenOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if reading fails, the file is not a supported Office format, or
    /// parsing fails.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, OfficeError> {
        Self::open_with(path, &OfficeOpenOptions::default())
    }

    /// Opens an Office document from a filesystem `path` with explicit [`OfficeOpenOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if reading fails, the file is not a supported Office format, or
    /// parsing fails.
    pub fn open_with(
        path: impl AsRef<Path>,
        options: &OfficeOpenOptions,
    ) -> Result<Self, OfficeError> {
        options.cancel.check()?;
        let path = path.as_ref();
        let bytes: Arc<[u8]> = std::fs::read(path)?.into();
        let hint = path
            .file_name()
            .and_then(|name| name.to_str())
            .or_else(|| path.extension().and_then(|ext| ext.to_str()));
        if options.resources.is_some() {
            return Self::from_bytes(bytes, hint, options);
        }
        let mut with_folder = options.clone();
        let folder = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => Some(parent),
            Some(_) => Some(Path::new(".")),
            None => None,
        };
        if let Some(dir) = folder
            && let Ok(archive) = FolderArchive::open(dir)
        {
            with_folder.resources = Some(Arc::new(archive));
        }
        Self::from_bytes(bytes, hint, &with_folder)
    }

    /// Opens an Office document from in-memory bytes, detecting the format from content and an
    /// optional filename, extension, or MIME `hint`.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError::UnsupportedFormat`] if the bytes are not a supported Office format,
    /// or another [`OfficeError`] if opening fails.
    pub fn from_bytes(
        bytes: Arc<[u8]>,
        hint: Option<&str>,
        options: &OfficeOpenOptions,
    ) -> Result<Self, OfficeError> {
        options.cancel.check()?;
        let format = OfficeFormat::detect(&bytes, hint).ok_or(OfficeError::UnsupportedFormat)?;
        Self::from_bytes_as(bytes, format, options)
    }

    /// Opens an Office document from in-memory bytes using an explicit [`OfficeFormat`].
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if parsing fails or limits/cancellation are triggered.
    pub fn from_bytes_as(
        bytes: Arc<[u8]>,
        format: OfficeFormat,
        options: &OfficeOpenOptions,
    ) -> Result<Self, OfficeError> {
        options.cancel.check()?;
        let svg_glyphs: Arc<dyn SvgGlyphs> = Arc::new(OfficeSvgGlyphs {
            painter: GlyphPainter::new(options.limits),
        });
        let reflow_opts = options.to_reflow_options(&svg_glyphs);
        let inner = books::open_as(format.into_document_format(), bytes, &reflow_opts)?;
        Ok(Self {
            format,
            inner,
            limits: options.limits,
            cancel: options.cancel.clone(),
            diagnostics: options.diagnostics.clone(),
            layout: options.layout.clone(),
            svg_glyphs,
        })
    }

    /// Returns the detected or declared [`OfficeFormat`].
    #[must_use]
    pub const fn format(&self) -> OfficeFormat {
        self.format
    }

    /// Returns the active pagination [`Layout`].
    #[must_use]
    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Returns the number of paginated pages, or `0` if counting fails.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.try_page_count(&self.cancel).unwrap_or(0)
    }

    /// Returns the number of paginated pages, propagating cancellation or layout errors.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if pagination is cancelled or fails.
    pub fn try_page_count(&self, cancel: &CancelToken) -> Result<usize, OfficeError> {
        Ok(self.inner.page_count(cancel)?)
    }

    /// Re-paginates this document to `layout` and returns a new immutable snapshot.
    #[must_use]
    pub fn with_layout(&self, layout: &Layout) -> Option<Self> {
        let relaid = self.inner.with_layout(layout)?;
        Some(Self {
            inner: relaid,
            layout: layout.clone(),
            ..self.clone()
        })
    }

    /// Opens a handle to 0-based page `index`.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError::PageOutOfRange`] when `index` exceeds the page count.
    pub fn page(&self, index: usize) -> Result<OfficePage, OfficeError> {
        let (width, height) = self
            .inner
            .page_size(index)
            .map_err(|err| self.map_page_error(err))?;
        Ok(OfficePage {
            document: self.clone(),
            index,
            bounds: Rect::new(0.0, 0.0, width, height),
            cached_list: Arc::new(OnceLock::new()),
        })
    }

    /// Returns a document metadata entry, if present.
    #[must_use]
    pub fn metadata(&self, key: MetadataKey) -> Option<String> {
        self.inner.metadata(key)
    }

    /// Returns the document outline (table of contents / headings / slide or sheet bookmarks).
    #[must_use]
    pub fn outline(&self) -> Vec<OutlineItem> {
        self.inner.outline()
    }

    /// Searches every page of the document for any of `needles`.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError::Search`] for invalid patterns or [`OfficeError::Cancelled`] if
    /// cancelled.
    pub fn search_all<S: AsRef<str>>(
        &self,
        needles: impl IntoIterator<Item = S>,
        options: &SearchOptions,
    ) -> Result<Vec<SearchHit>, OfficeError> {
        let searcher = Searcher::new(needles, options)?;
        let total = self.try_page_count(&self.cancel)?;
        let stext_opts = StextOptions::default();
        let mut hits = Vec::new();
        for index in 0..total {
            self.cancel.check()?;
            let text = self.page(index)?.text_with(&stext_opts, &self.cancel)?;
            hits.extend(searcher.search_page(&text, index));
        }
        Ok(hits)
    }

    /// Drains and returns collected diagnostic warnings.
    #[must_use]
    pub fn take_warnings(&self) -> Vec<String> {
        let mut warnings = self.diagnostics.take();
        warnings.extend(self.inner.take_warnings());
        warnings
    }

    /// Exports the entire document to PDF bytes using default [`PdfWriteOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if pagination or PDF writing fails.
    #[cfg(feature = "pdf-export")]
    pub fn to_pdf(&self) -> Result<Vec<u8>, OfficeError> {
        self.to_pdf_with(PdfWriteOptions::default(), None)
    }

    /// Exports all or selected 0-based `pages` to PDF bytes using custom [`PdfWriteOptions`].
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError::PageOutOfRange`] if any index in `pages` exceeds the page count, or
    /// [`OfficeError::WritePdf`] if PDF writing fails.
    #[cfg(feature = "pdf-export")]
    pub fn to_pdf_with(
        &self,
        options: PdfWriteOptions,
        pages: Option<&[usize]>,
    ) -> Result<Vec<u8>, OfficeError> {
        let total = self.try_page_count(&options.cancel)?;
        if let Some(selected) = pages {
            for &index in selected {
                if index >= total {
                    return Err(OfficeError::PageOutOfRange {
                        index,
                        page_count: total,
                    });
                }
            }
        }
        let out = convert_document_pages(self, pages, Vec::new(), options)?;
        Ok(out)
    }

    /// Converts the document into `format` and returns the encoded output bytes.
    ///
    /// When `format` is [`OutputFormat::Pdf`], requires the `pdf-export` Cargo feature.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError::FeatureDisabled`] if `OutputFormat::Pdf` is requested without
    /// `pdf-export`, or another [`OfficeError`] if writing fails.
    pub fn convert_to(&self, format: OutputFormat) -> Result<Vec<u8>, OfficeError> {
        let (sink, buffer) = Sink::memory();
        self.convert_to_with(format, WriterOptions::default(), sink, None)?;
        Ok(buffer.take())
    }

    /// Converts all or selected 0-based `pages` into `format`, writing into `sink`.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if page indices are out of range, `OutputFormat::Pdf` is requested
    /// without `pdf-export`, or writing fails.
    pub fn convert_to_with(
        &self,
        format: OutputFormat,
        mut options: WriterOptions,
        sink: Sink,
        pages: Option<&[usize]>,
    ) -> Result<(), OfficeError> {
        let cancel = options.cancel.clone();
        let total = self.try_page_count(&cancel)?;
        if let Some(selected) = pages {
            for &index in selected {
                if index >= total {
                    return Err(OfficeError::PageOutOfRange {
                        index,
                        page_count: total,
                    });
                }
            }
        }
        if format == OutputFormat::Pdf {
            #[cfg(feature = "pdf-export")]
            {
                let mut pdf_opts = PdfWriteOptions::default();
                pdf_opts.limits = options.limits;
                pdf_opts.cancel = cancel;
                pdf_opts.diagnostics = options.diagnostics;
                let out = sink.into_single_writer()?;
                let mut out = convert_document_pages(self, pages, out, pdf_opts)?;
                out.flush()?;
                return Ok(());
            }
            #[cfg(not(feature = "pdf-export"))]
            {
                let _ = (options, sink);
                return Err(OfficeError::FeatureDisabled("pdf-export"));
            }
        }

        if options.svg_glyphs.is_none() {
            options.svg_glyphs = Some(Arc::clone(&self.svg_glyphs));
        }
        if let Some(selected) = pages
            && options.page_map.is_none()
        {
            let mut map = vec![usize::MAX; total];
            for (out_idx, &src_idx) in selected.iter().enumerate() {
                if let Some(slot) = map.get_mut(src_idx)
                    && *slot == usize::MAX
                {
                    *slot = out_idx;
                }
            }
            options.page_map = Some(map.into());
        }
        let mut writer = create_writer(format, options, sink.into_output_sink())?;
        writer.set_info(&self.document_info());

        let indices: Vec<usize> = match pages {
            Some(selected) => selected.to_vec(),
            None => (0..total).collect(),
        };
        for index in indices {
            cancel.check()?;
            let mut page_opts = PageOptions::default();
            page_opts.cancel = cancel.clone();
            let list = self
                .inner
                .display_list(index, &page_opts)
                .map_err(|err| self.map_page_error(err))?;
            let mut extras = PageExtras::default();
            extras.links = self.inner.links(index).unwrap_or_default();
            writer.add_page_with(&list, &extras)?;
        }
        writer.finish()?;
        Ok(())
    }

    fn document_info(&self) -> DocumentInfo {
        let mut info = DocumentInfo::default();
        info.title = self.metadata(MetadataKey::Title);
        info.author = self.metadata(MetadataKey::Author);
        info.subject = self.metadata(MetadataKey::Subject);
        info.keywords = self.metadata(MetadataKey::Keywords);
        info.language = self.metadata(MetadataKey::Language);
        info.modified = self.metadata(MetadataKey::ModificationDate);
        info
    }

    fn map_page_error(&self, err: PageError) -> OfficeError {
        match err {
            PageError::NoSuchPage(index) => OfficeError::PageOutOfRange {
                index,
                page_count: self.page_count(),
            },
            other => other.into(),
        }
    }
}

impl PagedDocument for OfficeDocument {
    fn format(&self) -> DocumentFormat {
        self.format.into_document_format()
    }

    fn page_count(&self, cancel: &CancelToken) -> Result<usize, PageError> {
        self.inner.page_count(cancel)
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32), PageError> {
        self.inner.page_size(page)
    }

    fn display_list(
        &self,
        page: usize,
        options: &PageOptions,
    ) -> Result<Arc<DisplayList>, PageError> {
        self.inner.display_list(page, options)
    }

    fn links(&self, page: usize) -> Result<Vec<Link>, PageError> {
        self.inner.links(page)
    }

    fn outline(&self) -> Vec<OutlineItem> {
        self.inner.outline()
    }

    fn page_label(&self, page: usize) -> Option<String> {
        self.inner.page_label(page)
    }

    fn named_destination(&self, name: &str) -> Option<Destination> {
        self.inner.named_destination(name)
    }

    fn metadata(&self, key: MetadataKey) -> Option<String> {
        self.inner.metadata(key)
    }

    fn with_layout(&self, layout: &Layout) -> Option<Arc<dyn PagedDocument>> {
        Self::with_layout(self, layout).map(|doc| Arc::new(doc) as Arc<dyn PagedDocument>)
    }

    fn take_warnings(&self) -> Vec<String> {
        Self::take_warnings(self)
    }
}

/// Handle to a single paginated page of an [`OfficeDocument`].
#[derive(Debug, Clone)]
pub struct OfficePage {
    document: OfficeDocument,
    index: usize,
    bounds: Rect,
    cached_list: Arc<OnceLock<Arc<DisplayList>>>,
}

impl OfficePage {
    /// Returns the 0-based page index.
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Returns the page bounding rectangle in points (origin at top-left, y down).
    #[must_use]
    pub const fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Returns the parent [`OfficeDocument`].
    #[must_use]
    pub const fn document(&self) -> &OfficeDocument {
        &self.document
    }

    /// Returns the cached [`DisplayList`] for this page.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if page layout or cancellation fails.
    pub fn display_list(&self) -> Result<Arc<DisplayList>, OfficeError> {
        self.document.cancel.check()?;
        if let Some(cached) = self.cached_list.get() {
            return Ok(Arc::clone(cached));
        }
        let mut opts = PageOptions::default();
        opts.cancel = self.document.cancel.clone();
        let list = self
            .document
            .inner
            .display_list(self.index, &opts)
            .map_err(|err| self.document.map_page_error(err))?;
        let _ = self.cached_list.set(Arc::clone(&list));
        Ok(list)
    }

    /// Rasterizes this page into a [`Pixmap`] using `config`.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if rendering exceeds memory limits or is cancelled.
    pub fn render(&self, config: &OfficeRenderConfig) -> Result<Pixmap, OfficeError> {
        let cancel = config
            .cancel
            .clone()
            .unwrap_or_else(|| self.document.cancel.clone());
        let list = self.display_list()?;
        let render_opts = config.to_render_options(
            list.bounds(),
            self.document.limits,
            &cancel,
            &self.document.diagnostics,
            &self.document.svg_glyphs,
        );
        Ok(Renderer::new(render_opts).render(&list)?)
    }

    /// Extracts structured reading-order text, blocks, lines, and tables from this page.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if text extraction fails or is cancelled.
    pub fn text(&self) -> Result<TextPage, OfficeError> {
        self.text_with(&StextOptions::semantic(), &self.document.cancel)
    }

    /// Extracts structured text from this page with explicit [`StextOptions`] and [`CancelToken`].
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if text extraction fails or is cancelled.
    pub fn text_with(
        &self,
        options: &StextOptions,
        cancel: &CancelToken,
    ) -> Result<TextPage, OfficeError> {
        let list = self.display_list()?;
        Ok(TextPage::from_display_list(&list, options, cancel)?)
    }

    /// Extracts all detected [`Table`] grids from this page.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if table extraction fails or is cancelled.
    pub fn tables(&self) -> Result<Vec<Table>, OfficeError> {
        let mut opts = StextOptions::semantic();
        opts.table_hunt = true;
        let text = self.text_with(&opts, &self.document.cancel)?;
        Ok(text.tables().cloned().collect())
    }

    /// Searches this page for any of `needles`.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError::Search`] for invalid patterns or [`OfficeError::Cancelled`] if
    /// cancelled.
    pub fn search<S: AsRef<str>>(
        &self,
        needles: impl IntoIterator<Item = S>,
        options: &SearchOptions,
    ) -> Result<Vec<SearchHit>, OfficeError> {
        let searcher = Searcher::new(needles, options)?;
        let text = self.text_with(&StextOptions::default(), &self.document.cancel)?;
        Ok(searcher.search_page(&text, self.index))
    }

    /// Returns all interactive links on this page.
    ///
    /// # Errors
    ///
    /// Returns [`OfficeError`] if link extraction fails.
    pub fn links(&self) -> Result<Vec<Link>, OfficeError> {
        self.document
            .inner
            .links(self.index)
            .map_err(|err| self.document.map_page_error(err))
    }
}

fn default_fonts() -> Arc<FontLibrary> {
    static FONTS: LazyLock<Arc<FontLibrary>> =
        LazyLock::new(|| Arc::new(FontLibrary::bundled().with_system_fonts()));
    Arc::clone(&FONTS)
}

#[derive(Debug)]
struct OfficeSvgGlyphs {
    painter: GlyphPainter,
}

impl SvgGlyphs for OfficeSvgGlyphs {
    fn draw(&self, font: &Font, glyph: GlyphId, svg: &[u8]) -> Option<Arc<DisplayList>> {
        self.painter.draw(font, glyph, svg)
    }
}

#[derive(Debug)]
struct OfficeFilterRasterizer {
    limits: Limits,
    diagnostics: Diagnostics,
    svg_glyphs: Arc<dyn SvgGlyphs>,
}

impl Rasterizer for OfficeFilterRasterizer {
    fn rasterize(
        &self,
        list: &DisplayList,
        transform: Matrix,
        size: (u32, u32),
        cancel: &CancelToken,
    ) -> Option<Vec<u8>> {
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let width = i32::try_from(size.0).ok()?;
        let height = i32::try_from(size.1).ok()?;
        let mut options = RenderOptions::default();
        options.transform = transform;
        options.area = Some(IntRect::new(0, 0, width, height));
        options.space = ColorSpace::device_rgb();
        options.depth = Depth::Eight;
        options.alpha = AlphaChannel::Premultiplied;
        options.background = Background::Transparent;
        options.splitting = Splitting::Whole;
        options.limits = self.limits;
        options.cancel = cancel.clone();
        options.diagnostics = self.diagnostics.clone();
        options.svg_glyphs = Some(Arc::clone(&self.svg_glyphs));

        let pixmap = Renderer::new(options).render(list).ok()?;
        if pixmap.width() != size.0 || pixmap.height() != size.1 || pixmap.channels() != 4 {
            return None;
        }
        let row_bytes = (size.0 as usize).checked_mul(4)?;
        let total_bytes = row_bytes.checked_mul(size.1 as usize)?;
        if pixmap.stride() == row_bytes {
            return match pixmap.into_samples() {
                Samples::Eight(bytes) if bytes.len() == total_bytes => Some(bytes),
                _ => None,
            };
        }
        let mut out = Vec::with_capacity(total_bytes);
        for y in 0..height {
            let row = pixmap.row_8(y)?;
            if row.len() != row_bytes {
                return None;
            }
            out.extend_from_slice(row);
        }
        Some(out)
    }
}

const _: () = {
    const fn assert_send_sync_static<T: Send + Sync + 'static>() {}
    const fn assert_send_static<T: Send + 'static>() {}

    assert_send_sync_static::<OfficeDocument>();
    assert_send_sync_static::<OfficePage>();
    assert_send_sync_static::<OfficeFormat>();
    assert_send_sync_static::<OfficeOpenOptions>();
    assert_send_sync_static::<OfficeRenderConfig>();
    assert_send_sync_static::<OfficeError>();
    assert_send_static::<Sink>();
};

#[cfg(test)]
mod tests {
    use rupdf_output::{ZipMethod, ZipWriter};
    use rupdf_stext::FlattenOptions;

    use super::*;

    fn minimal_docx(body_xml: &str) -> Vec<u8> {
        let mut zip = ZipWriter::new(Vec::new());
        zip.add(
            "[Content_Types].xml",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
            ZipMethod::Deflate,
        )
        .expect("content types");
        zip.add(
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
            ZipMethod::Deflate,
        )
        .expect("root rels");
        let doc_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>{body_xml}</w:body>
</w:document>"#
        );
        zip.add("word/document.xml", doc_xml.as_bytes(), ZipMethod::Deflate)
            .expect("document.xml");
        zip.finish().expect("finish docx")
    }

    fn minimal_odt(body_xml: &str) -> Vec<u8> {
        let mut zip = ZipWriter::new(Vec::new());
        zip.add(
            "mimetype",
            b"application/vnd.oasis.opendocument.text",
            ZipMethod::Stored,
        )
        .expect("mimetype");
        let content = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  office:version="1.3">
  <office:body><office:text>{body_xml}</office:text></office:body>
</office:document-content>"#
        );
        zip.add("content.xml", content.as_bytes(), ZipMethod::Deflate)
            .expect("content.xml");
        zip.finish().expect("finish odt")
    }

    fn test_opts() -> OfficeOpenOptions {
        OfficeOpenOptions::new().with_fonts(Arc::new(FontLibrary::bundled()))
    }

    #[test]
    fn opens_docx_renders_extracts_text_tables_and_searches() {
        let docx = minimal_docx(
            r#"<w:p><w:r><w:t>Quarterly Report</w:t></w:r></w:p>
               <w:tbl>
                 <w:tblPr>
                   <w:tblBorders>
                     <w:top w:val="single" w:sz="6" w:color="000000"/>
                     <w:left w:val="single" w:sz="6" w:color="000000"/>
                     <w:bottom w:val="single" w:sz="6" w:color="000000"/>
                     <w:right w:val="single" w:sz="6" w:color="000000"/>
                     <w:insideH w:val="single" w:sz="6" w:color="000000"/>
                     <w:insideV w:val="single" w:sz="6" w:color="000000"/>
                   </w:tblBorders>
                 </w:tblPr>
                 <w:tblGrid>
                   <w:gridCol w:w="2400"/>
                   <w:gridCol w:w="2400"/>
                 </w:tblGrid>
                 <w:tr>
                   <w:tc><w:p><w:r><w:t>Region</w:t></w:r></w:p></w:tc>
                   <w:tc><w:p><w:r><w:t>Revenue</w:t></w:r></w:p></w:tc>
                 </w:tr>
                 <w:tr>
                   <w:tc><w:p><w:r><w:t>North</w:t></w:r></w:p></w:tc>
                   <w:tc><w:p><w:r><w:t>$420</w:t></w:r></w:p></w:tc>
                 </w:tr>
               </w:tbl>"#,
        );
        let doc = OfficeDocument::from_bytes(Arc::from(docx), Some("report.docx"), &test_opts())
            .expect("DOCX opens");
        assert_eq!(doc.format(), OfficeFormat::Docx);
        assert!(doc.page_count() >= 1);

        let page = doc.page(0).expect("page 0");
        let pixmap = page
            .render(&OfficeRenderConfig::for_dpi(72.0))
            .expect("renders");
        assert!(pixmap.width() > 0 && pixmap.height() > 0);

        let text = page.text().expect("text");
        let flat = text.flatten(&FlattenOptions::default());
        assert!(
            flat.as_str().contains("Quarterly Report") && flat.as_str().contains("North"),
            "extracted: {:?}",
            flat.as_str()
        );

        let tables = page.tables().expect("tables");
        assert!(!tables.is_empty(), "expected extracted table from DOCX");

        let hits = page
            .search(["Quarterly"], &SearchOptions::default())
            .expect("page search");
        assert_eq!(hits.len(), 1);

        let doc_hits = doc
            .search_all(["Revenue"], &SearchOptions::default())
            .expect("doc search");
        assert_eq!(doc_hits.len(), 1);

        // Convert to Markdown, SVG, and EPS.
        let md =
            String::from_utf8(doc.convert_to(OutputFormat::Markdown).expect("md")).expect("UTF-8");
        assert!(md.contains("Quarterly Report"), "{md}");
        let svg =
            String::from_utf8(doc.convert_to(OutputFormat::Svg).expect("svg")).expect("UTF-8");
        assert!(svg.contains("<svg"), "{svg}");
        let eps =
            String::from_utf8(doc.convert_to(OutputFormat::Eps).expect("eps")).expect("UTF-8");
        assert!(eps.starts_with("%!PS-Adobe-3.0 EPSF-3.0"), "{eps}");

        #[cfg(feature = "pdf-export")]
        {
            let pdf = doc.to_pdf().expect("to_pdf");
            assert!(pdf.starts_with(b"%PDF-"));
            let pdf_via_convert = doc.convert_to(OutputFormat::Pdf).expect("convert_to pdf");
            assert!(pdf_via_convert.starts_with(b"%PDF-"));
        }
    }

    #[test]
    fn supports_tracked_changes_templates_odt_rtf_and_rejects_non_office() {
        // Tracked changes in DOCX.
        let rev_docx = minimal_docx(
            r#"<w:p>
                 <w:r><w:t>Keep </w:t></w:r>
                 <w:ins w:id="1" w:author="Alice"><w:r><w:t>Added</w:t></w:r></w:ins>
                 <w:del w:id="2" w:author="Alice"><w:r><w:delText>Removed</w:delText></w:r></w:del>
               </w:p>"#,
        );
        let mut accept_opts = test_opts();
        accept_opts.office.tracked_changes = TrackedChanges::Accept;
        let accepted =
            OfficeDocument::from_bytes(Arc::from(rev_docx.clone()), Some("rev.docx"), &accept_opts)
                .expect("accept");
        let accepted_text = accepted
            .page(0)
            .expect("p0")
            .text()
            .expect("text")
            .flatten(&FlattenOptions::default())
            .as_str()
            .to_owned();
        assert!(accepted_text.contains("Added") && !accepted_text.contains("Removed"));

        let mut reject_opts = test_opts();
        reject_opts.office.tracked_changes = TrackedChanges::Reject;
        let rejected =
            OfficeDocument::from_bytes(Arc::from(rev_docx), Some("rev.docx"), &reject_opts)
                .expect("reject");
        let rejected_text = rejected
            .page(0)
            .expect("p0")
            .text()
            .expect("text")
            .flatten(&FlattenOptions::default())
            .as_str()
            .to_owned();
        assert!(rejected_text.contains("Removed") && !rejected_text.contains("Added"));

        // DOCX mustache template rendering + opening result.
        let tpl_docx = minimal_docx(r#"<w:p><w:r><w:t>Hello {{name}}!</w:t></w:r></w:p>"#);
        let rendered_docx =
            render_docx_template(&tpl_docx, r#"{"name":"RuOffice"}"#).expect("docx template");
        let tpl_doc =
            OfficeDocument::from_bytes(Arc::from(rendered_docx), Some("out.docx"), &test_opts())
                .expect("opens rendered template");
        let tpl_text = tpl_doc
            .page(0)
            .expect("p0")
            .text()
            .expect("text")
            .flatten(&FlattenOptions::default())
            .as_str()
            .to_owned();
        assert!(tpl_text.contains("Hello RuOffice!"), "{tpl_text:?}");

        // HTML template helper re-export.
        let rendered_html =
            render_html_template("<p>{{greeting}}</p>", r#"{"greeting":"Hi"}"#).expect("html tpl");
        assert_eq!(rendered_html, "<p>Hi</p>");

        // ODT & RTF support.
        let odt = minimal_odt(r#"<text:p>Hello OpenDocument</text:p>"#);
        let odt_doc = OfficeDocument::from_bytes(Arc::from(odt), Some("note.odt"), &test_opts())
            .expect("ODT opens");
        assert_eq!(odt_doc.format(), OfficeFormat::Odt);

        let rtf = b"{\\rtf1\\ansi Hello Rich Text!}";
        let rtf_doc =
            OfficeDocument::from_bytes(Arc::from(&rtf[..]), Some("doc.rtf"), &test_opts())
                .expect("RTF opens");
        assert_eq!(rtf_doc.format(), OfficeFormat::Rtf);

        // Non-Office PDF input is cleanly refused by ruoffice.
        assert!(matches!(
            OfficeDocument::from_bytes(Arc::from(&b"%PDF-1.7\n"[..]), Some("a.pdf"), &test_opts()),
            Err(OfficeError::UnsupportedFormat)
        ));

        // Version metadata re-exports match rupdf-core.
        assert!(!BUILD_VERSION.is_empty());
        assert_eq!(RELEASE_DATE.len(), 10);
        assert_eq!(
            version_banner("ruoffice"),
            format!("ruoffice {BUILD_VERSION} ({RELEASE_DATE})")
        );
    }
}
