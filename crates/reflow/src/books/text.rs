//! Plain text documents, with automatic encoding detection and two line-wrapping modes.

use std::sync::Arc;

use rupdf_core::DocumentFormat;
use rupdf_core::text::{decode, detect_encoding};
use rupdf_display::PagedDocument;

use super::markup::{self, push_text};
use crate::html::{Book, Chapter, HtmlSource};
use crate::{OpenOptions, ReflowError};

/// How line breaks in a plain text file are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineMode {
    /// Blank lines separate paragraphs; single line breaks within a paragraph wrap naturally.
    Paragraphs,
    /// Every line break and indentation is preserved verbatim, wrapping only at the page edge.
    #[default]
    PreserveLines,
}

/// Style sheet shared by plain text documents.
const STYLE: &str = "body { font-family: serif; line-height: 1.4; }
p { margin: 0 0 0.8em 0; }
pre.text-lines { font-family: monospace; white-space: pre-wrap; margin: 0; line-height: 1.35; }
div.page-break { break-before: page; }";

/// Opens a plain text document using `options.text_line_mode` (default [`LineMode::PreserveLines`]).
///
/// # Errors
///
/// Returns [`ReflowError::LimitExceeded`] if `data` is larger than
/// [`Limits::max_decoded_stream`](rupdf_core::Limits::max_decoded_stream).
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    open_with(data, options.text_line_mode, options)
}

/// Lines placed into one `<pre class="text-lines">` block in [`LineMode::PreserveLines`].
///
/// Chunking large plain-text files keeps paragraphs small so parallel shaping and line breaking
/// stay linear without introducing visual gaps (`margin: 0`).
const PRESERVE_CHUNK_LINES: usize = 64;

/// Opens a plain text document with an explicit [`LineMode`].
///
/// # Errors
///
/// Returns [`ReflowError::LimitExceeded`] if `data` is larger than
/// [`Limits::max_decoded_stream`](rupdf_core::Limits::max_decoded_stream).
pub fn open_with(
    data: Arc<[u8]>,
    mode: LineMode,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    if data.len() > options.limits.max_decoded_stream {
        return Err(ReflowError::LimitExceeded("plain text document"));
    }
    let encoding = detect_encoding(&data);
    let text = decode(&data, encoding);
    let normalized = normalize_newlines(&text);
    let mut builder = Book::builder(DocumentFormat::Text);
    for (page_index, page) in normalized.split('\x0C').enumerate() {
        let mut body = String::with_capacity(page.len() + 64);
        match mode {
            LineMode::Paragraphs => write_paragraphs(page, &mut body),
            LineMode::PreserveLines => write_preserved(page, &mut body),
        }
        if body.is_empty() {
            body.push_str("<p></p>");
        }
        let mut source = HtmlSource::xhtml(
            markup::document("", None, "", &body),
            format!("text/{page_index}.xhtml"),
        );
        source.css.push(STYLE.to_owned());
        builder = builder.chapter(Chapter::new(source));
    }
    Ok(Arc::new(builder.build(options)))
}

/// Turns decoded plain text into an [`HtmlSource`] chapter.
pub(super) fn to_html(text: &str, mode: LineMode) -> HtmlSource {
    let normalized = normalize_newlines(text);
    let mut body = String::with_capacity(normalized.len() + 64);
    for (page_index, page) in normalized.split('\x0C').enumerate() {
        if page_index > 0 {
            body.push_str("<div class=\"page-break\"></div>");
        }
        match mode {
            LineMode::Paragraphs => write_paragraphs(page, &mut body),
            LineMode::PreserveLines => write_preserved(page, &mut body),
        }
    }
    if body.is_empty() {
        body.push_str("<p></p>");
    }
    let mut source = HtmlSource::xhtml(markup::document("", None, "", &body), "text/0.xhtml");
    source.css.push(STYLE.to_owned());
    source
}

/// Replaces `\r\n` and lone `\r` with `\n`, and strips a leading UTF-8 BOM if present.
fn normalize_newlines(text: &str) -> String {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits text on blank lines into `<p>` elements.
fn write_paragraphs(text: &str, out: &mut String) {
    let mut paragraph = String::new();
    let flush = |paragraph: &mut String, out: &mut String| {
        if paragraph.is_empty() {
            return;
        }
        out.push_str("<p>");
        push_text(out, paragraph);
        out.push_str("</p>");
        paragraph.clear();
    };
    for line in text.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut paragraph, out);
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push(' ');
        }
        paragraph.push_str(trimmed);
    }
    flush(&mut paragraph, out);
}

/// Writes text verbatim inside wrapping `<pre>` blocks, expanding tabs to 4-column stops and
/// chunking long documents so each block stays fast to shape and break.
fn write_preserved(text: &str, out: &mut String) {
    let lines: Vec<&str> = text.split('\n').collect();
    for chunk in lines.chunks(PRESERVE_CHUNK_LINES) {
        out.push_str("<pre class=\"text-lines\">");
        for (idx, line) in chunk.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            let mut column = 0_usize;
            for c in line.chars() {
                if c == '\t' {
                    let spaces = 4 - (column % 4);
                    for _ in 0..spaces {
                        out.push(' ');
                    }
                    column += spaces;
                } else {
                    let mut buf = [0_u8; 4];
                    push_text(out, c.encode_utf8(&mut buf));
                    column += 1;
                }
            }
        }
        out.push_str("</pre>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_and_preserved_lines_differ() {
        let sample = "First line\nsecond line.\n\nSecond <para> & more.";
        let para = to_html(sample, LineMode::Paragraphs);
        assert!(para.html.contains("<p>First line second line.</p>"));
        assert!(para.html.contains("<p>Second &lt;para&gt; &amp; more.</p>"));

        let kept = to_html("a\tb\nc", LineMode::PreserveLines);
        assert!(
            kept.html
                .contains("<pre class=\"text-lines\">a   b\nc</pre>")
        );
    }

    #[test]
    fn form_feeds_start_new_pages_and_encodings_are_detected() {
        let html = to_html("Page 1\x0CPage 2", LineMode::Paragraphs);
        assert!(html.html.contains("<div class=\"page-break\"></div>"));

        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("Hello".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let doc = open(utf16.into(), &OpenOptions::default()).expect("opens UTF-16 text");
        assert_eq!(doc.format(), DocumentFormat::Text);

        let mut limited = OpenOptions::default();
        limited.limits.max_decoded_stream = 3;
        assert!(matches!(
            open(b"abcdef".as_slice().into(), &limited),
            Err(ReflowError::LimitExceeded(_))
        ));
    }

    #[test]
    fn large_preserved_text_chunks_into_multiple_pre_blocks() {
        let many_lines = (0..150)
            .map(|i| format!("Line {i:03} of sample plain text"))
            .collect::<Vec<_>>()
            .join("\n");
        let html = to_html(&many_lines, LineMode::PreserveLines);
        assert_eq!(
            html.html.matches("<pre class=\"text-lines\">").count(),
            3,
            "150 lines should chunk cleanly into 3 <pre> blocks"
        );
        assert!(html.html.contains("Line 000") && html.html.contains("Line 149"));
    }
}
