//! Opening documents of every supported format with cross-crate hooks wired automatically.

use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::Arc;
#[cfg(any(feature = "pdf", feature = "ebooks", feature = "office"))]
use std::sync::LazyLock;

use rupdf_codec::{CodecError, Filter, Predictor, decode as decode_filter};
use rupdf_core::archive::{Archive, FolderArchive};
use rupdf_core::{CancelToken, Diagnostics, DocumentFormat, Limits};
use rupdf_display::Layout;
#[cfg(any(feature = "ebooks", feature = "office"))]
use rupdf_display::PagedDocument;
use rupdf_font::FontLibrary;
#[cfg(feature = "pdf")]
use rupdf_font::cmap::BundledCMaps;
use rupdf_font::cmap::CMapSource;
#[cfg(feature = "pdf")]
use rupdf_pdf::PdfDocument;
#[cfg(feature = "pdf")]
use rupdf_pdf::interactive::InteractiveAppearances;
#[cfg(feature = "pdf")]
use rupdf_pdf::resource::{JxlFilterPolicy, LoaderOptions};
#[cfg(feature = "pdf")]
use rupdf_pdf::syntax::{Available, File as PdfFile, OpenOptions as PdfOpenOptions, SyntaxError};
#[cfg(any(feature = "ebooks", feature = "office"))]
use rupdf_reflow::books::text::LineMode;
#[cfg(any(feature = "ebooks", feature = "office"))]
use rupdf_reflow::fixed::svg::Rasterizer;
#[cfg(feature = "ebooks")]
use rupdf_reflow::fixed::{comics, djvu, eps, images, ofd, svg, xps};
#[cfg(feature = "ebooks")]
use rupdf_reflow::html;
#[cfg(any(feature = "ebooks", feature = "office"))]
use rupdf_reflow::{OfficeOptions, OpenOptions as ReflowOpenOptions, books};
use rupdf_render::SvgGlyphs;

#[cfg(any(feature = "pdf", feature = "ebooks", feature = "office"))]
use crate::document::Backend;
use crate::document::Document;
#[cfg(feature = "pdf")]
use crate::document::{LockedPdf, PdfBackend};
use crate::error::Error;
#[cfg(any(feature = "ebooks", feature = "office"))]
use crate::hooks::{SvgFilterRasterizer, SvgGlyphRenderer};

/// Maximum nested gzip layers unwrapped transparently.
const MAX_GZIP_WRAPPERS: usize = 4;

/// Maximum length scanned for the RFC 1952 `FNAME` field in a gzip header.
const MAX_GZIP_NAME_BYTES: usize = 4096;

/// Settings controlling how a [`Document`] is opened and configured.
///
/// Start from [`OpenOptions::default`] and override only the fields you need. Passwords are
/// redacted in [`fmt::Debug`] output.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct OpenOptions {
    /// Optional password for encrypted PDF files.
    ///
    /// When `None`, opening an encrypted PDF that requires a password still returns a locked
    /// [`Document`] (`needs_password() == true`) so callers can prompt and call
    /// [`Document::authenticate`]. When `Some`, opening fails immediately with
    /// [`Error::WrongPassword`] if the password does not unlock the file.
    pub password: Option<String>,
    /// Memory, stream, bitmap, cache, and nesting limits.
    pub limits: Limits,
    /// Cooperative cancellation token for opening and default document operations.
    pub cancel: CancelToken,
    /// Shared warning collector.
    pub diagnostics: Diagnostics,
    /// Initial page size, font size, and CSS configuration for reflowable formats.
    pub layout: Layout,
    /// Line-break handling when opening plain-text documents.
    #[cfg(any(feature = "ebooks", feature = "office"))]
    pub text_line_mode: LineMode,
    /// Slide notes, tracked changes, comments, and hidden-content policy for Office documents.
    #[cfg(any(feature = "ebooks", feature = "office"))]
    pub office: OfficeOptions,
    /// Font library used for fallback and substitution; `None` shares the lazily initialized
    /// bundled and system font library.
    pub fonts: Option<Arc<FontLibrary>>,
    /// Predefined `CMap` provider for PDF CJK encodings; `None` uses bundled `CMap`s.
    pub cmaps: Option<Arc<dyn CMapSource + Send + Sync>>,
    /// External resource archive for formats without a container of their own (such as standalone
    /// HTML or SVG files referencing sibling assets).
    ///
    /// When opening from a filesystem path with [`Document::open`] or [`Document::open_with`] and
    /// `resources` is `None`, the file's parent directory is attached automatically as a read-only
    /// [`FolderArchive`]. Nothing is ever loaded from the network.
    pub resources: Option<Arc<dyn Archive>>,
    /// Byte ranges available so far for progressive loading of linearized PDFs.
    #[cfg(feature = "pdf")]
    pub available: Option<Available>,
    /// Custom `OpenType` SVG glyph renderer; `None` wires the built-in renderer when available.
    pub svg_glyphs: Option<Arc<dyn SvgGlyphs>>,
    /// Custom SVG filter rasterizer; `None` wires a `rupdf-render`-backed rasterizer.
    #[cfg(any(feature = "ebooks", feature = "office"))]
    pub rasterizer: Option<Arc<dyn Rasterizer>>,
    /// Policy controlling opt-in decoding of non-standard `/JXLDecode` PDF image streams
    /// (default [`JxlFilterPolicy::Disabled`]).
    #[cfg(feature = "pdf")]
    pub jxl_filter: JxlFilterPolicy,
}

