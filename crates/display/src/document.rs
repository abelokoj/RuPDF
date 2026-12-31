//! What every paged document offers, whatever its format.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use rupdf_core::{CancelToken, Cancelled, DocumentFormat, Matrix, Quad};

use crate::DisplayList;

/// An open document with numbered pages.
///
/// Page numbers start at 0. Documents never change; operations that change one, such as a new
/// layout, return another document.
pub trait PagedDocument: Send + Sync {
    /// Returns the file format.
    fn format(&self) -> DocumentFormat;

    /// Returns the number of pages. Reflowable documents lay out their content first.
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] when the pages cannot be counted.
    fn page_count(&self, cancel: &CancelToken) -> Result<usize, PageError>;

    /// Returns the size of a page in points.
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] when there is no such page.
    fn page_size(&self, page: usize) -> Result<(f32, f32), PageError>;

    /// Returns the drawing events of a page, whose bounds start at (0, 0).
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] when nothing of the page can be drawn. Lesser damage gives a warning.
    fn display_list(
        &self,
        page: usize,
        options: &PageOptions,
    ) -> Result<Arc<DisplayList>, PageError>;

    /// Returns the links of a page in reading order.
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] when there is no such page.
    fn links(&self, page: usize) -> Result<Vec<Link>, PageError>;

    /// Returns the table of contents.
    fn outline(&self) -> Vec<OutlineItem> {
        Vec::new()
    }

    /// Returns the label shown for a page, such as `iv`, if it differs from its number.
    fn page_label(&self, _page: usize) -> Option<String> {
        None
    }

    /// Finds a named place in the document.
    fn named_destination(&self, _name: &str) -> Option<Destination> {
        None
    }

    /// Returns a piece of metadata.
    fn metadata(&self, _key: MetadataKey) -> Option<String> {
        None
    }

    /// Returns a copy laid out for another page size, or `None` for fixed pages.
    fn with_layout(&self, _layout: &Layout) -> Option<Arc<dyn PagedDocument>> {
        None
    }

    /// Returns the warnings collected since the last call.
    fn take_warnings(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Default upper bound on total (including flat top-level) Form `XObject` invocations while
/// interpreting a single page.
///
/// Generous enough for scatter plots, maps, and CAD drawings with hundreds of thousands of
/// repeated symbols, while still bounding pathological content streams alongside
/// [`DEFAULT_MAX_NESTED_FORM_EXPANSIONS`], [`DEFAULT_MAX_EVENTS`], and [`DEFAULT_MAX_CHARS`].
pub const DEFAULT_MAX_FORM_EXPANSIONS: usize = 1_000_000;

/// Default upper bound on nested Form `XObject` expansions (a Form `XObject` invoked inside
/// another active Form `XObject`) while interpreting a single page.
///
/// Matches [`DEFAULT_MAX_FORM_EXPANSIONS`] so scientific scatter plots and maps embedded inside
/// `LaTeX` or Typst outer Form `XObject` wrappers render cleanly, while amplified multi-level
/// recursive bombs remain bounded separately.
pub const DEFAULT_MAX_NESTED_FORM_EXPANSIONS: usize = 1_000_000;

/// Default upper bound on display events produced while interpreting a single page.
///
/// Generous enough for million-point plots while bounding memory growth in [`DisplayList`] and
/// streaming devices on pathological content streams.
pub const DEFAULT_MAX_EVENTS: usize = 10_000_000;

/// Default upper bound on characters emitted while interpreting a single page.
///
/// Matches the default per-page character ceiling enforced during text extraction.
pub const DEFAULT_MAX_CHARS: usize = 5_000_000;

/// Settings for [`PagedDocument::display_list`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PageOptions {
    /// What the page is drawn for, which decides about layers and annotations.
    pub usage: Usage,
    /// Which parts of the page to draw.
    pub parts: PageParts,
    /// Stops the work early.
    pub cancel: CancelToken,
    /// Maximum total number of Form `XObject` invocations allowed while interpreting one page
    /// (including flat top-level repeated symbols).
    ///
    /// `None` disables the cap. Defaults to `Some(`[`DEFAULT_MAX_FORM_EXPANSIONS`]`)`.
    pub max_form_expansions: Option<usize>,
    /// Maximum number of nested Form `XObject` expansions (invoked inside another Form `XObject`)
    /// allowed while interpreting one page.
    ///
    /// `None` disables the cap. Defaults to `Some(`[`DEFAULT_MAX_NESTED_FORM_EXPANSIONS`]`)`.
    pub max_nested_form_expansions: Option<usize>,
    /// Maximum number of drawing events allowed while interpreting one page.
    ///
    /// `None` disables the cap. Defaults to `Some(`[`DEFAULT_MAX_EVENTS`]`)`.
    pub max_events: Option<usize>,
    /// Maximum number of characters allowed while interpreting one page.
    ///
    /// `None` disables the cap. Defaults to `Some(`[`DEFAULT_MAX_CHARS`]`)`.
    pub max_chars: Option<usize>,
    /// Skips host system-font discovery when PDF metrics and Unicode maps suffice.
    ///
    /// Useful for text extraction, which rarely needs fallback glyph outlines. Defaults to `false`.
    pub skip_system_fonts: bool,
    /// Skips image `XObject`s, inline images, shadings, vector fills/strokes, and clipping paths
    /// when interpreting a page solely for text extraction.
    ///
    /// Form `XObject`s, graphics-state transforms, and text operators remain active so extracted
    /// character positions stay exact while avoiding unnecessary non-text work. Defaults to `false`.
    pub skip_images_and_clips: bool,
}

