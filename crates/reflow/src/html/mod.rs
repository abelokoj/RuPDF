//! HTML and CSS: parsing, layout, and stories.
//!
//! - [`open`] opens an HTML or XHTML file.
//! - [`Book`] lays out one or more chapters. Readers of other formats turn their content into
//!   [`Chapter`]s and pass them to [`Book::builder`].
//! - [`Story`] lays out HTML piece by piece into rectangles that the caller chooses.
//!
//! Nothing is ever loaded from the network: style sheets, fonts, and images come from the archive
//! given to [`BookBuilder::resources`], or from `data:` addresses.
//!
//! # Building a book
//!
//! ```
//! use rupdf_core::DocumentFormat;
//! use rupdf_reflow::OpenOptions;
//! use rupdf_reflow::html::{Book, Chapter, HtmlSource, TocEntry};
//!
//! let book = Book::builder(DocumentFormat::Epub)
//!     .chapter(Chapter::new(HtmlSource::xhtml("<html><body><p>One</p></body></html>", "one.xhtml")))
//!     .chapter(Chapter::new(HtmlSource::xhtml("<html><body><p>Two</p></body></html>", "two.xhtml")))
//!     .toc(vec![TocEntry::new("Two", "two.xhtml")])
//!     .build(&OpenOptions::default());
//! assert_eq!(book.chapter_count(), 2);
//! ```

mod book;
mod boxes;
mod chapter;
mod counters;
pub(crate) mod css;
pub(crate) mod dom;
mod layout;
mod marks;
mod math;
mod pages;
mod paint;
mod parse;
mod resource;
mod story;
#[cfg(test)]
mod testing;

use std::fmt;
use std::sync::Arc;

use rupdf_core::DocumentFormat;
use rupdf_core::archive::Archive;
use rupdf_core::text::{Encoding, decode, detect_encoding};
use rupdf_display::{MetadataKey, PagedDocument};

use crate::{OpenOptions, ReflowError};

pub use book::{Book, Bookmark, LayoutCache, LayoutCacheKey, ParseBookmarkError};
pub use dom::{Dom, DomError, NodeId};
pub use story::{ElementPosition, Fit, Placement, Story, StoryError};

/// How the text of an [`HtmlSource`] is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Syntax {
    /// HTML, with the error recovery that browsers use.
    #[default]
    Html,
    /// XHTML. Files that are not well-formed XML are parsed as [`Syntax::Html`].
    Xhtml,
}

/// Where the page size of a chapter comes from.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum PageSizing {
    /// From the [`Layout`](rupdf_display::Layout) that the reader chose.
    #[default]
    Layout,
    /// From the `size` property of the document's `@page` rules, or else from the layout.
    ///
    /// Use it for office files, whose pages have a size of their own.
    Document,
    /// The chapter is one page of this size in points, like a slide or a page of a fixed-layout
    /// book. The page has no margins except those of an `@page` rule.
    Fixed {
        /// Page width in points. One CSS pixel is 0.75 points.
        width: f32,
        /// Page height in points.
        height: f32,
    },
}

/// The text of one HTML file with what is needed to lay it out.
///
/// # Examples
///
/// ```
/// use rupdf_reflow::html::HtmlSource;
///
/// let mut source = HtmlSource::new("<p>Hello</p>", "text/ch1.html");
/// source.css.push("p { color: navy }".to_owned());
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct HtmlSource {
    /// The markup.
    pub html: String,
    /// How the markup is parsed.
    pub syntax: Syntax,
    /// Path of the file in the archive, such as `OEBPS/text/ch1.xhtml`.
    ///
    /// Relative references in the markup and in `css` start from its folder, and links from other
    /// chapters find this one by it.
    pub base: String,
    /// Style sheets of the document that the markup does not mention, applied before its own.
    pub css: Vec<String>,
    /// Where the page size comes from.
    pub page: PageSizing,
}

impl HtmlSource {
    /// Creates a source from HTML; `base` is its path in the archive and may be empty.
    #[must_use]
    pub fn new(html: impl Into<String>, base: impl Into<String>) -> Self {
        Self {
            html: html.into(),
            base: base.into(),
            ..Self::default()
        }
    }

    /// Creates a source from XHTML; `base` is its path in the archive and may be empty.
    #[must_use]
    pub fn xhtml(html: impl Into<String>, base: impl Into<String>) -> Self {
        Self {
            syntax: Syntax::Xhtml,
            ..Self::new(html, base)
        }
    }
}

