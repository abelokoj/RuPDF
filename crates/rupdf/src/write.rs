//! Unified document writing across all 35 [`OutputFormat`]s (34 `rupdf-output` formats + PDF)
//! and curated [`ConversionPreset`] profiles.

use std::fmt;
#[cfg(feature = "pdf")]
use std::fs::File as FsFile;
use std::io::Write;
#[cfg(feature = "pdf")]
use std::io::{self, BufWriter};
#[cfg(feature = "pdf")]
use std::mem;
use std::path::PathBuf;
use std::str::FromStr;
#[cfg(any(feature = "ebooks", feature = "office"))]
use std::sync::Arc;

#[cfg(feature = "pdf")]
use rupdf_core::Rect;
#[cfg(feature = "pdf")]
use rupdf_core::options::OptionError;
use rupdf_core::options::Options;
use rupdf_display::MetadataKey;
#[cfg(feature = "pdf")]
use rupdf_display::{Device, DisplayList};
#[cfg(feature = "pdf")]
use rupdf_output::OutputError;
use rupdf_output::{
    DocumentInfo, DocumentWriter, OutputFormat, PageExtras, SharedBuffer, Sink as OutputSink,
    WriterOptions, create_writer as create_output_writer,
};
#[cfg(feature = "pdf")]
use rupdf_pdf::syntax::{PdfDate, PdfVersion};
#[cfg(feature = "pdf")]
use rupdf_pdf::writer::{
    Conformance, ConformanceMode, DocumentMetadata as PdfDocumentMetadata, ImageCompression,
    PdfALevel, PdfUaLevel, PdfWriteOptions, PdfWriter, WritePdfError, convert_document_pages,
};

use crate::document::Document;
use crate::error::Error;
#[cfg(any(feature = "ebooks", feature = "office"))]
use crate::hooks::SvgGlyphRenderer;
use crate::page::DisplayOptions;

/// High-level conversion profile that picks a sensible default [`OutputFormat`] and curated
/// [`WriterOptions`] for common document workflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConversionPreset {
    /// Long-term archival preservation (`PDF/A-2b` with embedded fonts, XMP metadata, and lossless
    /// images; or 300 DPI multi-page TIFF for raster archives).
    Archive,
    /// Commercial prepress / print output (lossless high-resolution PDF, CMYK 300 DPI raster/EPS).
    Print,
    /// Compact web delivery (compressed PDF with object streams, or styled HTML/96 DPI web images).
    Web,
    /// Clean structured text extraction for `LLM` / `RAG` indexing (Markdown with dehyphenation,
    /// paragraph reconstruction, table hunting, and image descriptions).
    Rag,
    /// Editable office documents (DOCX/ODT flow layout with tables, styles, and embedded images;
    /// typed spreadsheets for XLSX/ODS; editable slides for PPTX).
    Editable,
}

impl ConversionPreset {
    /// Parses a preset name (`archive`, `print`, `web`, `rag`, or `editable`), case-insensitively.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidOption`] when `name` is not a recognized preset.
    pub fn from_name(name: &str) -> Result<Self, Error> {
        match name.trim().to_ascii_lowercase().as_str() {
            "archive" | "archival" | "pdfa" => Ok(Self::Archive),
            "print" | "prepress" | "press" => Ok(Self::Print),
            "web" | "screen" | "compact" => Ok(Self::Web),
            "rag" | "llm" | "ai" => Ok(Self::Rag),
            "editable" | "office" => Ok(Self::Editable),
            other => Err(Error::InvalidOption(format!(
                "unknown conversion preset {other:?}; expected archive, print, web, rag, or editable"
            ))),
        }
    }