impl Default for PageOptions {
    fn default() -> Self {
        Self {
            usage: Usage::default(),
            parts: PageParts::default(),
            cancel: CancelToken::new(),
            max_form_expansions: Some(DEFAULT_MAX_FORM_EXPANSIONS),
            max_nested_form_expansions: Some(DEFAULT_MAX_NESTED_FORM_EXPANSIONS),
            max_events: Some(DEFAULT_MAX_EVENTS),
            max_chars: Some(DEFAULT_MAX_CHARS),
            skip_system_fonts: false,
            skip_images_and_clips: false,
        }
    }
}

/// What a page is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Usage {
    /// Reading on a screen.
    #[default]
    View,
    /// Printing on paper.
    Print,
    /// Converting to another format.
    Export,
}

/// Which parts of a page are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PageParts {
    /// Contents, annotations, and form fields.
    #[default]
    All,
    /// Only the page contents.
    Contents,
    /// Only annotations and form fields.
    Annotations,
}

/// Page size and text size for reflowable documents.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Page width in points.
    pub width: f32,
    /// Page height in points; 0 gives one endless page per chapter.
    pub height: f32,
    /// Default text size in points.
    pub font_size: f32,
    /// CSS rules applied after those of the document.
    pub user_css: String,
    /// Whether the style sheets of the document are used.
    pub document_css: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            width: 420.0,
            height: 595.0,
            font_size: 12.0,
            user_css: String::new(),
            document_css: true,
        }
    }
}

/// An area of a page that leads somewhere.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// Areas that react to a click, in page space.
    pub areas: Vec<Quad>,
    /// Where the link leads.
    pub target: LinkTarget,
    /// Describes the link to readers who cannot see it.
    pub description: Option<String>,
}

/// Where a link or outline item leads.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum LinkTarget {
    /// A place in this document.
    Internal(Destination),
    /// A web address or other URI.
    Uri(String),
    /// A place in another file.
    File {
        /// Path as written in the document. Never open it without asking the reader.
        path: String,
        /// Place in the other file, if given.
        destination: Option<Box<Self>>,
    },
    /// A file attached to this document.
    Attachment {
        /// Name of the attached file.
        name: String,
        /// Place in the attached file, if given.
        destination: Option<Box<Self>>,
    },
    /// A named place that the target file must look up.
    Named(String),
    /// A viewer command such as `NextPage`.
    Command(String),
    /// A program to start. Never do so without asking the reader.
    Launch(String),
    /// A script to run; its source text.
    Script(String),
}

/// A place in a document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Destination {
    /// Page number, starting at 0.
    pub page: usize,
    /// How the page is shown.
    pub view: DestinationView,
}