/// Produces the text of a chapter when it is first needed.
type LoadChapter = Box<dyn Fn() -> Result<HtmlSource, ReflowError> + Send + Sync>;

enum ChapterText {
    Ready(HtmlSource),
    Deferred { base: String, load: LoadChapter },
}

/// One chapter of a [`Book`]. Every chapter starts on a new page.
pub struct Chapter {
    text: ChapterText,
    page_number_start: Option<usize>,
}

impl Chapter {
    /// Creates a chapter from text that is already in memory.
    #[must_use]
    pub const fn new(source: HtmlSource) -> Self {
        Self {
            text: ChapterText::Ready(source),
            page_number_start: None,
        }
    }

    /// Creates a chapter that `load` reads when it is first shown.
    ///
    /// `base` is the path that links use for this chapter; it replaces the one in the loaded
    /// source. `load` may be called from any thread, and more than once if it fails. An error
    /// leaves the chapter empty and adds a warning.
    #[must_use]
    pub fn deferred(
        base: impl Into<String>,
        load: impl Fn() -> Result<HtmlSource, ReflowError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            text: ChapterText::Deferred {
                base: base.into(),
                load: Box::new(load),
            },
            page_number_start: None,
        }
    }

    /// Resets the logical `@page` `counter(page)` to `start` at the first page of this chapter.
    #[must_use]
    pub(crate) const fn with_page_number_start(mut self, start: usize) -> Self {
        self.page_number_start = Some(start);
        self
    }

    /// Returns the explicit logical starting page number for this chapter, if any.
    #[must_use]
    pub(crate) const fn page_number_start(&self) -> Option<usize> {
        self.page_number_start
    }

    /// Returns the path of the chapter in the archive.
    #[must_use]
    pub fn base(&self) -> &str {
        match &self.text {
            ChapterText::Ready(source) => &source.base,
            ChapterText::Deferred { base, .. } => base,
        }
    }

    pub(super) const fn ready_source(&self) -> Option<&HtmlSource> {
        match &self.text {
            ChapterText::Ready(source) => Some(source),
            ChapterText::Deferred { .. } => None,
        }
    }

    fn load(&self) -> Result<HtmlSource, ReflowError> {
        match &self.text {
            ChapterText::Ready(source) => Ok(source.clone()),
            ChapterText::Deferred { base, load } => {
                let mut source = load()?;
                source.base.clone_from(base);
                Ok(source)
            }
        }
    }
}

impl From<HtmlSource> for Chapter {
    fn from(source: HtmlSource) -> Self {
        Self::new(source)
    }
}

impl fmt::Debug for Chapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chapter")
            .field("base", &self.base())
            .finish_non_exhaustive()
    }
}

/// An entry of a table of contents that comes from the file, not from headings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct TocEntry {
    /// Text shown to the reader.
    pub title: String,
    /// Where it leads: a path from the top of the archive, with a fragment if needed, such as
    /// `OEBPS/text/ch1.xhtml#part2`. `None` for an entry that only groups others.
    pub href: Option<String>,
    /// Whether the children are hidden at first.
    pub collapsed: bool,
    /// Entries below this one.
    pub children: Vec<Self>,
}

impl TocEntry {
    /// Creates an entry without children.
    #[must_use]
    pub fn new(title: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            href: Some(href.into()),
            ..Self::default()
        }
    }
}

/// Collects the parts of a [`Book`].
#[derive(Debug)]
pub struct BookBuilder {
    format: DocumentFormat,
    chapters: Vec<Chapter>,
    resources: Option<Arc<dyn Archive>>,
    toc: Vec<TocEntry>,
    page_list: Vec<(String, String)>,
    metadata: Vec<(MetadataKey, String)>,
    source_fingerprint: Option<[u8; 32]>,
}

impl BookBuilder {
    const fn new(format: DocumentFormat) -> Self {
        Self {
            format,
            chapters: Vec::new(),
            resources: None,
            toc: Vec::new(),
            page_list: Vec::new(),
            metadata: Vec::new(),
            source_fingerprint: None,
        }
    }

    /// Adds a chapter after those already there.
    #[must_use]
    pub fn chapter(mut self, chapter: impl Into<Chapter>) -> Self {
        self.chapters.push(chapter.into());
        self
    }

    /// Adds several chapters in reading order.
    #[must_use]
    pub fn chapters(mut self, chapters: impl IntoIterator<Item = Chapter>) -> Self {
        self.chapters.extend(chapters);
        self
    }