    /// Returns the canonical lowercase name of this preset.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Print => "print",
            Self::Web => "web",
            Self::Rag => "rag",
            Self::Editable => "editable",
        }
    }

    /// Returns the default [`OutputFormat`] associated with this preset when the caller does not
    /// explicitly choose one.
    #[must_use]
    pub const fn default_format(self) -> OutputFormat {
        match self {
            Self::Archive | Self::Print | Self::Web => OutputFormat::Pdf,
            Self::Rag => OutputFormat::Markdown,
            Self::Editable => OutputFormat::Docx,
        }
    }

    /// Returns a format-compatible [`Options`] string tailored for `(self, target)`.
    #[must_use]
    pub const fn writer_option_string(self, target: OutputFormat) -> &'static str {
        match (self, target) {
            (Self::Archive, OutputFormat::Pdf) => {
                "pdfa=2b,subset-fonts=yes,write-xmp=yes,image-compression=lossless,pass-through-images=yes"
            }
            (Self::Archive, OutputFormat::Tiff) => "resolution=300,multipage=yes",
            (Self::Archive, OutputFormat::Png | OutputFormat::Jpeg2000) => "resolution=300",
            (Self::Print, OutputFormat::Pdf) => {
                "version=1.6,subset-fonts=yes,write-xmp=yes,image-compression=lossless,pass-through-images=yes"
            }
            (Self::Print, OutputFormat::Tiff | OutputFormat::PostScript | OutputFormat::Psd) => {
                "resolution=300,colorspace=cmyk"
            }
            (Self::Print, OutputFormat::Eps | OutputFormat::Png | OutputFormat::Jpeg) => {
                "resolution=300"
            }
            (Self::Web, OutputFormat::Pdf) => {
                "version=1.7,object-streams=yes,subset-fonts=yes,image-compression=auto,quality=80"
            }
            (Self::Web, OutputFormat::Html | OutputFormat::Xhtml) => {
                "preserve-images=yes,collect-styles=yes"
            }
            (Self::Web, OutputFormat::Jpeg) => "resolution=96,quality=80",
            (Self::Web, OutputFormat::Png | OutputFormat::Svg) => "resolution=96",
            (
                Self::Rag,
                OutputFormat::Markdown
                | OutputFormat::Text
                | OutputFormat::FlatText
                | OutputFormat::StextJson
                | OutputFormat::StextXml,
            ) => "dehyphenate=yes,table-hunt=yes,paragraph-break=yes,images=describe",
            (Self::Editable, OutputFormat::Docx | OutputFormat::Odt) => {
                "mode=flow,preserve-images=yes,table-hunt=yes,collect-styles=yes"
            }
            (Self::Editable, OutputFormat::Xlsx | OutputFormat::Ods) => {
                "join-tables=yes,detect-numbers=yes"
            }
            (Self::Editable, OutputFormat::Pptx) => "mode=editable,preserve-images=yes",
            _ => "",
        }
    }

    /// Builds curated [`WriterOptions`] for converting to `target`.
    #[must_use]
    pub fn writer_options(self, target: OutputFormat) -> WriterOptions {
        let spec = self.writer_option_string(target);
        if spec.is_empty() {
            return WriterOptions::default();
        }
        Options::parse(spec).map_or_else(|_| WriterOptions::default(), WriterOptions::from)
    }
}

impl fmt::Display for ConversionPreset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for ConversionPreset {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_name(s)
    }
}

/// Destination for [`create_writer`], [`convert_document`], and [`convert_document_with_preset`].
///
/// Works identically for [`OutputFormat::Pdf`] (when the `pdf` feature is enabled) and all 34
/// non-PDF formats (written through `rupdf-output`).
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

    /// Directs output to a filesystem path (or printf-style per-page pattern such as
    /// `page-%03d.png` for single-page-per-file formats).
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

    #[cfg(feature = "pdf")]
    fn into_single_writer(self) -> io::Result<Box<dyn Write + Send>> {
        match self.0 {
            SinkKind::Stream(out) => Ok(out),
            SinkKind::Path(path) => Ok(Box::new(BufWriter::new(FsFile::create(path)?))),
        }
    }
}

/// Adapts [`PdfWriter`] to the [`DocumentWriter`] trait so PDF and non-PDF formats share one
/// streaming writer interface.
#[cfg(feature = "pdf")]
struct PdfDocumentWriter {
    writer: PdfWriter<Box<dyn Write + Send>>,
    metadata: PdfDocumentMetadata,
}

