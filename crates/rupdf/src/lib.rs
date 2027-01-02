//! High-level pure-Rust multi-format document engine (`RuPDF`).
//!
//! `rupdf` unifies the workspace crates behind one `Send + Sync` facade with additive Cargo
//! feature flags (`pdf`, `ebooks`, `office`, `ocr`, `barcode`, `js`, `sevenz`, all enabled by
//! default):
//!
//! - [`Document`] and [`Page`] open, authenticate, inspect, render, extract text from, and search
//!   PDF, XPS, SVG, EPS, comic archives, raster images, EPUB, MOBI/KF8, `FictionBook` 2, HTML,
//!   XHTML, Markdown, plain text, DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX, legacy Office, RTF, EML,
//!   and gzip-wrapped files.
//! - Cross-crate hooks are wired automatically: `rupdf-render` draws pixel-based SVG filters for
//!   `rupdf-reflow`, `SvgGlyphRenderer` draws `OpenType` `SVG ` color glyphs for `rupdf-render`,
//!   and `InteractiveAppearances` synthesizes missing PDF annotation and widget appearances.
//! - [`create_writer`], [`convert_document`], and [`convert_document_with_preset`] handle both
//!   PDF (`PDF/A`, `PDF/UA`) and all 34 non-PDF formats in [`OutputFormat`] through one unified
//!   [`DocumentWriter`] API.
//! - `reflow_document` turns fixed-layout documents into reflowable HTML books.
//! - [`compare_documents`] diffs two documents in parallel by both text and rendered appearance.
//! - `validate_pdf` checks PDF structure alongside `PDF/A` and `PDF/UA` conformance profiles.
//! - Re-exported submodules ([`core`], [`codec`], [`color`], [`font`], [`display`], [`render`],
//!   [`stext`], [`output`], plus optional `barcode`, `ocr`, `pdf`, `reflow`, `js`) expose every
//!   lower-level crate without version drift.

#![forbid(unsafe_code)]

mod compare;
mod document;
#[cfg(feature = "pdf")]
mod edit_ext;
mod error;
#[cfg(any(feature = "ebooks", feature = "office"))]
mod hooks;
mod open;
mod page;
#[cfg(any(feature = "ebooks", feature = "office"))]
#[path = "reflow.rs"]
mod reflow_bridge;
#[cfg(feature = "pdf")]
mod validate;
mod write;

#[cfg(test)]
mod tests;

#[cfg(feature = "barcode")]
pub use rupdf_barcode as barcode;
pub use rupdf_codec as codec;
pub use rupdf_color as color;
pub use rupdf_core as core;
pub use rupdf_display as display;
pub use rupdf_font as font;
#[cfg(feature = "js")]
pub use rupdf_js as js;
#[cfg(feature = "ocr")]
pub use rupdf_ocr as ocr;
pub use rupdf_output as output;
#[cfg(feature = "pdf")]
pub use rupdf_pdf as pdf;
#[cfg(any(feature = "ebooks", feature = "office"))]
pub use rupdf_reflow as reflow;
pub use rupdf_render as render;
pub use rupdf_stext as stext;