    /// Sets the archive that holds images, fonts, and style sheets.
    ///
    /// Without it, the resources of the [`OpenOptions`] are used.
    #[must_use]
    pub fn resources(mut self, archive: Arc<dyn Archive>) -> Self {
        self.resources = Some(archive);
        self
    }

    /// Sets the table of contents. Without one, it is made from the headings.
    #[must_use]
    pub fn toc(mut self, entries: Vec<TocEntry>) -> Self {
        self.toc = entries;
        self
    }

    /// Sets the page numbers of a printed edition, as labels with the places where they start.
    ///
    /// Places are written like [`TocEntry::href`]. Each page then gets the label of the last
    /// printed page that starts on it or before it.
    #[must_use]
    pub fn page_list(mut self, labels: Vec<(String, String)>) -> Self {
        self.page_list = labels;
        self
    }

    /// Adds a piece of metadata. The first value for a key counts, before anything in the markup.
    #[must_use]
    pub fn metadata(mut self, key: MetadataKey, value: impl Into<String>) -> Self {
        self.metadata.push((key, value.into()));
        self
    }

    /// Sets a 32-byte digest of the source file or archive so deferred chapters can reuse cached
    /// page counts from [`LayoutCache`] without loading their text up front.
    #[must_use]
    pub const fn source_fingerprint(mut self, fingerprint: [u8; 32]) -> Self {
        self.source_fingerprint = Some(fingerprint);
        self
    }

    /// Finishes the book. Nothing is parsed or laid out yet.
    #[must_use]
    pub fn build(self, options: &OpenOptions) -> Book {
        Book::from_builder(self, options)
    }
}

impl Book {
    /// Starts a book of the given format, which [`PagedDocument::format`] will return.
    #[must_use]
    pub const fn builder(format: DocumentFormat) -> BookBuilder {
        BookBuilder::new(format)
    }
}

/// Opens an HTML or XHTML file.
///
/// Style sheets, fonts, and images come from [`OpenOptions::resources`], with paths that start
/// where the file is.
///
/// # Errors
///
/// None at present: damaged markup is repaired, with a warning where something is lost.
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let text = decode_html(&data);
    let head: String = text.chars().take(1024).collect();
    let is_xhtml = text.trim_start().starts_with("<?xml")
        || head.contains("http://www.w3.org/1999/xhtml\"") && !head.contains("<!doctype html>");
    let (format, syntax) = if is_xhtml {
        (DocumentFormat::Xhtml, Syntax::Xhtml)
    } else {
        (DocumentFormat::Html, Syntax::Html)
    };
    if let Some(chapters) = split_placed_html_pages(&text, syntax) {
        let book = Book::builder(format).chapters(chapters).build(options);
        return Ok(Arc::new(book));
    }
    let mut source = if is_xhtml {
        HtmlSource::xhtml(text, "")
    } else {
        HtmlSource::new(text, "")
    };
    source.page = PageSizing::Document;
    let book = Book::builder(format).chapter(source).build(options);
    Ok(Arc::new(book))
}