#[cfg(feature = "pdf")]
impl fmt::Debug for PdfDocumentWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfDocumentWriter")
            .field("page_count", &self.writer.page_count())
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "pdf")]
impl DocumentWriter for PdfDocumentWriter {
    fn begin_page(&mut self, bounds: Rect) -> Result<&mut dyn Device, OutputError> {
        self.writer
            .begin_page(bounds)
            .map_err(write_pdf_to_output_error)
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        self.writer.end_page().map_err(write_pdf_to_output_error)
    }

    fn add_page_with(
        &mut self,
        page: &DisplayList,
        extras: &PageExtras,
    ) -> Result<(), OutputError> {
        self.writer
            .add_page_with(page, &extras.links)
            .map_err(write_pdf_to_output_error)
    }

    fn set_info(&mut self, info: &DocumentInfo) {
        merge_document_info(&mut self.metadata, info);
        self.writer.set_metadata(self.metadata.clone());
    }

    fn finish(self: Box<Self>) -> Result<(), OutputError> {
        let mut sink = self.writer.finish().map_err(write_pdf_to_output_error)?;
        sink.flush()?;
        Ok(())
    }
}

/// Creates a streaming [`DocumentWriter`] for any [`OutputFormat`], including [`OutputFormat::Pdf`]
/// (when the `pdf` feature is enabled).
///
/// Automatically wires the `OpenType` SVG glyph renderer when `options.svg_glyphs` is `None` and
/// the reflow engine is enabled. When `format` is [`OutputFormat::Pdf`], recognized PDF writer
/// keys (`version`, `pdfa`, `pdfua`, `conformance-mode`, `subset-fonts`, `object-streams`,
/// `deterministic`, `write-xmp`/`xmp`, `pass-through-images`, `image-compression`, `quality`,
/// `title`, `author`, `subject`, `keywords`, `creator`, `producer`, `language`) are parsed from
/// `options.options`, and any unknown keys are reported to `options.diagnostics`.
///
/// # Errors
///
/// Returns [`Error::FeatureDisabled`] if `format` is [`OutputFormat::Pdf`] and the `pdf` feature
/// is disabled, or [`Error`] if an option value is invalid or writer initialization fails.
pub fn create_writer(
    format: OutputFormat,
    options: WriterOptions,
    sink: Sink,
) -> Result<Box<dyn DocumentWriter>, Error> {
    #[cfg(any(feature = "ebooks", feature = "office"))]
    let mut options = options;
    #[cfg(any(feature = "ebooks", feature = "office"))]
    if options.svg_glyphs.is_none() {
        options.svg_glyphs = Some(Arc::new(SvgGlyphRenderer::new(options.limits)));
    }
    if format == OutputFormat::Pdf {
        #[cfg(feature = "pdf")]
        {
            let pdf_options = pdf_write_options_from_writer_options(options)?;
            return create_pdf_writer(pdf_options, sink);
        }
        #[cfg(not(feature = "pdf"))]
        {
            return Err(Error::FeatureDisabled("pdf"));
        }
    }
    Ok(create_output_writer(
        format,
        options,
        sink.into_output_sink(),
    )?)
}

/// Creates a streaming PDF [`DocumentWriter`] directly from typed [`PdfWriteOptions`] (supporting
/// `PDF/A`, `PDF/UA`, custom output intents, and viewer preferences).
///
/// # Errors
///
/// Returns [`Error`] if the sink cannot be opened or `options` combines incompatible standards.
#[cfg(feature = "pdf")]
pub fn create_pdf_writer(
    options: PdfWriteOptions,
    sink: Sink,
) -> Result<Box<dyn DocumentWriter>, Error> {
    let metadata = options.metadata.clone();
    let out = sink.into_single_writer()?;
    let writer = PdfWriter::new(out, options)?;
    Ok(Box::new(PdfDocumentWriter { writer, metadata }))
}