impl OpenOptions {
    /// Creates default open options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the password used to unlock an encrypted PDF.
    #[must_use]
    pub fn with_password(mut self, password: impl Into<String>) -> Self {
        self.password = Some(password.into());
        self
    }

    /// Sets resource limits for the document.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Sets the initial layout for reflowable formats.
    #[must_use]
    pub fn with_layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    /// Sets line-break handling for plain-text documents.
    #[cfg(any(feature = "ebooks", feature = "office"))]
    #[must_use]
    pub const fn with_text_line_mode(mut self, mode: LineMode) -> Self {
        self.text_line_mode = mode;
        self
    }

    /// Sets Office document conversion options (notes, tracked changes, comments, hidden content).
    #[cfg(any(feature = "ebooks", feature = "office"))]
    #[must_use]
    pub const fn with_office(mut self, office: OfficeOptions) -> Self {
        self.office = office;
        self
    }

    /// Sets the cooperative cancellation token.
    #[must_use]
    pub fn with_cancel(mut self, cancel: CancelToken) -> Self {
        self.cancel = cancel;
        self
    }

    /// Sets the font library used for fallback and substitution.
    #[must_use]
    pub fn with_fonts(mut self, fonts: Arc<FontLibrary>) -> Self {
        self.fonts = Some(fonts);
        self
    }

    /// Sets the archive used to resolve sibling resources for standalone HTML/SVG files.
    #[must_use]
    pub fn with_resources(mut self, resources: Arc<dyn Archive>) -> Self {
        self.resources = Some(resources);
        self
    }

    /// Sets the opt-in policy for decoding non-standard `/JXLDecode` PDF image streams.
    #[cfg(feature = "pdf")]
    #[must_use]
    pub const fn with_jxl_filter(mut self, policy: JxlFilterPolicy) -> Self {
        self.jxl_filter = policy;
        self
    }

    /// Resolves the [`LoaderOptions`] used for PDF resources and interactive appearances.
    #[cfg(feature = "pdf")]
    pub(crate) fn pdf_loader_options(&self) -> LoaderOptions {
        let mut options = LoaderOptions::default();
        options.fonts = self.fonts.clone().unwrap_or_else(default_fonts);
        options.cmaps = self.cmaps.clone().unwrap_or_else(default_cmaps);
        options
    }

    /// Resolves the SVG glyph renderer hook.
    pub(crate) fn resolved_svg_glyphs(&self) -> Option<Arc<dyn SvgGlyphs>> {
        #[cfg(any(feature = "ebooks", feature = "office"))]
        {
            Some(
                self.svg_glyphs
                    .clone()
                    .unwrap_or_else(|| Arc::new(SvgGlyphRenderer::new(self.limits))),
            )
        }
        #[cfg(not(any(feature = "ebooks", feature = "office")))]
        {
            self.svg_glyphs.clone()
        }
    }

    /// Resolves the [`ReflowOpenOptions`] with the `rupdf-render`-backed SVG filter rasterizer.
    #[cfg(any(feature = "ebooks", feature = "office"))]
    pub(crate) fn reflow_options(
        &self,
        svg_glyphs: &Option<Arc<dyn SvgGlyphs>>,
    ) -> ReflowOpenOptions {
        let fonts = self.fonts.clone().unwrap_or_else(default_fonts);
        let rasterizer = self.rasterizer.clone().unwrap_or_else(|| {
            Arc::new(SvgFilterRasterizer::new(
                self.limits,
                self.diagnostics.clone(),
                svg_glyphs.clone(),
            ))
        });
        let mut options = ReflowOpenOptions::default();
        options.limits = self.limits;
        options.fonts = fonts;
        options.resources = self.resources.clone();
        options.layout = self.layout.clone();
        options.text_line_mode = self.text_line_mode;
        options.office = self.office;
        options.diagnostics = self.diagnostics.clone();
        options.rasterizer = Some(rasterizer);
        options
    }