/// Detects fixed-size placed-page HTML (such as PDF-to-HTML output containing per-page
/// `<div id="page1" style="position:relative;width:...pt;height:...pt">` or `<section class="rupdf-page">`)
/// and turns each page container into a dedicated [`PageSizing::Fixed`] [`Chapter`].
///
/// Without per-page fixed sizing, a `612pt x 792pt` placed page opened against the default
/// reflowable layout (`420pt x 595pt` with `2.5em` margins) clips ~23–32% of right-margin words.
fn split_placed_html_pages(text: &str, syntax: Syntax) -> Option<Vec<Chapter>> {
    if !text.contains("position:absolute") && !text.contains("position: absolute") {
        return None;
    }
    if text.contains("href=\"#") || text.contains("href='#") {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let body_open = find_tag_start(&lower, "body")?;
    let body_start = find_tag_end(text, body_open)?;
    let body_close = lower[body_start..]
        .rfind("</body")
        .map_or(text.len(), |rel| body_start + rel);
    let head_slice = find_tag_start(&lower, "head")
        .and_then(|start| {
            let end = lower[start..].find("</head>")?;
            Some(&text[start..start + end + "</head>".len()])
        })
        .unwrap_or("");
    let body = &text[body_start..body_close];
    let body_lower = &lower[body_start..body_close];

    let mut pages: Vec<(&str, f32, f32)> = Vec::new();
    let mut pos = 0;
    while pos < body.len() {
        pos = skip_ws_and_html_comments(body, pos);
        if pos >= body.len() {
            break;
        }
        let tag = if body_lower[pos..].starts_with("<div")
            && body
                .as_bytes()
                .get(pos + 4)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            "div"
        } else if body_lower[pos..].starts_with("<section")
            && body
                .as_bytes()
                .get(pos + 8)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            "section"
        } else {
            return None;
        };
        let open_end = find_tag_end(body, pos)?;
        let open_tag = &body[pos..open_end];
        let (width, height) = parse_placed_page_dimensions(open_tag)?;
        let elem_end = find_matching_close(body, body_lower, open_end, tag)?;
        pages.push((&body[pos..elem_end], width, height));
        pos = elem_end;
    }
    if pages.is_empty() {
        return None;
    }

    let mut chapters = Vec::with_capacity(pages.len());
    for (idx, (page_html, width, height)) in pages.into_iter().enumerate() {
        let mut doc = String::with_capacity(head_slice.len() + page_html.len() + 64);
        if syntax == Syntax::Xhtml {
            doc.push_str("<html xmlns=\"http://www.w3.org/1999/xhtml\">");
        } else {
            doc.push_str("<!DOCTYPE html><html>");
        }
        doc.push_str(head_slice);
        doc.push_str("<body>");
        doc.push_str(page_html);
        doc.push_str("</body></html>");
        let base = format!("placed-page-{}.html", idx + 1);
        let mut source = if syntax == Syntax::Xhtml {
            HtmlSource::xhtml(doc, base)
        } else {
            HtmlSource::new(doc, base)
        };
        source.page = PageSizing::Fixed { width, height };
        source
            .css
            .push("html, body { margin: 0; padding: 0; }".to_owned());
        chapters.push(Chapter::new(source));
    }
    Some(chapters)
}

fn find_tag_start(lower: &str, name: &str) -> Option<usize> {
    let needle = format!("<{name}");
    let mut from = 0;
    while let Some(rel) = lower[from..].find(&needle) {
        let pos = from + rel;
        let after = pos + needle.len();
        if lower
            .as_bytes()
            .get(after)
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
        {
            return Some(pos);
        }
        from = after;
    }
    None
}

fn find_tag_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i);
        }
    }
    None
}

fn skip_ws_and_html_comments(text: &str, mut pos: usize) -> usize {
    loop {
        while let Some(&b) = text.as_bytes().get(pos) {
            if b.is_ascii_whitespace() {
                pos += 1;
            } else {
                break;
            }
        }
        if text[pos..].starts_with("<!--") {
            if let Some(end) = text[pos + 4..].find("-->") {
                pos += 4 + end + 3;
                continue;
            }
            return text.len();
        }
        return pos;
    }
}

fn find_matching_close(text: &str, lower: &str, mut pos: usize, tag: &str) -> Option<usize> {
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}");
    let mut depth = 1_usize;
    while pos < lower.len() {
        let rel = lower[pos..].find('<')?;
        pos += rel;
        if lower[pos..].starts_with("<!--") {
            let end = lower[pos + 4..].find("-->")?;
            pos += 4 + end + 3;
            continue;
        }
        if lower[pos..].starts_with(&close_pat)
            && lower
                .as_bytes()
                .get(pos + close_pat.len())
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            let end = find_tag_end(text, pos)?;
            depth -= 1;
            if depth == 0 {
                return Some(end);
            }
            pos = end;
        } else if lower[pos..].starts_with(&open_pat)
            && lower
                .as_bytes()
                .get(pos + open_pat.len())
                .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
        {
            let end = find_tag_end(text, pos)?;
            if !text[pos..end].trim_end().ends_with("/>") {
                depth += 1;
            }
            pos = end;
        } else {
            pos += 1;
        }
    }
    None
}

fn parse_placed_page_dimensions(open_tag: &str) -> Option<(f32, f32)> {
    let style = extract_html_attr(open_tag, "style")?;
    let class_attr = extract_html_attr(open_tag, "class").unwrap_or("");
    let mut is_positioned = class_attr
        .split_ascii_whitespace()
        .any(|c| c == "rupdf-page");
    let mut width = None;
    let mut height = None;
    for decl in style.split(';') {
        let Some((key, val)) = decl.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let val = val.trim();
        match key.as_str() {
            "position" => {
                if val.eq_ignore_ascii_case("relative") || val.eq_ignore_ascii_case("absolute") {
                    is_positioned = true;
                }
            }
            "width" => width = parse_css_abs_pt(val),
            "height" => height = parse_css_abs_pt(val),
            _ => {}
        }
    }
    if !is_positioned {
        return None;
    }
    let (w, h) = (width?, height?);
    (w >= 50.0 && h >= 50.0 && w <= 14_400.0 && h <= 14_400.0).then_some((w, h))
}