/// How a [`Destination`] shows its page. Lengths are in page space.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum DestinationView {
    /// Shows a point at the top left. Missing values stay as they are.
    Position {
        /// Horizontal position.
        x: Option<f32>,
        /// Vertical position.
        y: Option<f32>,
        /// Magnification, where 1 is full size.
        zoom: Option<f32>,
    },
    /// Fits the whole page.
    Fit,
    /// Fits the page width, with this vertical position at the top.
    FitWidth(Option<f32>),
    /// Fits the page height, with this horizontal position at the left.
    FitHeight(Option<f32>),
    /// Fits a rectangle.
    FitArea(rupdf_core::Rect),
}

/// One entry of a table of contents.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineItem {
    /// Text shown to the reader.
    pub title: String,
    /// Where the entry leads.
    pub target: Option<LinkTarget>,
    /// Whether the children are shown at first.
    pub open: bool,
    /// Whether the title is bold.
    pub bold: bool,
    /// Whether the title is italic.
    pub italic: bool,
    /// Text color as red, green, and blue from 0 to 1.
    pub color: Option<[f32; 3]>,
    /// Entries below this one.
    pub children: Vec<Self>,
}

/// Metadata found in most formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MetadataKey {
    /// Format name and version, such as `PDF 1.7`.
    Format,
    /// How the document is encrypted.
    Encryption,
    /// Title.
    Title,
    /// Author.
    Author,
    /// Subject or description.
    Subject,
    /// Keywords.
    Keywords,
    /// Program that made the original document.
    Creator,
    /// Program that made this file.
    Producer,
    /// Creation date in RFC 3339 form.
    CreationDate,
    /// Date of the last change in RFC 3339 form.
    ModificationDate,
    /// Main language as a BCP 47 tag.
    Language,
}

/// Why a page could not be produced.
#[derive(Debug)]
#[non_exhaustive]
pub enum PageError {
    /// There is no page with this number.
    NoSuchPage(usize),
    /// The caller cancelled the work.
    Cancelled,
    /// A size limit was reached.
    LimitExceeded(&'static str),
    /// More of the file is needed; these are the first missing bytes.
    MissingData(std::ops::Range<u64>),
    /// The document is too damaged, or something in it is unsupported.
    Document(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchPage(page) => write!(f, "there is no page with index {page}"),
            Self::Cancelled => f.write_str("page loading was cancelled"),
            Self::LimitExceeded(what) => write!(f, "limit exceeded: {what}"),
            Self::MissingData(range) => {
                write!(f, "bytes {} to {} are missing", range.start, range.end)
            }
            Self::Document(error) => write!(f, "cannot read document: {error}"),
        }
    }
}

impl Error for PageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Document(error) => Some(&**error),
            _ => None,
        }
    }
}

impl From<Cancelled> for PageError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl Destination {
    /// Returns the top of a page at the current magnification.
    #[must_use]
    pub const fn page_top(page: usize) -> Self {
        Self {
            page,
            view: DestinationView::Position {
                x: None,
                y: Some(0.0),
                zoom: None,
            },
        }
    }
}

impl Link {
    /// Returns this link with its areas moved by `matrix`.
    #[must_use]
    pub fn transformed(mut self, matrix: Matrix) -> Self {
        for area in &mut self.areas {
            *area = matrix.transform_quad(*area);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_options_defaults_enable_interpretation_budgets() {
        let opts = PageOptions::default();
        assert_eq!(opts.usage, Usage::View);
        assert_eq!(opts.parts, PageParts::All);
        assert_eq!(opts.max_form_expansions, Some(DEFAULT_MAX_FORM_EXPANSIONS));
        assert_eq!(
            opts.max_nested_form_expansions,
            Some(DEFAULT_MAX_NESTED_FORM_EXPANSIONS)
        );
        assert_eq!(DEFAULT_MAX_FORM_EXPANSIONS, 1_000_000);
        assert_eq!(DEFAULT_MAX_NESTED_FORM_EXPANSIONS, 1_000_000);
        assert_eq!(DEFAULT_MAX_EVENTS, 10_000_000);
        assert_eq!(DEFAULT_MAX_CHARS, 5_000_000);
        assert_eq!(opts.max_events, Some(DEFAULT_MAX_EVENTS));
        assert_eq!(opts.max_chars, Some(DEFAULT_MAX_CHARS));
        assert!(!opts.skip_system_fonts);
        assert!(!opts.skip_images_and_clips);
    }
}