/// Converts all or selected 0-based `pages` of `document` into any [`OutputFormat`] (including
/// PDF, `PDF/A`, and `PDF/UA` when the `pdf` feature is enabled).
///
/// When `format` is [`OutputFormat::Pdf`], delegates to `convert_document_pages` so outlines,
/// page labels, named destinations, and remapped internal links are preserved alongside page
/// content.
///
/// # Errors
///
/// Returns [`Error::PasswordRequired`] if `document` is locked, [`Error::PageOutOfRange`] if any
/// index in `pages` exceeds the page count, [`Error::FeatureDisabled`] if PDF output is requested
/// without the `pdf` feature, or another [`Error`] if reading or writing fails.
pub fn convert_document(
    document: &Document,
    format: OutputFormat,
    mut options: WriterOptions,
    sink: Sink,
    pages: Option<&[usize]>,
) -> Result<(), Error> {
    if document.needs_password() {
        return Err(Error::PasswordRequired);
    }
    let cancel = options.cancel.clone();
    let total = document.try_page_count(&cancel)?;
    if let Some(selected) = pages {
        for &index in selected {
            if index >= total {
                return Err(Error::PageOutOfRange {
                    index,
                    page_count: total,
                });
            }
        }
    }

    if format == OutputFormat::Pdf {
        #[cfg(feature = "pdf")]
        {
            let pdf_options = pdf_write_options_from_writer_options(options)?;
            return convert_document_to_pdf(document, pdf_options, sink, pages);
        }
        #[cfg(not(feature = "pdf"))]
        {
            return Err(Error::FeatureDisabled("pdf"));
        }
    }

    if options.svg_glyphs.is_none() {
        options.svg_glyphs = document.svg_glyphs().cloned();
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
    let is_plain_text = matches!(format, OutputFormat::Text | OutputFormat::FlatText);
    let skip_system_fonts = is_plain_text
        && !option_is_set_truthy(&options.options, "accurate-bboxes")
        && !option_is_set_truthy(&options.options, "accurate-ascenders")
        && !option_is_set_truthy(&options.options, "accurate-side-bearings")
        && !option_is_set_truthy(&options.options, "recover-text");
    let skip_images_and_clips = is_plain_text
        && !option_is_set_truthy(&options.options, "preserve-images")
        && !option_is_set_truthy(&options.options, "vectors")
        && !option_is_set_truthy(&options.options, "fuzzy-vectors")
        && !option_is_set_truthy(&options.options, "table-hunt")
        && !option_is_set_truthy(&options.options, "clip")
        && options.options.get("clip-rect").is_none()
        && !option_is_set_truthy(&options.options, "collect-styles")
        && !option_is_set_truthy(&options.options, "recover-text");

    let mut writer = create_writer(format, options, sink)?;
    writer.set_info(&document_info(document));

    let mut page_opts = DisplayOptions::default();
    page_opts.cancel = cancel.clone();
    page_opts.skip_system_fonts = skip_system_fonts;
    page_opts.skip_images_and_clips = skip_images_and_clips;
    let indices: Vec<usize> = match pages {
        Some(selected) => selected.to_vec(),
        None => (0..total).collect(),
    };
    for index in indices {
        cancel.check()?;
        let page = document.page(index)?;
        let list = page.display_list_with(&page_opts)?;
        let mut extras = PageExtras::default();
        extras.links = page.links().unwrap_or_default();
        writer.add_page_with(&list, &extras)?;
    }
    writer.finish()?;
    Ok(())
}

/// Converts `document` using a curated [`ConversionPreset`], defaulting to
/// [`ConversionPreset::default_format`] when `format` is `None`.
///
/// # Errors
///
/// Returns [`Error`] on locked documents, out-of-range page indices, disabled features, or I/O /
/// writer failures.
pub fn convert_document_with_preset(
    document: &Document,
    preset: ConversionPreset,
    format: Option<OutputFormat>,
    sink: Sink,
    pages: Option<&[usize]>,
) -> Result<(), Error> {
    let target = format.unwrap_or_else(|| preset.default_format());
    let mut options = preset.writer_options(target);
    options.limits = document.limits();
    convert_document(document, target, options, sink, pages)
}

/// Converts all or selected 0-based `pages` of `document` to PDF using typed [`PdfWriteOptions`].
///
/// # Errors
///
/// Returns [`Error::PasswordRequired`] if locked, [`Error::PageOutOfRange`] if any requested page
/// index is out of range, or [`Error::WritePdf`] if writing or conformance checking fails.
#[cfg(feature = "pdf")]
pub fn convert_document_to_pdf(
    document: &Document,
    options: PdfWriteOptions,
    sink: Sink,
    pages: Option<&[usize]>,
) -> Result<(), Error> {
    if document.needs_password() {
        return Err(Error::PasswordRequired);
    }
    let total = document.try_page_count(&options.cancel)?;
    if let Some(selected) = pages {
        for &index in selected {
            if index >= total {
                return Err(Error::PageOutOfRange {
                    index,
                    page_count: total,
                });
            }
        }
    }
    let out = sink.into_single_writer()?;
    let mut out = convert_document_pages(document, pages, out, options)?;
    out.flush()?;
    Ok(())
}

fn option_is_set_truthy(options: &Options, name: &str) -> bool {
    let Some(value) = options.get(name) else {
        return false;
    };
    !matches!(
        value.to_ascii_lowercase().as_str(),
        "false" | "no" | "off" | "disable" | "0"
    )
}

/// Collects the title, author, language and other facts of `document` for a [`DocumentWriter`].
#[must_use]
pub fn document_info(document: &Document) -> DocumentInfo {
    let mut info = DocumentInfo::default();
    info.title = document.metadata(MetadataKey::Title);
    info.author = document.metadata(MetadataKey::Author);
    info.subject = document.metadata(MetadataKey::Subject);
    info.keywords = document.metadata(MetadataKey::Keywords);
    info.language = document.metadata(MetadataKey::Language);
    info.modified = document.metadata(MetadataKey::ModificationDate);
    info
}

#[cfg(feature = "pdf")]
fn merge_document_info(target: &mut PdfDocumentMetadata, info: &DocumentInfo) {
    if let Some(title) = &info.title {
        target.title = Some(title.clone());
    }
    if let Some(author) = &info.author {
        target.author = Some(author.clone());
    }
    if let Some(subject) = &info.subject {
        target.subject = Some(subject.clone());
    }
    if let Some(keywords) = &info.keywords {
        target.keywords = Some(keywords.clone());
    }
    if let Some(language) = &info.language {
        target.language = Some(language.clone());
    }
    if let Some(modified) = &info.modified
        && let Some(date) = parse_date(modified)
    {
        target.modified = Some(date);
    }
}

#[cfg(feature = "pdf")]
fn pdf_write_options_from_writer_options(
    mut writer_options: WriterOptions,
) -> Result<PdfWriteOptions, Error> {
    let mut opts = PdfWriteOptions::default();
    opts.limits = writer_options.limits;
    opts.cancel = writer_options.cancel.clone();
    opts.diagnostics = writer_options.diagnostics.clone();

    let mut parsed = mem::take(&mut writer_options.options);

    if let Some(version) = parsed.take_string("version") {
        opts.version = parse_pdf_version("version", version)?;
    }
    let pdf_a = match parsed
        .take_string("pdfa")
        .or_else(|| parsed.take_string("pdf-a"))
    {
        Some(value) => parse_pdf_a("pdfa", value)?,
        None => None,
    };
    let pdf_ua = match parsed
        .take_string("pdfua")
        .or_else(|| parsed.take_string("pdf-ua"))
    {
        Some(value) => parse_pdf_ua("pdfua", value)?,
        None => None,
    };
    if pdf_a.is_some() || pdf_ua.is_some() {
        opts.conformance = Some(Conformance { pdf_a, pdf_ua });
    }
    if let Some(mode) = parsed.take_string("conformance-mode") {
        opts.conformance_mode = match mode.to_ascii_lowercase().as_str() {
            "strict" => ConformanceMode::Strict,
            "omit" | "lenient" | "omit-claim" => ConformanceMode::OmitClaimOnFailure,
            _ => {
                return Err(invalid_option("conformance-mode", mode, "strict or omit"));
            }
        };
    }
    if let Some(flag) = parsed.take_bool("subset-fonts")? {
        opts.subset_fonts = flag;
    }
    if let Some(flag) = parsed.take_bool("object-streams")? {
        opts.object_streams = flag;
    }
    if let Some(flag) = parsed.take_bool("deterministic")? {
        opts.deterministic = flag;
    }
    if let Some(flag) = parsed.take_bool("write-xmp")? {
        opts.write_xmp = flag;
    }
    if let Some(flag) = parsed.take_bool("xmp")? {
        opts.write_xmp = flag;
    }
    if let Some(flag) = parsed.take_bool("pass-through-images")? {
        opts.pass_through_images = flag;
    }
    let quality = take_quality(&mut parsed)?;
    if let Some(compression) = parsed.take_string("image-compression") {
        let q = quality.unwrap_or(85);
        opts.image_compression = match compression.to_ascii_lowercase().as_str() {
            "lossless" | "flate" => ImageCompression::Lossless,
            "jpeg" | "jpg" | "dct" => ImageCompression::Jpeg { quality: q },
            "auto" => ImageCompression::Auto { quality: q },
            _ => {
                return Err(invalid_option(
                    "image-compression",
                    compression,
                    "lossless, jpeg, or auto",
                ));
            }
        };
    } else if let Some(q) = quality {
        opts.image_compression = ImageCompression::Auto { quality: q };
    }

    opts.metadata.title = parsed.take_string("title");
    opts.metadata.author = parsed.take_string("author");
    opts.metadata.subject = parsed.take_string("subject");
    opts.metadata.keywords = parsed.take_string("keywords");
    opts.metadata.creator = parsed.take_string("creator");
    opts.metadata.producer = parsed.take_string("producer");
    opts.metadata.language = parsed.take_string("language");

    for warning in parsed.finish() {
        writer_options.diagnostics.warn(warning);
    }
    Ok(opts)
}

#[cfg(feature = "pdf")]
fn take_quality(options: &mut Options) -> Result<Option<u8>, Error> {
    let Some(number) = options.take_number("quality")? else {
        return Ok(None);
    };
    let rounded = number.round();
    if !(1.0..=100.0).contains(&rounded) {
        return Err(invalid_option(
            "quality",
            number.to_string(),
            "an integer from 1 to 100",
        ));
    }
    Ok(Some(rounded as u8))
}

#[cfg(feature = "pdf")]
fn parse_pdf_version(name: &str, value: String) -> Result<PdfVersion, Error> {
    match value.trim() {
        "1.4" => Ok(PdfVersion::new(1, 4)),
        "1.5" => Ok(PdfVersion::new(1, 5)),
        "1.6" => Ok(PdfVersion::new(1, 6)),
        "1.7" => Ok(PdfVersion::new(1, 7)),
        "2.0" => Ok(PdfVersion::new(2, 0)),
        _ => Err(invalid_option(name, value, "1.4, 1.5, 1.6, 1.7, or 2.0")),
    }
}

#[cfg(feature = "pdf")]
fn parse_pdf_a(name: &str, value: String) -> Result<Option<PdfALevel>, Error> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    PdfALevel::parse_label(trimmed)
        .map(Some)
        .ok_or_else(|| invalid_option(name, value, "1a, 1b, 2a, 2b, 2u, 3b, 4, 4e, 4f, or none"))
}