fn extract_html_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let bytes = tag.as_bytes();
    let mut i = 0;
    while let Some(rel) = lower[i..].find(name) {
        let pos = i + rel;
        let before_ok = pos > 0 && bytes[pos - 1].is_ascii_whitespace();
        let mut after = pos + name.len();
        while bytes.get(after).is_some_and(u8::is_ascii_whitespace) {
            after += 1;
        }
        if before_ok && bytes.get(after) == Some(&b'=') {
            after += 1;
            while bytes.get(after).is_some_and(u8::is_ascii_whitespace) {
                after += 1;
            }
            if let Some(&q @ (b'"' | b'\'')) = bytes.get(after) {
                let start = after + 1;
                let end = tag[start..].find(char::from(q))?;
                return Some(&tag[start..start + end]);
            }
        }
        i = pos + name.len();
    }
    None
}

fn parse_css_abs_pt(raw: &str) -> Option<f32> {
    let token = raw.split_ascii_whitespace().next()?.trim();
    if token.is_empty() || token.ends_with('%') {
        return None;
    }
    let lower = token.to_ascii_lowercase();
    let split = lower
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '+' | '-')))
        .unwrap_or(lower.len());
    let num: f32 = lower[..split].parse().ok()?;
    if !num.is_finite() || num <= 0.0 {
        return None;
    }
    let factor = match lower[split..].trim() {
        "pt" => 1.0,
        "px" => 0.75,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        _ => return None,
    };
    Some(num * factor)
}

/// Decodes a file by its byte order mark, its `charset` declaration, or a guess.
pub(crate) fn decode_html(data: &[u8]) -> String {
    let text = match data {
        [0xEF, 0xBB, 0xBF, rest @ ..] => decode(rest, Encoding::Utf8),
        [0xFF, 0xFE, ..] => decode(data, Encoding::Utf16Le),
        [0xFE, 0xFF, ..] => decode(data, Encoding::Utf16Be),
        _ => match declared_encoding(data) {
            // Files often claim an old encoding but are UTF-8.
            Some(encoding) if std::str::from_utf8(data).is_err() => decode(data, encoding),
            _ => decode(data, detect_encoding(data)),
        },
    };
    match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    }
}

/// Reads the encoding from an XML declaration or a `meta` element near the start of the file.
fn declared_encoding(data: &[u8]) -> Option<Encoding> {
    let head = data.get(..1024).unwrap_or(data);
    let head = String::from_utf8_lossy(head).to_ascii_lowercase();
    let label = ["charset", "encoding"].into_iter().find_map(|key| {
        let (_, rest) = head.split_once(key)?;
        let rest = rest.trim_start().strip_prefix('=')?;
        let label = rest
            .trim_start()
            .trim_start_matches(['"', '\''])
            .split(|c: char| c == '"' || c == '\'' || c == '>' || c == ';' || c.is_whitespace())
            .next()?;
        Some(label.to_owned())
    })?;
    // The declaration could be read as ASCII, so the file cannot be UTF-16.
    Encoding::from_label(&label)
        .filter(|encoding| !matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be))
}