pub use rupdf_color::{ColorParams, ColorSpace, RenderingIntent, Separations};
pub use rupdf_core::options::{OptionError, Options};
pub use rupdf_core::{
    BUILD_VERSION, CancelToken, Cancelled, ColorRgba8, Diagnostics, DocumentFormat, IntRect,
    Limits, Matrix, Path, PathSegment, Point, Quad, RELEASE_DATE, Rect, version_banner,
};
pub use rupdf_display::{
    BlendMode, Destination, DestinationView, Device, DisplayList, Event, FillRule, Layout, Link,
    LinkTarget, MetadataKey, OutlineItem, PageOptions, PageParts, PagedDocument, Paint,
    StrokeStyle, StructureRole, Usage,
};
pub use rupdf_font::{Font, FontLibrary, GlyphId, WritingMode};
pub use rupdf_output::{
    DocumentInfo, DocumentWriter, OutputFormat, PageExtras, PagePattern, SharedBuffer,
    WriterOptions,
};
#[cfg(feature = "pdf")]
pub use rupdf_pdf::PdfDocument;
#[cfg(feature = "pdf")]
pub use rupdf_pdf::content::{PageChange, Presentation, Transition as PdfTransition};
#[cfg(feature = "pdf")]
pub use rupdf_pdf::interactive::Annotation;
#[cfg(feature = "pdf")]
pub use rupdf_pdf::resource::JxlFilterPolicy;
#[cfg(feature = "pdf")]
pub use rupdf_pdf::syntax::{
    Access, CheckReport, Edit, File as PdfFile, History, ObjRef, Object as PdfObject, PdfVersion,
    Permissions, WriteOptions,
};
#[cfg(feature = "pdf")]
pub use rupdf_pdf::writer::{
    Conformance, ConformanceMode, ConformanceReport, ConformanceViolation, PdfALevel, PdfUaLevel,
    PdfWriteOptions, PdfWriter,
};
#[cfg(any(feature = "ebooks", feature = "office"))]
pub use rupdf_reflow::books::text::LineMode;
#[cfg(any(feature = "ebooks", feature = "office"))]
pub use rupdf_reflow::html::{Book, Bookmark, Story};
#[cfg(any(feature = "ebooks", feature = "office"))]
pub use rupdf_reflow::{NotesPlacement, OfficeOptions, TrackedChanges};
pub use rupdf_render::{
    AlphaChannel, AntiAliasing, Background, Bitmap, Depth, Dithering, ImageFilter, OverprintMode,
    PixelFormat, Pixmap, Progress, ProgressListener, RasterDevice, RenderOptions, Renderer,
    Samples, Splitting, SvgGlyphs, Transition as RenderTransition,
};
pub use rupdf_stext::{
    SearchDirection, SearchHit, SearchIndex, SearchOptions, Searcher, Selection, SelectionMode,
    StextOptions, Table, TextDevice, TextPage, join_tables,
};

pub use compare::{
    CompareMode, CompareOptions, ComparisonReport, DiffRegion, PageComparison, PagePresence,
    TextChange, TextChangeKind, TextDiff, VisualDiff, compare_documents,
};
pub use document::Document;
#[cfg(all(feature = "pdf", any(feature = "ebooks", feature = "office")))]
pub use edit_ext::insert_htmlbox;
#[cfg(feature = "pdf")]
pub use edit_ext::{InsertTextOptions, add_detected_web_links, insert_image, insert_text};
pub use error::Error;
#[cfg(any(feature = "ebooks", feature = "office"))]
pub use hooks::SvgGlyphRenderer;
pub use open::OpenOptions;
pub use page::{DisplayOptions, Page, RenderConfig, TextOptions};
#[cfg(any(feature = "ebooks", feature = "office"))]
pub use reflow_bridge::{ReflowMode, ReflowOptions, reflow_document, reflow_document_with};
#[cfg(feature = "pdf")]
pub use validate::{ValidationReport, validate_pdf, validate_pdf_detailed};
pub use write::{
    ConversionPreset, Sink, convert_document, convert_document_with_preset, create_writer,
    document_info,
};
#[cfg(feature = "pdf")]
pub use write::{convert_document_to_pdf, create_pdf_writer};

const _: () = {
    const fn assert_send_sync_static<T: Send + Sync + 'static>() {}
    const fn assert_send_static<T: Send + 'static>() {}

    assert_send_sync_static::<Document>();
    assert_send_sync_static::<Page>();
    assert_send_sync_static::<OpenOptions>();
    assert_send_sync_static::<RenderConfig>();
    assert_send_sync_static::<ComparisonReport>();
    assert_send_sync_static::<ConversionPreset>();
    assert_send_sync_static::<Error>();
    #[cfg(any(feature = "ebooks", feature = "office"))]
    assert_send_sync_static::<SvgGlyphRenderer>();
    #[cfg(any(feature = "ebooks", feature = "office"))]
    assert_send_sync_static::<ReflowMode>();
    #[cfg(any(feature = "ebooks", feature = "office"))]
    assert_send_sync_static::<ReflowOptions>();
    assert_send_sync_static::<CompareMode>();
    assert_send_sync_static::<CompareOptions>();
    assert_send_sync_static::<PageComparison>();
    assert_send_sync_static::<PagePresence>();
    assert_send_sync_static::<TextDiff>();
    assert_send_sync_static::<TextChange>();
    assert_send_sync_static::<TextChangeKind>();
    assert_send_sync_static::<VisualDiff>();
    assert_send_sync_static::<DiffRegion>();
    #[cfg(feature = "pdf")]
    assert_send_sync_static::<ValidationReport>();
    assert_send_static::<Sink>();
};