#[cfg(feature = "pdf")]
fn parse_pdf_ua(name: &str, value: String) -> Result<Option<PdfUaLevel>, Error> {
    match value.trim().to_ascii_lowercase().as_str() {
        "none" | "" => Ok(None),
        "1" | "pdf/ua-1" => Ok(Some(PdfUaLevel::Ua1)),
        "2" | "pdf/ua-2" => Ok(Some(PdfUaLevel::Ua2)),
        _ => Err(invalid_option(name, value, "1, 2, or none")),
    }
}

#[cfg(feature = "pdf")]
fn invalid_option(name: &str, value: String, expected: &'static str) -> Error {
    Error::Option(OptionError::InvalidValue {
        name: name.to_owned(),
        value,
        expected,
    })
}

#[cfg(feature = "pdf")]
fn write_pdf_to_output_error(err: WritePdfError) -> OutputError {
    match err {
        WritePdfError::Cancelled => OutputError::Cancelled,
        WritePdfError::Io(io_err) => OutputError::Io(io_err),
        WritePdfError::LimitExceeded(what) => OutputError::LimitExceeded(what),
        WritePdfError::Codec(codec_err) => OutputError::Codec(codec_err),
        WritePdfError::Unsupported(what) => OutputError::Unsupported(what),
        other => OutputError::Device(rupdf_display::DeviceError::Other(Box::new(other))),
    }
}