const _: () = {
    const fn assert_shared<T: Send + Sync>() {}
    assert_shared::<Book>();
    assert_shared::<BookBuilder>();
    assert_shared::<Bookmark>();
    assert_shared::<Chapter>();
    assert_shared::<Dom>();
    assert_shared::<DomError>();
    assert_shared::<ElementPosition>();
    assert_shared::<Fit>();
    assert_shared::<HtmlSource>();
    assert_shared::<LayoutCache>();
    assert_shared::<LayoutCacheKey>();
    assert_shared::<NodeId>();
    assert_shared::<PageSizing>();
    assert_shared::<ParseBookmarkError>();
    assert_shared::<Placement>();
    assert_shared::<Story>();
    assert_shared::<StoryError>();
    assert_shared::<Syntax>();
    assert_shared::<TocEntry>();
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_are_recognized() {
        assert_eq!(decode_html("caf\u{e9}".as_bytes()), "caf\u{e9}");
        assert_eq!(decode_html(b"\xEF\xBB\xBFx"), "x");
        let latin = b"<meta charset=\"iso-8859-1\">caf\xe9";
        assert!(decode_html(latin).ends_with("caf\u{e9}"));
        let wide: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("hi".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode_html(&wide), "hi");
    }

    #[test]
    fn a_deferred_chapter_keeps_its_own_path() {
        let chapter = Chapter::deferred("a.html", || Ok(HtmlSource::new("<p>x", "other.html")));
        assert_eq!(chapter.base(), "a.html");
        assert_eq!(chapter.load().expect("it loads").base, "a.html");
    }

    #[test]
    fn standalone_viewport_meta_sizes_page() {
        let opts = testing::options(200.0, 300.0);
        let px_html = "<!doctype html><html><head>\
            <meta name=\"viewport\" content=\"width=800, height=600\">\
            </head><body><p>Hello</p></body></html>";
        let px_doc = open(Arc::from(px_html.as_bytes()), &opts).expect("opens");
        assert_eq!(px_doc.page_size(0).ok(), Some((600.0, 450.0)));

        let pt_html = "<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head>\
            <meta name=\"viewport\" content=\"width=500pt, height=400pt\"/>\
            </head><body><p>Hello</p></body></html>";
        let pt_doc = open(Arc::from(pt_html.as_bytes()), &opts).expect("opens");
        assert_eq!(pt_doc.page_size(0).ok(), Some((500.0, 400.0)));

        let device_html = "<!doctype html><html><head>\
            <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\
            </head><body><p>Hello</p></body></html>";
        let device_doc = open(Arc::from(device_html.as_bytes()), &opts).expect("opens");
        assert_eq!(device_doc.page_size(0).ok(), Some((200.0, 300.0)));
    }

    #[test]
    fn placed_html_pages_preserve_exact_page_size_and_all_right_edge_words() {
        use rupdf_core::CancelToken;
        use rupdf_display::{Event, PageOptions};
        use rupdf_font::FontLibrary;

        let placed = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"/></head><body>\n\
<div id=\"page1\" style=\"position:relative;width:612pt;height:792pt;background-color:white\">\n\
<p style=\"position:absolute;white-space:pre;margin:0;padding:0;top:72pt;left:72pt;line-height:14pt\"><span style=\"font-family:Helvetica,sans-serif;font-size:12pt\">LeftWord</span></p>\n\
<p style=\"position:absolute;white-space:pre;margin:0;padding:0;top:72pt;left:490pt;line-height:14pt\"><span style=\"font-family:Helvetica,sans-serif;font-size:12pt\">RightEdgeWord</span></p>\n\
<p style=\"position:absolute;white-space:pre;margin:0;padding:0;top:740pt;left:72pt;line-height:14pt\"><span style=\"font-family:Helvetica,sans-serif;font-size:12pt\">BottomEdgeWord</span></p>\n\
</div>\n\
<div id=\"page2\" style=\"position:relative;width:792pt;height:612pt;background-color:white\">\n\
<p style=\"position:absolute;white-space:pre;margin:0;padding:0;top:50pt;left:640pt;line-height:14pt\"><span style=\"font-family:Helvetica,sans-serif;font-size:12pt\">LandscapeRightWord</span></p>\n\
</div>\n\
</body></html>";

        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..testing::options(420.0, 595.0)
        };
        let doc = open(Arc::from(placed.as_bytes()), &opts).expect("opens placed HTML");
        assert_eq!(doc.page_count(&CancelToken::new()).ok(), Some(2));
        assert_eq!(doc.page_size(0).ok(), Some((612.0, 792.0)));
        assert_eq!(doc.page_size(1).ok(), Some((792.0, 612.0)));

        let collect_text = |page: usize| -> String {
            let list = doc
                .display_list(page, &PageOptions::default())
                .expect("renders page");
            let mut out = String::new();
            for event in list.events() {
                if let Event::FillText { text, .. } = event {
                    for span in &text.spans {
                        out.push_str(span.text());
                    }
                    out.push(' ');
                }
            }
            out
        };
        let p0 = collect_text(0);
        assert!(p0.contains("LeftWord"), "{p0}");
        assert!(p0.contains("RightEdgeWord"), "{p0}");
        assert!(p0.contains("BottomEdgeWord"), "{p0}");
        let p1 = collect_text(1);
        assert!(p1.contains("LandscapeRightWord"), "{p1}");
    }
}