    /// Builds [`PdfOpenOptions`] with an optional password override.
    #[cfg(feature = "pdf")]
    pub(crate) fn pdf_open_options(&self, password: Option<String>) -> PdfOpenOptions {
        PdfOpenOptions {
            password,
            limits: self.limits,
            cancel: self.cancel.clone(),
            available: self.available.clone(),
        }
    }
}

impl fmt::Debug for OpenOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("OpenOptions");
        s.field("has_password", &self.password.is_some())
            .field("limits", &self.limits)
            .field("layout", &self.layout);
        #[cfg(any(feature = "ebooks", feature = "office"))]
        s.field("text_line_mode", &self.text_line_mode)
            .field("office", &self.office);
        s.field("has_fonts", &self.fonts.is_some())
            .field("has_cmaps", &self.cmaps.is_some())
            .field("has_resources", &self.resources.is_some());
        #[cfg(feature = "pdf")]
        s.field("available", &self.available);
        s.field("has_svg_glyphs", &self.svg_glyphs.is_some());
        #[cfg(any(feature = "ebooks", feature = "office"))]
        s.field("has_rasterizer", &self.rasterizer.is_some());
        #[cfg(feature = "pdf")]
        s.field("jxl_filter", &self.jxl_filter);
        s.finish_non_exhaustive()
    }
}

/// Shared default [`FontLibrary`] combining bundled standard fonts with system fallback fonts.
#[cfg(any(feature = "pdf", feature = "ebooks", feature = "office"))]
fn default_fonts() -> Arc<FontLibrary> {
    static FONTS: LazyLock<Arc<FontLibrary>> =
        LazyLock::new(|| Arc::new(FontLibrary::bundled().with_system_fonts()));
    Arc::clone(&FONTS)
}

/// Shared default predefined [`CMapSource`].
#[cfg(feature = "pdf")]
fn default_cmaps() -> Arc<dyn CMapSource + Send + Sync> {
    static CMAPS: LazyLock<Arc<dyn CMapSource + Send + Sync>> =
        LazyLock::new(|| Arc::new(BundledCMaps));
    Arc::clone(&CMAPS)
}

/// Builds a [`PdfDocument`] with [`InteractiveAppearances`] wired automatically.
#[cfg(feature = "pdf")]
pub(crate) fn build_pdf_document(
    file: PdfFile,
    loader_options: LoaderOptions,
    jxl_filter: JxlFilterPolicy,
) -> PdfDocument {
    let appearances = Arc::new(InteractiveAppearances::new(loader_options.clone()));
    let doc = PdfDocument::new(file, loader_options).with_appearance_builder(appearances);
    if jxl_filter == JxlFilterPolicy::Disabled {
        doc
    } else {
        doc.with_jxl_filter(jxl_filter)
    }
}