/// Parses either a PDF date string (`D:YYYY...`) or an RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
#[cfg(feature = "pdf")]
fn parse_date(text: &str) -> Option<PdfDate> {
    let trimmed = text.trim();
    if trimmed.contains('-')
        && let Some(date) = parse_rfc3339(trimmed)
    {
        return Some(date);
    }
    PdfDate::parse(trimmed)
}

#[cfg(feature = "pdf")]
fn parse_rfc3339(text: &str) -> Option<PdfDate> {
    let bytes = text.as_bytes();
    let parse_u16 = |range: std::ops::Range<usize>| -> Option<u16> {
        std::str::from_utf8(bytes.get(range)?).ok()?.parse().ok()
    };
    let parse_u8 = |range: std::ops::Range<usize>| -> Option<u8> {
        std::str::from_utf8(bytes.get(range)?).ok()?.parse().ok()
    };
    let year = parse_u16(0..4)?;
    if bytes.get(4) != Some(&b'-') {
        return None;
    }
    let month = parse_u8(5..7).filter(|m| (1..=12).contains(m))?;
    if bytes.get(7) != Some(&b'-') {
        return None;
    }
    let day = parse_u8(8..10).filter(|d| (1..=31).contains(d))?;
    if bytes.len() == 10 {
        return Some(PdfDate {
            year,
            month,
            day,
            hour: 0,
            minute: 0,
            second: 0,
            utc_offset: None,
        });
    }
    if !matches!(bytes.get(10), Some(b'T' | b't' | b' ')) {
        return None;
    }
    let hour = parse_u8(11..13).filter(|h| *h <= 23)?;
    if bytes.get(13) != Some(&b':') {
        return None;
    }
    let minute = parse_u8(14..16).filter(|m| *m <= 59)?;
    let (second, mut rest) = if bytes.get(16) == Some(&b':') {
        let second = parse_u8(17..19).filter(|s| *s <= 60)?.min(59);
        (second, bytes.get(19..).unwrap_or_default())
    } else {
        (0, bytes.get(16..).unwrap_or_default())
    };
    // Skip optional fractional seconds.
    if rest.starts_with(b".") {
        let frac = rest[1..].iter().take_while(|b| b.is_ascii_digit()).count();
        rest = rest.get(1 + frac..).unwrap_or_default();
    }
    let utc_offset = match rest.first() {
        Some(b'Z' | b'z') => Some(0),
        Some(sign @ (b'+' | b'-')) => {
            let tz_h = std::str::from_utf8(rest.get(1..3)?)
                .ok()?
                .parse::<i16>()
                .ok()?;
            let min_slice = if rest.get(3) == Some(&b':') {
                rest.get(4..6)?
            } else {
                rest.get(3..5)?
            };
            let tz_m = std::str::from_utf8(min_slice).ok()?.parse::<i16>().ok()?;
            let total = tz_h.checked_mul(60)?.checked_add(tz_m)?;
            Some(if *sign == b'-' { -total } else { total })
        }
        _ => None,
    };
    Some(PdfDate {
        year,
        month,
        day,
        hour,
        minute,
        second,
        utc_offset,
    })
}