/// Opens a document from a filesystem path.
pub(crate) fn open_path(path: &Path, options: &OpenOptions) -> Result<Document, Error> {
    options.cancel.check()?;
    let bytes: Arc<[u8]> = fs::read(path)?.into();
    let hint = path
        .file_name()
        .and_then(|name| name.to_str())
        .or_else(|| path.extension().and_then(|ext| ext.to_str()));

    if options.resources.is_some() {
        return open_bytes(bytes, hint, options);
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
    open_bytes(bytes, hint, &with_folder)
}

/// Detects format from `bytes` and `hint` and opens the document.
pub(crate) fn open_bytes(
    bytes: Arc<[u8]>,
    hint: Option<&str>,
    options: &OpenOptions,
) -> Result<Document, Error> {
    options.cancel.check()?;
    let format = DocumentFormat::detect(&bytes, hint).ok_or(Error::UnrecognizedFormat)?;
    if format == DocumentFormat::Gzip {
        let (inner_format, unpacked) = unpack_gzip(bytes, hint, options)?;
        return open_bytes_as(unpacked, inner_format, options);
    }
    open_bytes_as(bytes, format, options)
}

/// Opens `bytes` as the explicitly supplied [`DocumentFormat`].
pub(crate) fn open_bytes_as(
    bytes: Arc<[u8]>,
    format: DocumentFormat,
    options: &OpenOptions,
) -> Result<Document, Error> {
    options.cancel.check()?;
    #[cfg(any(feature = "pdf", feature = "ebooks", feature = "office"))]
    let svg_glyphs = options.resolved_svg_glyphs();
    match format {
        DocumentFormat::Gzip => {
            let (inner_format, unpacked) = unpack_gzip(bytes, None, options)?;
            open_bytes_as(unpacked, inner_format, options)
        }
        DocumentFormat::Pdf => {
            #[cfg(feature = "pdf")]
            {
                open_pdf(bytes, options, svg_glyphs)
            }
            #[cfg(not(feature = "pdf"))]
            {
                Err(Error::FeatureDisabled("pdf"))
            }
        }
        DocumentFormat::Docx
        | DocumentFormat::Xlsx
        | DocumentFormat::Pptx
        | DocumentFormat::Odt
        | DocumentFormat::Ods
        | DocumentFormat::Odp
        | DocumentFormat::Hwpx
        | DocumentFormat::Rtf
        | DocumentFormat::Doc
        | DocumentFormat::Xls
        | DocumentFormat::Ppt => {
            #[cfg(feature = "office")]
            {
                let doc: Arc<dyn PagedDocument> =
                    books::open_as(format, bytes, &options.reflow_options(&svg_glyphs))?;
                Ok(Document::from_backend(
                    format,
                    Backend::Other(doc),
                    options,
                    svg_glyphs,
                ))
            }
            #[cfg(not(feature = "office"))]
            {
                Err(Error::FeatureDisabled("office"))
            }
        }
        DocumentFormat::Xps
        | DocumentFormat::DjVu
        | DocumentFormat::Ofd
        | DocumentFormat::Svg
        | DocumentFormat::Eps
        | DocumentFormat::Cbz
        | DocumentFormat::Image
        | DocumentFormat::Html
        | DocumentFormat::Xhtml
        | DocumentFormat::Epub
        | DocumentFormat::Mobi
        | DocumentFormat::Fb2
        | DocumentFormat::Markdown
        | DocumentFormat::Text
        | DocumentFormat::Chm
        | DocumentFormat::Eml => {
            #[cfg(feature = "ebooks")]
            {
                let reflow_opts = options.reflow_options(&svg_glyphs);
                let doc: Arc<dyn PagedDocument> = match format {
                    DocumentFormat::Xps => xps::open(bytes, &reflow_opts)?,
                    DocumentFormat::DjVu => djvu::open(bytes, &reflow_opts)?,
                    DocumentFormat::Ofd => ofd::open(bytes, &reflow_opts)?,
                    DocumentFormat::Svg => svg::open(bytes, &reflow_opts)?,
                    DocumentFormat::Eps => {
                        eps::open_with_cancel(bytes, &reflow_opts, &options.cancel)?
                    }
                    DocumentFormat::Cbz => comics::open(bytes, &reflow_opts)?,
                    DocumentFormat::Image => images::open(bytes, &reflow_opts)?,
                    DocumentFormat::Html | DocumentFormat::Xhtml => {
                        html::open(bytes, &reflow_opts)?
                    }
                    _ => books::open_as(format, bytes, &reflow_opts)?,
                };
                Ok(Document::from_backend(
                    format,
                    Backend::Other(doc),
                    options,
                    svg_glyphs,
                ))
            }
            #[cfg(not(feature = "ebooks"))]
            {
                Err(Error::FeatureDisabled("ebooks"))
            }
        }
        _ => Err(Error::UnrecognizedFormat),
    }
}

#[cfg(feature = "pdf")]
fn open_pdf(
    bytes: Arc<[u8]>,
    options: &OpenOptions,
    svg_glyphs: Option<Arc<dyn SvgGlyphs>>,
) -> Result<Document, Error> {
    let loader_options = options.pdf_loader_options();
    let pdf_opts = options.pdf_open_options(options.password.clone());
    match PdfFile::open(Arc::clone(&bytes), &pdf_opts) {
        Ok(file) => {
            for warning in options.diagnostics.take() {
                file.diagnostics().warn(warning);
            }
            let pdf = build_pdf_document(file, loader_options.clone(), options.jxl_filter);
            Ok(Document::from_backend(
                DocumentFormat::Pdf,
                Backend::Pdf(Box::new(PdfBackend {
                    doc: pdf,
                    loader_options,
                    available: options.available.clone(),
                    jxl_filter: options.jxl_filter,
                })),
                options,
                svg_glyphs,
            ))
        }
        Err(SyntaxError::PasswordRequired) if options.password.is_none() => {
            let locked = Arc::new(LockedPdf {
                bytes,
                limits: options.limits,
                cancel: options.cancel.clone(),
                available: options.available.clone(),
                loader_options,
                jxl_filter: options.jxl_filter,
            });
            Ok(Document::from_backend(
                DocumentFormat::Pdf,
                Backend::LockedPdf(locked),
                options,
                svg_glyphs,
            ))
        }
        Err(err) => Err(err.into()),
    }
}

/// Transparently unpacks up to [`MAX_GZIP_WRAPPERS`] gzip layers and detects the inner format.
fn unpack_gzip(
    mut data: Arc<[u8]>,
    outer_hint: Option<&str>,
    options: &OpenOptions,
) -> Result<(DocumentFormat, Arc<[u8]>), Error> {
    let mut stored_name = None;
    for _ in 0..MAX_GZIP_WRAPPERS {
        options.cancel.check()?;
        if !is_gzip(&data) {
            break;
        }
        stored_name = gzip_stored_name(&data).or(stored_name);
        data = gunzip_bytes(&data, options.limits.max_decoded_stream)?.into();
    }
    if is_gzip(&data) {
        return Err(Error::LimitExceeded("nested gzip wrappers"));
    }
    let derived_hint = stored_name
        .as_deref()
        .map(strip_gzip_suffix)
        .or_else(|| outer_hint.map(strip_gzip_suffix));
    let format =
        DocumentFormat::detect(&data, derived_hint.as_deref()).ok_or(Error::UnrecognizedFormat)?;
    if format == DocumentFormat::Gzip {
        return Err(Error::LimitExceeded("nested gzip wrappers"));
    }
    Ok((format, data))
}

fn is_gzip(data: &[u8]) -> bool {
    data.starts_with(b"\x1f\x8b\x08")
}

fn gunzip_bytes(data: &[u8], limit: usize) -> Result<Vec<u8>, Error> {
    let body = gzip_body(data).ok_or(Error::Codec(CodecError::Corrupt("gzip header")))?;
    let decoded = decode_filter(body, &Filter::Flate(Predictor::default()), limit);
    match decoded.error {
        Some(CodecError::LimitExceeded) => Err(Error::LimitExceeded("unpacked gzip data")),
        Some(error) if decoded.data.is_empty() => Err(Error::Codec(error)),
        _ => Ok(decoded.data),
    }
}

fn gzip_body(data: &[u8]) -> Option<&[u8]> {
    const HAS_HEADER_CHECKSUM: u8 = 2;
    const HAS_EXTRA: u8 = 4;
    const HAS_NAME: u8 = 8;
    const HAS_COMMENT: u8 = 16;
    if !is_gzip(data) {
        return None;
    }
    let flags = *data.get(3)?;
    let mut rest = data.get(10..)?;
    if flags & HAS_EXTRA != 0 {
        let length = u16::from_le_bytes([*rest.first()?, *rest.get(1)?]);
        rest = rest.get(2 + usize::from(length)..)?;
    }
    for flag in [HAS_NAME, HAS_COMMENT] {
        if flags & flag != 0 {
            let end = rest.iter().position(|&byte| byte == 0)?;
            rest = &rest[end + 1..];
        }
    }
    if flags & HAS_HEADER_CHECKSUM != 0 {
        rest = rest.get(2..)?;
    }
    Some(rest)
}

/// Reads the optional RFC 1952 `FNAME` field from a gzip header.
fn gzip_stored_name(data: &[u8]) -> Option<String> {
    const HAS_EXTRA: u8 = 4;
    const HAS_NAME: u8 = 8;
    let flags = *data.get(3)?;
    if flags & HAS_NAME == 0 {
        return None;
    }
    let mut rest = data.get(10..)?;
    if flags & HAS_EXTRA != 0 {
        let len = u16::from_le_bytes([*rest.first()?, *rest.get(1)?]);
        rest = rest.get(2 + usize::from(len)..)?;
    }
    let end = rest
        .iter()
        .take(MAX_GZIP_NAME_BYTES)
        .position(|&byte| byte == 0)?;
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// Strips outer gzip extensions (`.gz`, `.gzip`, `.svgz`, `.tgz`) from a filename or hint.
fn strip_gzip_suffix(hint: &str) -> String {
    let trimmed = hint.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".svgz") || lower == "svgz" {
        "svg".to_owned()
    } else if lower.ends_with(".tgz") || lower == "tgz" {
        "tar".to_owned()
    } else if lower.ends_with(".gzip") {
        trimmed[..trimmed.len() - 5].to_owned()
    } else if lower.ends_with(".gz") {
        trimmed[..trimmed.len() - 3].to_owned()
    } else {
        trimmed.to_owned()
    }
}
