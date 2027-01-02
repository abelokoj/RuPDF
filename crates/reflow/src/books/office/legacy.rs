//! Legacy document and message readers: `RTF`, `RFC 5322` email (`.eml`), and legacy `CFB`
//! Microsoft Office binaries (`.doc`, `.xls`, `.ppt`).
//!
//! Each reader decodes its source format purely in Rust into clean `HTML`/`XHTML` chapters and
//! builds a paginated [`Book`] implementing [`PagedDocument`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use rupdf_core::archive::{Archive, ArchiveError, CfbArchive};
use rupdf_core::text::{Encoding, decode};
use rupdf_core::{Diagnostics, DocumentFormat};
use rupdf_display::{MetadataKey, PagedDocument};

use super::super::markup::{self, Pt, push_text};
use super::sheet_layout::{
    SheetOrientation, SheetPrintSetup, column_range_label, estimate_col_width_pt, paper_size_pt,
    plan_sheet_layout, push_run_over,
};
use super::{
    MAX_CELLS, MAX_CHAPTER_HTML_BYTES, MAX_COLS, MAX_DEPTH, MAX_ROWS, MAX_SHEETS, MAX_SLIDES,
};
use crate::html::{Book, Chapter, HtmlSource, PageSizing};
use crate::{OpenOptions, ReflowError};

/// Shared stylesheet for `RTF` documents.
const RTF_STYLE: &str = "body { font-family: serif; font-size: 11pt; line-height: 1.45; }
p { margin: 0 0 0.55em 0; }
table { border-collapse: collapse; margin: 0.6em 0; width: 100%; }
td, th { border: 0.75pt solid #888; padding: 3pt 5pt; vertical-align: top; }
div.page-break { break-before: page; }";

/// Shared stylesheet for `RFC 5322` email (`.eml`) messages.
const EML_STYLE: &str = "body { font-family: sans-serif; font-size: 10.5pt; line-height: 1.45; }
table.eml-headers { border-collapse: collapse; width: 100%; margin: 0 0 12pt 0; background-color: #f6f8fa; }
table.eml-headers th { text-align: left; width: 72pt; padding: 3pt 6pt; color: #4a5568; border-bottom: 0.5pt solid #d0d7de; }
table.eml-headers td { padding: 3pt 6pt; border-bottom: 0.5pt solid #d0d7de; }
div.eml-body { margin: 8pt 0; }
div.eml-attachments { margin-top: 12pt; padding: 6pt 8pt; border-top: 1pt solid #cbd5e0; font-size: 9.5pt; color: #4a5568; }";

/// Shared stylesheet for legacy `.doc` and `.ppt` documents.
const LEGACY_OFFICE_STYLE: &str =
    "body { font-family: sans-serif; font-size: 10.5pt; line-height: 1.45; }
h1, h2 { margin: 0 0 0.6em 0; color: #1a202c; }
p { margin: 0 0 0.5em 0; }
table { border-collapse: collapse; margin: 0.6em 0; width: 100%; font-size: 9.5pt; }
td, th { border: 0.5pt solid #999; padding: 3pt 5pt; text-align: left; vertical-align: top; }
section.slide { margin: 0 0 14pt 0; padding: 10pt; border: 0.75pt solid #cbd5e0; }
div.slide-header { font-size: 8.5pt; color: #4a5568; border-bottom: 0.5pt solid #e2e8f0; margin-bottom: 6pt; padding-bottom: 3pt; }
div.slide-footer { font-size: 8.5pt; color: #4a5568; border-top: 0.5pt solid #e2e8f0; margin-top: 8pt; padding-top: 3pt; }
div.slide-chart { margin: 6pt 0; padding: 5pt 7pt; border: 0.5pt solid #b0bcc9; background-color: #f8fafc; font-size: 9.5pt; }
div.page-break { break-before: page; }";

/// Stylesheet for legacy `.xls` spreadsheet chapters.
const LEGACY_XLS_STYLE: &str = "body { font-family: sans-serif; font-size: 9.5pt; margin: 0; }
h2.sheet-title { font-size: 12pt; margin: 0 0 6pt 0; break-after: avoid; }
table.sheet { border-collapse: collapse; table-layout: fixed; }
table.sheet td { border: 0.5pt solid #999; padding: 2pt 4pt; text-align: left; vertical-align: top; overflow-wrap: break-word; word-break: break-word; }";

// ===========================================================================
// 1. Rich Text Format (`RTF`)
// ===========================================================================

/// Opens a Rich Text Format (`RTF`) document.
///
/// Supports formatting control words (`\b`, `\i`, `\ul`, `\fsN`), Unicode escapes (`\uN`),
/// code-page hex escapes (`\'hh` with `\ansicpgN`), paragraphs/line breaks (`\par`, `\line`,
/// `\tab`, `\page`), tables (`\trowd`/`\cell`/`\row`), document metadata (`\info`), and skips
/// ignorable destinations (`{\*\...}`, `\fonttbl`, `\colortbl`, `\stylesheet`).
///
/// # Errors
///
/// Returns [`ReflowError::LimitExceeded`] if `data` exceeds `options.limits.max_decoded_stream`,
/// or [`ReflowError::Corrupt`] if `data` does not start with an `RTF` header (`{\rtf`).
pub fn open_rtf(
    data: Arc<[u8]>,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    if data.len() > options.limits.max_decoded_stream {
        return Err(ReflowError::LimitExceeded("RTF document"));
    }
    let trimmed = strip_bom_and_ws(&data);
    if !trimmed.starts_with(b"{\\rtf") {
        return Err(ReflowError::Corrupt("missing {\\rtf header"));
    }
    let parsed = parse_rtf(trimmed)?;
    let title = parsed.title.as_deref().unwrap_or("");
    let html = markup::document(title, None, "", &parsed.body_html);
    let mut source = HtmlSource::xhtml(html, "rtf/0.xhtml");
    source.css.push(RTF_STYLE.to_owned());

    let mut builder = Book::builder(DocumentFormat::Rtf).chapter(Chapter::new(source));
    if let Some(title) = parsed.title {
        builder = builder.metadata(MetadataKey::Title, title);
    }
    if let Some(author) = parsed.author {
        builder = builder.metadata(MetadataKey::Author, author);
    }
    if let Some(lang) = parsed.language {
        builder = builder.metadata(MetadataKey::Language, lang);
    }
    Ok(Arc::new(builder.build(options)))
}

/// Maps common Windows Language IDs (LCIDs) used in RTF `\deflang` and legacy `.doc` FIB headers
/// to BCP 47 language tags.
const fn windows_lcid_to_bcp47(lcid: u16) -> Option<&'static str> {
    Some(match lcid {
        1025 => "ar-SA",
        1028 => "zh-TW",
        1029 => "cs-CZ",
        1030 => "da-DK",
        1031 => "de-DE",
        1032 => "el-GR",
        1033 => "en-US",
        1035 => "fi-FI",
        1036 => "fr-FR",
        1037 => "he-IL",
        1038 => "hu-HU",
        1040 => "it-IT",
        1041 => "ja-JP",
        1042 => "ko-KR",
        1043 => "nl-NL",
        1044 => "nb-NO",
        1045 => "pl-PL",
        1046 => "pt-BR",
        1048 => "ro-RO",
        1049 => "ru-RU",
        1053 => "sv-SE",
        1054 => "th-TH",
        1055 => "tr-TR",
        1058 => "uk-UA",
        1066 => "vi-VN",
        1081 => "hi-IN",
        2052 => "zh-CN",
        2055 => "de-CH",
        2057 => "en-GB",
        2058 => "es-MX",
        2070 => "pt-PT",
        3079 => "de-AT",
        3081 => "en-AU",
        3082 => "es-ES",
        3084 => "fr-CA",
        4105 => "en-CA",
        _ => return None,
    })
}

/// Returns whether a short cell value looks like a numeric/currency literal that should not wrap
/// mid-number in spreadsheet tables.
fn is_short_numeric_cell(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return false;
    }
    let mut has_digit = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            has_digit = true;
        } else if !matches!(
            ch,
            '+' | '-' | '.' | ',' | '%' | '$' | '€' | '£' | '¥' | '(' | ')' | ' '
        ) {
            return false;
        }
    }
    has_digit
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RtfDest {
    Body,
    Skip,
    Info,
    Title,
    Author,
}

#[derive(Debug, Clone, Copy)]
struct RtfState {
    bold: bool,
    italic: bool,
    underline: bool,
    font_size_half_pt: u16,
    uc: usize,
    dest: RtfDest,
}

impl Default for RtfState {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            font_size_half_pt: 22,
            uc: 1,
            dest: RtfDest::Body,
        }
    }
}

struct RtfParsed {
    body_html: String,
    title: Option<String>,
    author: Option<String>,
    language: Option<String>,
}

fn parse_rtf(bytes: &[u8]) -> Result<RtfParsed, ReflowError> {
    let mut stack: Vec<RtfState> = vec![RtfState::default()];
    let mut codepage = Encoding::Windows1252;
    let mut deflang: Option<&'static str> = None;
    let mut first_lang: Option<&'static str> = None;
    let mut skip_chars = 0_usize;
    let mut pending_hex: Vec<u8> = Vec::new();
    let mut pending_high_surrogate: Option<u16> = None;

    let mut out = String::with_capacity(bytes.len().min(1 << 20));
    let mut current_para = String::new();
    let mut in_table = false;
    let mut in_table_para = false;
    let mut current_row: Vec<String> = Vec::new();
    let mut emitted_table_cells = 0_usize;
    let mut title_buf = String::new();
    let mut author_buf = String::new();

    let flush_hex = |pending: &mut Vec<u8>,
                     cp: Encoding,
                     state: RtfState,
                     para: &mut String,
                     title: &mut String,
                     author: &mut String| {
        if pending.is_empty() {
            return;
        }
        let decoded = decode(pending, cp);
        pending.clear();
        emit_rtf_text(&decoded, state, para, title, author);
    };

    let flush_para = |para: &mut String, out: &mut String, in_table: &mut bool| {
        if *in_table {
            out.push_str("</table>");
            *in_table = false;
        }
        if !para.is_empty() {
            out.push_str("<p>");
            out.push_str(para);
            out.push_str("</p>");
            para.clear();
        }
    };

    let mut i = 0_usize;
    while i < bytes.len() {
        if out.len().saturating_add(current_para.len()) >= MAX_CHAPTER_HTML_BYTES {
            break;
        }
        let state = *stack.last().unwrap_or(&RtfState::default());
        let b = bytes[i];
        match b {
            b'{' => {
                flush_hex(
                    &mut pending_hex,
                    codepage,
                    state,
                    &mut current_para,
                    &mut title_buf,
                    &mut author_buf,
                );
                if stack.len() >= MAX_DEPTH * 4 {
                    return Err(ReflowError::LimitExceeded("RTF group nesting depth"));
                }
                stack.push(state);
                i += 1;
            }
            b'}' => {
                flush_hex(
                    &mut pending_hex,
                    codepage,
                    state,
                    &mut current_para,
                    &mut title_buf,
                    &mut author_buf,
                );
                if stack.len() > 1 {
                    stack.pop();
                }
                i += 1;
            }
            b'\r' | b'\n' => {
                i += 1;
            }
            b'\\' => {
                i += 1;
                let Some(&next) = bytes.get(i) else {
                    break;
                };
                if next == b'\'' {
                    // Hex escape `\'hh`
                    if let (Some(&h1), Some(&h2)) = (bytes.get(i + 1), bytes.get(i + 2))
                        && let (Some(d1), Some(d2)) = (hex_val(h1), hex_val(h2))
                    {
                        i += 3;
                        if skip_chars > 0 {
                            skip_chars -= 1;
                        } else if state.dest != RtfDest::Skip {
                            pending_hex.push((d1 << 4) | d2);
                        }
                        continue;
                    }
                    i += 1;
                    continue;
                }

                flush_hex(
                    &mut pending_hex,
                    codepage,
                    state,
                    &mut current_para,
                    &mut title_buf,
                    &mut author_buf,
                );

                if next == b'*' {
                    pending_high_surrogate = None;
                    if let Some(top) = stack.last_mut() {
                        top.dest = RtfDest::Skip;
                    }
                    i += 1;
                    continue;
                }
                if !next.is_ascii_alphabetic() {
                    pending_high_surrogate = None;
                    i += 1;
                    if skip_chars > 0 {
                        skip_chars -= 1;
                        continue;
                    }
                    match next {
                        b'\\' | b'{' | b'}' => {
                            let s = [next];
                            emit_rtf_text(
                                &String::from_utf8_lossy(&s),
                                state,
                                &mut current_para,
                                &mut title_buf,
                                &mut author_buf,
                            );
                        }
                        b'~' => emit_rtf_text(
                            "\u{00A0}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        ),
                        b'_' => emit_rtf_text(
                            "\u{2011}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        ),
                        b'-' => emit_rtf_text(
                            "\u{00AD}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        ),
                        b'\r' | b'\n' if state.dest == RtfDest::Body => {
                            if in_table_para || !current_row.is_empty() {
                                if !current_para.is_empty() {
                                    current_para.push_str("<br/>");
                                }
                            } else {
                                flush_para(&mut current_para, &mut out, &mut in_table);
                            }
                        }
                        _ => {}
                    }
                    continue;
                }

                let word_start = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = &bytes[word_start..i];
                let param_start = i;
                if bytes.get(i) == Some(&b'-') {
                    i += 1;
                }
                let digits_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let param: Option<i32> = if i > digits_start {
                    std::str::from_utf8(&bytes[param_start..i])
                        .ok()
                        .and_then(|s| s.parse().ok())
                } else {
                    None
                };
                // A single space delimiter after a control word is consumed by the parser.
                if bytes.get(i) == Some(&b' ') {
                    i += 1;
                }

                if word != b"u" {
                    pending_high_surrogate = None;
                }

                match word {
                    b"ansicpg" => {
                        if let Some(cp) = param {
                            codepage = rtf_codepage(cp);
                        }
                    }
                    b"deflang" => {
                        if let Some(lcid) = param.and_then(|v| u16::try_from(v).ok())
                            && let Some(tag) = windows_lcid_to_bcp47(lcid)
                        {
                            deflang = Some(tag);
                        }
                    }
                    b"lang" if first_lang.is_none() => {
                        if let Some(lcid) = param.and_then(|v| u16::try_from(v).ok())
                            && let Some(tag) = windows_lcid_to_bcp47(lcid)
                        {
                            first_lang = Some(tag);
                        }
                    }
                    b"fonttbl"
                    | b"colortbl"
                    | b"stylesheet"
                    | b"pict"
                    | b"header"
                    | b"footer"
                    | b"headerl"
                    | b"headerr"
                    | b"headerf"
                    | b"footerl"
                    | b"footerr"
                    | b"footerf"
                    | b"listtable"
                    | b"listoverridetable"
                    | b"revtbl"
                    | b"rsidtbl"
                    | b"generator"
                    | b"object"
                    | b"themedata"
                    | b"colorschememapping" => {
                        if let Some(top) = stack.last_mut() {
                            top.dest = RtfDest::Skip;
                        }
                    }
                    b"info" => {
                        if let Some(top) = stack.last_mut()
                            && top.dest != RtfDest::Skip
                        {
                            top.dest = RtfDest::Info;
                        }
                    }
                    b"title" if state.dest == RtfDest::Info => {
                        if let Some(top) = stack.last_mut() {
                            top.dest = RtfDest::Title;
                        }
                    }
                    b"author" if state.dest == RtfDest::Info => {
                        if let Some(top) = stack.last_mut() {
                            top.dest = RtfDest::Author;
                        }
                    }
                    b"uc" => {
                        if let Some(top) = stack.last_mut()
                            && let Some(n) = param
                        {
                            top.uc = n.clamp(0, 16) as usize;
                        }
                    }
                    b"u" if state.dest != RtfDest::Skip => {
                        if let Some(raw) = param {
                            let code = if raw < 0 {
                                (raw + 65_536) as u16
                            } else {
                                raw as u16
                            };
                            if (0xD800..=0xDBFF).contains(&code) {
                                pending_high_surrogate = Some(code);
                            } else if (0xDC00..=0xDFFF).contains(&code)
                                && let Some(hi) = pending_high_surrogate.take()
                            {
                                let scalar = 0x1_0000
                                    + ((u32::from(hi - 0xD800) << 10) | u32::from(code - 0xDC00));
                                if let Some(ch) = char::from_u32(scalar) {
                                    let mut buf = [0_u8; 4];
                                    emit_rtf_text(
                                        ch.encode_utf8(&mut buf),
                                        state,
                                        &mut current_para,
                                        &mut title_buf,
                                        &mut author_buf,
                                    );
                                }
                            } else if let Some(ch) = char::from_u32(u32::from(code)) {
                                let mut buf = [0_u8; 4];
                                emit_rtf_text(
                                    ch.encode_utf8(&mut buf),
                                    state,
                                    &mut current_para,
                                    &mut title_buf,
                                    &mut author_buf,
                                );
                            }
                            skip_chars = state.uc;
                        }
                    }
                    b"b" => {
                        if let Some(top) = stack.last_mut() {
                            top.bold = param != Some(0);
                        }
                    }
                    b"i" => {
                        if let Some(top) = stack.last_mut() {
                            top.italic = param != Some(0);
                        }
                    }
                    b"ul" => {
                        if let Some(top) = stack.last_mut() {
                            top.underline = param != Some(0);
                        }
                    }
                    b"ulnone" => {
                        if let Some(top) = stack.last_mut() {
                            top.underline = false;
                        }
                    }
                    b"plain" => {
                        if let Some(top) = stack.last_mut() {
                            top.bold = false;
                            top.italic = false;
                            top.underline = false;
                            top.font_size_half_pt = 22;
                        }
                    }
                    b"fs" => {
                        if let Some(top) = stack.last_mut()
                            && let Some(sz) = param
                            && sz > 0
                        {
                            top.font_size_half_pt = sz.min(400) as u16;
                        }
                    }
                    b"rquote" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2019}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"lquote" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2018}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"ldblquote" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{201C}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"rdblquote" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{201D}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"endash" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2013}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"emdash" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2014}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"bullet" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2022}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"enspace" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2002}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"emspace" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2003}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"qmspace" if state.dest != RtfDest::Skip => {
                        emit_rtf_text(
                            "\u{2005}",
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                    b"pard" if state.dest == RtfDest::Body => {
                        in_table_para = false;
                    }
                    b"intbl" if state.dest == RtfDest::Body => {
                        in_table_para = param != Some(0);
                    }
                    b"par" if state.dest == RtfDest::Body => {
                        if in_table_para || !current_row.is_empty() {
                            if !current_para.is_empty() {
                                current_para.push_str("<br/>");
                            }
                        } else {
                            flush_para(&mut current_para, &mut out, &mut in_table);
                        }
                    }
                    b"line" if state.dest == RtfDest::Body => {
                        current_para.push_str("<br/>");
                    }
                    b"tab" if state.dest == RtfDest::Body => {
                        current_para.push_str("    ");
                    }
                    b"page" if state.dest == RtfDest::Body => {
                        in_table_para = false;
                        flush_para(&mut current_para, &mut out, &mut in_table);
                        out.push_str("<div class=\"page-break\"></div>");
                    }
                    b"trowd" if state.dest == RtfDest::Body => {
                        if !current_para.is_empty() && current_row.is_empty() && !in_table_para {
                            flush_para(&mut current_para, &mut out, &mut in_table);
                        }
                        in_table_para = true;
                    }
                    b"cell" if state.dest == RtfDest::Body => {
                        if current_row.len() < MAX_COLS {
                            current_row.push(std::mem::take(&mut current_para));
                        } else {
                            current_para.clear();
                        }
                    }
                    b"row" if state.dest == RtfDest::Body => {
                        if !current_para.is_empty() && current_row.len() < MAX_COLS {
                            current_row.push(std::mem::take(&mut current_para));
                        } else {
                            current_para.clear();
                        }
                        if !current_row.is_empty() && emitted_table_cells < MAX_CELLS {
                            if !in_table {
                                out.push_str("<table>");
                                in_table = true;
                            }
                            out.push_str("<tr>");
                            for cell in current_row.drain(..) {
                                if emitted_table_cells >= MAX_CELLS {
                                    break;
                                }
                                emitted_table_cells += 1;
                                let _ = write!(out, "<td>{cell}</td>");
                            }
                            out.push_str("</tr>");
                        } else {
                            current_row.clear();
                        }
                        in_table_para = false;
                    }
                    _ => {}
                }
            }
            _ if b >= 0x80 => {
                if skip_chars > 0 {
                    skip_chars -= 1;
                } else {
                    pending_high_surrogate = None;
                    if state.dest != RtfDest::Skip {
                        pending_hex.push(b);
                    }
                }
                i += 1;
            }
            _ => {
                flush_hex(
                    &mut pending_hex,
                    codepage,
                    state,
                    &mut current_para,
                    &mut title_buf,
                    &mut author_buf,
                );
                if skip_chars > 0 {
                    skip_chars -= 1;
                    i += 1;
                    continue;
                }
                pending_high_surrogate = None;
                let run_start = i;
                while i < bytes.len()
                    && !matches!(bytes[i], b'{' | b'}' | b'\\' | b'\r' | b'\n')
                    && (0x20..0x80).contains(&bytes[i])
                {
                    i += 1;
                }
                if i > run_start {
                    if state.dest != RtfDest::Skip
                        && let Ok(text) = std::str::from_utf8(&bytes[run_start..i])
                    {
                        emit_rtf_text(
                            text,
                            state,
                            &mut current_para,
                            &mut title_buf,
                            &mut author_buf,
                        );
                    }
                } else {
                    i += 1;
                }
            }
        }
    }

    let final_state = *stack.last().unwrap_or(&RtfState::default());
    flush_hex(
        &mut pending_hex,
        codepage,
        final_state,
        &mut current_para,
        &mut title_buf,
        &mut author_buf,
    );
    if !current_row.is_empty() {
        if !in_table {
            out.push_str("<table>");
            in_table = true;
        }
        out.push_str("<tr>");
        for cell in current_row {
            let _ = write!(out, "<td>{cell}</td>");
        }
        out.push_str("</tr>");
    }
    flush_para(&mut current_para, &mut out, &mut in_table);
    if out.is_empty() {
        out.push_str("<p></p>");
    }

    let clean_opt = |s: String| {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_owned())
    };
    Ok(RtfParsed {
        body_html: out,
        title: clean_opt(title_buf),
        author: clean_opt(author_buf),
        language: deflang.or(first_lang).map(str::to_owned),
    })
}

fn emit_rtf_text(
    text: &str,
    state: RtfState,
    para: &mut String,
    title: &mut String,
    author: &mut String,
) {
    match state.dest {
        RtfDest::Title => title.push_str(text),
        RtfDest::Author => author.push_str(text),
        RtfDest::Body => {
            let styled =
                state.bold || state.italic || state.underline || state.font_size_half_pt != 22;
            if styled {
                para.push_str("<span style=\"");
                if state.bold {
                    para.push_str("font-weight:bold;");
                }
                if state.italic {
                    para.push_str("font-style:italic;");
                }
                if state.underline {
                    para.push_str("text-decoration:underline;");
                }
                if state.font_size_half_pt != 22 {
                    let pt = f32::from(state.font_size_half_pt) * 0.5;
                    let _ = write!(para, "font-size:{pt:.1}pt;");
                }
                para.push_str("\">");
                push_text(para, text);
                para.push_str("</span>");
            } else {
                push_text(para, text);
            }
        }
        RtfDest::Skip | RtfDest::Info => {}
    }
}

const fn rtf_codepage(cp: i32) -> Encoding {
    match cp {
        874 => Encoding::Windows874,
        932 => Encoding::ShiftJis,
        936 => Encoding::Gb18030,
        949 => Encoding::EucKr,
        950 => Encoding::Big5,
        1250 => Encoding::Windows1250,
        1251 => Encoding::Windows1251,
        1253 => Encoding::Windows1253,
        1254 => Encoding::Windows1254,
        1255 => Encoding::Windows1255,
        1256 => Encoding::Windows1256,
        1257 => Encoding::Windows1257,
        1258 => Encoding::Windows1258,
        65001 => Encoding::Utf8,
        _ => Encoding::Windows1252,
    }
}

// ===========================================================================
// 2. RFC 5322 Email (`.eml`)
// ===========================================================================

/// Opens an `RFC 5322` / `MIME` email message (`.eml`).
///
/// Parses unfolded headers (`From`, `To`, `Cc`, `Subject`, `Date`, `Content-Type`,
/// `Content-Transfer-Encoding`), decodes `RFC 2047` `=?charset?B/Q?...?=` header words, handles
/// `multipart/alternative` and `multipart/mixed`, decodes `Base64` and `Quoted-Printable` bodies,
/// and renders a structured header table, body, and attachment summary into a paginated [`Book`].
///
/// # Errors
///
/// Returns [`ReflowError::LimitExceeded`] if `data` exceeds `options.limits.max_decoded_stream`,
/// or [`ReflowError::Corrupt`] if `data` contains no readable headers or body.
pub fn open_eml(
    data: Arc<[u8]>,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    if data.len() > options.limits.max_decoded_stream {
        return Err(ReflowError::LimitExceeded("EML email message"));
    }
    if data.is_empty() {
        return Err(ReflowError::Corrupt("empty email message"));
    }

    let (raw_headers, raw_body) = split_header_body(&data);
    let headers = parse_rfc5322_headers(raw_headers);
    let get_hdr = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| decode_rfc2047(v))
    };

    let subject = get_hdr("subject").unwrap_or_default();
    let from = get_hdr("from").unwrap_or_default();
    let to = get_hdr("to").unwrap_or_default();
    let cc = get_hdr("cc").unwrap_or_default();
    let date = get_hdr("date").unwrap_or_default();

    let mut extracted = ExtractedEmail::default();
    extract_mime_part(&headers, raw_body, 0, &mut extracted);

    let mut body_out = String::with_capacity(raw_body.len().min(1 << 20) + 512);
    body_out.push_str("<table class=\"eml-headers\">");
    for (label, val) in [
        ("Subject", subject.as_str()),
        ("From", from.as_str()),
        ("To", to.as_str()),
        ("Cc", cc.as_str()),
        ("Date", date.as_str()),
    ] {
        if !val.is_empty() {
            let _ = write!(body_out, "<tr><th>{label}</th><td>");
            push_text(&mut body_out, val);
            body_out.push_str("</td></tr>");
        }
    }
    body_out.push_str("</table><div class=\"eml-body\">");
    if extracted.fragments.is_empty() {
        body_out.push_str("<p></p>");
    } else {
        for frag in &extracted.fragments {
            if body_out.len().saturating_add(frag.len()) > MAX_CHAPTER_HTML_BYTES {
                break;
            }
            body_out.push_str(frag);
        }
    }
    body_out.push_str("</div>");

    if !extracted.attachments.is_empty() {
        body_out.push_str("<div class=\"eml-attachments\"><strong>Attachments:</strong><ul>");
        for att in &extracted.attachments {
            body_out.push_str("<li>");
            push_text(&mut body_out, &att.filename);
            body_out.push_str(" (");
            push_text(&mut body_out, &att.media_type);
            let _ = write!(body_out, ", {} bytes)</li>", att.size);
        }
        body_out.push_str("</ul></div>");
    }

    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"/><title>{}</title></head><body>{body_out}</body></html>",
        rupdf_core::xml::escape_text(&subject)
    );
    let mut source = HtmlSource::new(html, "email/0.html");
    source.css.push(EML_STYLE.to_owned());

    let mut builder = Book::builder(DocumentFormat::Eml).chapter(Chapter::new(source));
    if !subject.is_empty() {
        builder = builder.metadata(MetadataKey::Title, subject);
    }
    if !from.is_empty() {
        builder = builder.metadata(MetadataKey::Author, from);
    }
    if !date.is_empty() {
        builder = builder.metadata(MetadataKey::CreationDate, date);
    }
    Ok(Arc::new(builder.build(options)))
}

#[derive(Default)]
struct ExtractedEmail {
    fragments: Vec<String>,
    attachments: Vec<EmailAttachment>,
    total_html_bytes: usize,
}

impl ExtractedEmail {
    fn push_fragment(&mut self, html: String) {
        if html.is_empty() {
            return;
        }
        if self.total_html_bytes.saturating_add(html.len()) > MAX_CHAPTER_HTML_BYTES {
            return;
        }
        self.total_html_bytes = self.total_html_bytes.saturating_add(html.len());
        self.fragments.push(html);
    }
}

struct EmailAttachment {
    filename: String,
    media_type: String,
    size: usize,
}

fn format_plain_text_as_html(plain: &str) -> String {
    let mut out = String::new();
    for para in plain.split("\n\n") {
        let trimmed = para.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push_str("<p>");
        for (idx, line) in trimmed.split('\n').enumerate() {
            if idx > 0 {
                out.push_str("<br/>");
            }
            push_text(&mut out, line);
        }
        out.push_str("</p>");
    }
    out
}

fn split_header_body(data: &[u8]) -> (&[u8], &[u8]) {
    let mut i = 0;
    while i < data.len() {
        if data.get(i..i + 4) == Some(b"\r\n\r\n") {
            return (&data[..i], &data[i + 4..]);
        }
        if data.get(i..i + 2) == Some(b"\n\n") {
            return (&data[..i], &data[i + 2..]);
        }
        i += 1;
    }
    (data, &[])
}

fn parse_rfc5322_headers(raw: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(raw);
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, val)) = headers.last_mut() {
                val.push(' ');
                val.push_str(line.trim());
            }
            continue;
        }
        if let Some((name, val)) = line.split_once(':') {
            headers.push((name.trim().to_owned(), val.trim().to_owned()));
        }
    }
    headers
}

fn parse_header_params(value: &str) -> (String, BTreeMap<String, String>) {
    let mut parts = value.split(';');
    let main = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
    let mut params = BTreeMap::new();
    for part in parts {
        if let Some((k, v)) = part.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_owned();
            params.insert(key, val);
        }
    }
    (main, params)
}

fn extract_mime_part(
    headers: &[(String, String)],
    body: &[u8],
    depth: usize,
    out: &mut ExtractedEmail,
) {
    if depth >= MAX_DEPTH || out.total_html_bytes >= MAX_CHAPTER_HTML_BYTES {
        return;
    }
    let header_val = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    let (media_type, ct_params) = header_val("content-type")
        .map(parse_header_params)
        .unwrap_or_else(|| ("text/plain".to_owned(), BTreeMap::new()));
    let encoding = header_val("content-transfer-encoding")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let disposition = header_val("content-disposition").map(parse_header_params);

    if media_type.starts_with("multipart/")
        && let Some(boundary) = ct_params.get("boundary")
    {
        let parts = split_multipart(body, boundary);
        if media_type == "multipart/alternative" {
            // Inside `multipart/alternative`, prefer the richest `text/html` (or nested HTML-bearing)
            // alternative over `text/plain`, rather than emitting duplicates.
            let mut best_html: Option<ExtractedEmail> = None;
            let mut best_plain: Option<ExtractedEmail> = None;
            for part_bytes in parts {
                let (sub_hdrs_raw, sub_body) = split_header_body(part_bytes);
                let sub_hdrs = parse_rfc5322_headers(sub_hdrs_raw);
                let sub_ct = sub_hdrs
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                    .map(|(_, v)| parse_header_params(v).0)
                    .unwrap_or_else(|| "text/plain".to_owned());
                let mut branch = ExtractedEmail::default();
                extract_mime_part(&sub_hdrs, sub_body, depth + 1, &mut branch);
                if sub_ct == "text/html"
                    || (sub_ct.starts_with("multipart/") && !branch.fragments.is_empty())
                {
                    best_html = Some(branch);
                } else if !branch.fragments.is_empty() || !branch.attachments.is_empty() {
                    best_plain = Some(branch);
                }
            }
            if let Some(chosen) = best_html.or(best_plain) {
                for frag in chosen.fragments {
                    out.push_fragment(frag);
                }
                out.attachments.extend(chosen.attachments);
            }
        } else {
            // In `multipart/mixed`, `multipart/related`, etc., keep every part in order.
            for part_bytes in parts {
                let (sub_hdrs_raw, sub_body) = split_header_body(part_bytes);
                let sub_hdrs = parse_rfc5322_headers(sub_hdrs_raw);
                extract_mime_part(&sub_hdrs, sub_body, depth + 1, out);
            }
        }
        return;
    }

    let decoded_bytes = match encoding.as_str() {
        "base64" => decode_base64(body),
        "quoted-printable" => decode_quoted_printable(body),
        _ => body.to_vec(),
    };

    let is_attachment = disposition
        .as_ref()
        .is_some_and(|(disp, _)| disp == "attachment");
    let filename = disposition
        .as_ref()
        .and_then(|(_, p)| p.get("filename"))
        .or_else(|| ct_params.get("name"))
        .map(|s| decode_rfc2047(s));

    if media_type == "message/rfc822" && !is_attachment {
        // Render forwarded/nested RFC 5322 messages inline.
        let (nested_hdrs_raw, nested_body) = split_header_body(&decoded_bytes);
        let nested_hdrs = parse_rfc5322_headers(nested_hdrs_raw);
        let get_nested = |name: &str| {
            nested_hdrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| decode_rfc2047(v))
                .unwrap_or_default()
        };
        let mut nested = ExtractedEmail::default();
        extract_mime_part(&nested_hdrs, nested_body, depth + 1, &mut nested);
        let mut block =
            String::from("<blockquote class=\"eml-forwarded\"><table class=\"eml-headers\">");
        for (label, val) in [
            ("Subject", get_nested("subject")),
            ("From", get_nested("from")),
            ("To", get_nested("to")),
            ("Date", get_nested("date")),
        ] {
            if !val.is_empty() {
                let _ = write!(block, "<tr><th>{label}</th><td>");
                push_text(&mut block, &val);
                block.push_str("</td></tr>");
            }
        }
        block.push_str("</table>");
        for frag in nested.fragments {
            block.push_str(&frag);
        }
        block.push_str("</blockquote>");
        out.push_fragment(block);
        out.attachments.extend(nested.attachments);
        return;
    }

    if is_attachment || (!media_type.starts_with("text/") && filename.is_some()) {
        out.attachments.push(EmailAttachment {
            filename: filename.unwrap_or_else(|| "attachment".to_owned()),
            media_type,
            size: decoded_bytes.len(),
        });
        return;
    }

    let charset = ct_params
        .get("charset")
        .and_then(|c| Encoding::from_label(c))
        .unwrap_or(Encoding::Utf8);
    let text = decode(&decoded_bytes, charset).replace("\r\n", "\n");

    match media_type.as_str() {
        "text/html" => {
            out.push_fragment(strip_html_envelope(&text));
        }
        "text/plain" => {
            out.push_fragment(format_plain_text_as_html(&text));
        }
        _ => {
            out.attachments.push(EmailAttachment {
                filename: filename.unwrap_or_else(|| "part.bin".to_owned()),
                media_type,
                size: decoded_bytes.len(),
            });
        }
    }
}

fn split_multipart<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    struct BoundaryHit {
        line_start: usize,
        next_part_start: usize,
        is_close: bool,
    }

    if boundary.is_empty() {
        return Vec::new();
    }
    let marker = format!("--{boundary}");
    let marker_bytes = marker.as_bytes();
    let mut hits = Vec::new();
    let mut pos = 0_usize;

    // RFC 2046 §5.1.1: delimiter lines must start at byte 0 or immediately after `\n` and end
    // with `--` (closing) or optional `[ \t]*` followed by `\r\n`, `\n`, or EOF.
    while pos < body.len() {
        if body[pos..].starts_with(marker_bytes) {
            let mut cur = pos + marker_bytes.len();
            let is_close = body.get(cur..cur + 2) == Some(b"--");
            if is_close {
                cur += 2;
            }
            while matches!(body.get(cur), Some(b' ' | b'\t')) {
                cur += 1;
            }
            let valid_eol = if body.get(cur..cur + 2) == Some(b"\r\n") {
                cur += 2;
                true
            } else if body.get(cur) == Some(&b'\n') {
                cur += 1;
                true
            } else {
                cur == body.len()
            };
            if valid_eol {
                hits.push(BoundaryHit {
                    line_start: pos,
                    next_part_start: cur,
                    is_close,
                });
                if is_close {
                    break;
                }
                pos = cur;
                continue;
            }
        }
        match body[pos..].iter().position(|&b| b == b'\n') {
            Some(rel) => pos += rel + 1,
            None => break,
        }
    }

    let mut parts = Vec::new();
    for (idx, hit) in hits.iter().enumerate() {
        if hit.is_close {
            break;
        }
        let start = hit.next_part_start;
        let mut end = hits.get(idx + 1).map_or(body.len(), |next| next.line_start);
        if idx + 1 < hits.len() {
            if end >= start + 2 && &body[end - 2..end] == b"\r\n" {
                end -= 2;
            } else if end > start && body[end - 1] == b'\n' {
                end -= 1;
            }
        }
        if start <= end {
            parts.push(&body[start..end]);
        }
    }
    parts
}

/// Decodes `RFC 2047` `=?charset?B/Q?...?=` encoded words in email header values.
fn decode_rfc2047(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut prev_was_encoded = false;

    while let Some(start) = rest.find("=?") {
        let before = &rest[..start];
        if !(prev_was_encoded && before.trim().is_empty()) {
            out.push_str(before);
        }
        let after_prefix = &rest[start + 2..];
        let Some(q1) = after_prefix.find('?') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let charset = &after_prefix[..q1];
        let after_cs = &after_prefix[q1 + 1..];
        let Some(q2) = after_cs.find('?') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let enc = &after_cs[..q2];
        let after_enc = &after_cs[q2 + 1..];
        let Some(end) = after_enc.find("?=") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let payload = &after_enc[..end];
        let bytes = if enc.eq_ignore_ascii_case("B") {
            decode_base64(payload.as_bytes())
        } else if enc.eq_ignore_ascii_case("Q") {
            decode_rfc2047_q(payload.as_bytes())
        } else {
            payload.as_bytes().to_vec()
        };
        let encoding = Encoding::from_label(charset).unwrap_or(Encoding::Utf8);
        out.push_str(&decode(&bytes, encoding));
        rest = &after_enc[end + 2..];
        prev_was_encoded = true;
    }
    out.push_str(rest);
    out
}

fn decode_rfc2047_q(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        match data[i] {
            b'_' => {
                out.push(b' ');
                i += 1;
            }
            b'=' if i + 2 < data.len() => {
                if let (Some(h), Some(l)) = (hex_val(data[i + 1]), hex_val(data[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'=');
                    i += 1;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

fn decode_quoted_printable(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'=' {
            if data.get(i + 1..i + 3) == Some(b"\r\n") {
                i += 3;
                continue;
            }
            if data.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            if let (Some(&h), Some(&l)) = (data.get(i + 1), data.get(i + 2))
                && let (Some(hv), Some(lv)) = (hex_val(h), hex_val(l))
            {
                out.push((hv << 4) | lv);
                i += 3;
                continue;
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn decode_base64(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let mut acc = 0_u32;
    let mut bits = 0_u8;
    for &byte in data {
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn strip_html_envelope(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if let Some(body_open) = lower.find("<body")
        && let Some(tag_end_rel) = lower[body_open..].find('>')
    {
        let start = body_open + tag_end_rel + 1;
        let end = lower[start..]
            .rfind("</body>")
            .map_or(html.len(), |rel| start + rel);
        return html[start..end].to_owned();
    }
    html.to_owned()
}

// ===========================================================================
// 3. Legacy Binary Microsoft Word (`.doc` / `CFB`)
// ===========================================================================

/// Opens a legacy binary Microsoft Word document (`.doc`, `CFB` / `[MS-DOC]`).
///
/// Reads the `WordDocument` File Information Block (`FIB`), resolves the `PlcPcd` piece table in
/// `0Table` or `1Table` (supporting both compressed `CP1252` and `UTF-16LE` pieces), strips field
/// control markers, and converts paragraphs and Word table cells into `XHTML` for [`Book`].
///
/// # Errors
///
/// Returns [`ReflowError::Encrypted`] for encrypted Word documents, [`ReflowError::Archive`] for
/// unreadable `CFB` containers, or [`ReflowError::Corrupt`] for missing or invalid `FIB` headers.
pub fn open_legacy_doc(
    data: Arc<[u8]>,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let archive = CfbArchive::new(data)?;
    let limit = options.limits.max_decoded_stream;
    let word_doc = archive.read("WordDocument", limit).map_err(map_cfb_err)?;
    if word_doc.len() < 0x44 {
        return Err(ReflowError::Corrupt("WordDocument stream shorter than FIB"));
    }
    let w_ident = u16_le(&word_doc, 0).unwrap_or(0);
    if w_ident != 0xA5EC && w_ident != 0xA5DC {
        return Err(ReflowError::Corrupt("invalid Word FIB wIdent signature"));
    }
    let flags = u16_le(&word_doc, 0x000A).unwrap_or(0);
    if (flags & 0x0100) != 0 {
        return Err(ReflowError::Encrypted);
    }
    let table_name = if (flags & 0x0200) != 0 {
        "1Table"
    } else {
        "0Table"
    };

    let lid = u16_le(&word_doc, 0x0006).unwrap_or(0);
    let extracted = extract_word_text(&word_doc, &archive, table_name, limit)?;
    let body_html = word_text_to_html(&extracted.text, &extracted.para_flags);
    let html = markup::document("", None, "", &body_html);
    let mut source = HtmlSource::xhtml(html, "doc/0.xhtml");
    source.css.push(LEGACY_OFFICE_STYLE.to_owned());

    let mut builder = Book::builder(DocumentFormat::Doc).chapter(Chapter::new(source));
    if let Some(lang) = windows_lcid_to_bcp47(lid) {
        builder = builder.metadata(MetadataKey::Language, lang.to_owned());
    }
    let book = builder.build(options);
    Ok(Arc::new(book))
}

#[derive(Debug, Clone, Copy, Default)]
struct WordParaFlags {
    in_table: bool,
    is_ttp: bool,
}

struct WordExtracted {
    text: String,
    /// Per-char paragraph flags aligned with `text.chars()` when PAPX FKP tables are present.
    para_flags: Vec<WordParaFlags>,
}

/// `[fc_start, fc_end)` range for skipped (deleted/hidden) runs from CHPX FKPs.
#[derive(Debug, Clone, Copy)]
struct FcSkipRange {
    start: u32,
    end: u32,
}

/// `[fc_start, fc_end)` paragraph table flags from PAPX FKPs.
#[derive(Debug, Clone, Copy)]
struct FcParaRange {
    start: u32,
    end: u32,
    flags: WordParaFlags,
}

fn extract_word_text(
    word_doc: &[u8],
    archive: &CfbArchive,
    table_name: &str,
    limit: usize,
) -> Result<WordExtracted, ReflowError> {
    // Parse variable-length FIB sections (`FibBase` = 32 bytes).
    let mut pos = 32_usize;
    let csw = usize::from(u16_le(word_doc, pos).unwrap_or(0));
    pos = pos.saturating_add(2).saturating_add(csw.saturating_mul(2));
    let cslw = usize::from(u16_le(word_doc, pos).unwrap_or(0));
    let rg_lw_start = pos.saturating_add(2);
    let ccp_text = if cslw > 3 {
        u32_le(word_doc, rg_lw_start + 12).unwrap_or(0) as usize
    } else {
        0
    };
    pos = rg_lw_start.saturating_add(cslw.saturating_mul(4));
    let cb_rg_fclcb = usize::from(u16_le(word_doc, pos).unwrap_or(0));
    let rg_fclcb_start = pos.saturating_add(2);

    // `fcClx` / `lcbClx` is entry index 33 in `FibRgFcLcb97`.
    // Entry 12 is `PlcBteChpx` (character properties); entry 13 is `PlcBtePapx` (paragraph properties).
    if cb_rg_fclcb > 33
        && let (Some(fc_clx), Some(lcb_clx)) = (
            u32_le(word_doc, rg_fclcb_start + 33 * 8),
            u32_le(word_doc, rg_fclcb_start + 33 * 8 + 4),
        )
        && lcb_clx > 0
        && let Ok(table) = archive.read(table_name, limit)
    {
        let chpx_skips = if let (Some(fc), Some(lcb)) = (
            u32_le(word_doc, rg_fclcb_start + 12 * 8),
            u32_le(word_doc, rg_fclcb_start + 12 * 8 + 4),
        ) && lcb >= 12
            && let Some(plc) = table.get(fc as usize..(fc as usize).saturating_add(lcb as usize))
        {
            parse_word_chpx_skips(word_doc, plc)
        } else {
            Vec::new()
        };

        let papx_ranges = if let (Some(fc), Some(lcb)) = (
            u32_le(word_doc, rg_fclcb_start + 13 * 8),
            u32_le(word_doc, rg_fclcb_start + 13 * 8 + 4),
        ) && lcb >= 12
            && let Some(plc) = table.get(fc as usize..(fc as usize).saturating_add(lcb as usize))
        {
            parse_word_papx_ranges(word_doc, plc)
        } else {
            Vec::new()
        };

        let start = fc_clx as usize;
        let end = start.saturating_add(lcb_clx as usize);
        if let Some(clx) = table.get(start..end) {
            let mut extracted =
                parse_word_clx(word_doc, clx, limit, ccp_text, &chpx_skips, &papx_ranges)?;
            if ccp_text > 0 && extracted.text.chars().count() > ccp_text {
                extracted.text = extracted.text.chars().take(ccp_text).collect();
                extracted.para_flags.truncate(ccp_text);
            }
            return Ok(extracted);
        }
    }

    // Fallback for minimal pre-97 `.doc` streams without `Clx`: read text at `fcMin..fcMac`.
    let fc_min = u32_le(word_doc, 0x0018).unwrap_or(0) as usize;
    let fc_mac = u32_le(word_doc, 0x001C).unwrap_or(0) as usize;
    if fc_mac > fc_min && fc_mac <= word_doc.len() {
        return Ok(WordExtracted {
            text: decode(&word_doc[fc_min..fc_mac], Encoding::Windows1252),
            para_flags: Vec::new(),
        });
    }
    Err(ReflowError::Corrupt(
        "WordDocument missing piece table and text range",
    ))
}

fn scan_grpprl_chpx_deleted_or_hidden(grpprl: &[u8]) -> bool {
    let mut at = 0_usize;
    while at + 2 <= grpprl.len() {
        let sprm = u16_le(grpprl, at).unwrap_or(0);
        let op_len = sprm_operand_len(sprm, &grpprl[at + 2..]);
        let next = at.saturating_add(2).saturating_add(op_len);
        if next > grpprl.len() {
            break;
        }
        let operand = &grpprl[at + 2..next];
        // `sprmCFRMarkDel` (0x0800) or `sprmCFVanish` (0x0802): non-zero byte skips text.
        if matches!(sprm, 0x0800 | 0x0802) && operand.first().copied().unwrap_or(0) != 0 {
            return true;
        }
        at = next;
    }
    false
}

fn scan_grpprl_papx_table_flags(grpprl: &[u8]) -> WordParaFlags {
    let mut flags = WordParaFlags::default();
    let mut at = 0_usize;
    while at + 2 <= grpprl.len() {
        let sprm = u16_le(grpprl, at).unwrap_or(0);
        let op_len = sprm_operand_len(sprm, &grpprl[at + 2..]);
        let next = at.saturating_add(2).saturating_add(op_len);
        if next > grpprl.len() {
            break;
        }
        let operand = &grpprl[at + 2..next];
        match sprm {
            // `sprmPFInTable` (0x2416) / `sprmPFInnerTableCell` (0x244B)
            0x2416 | 0x244B => {
                flags.in_table = operand.first().copied().unwrap_or(0) != 0;
            }
            // `sprmPFTtp` (0x2417) / `sprmPFInnerTtp` (0x244C)
            0x2417 | 0x244C => {
                flags.is_ttp = operand.first().copied().unwrap_or(0) != 0;
            }
            // `sprmPTableDepth` (0x6649)
            0x6649 if operand.len() >= 4 => {
                let depth = u32::from_le_bytes([operand[0], operand[1], operand[2], operand[3]]);
                if depth >= 1 {
                    flags.in_table = true;
                }
            }
            _ => {}
        }
        at = next;
    }
    flags
}

fn sprm_operand_len(sprm: u16, rest: &[u8]) -> usize {
    match (sprm >> 13) & 0x07 {
        0 | 1 => 1,
        2 | 4 | 5 => 2,
        3 => 4,
        7 => 3,
        6 => {
            if sprm == 0xD608 {
                // `sprmTDefTable`: 2-byte length + 1.
                u16_le(rest, 0).map_or(rest.len(), |n| usize::from(n).saturating_add(1))
            } else {
                rest.first()
                    .map_or(rest.len(), |&len| usize::from(len).saturating_add(1))
            }
        }
        _ => 1,
    }
}

fn parse_word_chpx_skips(word_doc: &[u8], plc: &[u8]) -> Vec<FcSkipRange> {
    let mut skips = Vec::new();
    if plc.len() < 12 {
        return skips;
    }
    let n = (plc.len() - 4) / 8;
    let pn_base = (n + 1) * 4;
    for i in 0..n.min(4096) {
        let pn = u32_le(plc, pn_base + i * 4).unwrap_or(0) & 0x003F_FFFF;
        let fkp_off = (pn as usize).saturating_mul(512);
        let Some(fkp) = word_doc.get(fkp_off..fkp_off.saturating_add(512)) else {
            continue;
        };
        let crun = usize::from(fkp[511]);
        if crun == 0 || (crun + 1) * 4 + crun > 511 {
            continue;
        }
        let rgb_base = (crun + 1) * 4;
        for r in 0..crun {
            let fc0 = u32_le(fkp, r * 4).unwrap_or(0);
            let fc1 = u32_le(fkp, (r + 1) * 4).unwrap_or(fc0);
            let b_off = usize::from(fkp[rgb_base + r]) * 2;
            if b_off == 0 || b_off >= 511 {
                continue;
            }
            let cb = usize::from(fkp[b_off]);
            if let Some(grpprl) = fkp.get(b_off + 1..b_off + 1 + cb)
                && scan_grpprl_chpx_deleted_or_hidden(grpprl)
                && fc1 > fc0
            {
                skips.push(FcSkipRange {
                    start: fc0,
                    end: fc1,
                });
            }
        }
    }
    skips.sort_by_key(|r| r.start);
    skips
}

fn parse_word_papx_ranges(word_doc: &[u8], plc: &[u8]) -> Vec<FcParaRange> {
    let mut ranges = Vec::new();
    if plc.len() < 12 {
        return ranges;
    }
    let n = (plc.len() - 4) / 8;
    let pn_base = (n + 1) * 4;
    for i in 0..n.min(4096) {
        let pn = u32_le(plc, pn_base + i * 4).unwrap_or(0) & 0x003F_FFFF;
        let fkp_off = (pn as usize).saturating_mul(512);
        let Some(fkp) = word_doc.get(fkp_off..fkp_off.saturating_add(512)) else {
            continue;
        };
        let crun = usize::from(fkp[511]);
        if crun == 0 || (crun + 1) * 4 + crun * 13 > 511 {
            continue;
        }
        let bx_base = (crun + 1) * 4;
        for r in 0..crun {
            let fc0 = u32_le(fkp, r * 4).unwrap_or(0);
            let fc1 = u32_le(fkp, (r + 1) * 4).unwrap_or(fc0);
            let b_off = usize::from(fkp[bx_base + r * 13]) * 2;
            if b_off == 0 || b_off + 3 >= 511 {
                continue;
            }
            let cb = usize::from(fkp[b_off]);
            let grpprl = if cb == 0 {
                let cb_words = usize::from(fkp[b_off + 1]);
                let total = cb_words.saturating_mul(2);
                total
                    .checked_sub(2)
                    .and_then(|g_len| fkp.get(b_off + 4..b_off + 4 + g_len))
            } else {
                let total = cb.saturating_mul(2);
                total
                    .checked_sub(3)
                    .and_then(|g_len| fkp.get(b_off + 3..b_off + 3 + g_len))
            };
            if let Some(grpprl) = grpprl {
                let flags = scan_grpprl_papx_table_flags(grpprl);
                if (flags.in_table || flags.is_ttp) && fc1 > fc0 {
                    ranges.push(FcParaRange {
                        start: fc0,
                        end: fc1,
                        flags,
                    });
                }
            }
        }
    }
    ranges.sort_by_key(|r| r.start);
    ranges
}

fn is_fc_skipped(skips: &[FcSkipRange], fc: u32) -> bool {
    if skips.is_empty() {
        return false;
    }
    let idx = skips.partition_point(|r| r.end <= fc);
    skips.get(idx).is_some_and(|r| fc >= r.start && fc < r.end)
}

fn papx_flags_at(ranges: &[FcParaRange], fc: u32) -> WordParaFlags {
    if ranges.is_empty() {
        return WordParaFlags::default();
    }
    let idx = ranges.partition_point(|r| r.end <= fc);
    ranges
        .get(idx)
        .filter(|r| fc >= r.start && fc < r.end)
        .map_or(WordParaFlags::default(), |r| r.flags)
}

fn parse_word_clx(
    word_doc: &[u8],
    clx: &[u8],
    limit: usize,
    ccp_text: usize,
    chpx_skips: &[FcSkipRange],
    papx_ranges: &[FcParaRange],
) -> Result<WordExtracted, ReflowError> {
    let has_papx = !papx_ranges.is_empty();
    let mut at = 0_usize;
    while at < clx.len() {
        match clx[at] {
            0x01 => {
                // `Prc`: 1-byte tag + 2-byte `cbGrpprl` + payload.
                let Some(cb) = u16_le(clx, at + 1) else {
                    break;
                };
                at = at.saturating_add(3 + usize::from(cb));
            }
            0x02 => {
                // `Pcdt`: 1-byte tag + 4-byte `lcb` + `PlcPcd`.
                let lcb =
                    u32_le(clx, at + 1).ok_or(ReflowError::Corrupt("truncated Pcdt"))? as usize;
                let plc = clx
                    .get(at + 5..at + 5 + lcb)
                    .ok_or(ReflowError::Corrupt("PlcPcd out of bounds"))?;
                if plc.len() < 16 {
                    return Ok(WordExtracted {
                        text: String::new(),
                        para_flags: Vec::new(),
                    });
                }
                let n = (plc.len() - 4) / 12;
                let pcd_base = (n + 1) * 4;
                let mut out = String::new();
                let mut para_flags = Vec::new();
                let mut cp = 0_usize;
                let mut utf16_buf: Vec<u8> = Vec::new();
                let mut utf16_flags: Vec<WordParaFlags> = Vec::new();

                let flush_utf16 =
                    |utf16_buf: &mut Vec<u8>,
                     utf16_flags: &mut Vec<WordParaFlags>,
                     out: &mut String,
                     para_flags: &mut Vec<WordParaFlags>| {
                        if utf16_buf.is_empty() {
                            return;
                        }
                        let decoded = decode(utf16_buf, Encoding::Utf16Le);
                        if has_papx {
                            let mut unit_idx = 0_usize;
                            for ch in decoded.chars() {
                                let pf = utf16_flags.get(unit_idx).copied().unwrap_or_default();
                                para_flags.push(pf);
                                unit_idx += ch.len_utf16();
                            }
                        }
                        out.push_str(&decoded);
                        utf16_buf.clear();
                        utf16_flags.clear();
                    };

                for i in 0..n {
                    if ccp_text > 0 && cp >= ccp_text {
                        break;
                    }
                    let cp0 = u32_le(plc, i * 4).unwrap_or(0);
                    let cp1 = u32_le(plc, (i + 1) * 4).unwrap_or(cp0);
                    let mut piece_cps = cp1.saturating_sub(cp0) as usize;
                    if ccp_text > 0 {
                        piece_cps = piece_cps.min(ccp_text.saturating_sub(cp));
                    }
                    let fc_raw = u32_le(plc, pcd_base + i * 8 + 2).unwrap_or(0);
                    let compressed = (fc_raw & 0x4000_0000) != 0;
                    if out.len().saturating_add(piece_cps) > limit {
                        return Err(ReflowError::LimitExceeded("Word piece table text"));
                    }
                    if compressed {
                        let byte_off = ((fc_raw & !0x4000_0000) / 2) as usize;
                        if let Some(slice) =
                            word_doc.get(byte_off..byte_off.saturating_add(piece_cps))
                        {
                            for (k, &byte) in slice.iter().enumerate() {
                                let fc = (byte_off + k) as u32;
                                if is_fc_skipped(chpx_skips, fc) {
                                    continue;
                                }
                                let decoded = decode(&[byte], Encoding::Windows1252);
                                let pf = papx_flags_at(papx_ranges, fc);
                                for ch in decoded.chars() {
                                    out.push(ch);
                                    if has_papx {
                                        para_flags.push(pf);
                                    }
                                }
                            }
                        }
                    } else {
                        let byte_off = fc_raw as usize;
                        let byte_len = piece_cps.saturating_mul(2);
                        if let Some(slice) =
                            word_doc.get(byte_off..byte_off.saturating_add(byte_len))
                        {
                            for (k, pair) in slice.as_chunks::<2>().0.iter().enumerate() {
                                let fc = (byte_off + k * 2) as u32;
                                if is_fc_skipped(chpx_skips, fc) {
                                    flush_utf16(
                                        &mut utf16_buf,
                                        &mut utf16_flags,
                                        &mut out,
                                        &mut para_flags,
                                    );
                                    continue;
                                }
                                utf16_buf.extend_from_slice(pair);
                                if has_papx {
                                    utf16_flags.push(papx_flags_at(papx_ranges, fc));
                                }
                            }
                            flush_utf16(
                                &mut utf16_buf,
                                &mut utf16_flags,
                                &mut out,
                                &mut para_flags,
                            );
                        }
                    }
                    cp = cp.saturating_add(piece_cps);
                }
                return Ok(WordExtracted {
                    text: out,
                    para_flags,
                });
            }
            _ => break,
        }
    }
    Err(ReflowError::Corrupt("Word Clx missing Pcdt piece table"))
}

fn word_text_to_html(text: &str, para_flags: &[WordParaFlags]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let has_papx = para_flags.len() == chars.len();
    let mut out = String::with_capacity(text.len() + 64);
    let mut para = String::new();
    let mut row_cells: Vec<String> = Vec::new();
    let mut in_table = false;
    let mut in_field_code = false;
    let mut emitted_cells = 0_usize;

    let flush_para = |para: &mut String, out: &mut String, in_table: &mut bool| {
        if *in_table {
            out.push_str("</table>");
            *in_table = false;
        }
        if !para.is_empty() {
            out.push_str("<p>");
            out.push_str(para);
            out.push_str("</p>");
            para.clear();
        }
    };

    let mut idx = 0_usize;
    while idx < chars.len() {
        if out.len().saturating_add(para.len()) >= MAX_CHAPTER_HTML_BYTES {
            break;
        }
        let ch = chars[idx];
        let pf = if has_papx {
            para_flags[idx]
        } else {
            WordParaFlags::default()
        };
        idx += 1;

        match ch {
            '\u{0013}' => in_field_code = true,
            '\u{0014}' | '\u{0015}' => in_field_code = false,
            _ if in_field_code => {}
            '\u{0007}' => {
                // End-of-row when PAPX marks `fTtp`, or (without PAPX) double `0x07` after cells.
                let is_row_end = if has_papx {
                    pf.is_ttp
                } else {
                    para.is_empty()
                        && !row_cells.is_empty()
                        && !matches!(chars.get(idx), Some('\u{0007}'))
                };
                if is_row_end {
                    if !para.is_empty() && row_cells.len() < MAX_COLS {
                        row_cells.push(std::mem::take(&mut para));
                    } else {
                        para.clear();
                    }
                    if !row_cells.is_empty() && emitted_cells < MAX_CELLS {
                        if !in_table {
                            out.push_str("<table>");
                            in_table = true;
                        }
                        out.push_str("<tr>");
                        for cell in row_cells.drain(..) {
                            if emitted_cells >= MAX_CELLS {
                                break;
                            }
                            emitted_cells += 1;
                            let _ = write!(out, "<td>{cell}</td>");
                        }
                        out.push_str("</tr>");
                    } else {
                        row_cells.clear();
                    }
                } else if row_cells.len() < MAX_COLS {
                    row_cells.push(std::mem::take(&mut para));
                } else {
                    para.clear();
                }
            }
            '\r' => {
                if chars.get(idx) == Some(&'\n') {
                    idx += 1;
                }
                // Inside a table cell, paragraph breaks become `<br/>` instead of closing `<table>`.
                let in_cell = if has_papx {
                    pf.in_table
                } else {
                    let next_cell_end =
                        chars[idx..].iter().take(512).position(|&c| c == '\u{0007}');
                    let next_para_end = chars[idx..].iter().take(512).position(|&c| c == '\r');
                    (in_table || !row_cells.is_empty())
                        && next_cell_end.is_some_and(|ce| next_para_end.is_none_or(|pe| ce < pe))
                };
                if in_cell {
                    if !para.is_empty() {
                        para.push_str("<br/>");
                    }
                } else {
                    flush_para(&mut para, &mut out, &mut in_table);
                }
            }
            '\u{000B}' => para.push_str("<br/>"),
            '\u{000C}' => {
                flush_para(&mut para, &mut out, &mut in_table);
                out.push_str("<div class=\"page-break\"></div>");
            }
            c if c.is_control() && c != '\t' => {}
            c => {
                let mut buf = [0_u8; 4];
                push_text(&mut para, c.encode_utf8(&mut buf));
            }
        }
    }
    if !row_cells.is_empty() && emitted_cells < MAX_CELLS {
        if !in_table {
            out.push_str("<table>");
            in_table = true;
        }
        out.push_str("<tr>");
        for cell in row_cells {
            if emitted_cells >= MAX_CELLS {
                break;
            }
            emitted_cells += 1;
            let _ = write!(out, "<td>{cell}</td>");
        }
        out.push_str("</tr>");
    }
    flush_para(&mut para, &mut out, &mut in_table);
    if out.is_empty() {
        out.push_str("<p></p>");
    }
    out
}

// ===========================================================================
// 4. Legacy Binary Microsoft Excel (`.xls` / `CFB` / `BIFF8`)
// ===========================================================================

/// Opens a legacy binary Microsoft Excel workbook (`.xls`, `CFB` / `BIFF8`).
///
/// Parses `BOF`, `BOUNDSHEET`, `SST` + `CONTINUE`, `LABELSST`, `LABEL`, `NUMBER`, `RK`, `MULRK`,
/// `BOOLERR`, `FORMULA`, and `EOF` records and renders each worksheet as an `XHTML` table chapter
/// inside a paginated [`Book`].
///
/// # Errors
///
/// Returns [`ReflowError::Encrypted`] if a `FILEPASS` record is present, [`ReflowError::Archive`]
/// if the `CFB` archive is damaged, or [`ReflowError::Corrupt`] if no workbook stream exists.
pub fn open_legacy_xls(
    data: Arc<[u8]>,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let archive = CfbArchive::new(data)?;
    let limit = options.limits.max_decoded_stream;
    let (stream, is_book_stream) = match archive.read("Workbook", limit) {
        Ok(s) => (s, false),
        Err(_) => (archive.read("Book", limit).map_err(map_cfb_err)?, true),
    };

    let sheets = parse_biff_workbook(
        &stream,
        is_book_stream,
        options.office.include_hidden,
        limit,
        &options.diagnostics,
    )?;
    if sheets.is_empty() {
        return Err(ReflowError::Corrupt("XLS workbook contains no worksheets"));
    }

    let mut chapters = Vec::with_capacity(sheets.len());
    for (idx, sheet) in sheets.iter().enumerate() {
        // Workbooks often have unused sheets, which would only give blank pages.
        if sheet.cells.is_empty() && sheets.iter().any(|sheet| !sheet.cells.is_empty()) {
            continue;
        }
        let mut body = String::new();
        body.push_str("<h2 class=\"sheet-title\">");
        push_text(&mut body, &sheet.name);
        body.push_str("</h2>");

        let page_css = if sheet.cells.is_empty() {
            body.push_str("<p></p>");
            plan_sheet_layout(
                &[],
                &[],
                &sheet.print_setup,
                9.5,
                &sheet.name,
                &options.diagnostics,
            )
            .page_css()
        } else {
            // Render populated rows (collapsing empty row gaps > 32 rows) and paginate wide sheets
            // across horizontal column bands so 100% of columns fit cleanly inside page bounds.
            let mut populated_rows: Vec<usize> = sheet.cells.keys().map(|(r, _)| *r).collect();
            populated_rows.dedup();
            let max_c = sheet
                .cells
                .keys()
                .map(|(_, c)| *c)
                .max()
                .unwrap_or(0)
                .min(MAX_COLS - 1);

            let visible_cols: Vec<usize> = (0..=max_c)
                .filter(|c| options.office.include_hidden || !sheet.hidden_cols.contains(c))
                .collect();

            let mut rendered_rows: Vec<usize> = Vec::new();
            let mut prev_r: Option<usize> = None;
            for r in populated_rows {
                if let Some(pr) = prev_r {
                    let gap = r.saturating_sub(pr + 1).min(32);
                    for g in 1..=gap {
                        rendered_rows.push(pr + g);
                    }
                } else {
                    let lead = r.min(32);
                    for g in 0..lead {
                        rendered_rows.push(g);
                    }
                }
                rendered_rows.push(r);
                prev_r = Some(r);
            }

            let mut col_max_chars = vec![0_usize; visible_cols.len()];
            for (&(_, c), val) in &sheet.cells {
                if let Ok(vi) = visible_cols.binary_search(&c) {
                    let max_line = val.lines().map(|l| l.chars().count()).max().unwrap_or(0);
                    col_max_chars[vi] = col_max_chars[vi].max(max_line);
                }
            }
            let natural_widths: Vec<f32> = visible_cols
                .iter()
                .enumerate()
                .map(|(vi, &raw_c)| {
                    estimate_col_width_pt(
                        sheet.col_widths_pt.get(&raw_c).copied(),
                        col_max_chars[vi],
                    )
                })
                .collect();

            let plan = plan_sheet_layout(
                &natural_widths,
                &[],
                &sheet.print_setup,
                9.5,
                &sheet.name,
                &options.diagnostics,
            );

            let mut emitted_cells = 0_usize;
            let mut truncated_emit = false;
            for (band_idx, band) in plan.bands.iter().enumerate() {
                if emitted_cells >= MAX_CELLS || body.len() >= MAX_CHAPTER_HTML_BYTES {
                    truncated_emit = true;
                    break;
                }
                if band_idx > 0 {
                    let first_raw = visible_cols[band.first_own_vis];
                    let last_raw = visible_cols[band.last_own_vis];
                    let range_lbl = column_range_label(first_raw, last_raw);
                    body.push_str("<div class=\"sheet-band-cont\"><h3 class=\"sheet-band-title\">");
                    push_text(&mut body, &format!("{} ({range_lbl})", sheet.name));
                    body.push_str("</h3>");
                }
                let _ = write!(
                    body,
                    "<table class=\"sheet\" style=\"width:{};\"><colgroup>",
                    Pt(band.table_width_pt())
                );
                for &w in &band.widths_pt {
                    let _ = write!(body, "<col style=\"width:{};\"/>", Pt(w));
                }
                body.push_str("</colgroup><tbody>");
                for &r in &rendered_rows {
                    if emitted_cells >= MAX_CELLS || body.len() >= MAX_CHAPTER_HTML_BYTES {
                        truncated_emit = true;
                        break;
                    }
                    body.push_str("<tr>");
                    for (bi, &vi) in band.vis_indices.iter().enumerate() {
                        if emitted_cells >= MAX_CELLS || body.len() >= MAX_CHAPTER_HTML_BYTES {
                            truncated_emit = true;
                            break;
                        }
                        emitted_cells += 1;
                        let c = visible_cols[vi];
                        if let Some(val) = sheet.cells.get(&(r, c)) {
                            let is_num = is_short_numeric_cell(val);
                            if is_num {
                                body.push_str(
                                    "<td style=\"text-align:right;white-space:nowrap;\">",
                                );
                            } else {
                                body.push_str("<td>");
                            }
                            let empty_after = if is_num {
                                0
                            } else {
                                band.vis_indices[bi + 1..]
                                    .iter()
                                    .take_while(|&&next| {
                                        sheet
                                            .cells
                                            .get(&(r, visible_cols[next]))
                                            .is_none_or(|text| text.trim().is_empty())
                                    })
                                    .count()
                            };
                            if empty_after > 0 {
                                let mut text = String::new();
                                push_text(&mut text, val);
                                let widths = &band.widths_pt[bi..=bi + empty_after];
                                push_run_over(&mut body, widths, &text);
                            } else {
                                push_text(&mut body, val);
                            }
                        } else {
                            body.push_str("<td>");
                        }
                        body.push_str("</td>");
                    }
                    body.push_str("</tr>");
                }
                body.push_str("</tbody></table>");
                if band_idx > 0 {
                    body.push_str("</div>");
                }
            }
            if truncated_emit {
                options.diagnostics.warn(format!(
                    "xls sheet '{}': truncated emitted cells or HTML bytes at safety limit",
                    sheet.name
                ));
            }
            plan.page_css()
        };
        let html = markup::document(&sheet.name, None, "", &body);
        let mut source = HtmlSource::xhtml(html, format!("xls/sheet_{idx}.xhtml"));
        source.css.push(LEGACY_XLS_STYLE.to_owned());
        source.css.push(page_css);
        source.page = PageSizing::Document;
        chapters.push(Chapter::new(source));
    }

    let book = Book::builder(DocumentFormat::Xls)
        .chapters(chapters)
        .build(options);
    Ok(Arc::new(book))
}

struct XlsSheet {
    name: String,
    cells: BTreeMap<(usize, usize), Arc<str>>,
    col_widths_pt: HashMap<usize, f32>,
    hidden_cols: HashSet<usize>,
    print_setup: SheetPrintSetup,
}

struct BiffWorksheetData {
    cells: BTreeMap<(usize, usize), Arc<str>>,
    col_widths_pt: HashMap<usize, f32>,
    hidden_cols: HashSet<usize>,
    print_setup: SheetPrintSetup,
}

struct BoundSheetInfo {
    name: String,
    offset: usize,
    hidden: bool,
    sheet_type: u8,
}

#[derive(Default)]
struct BiffFormatTable {
    is_biff8: bool,
    date_1904: bool,
    formats: HashMap<u16, String>,
    xf_num_fmts: Vec<u16>,
}

impl BiffFormatTable {
    fn format_number(&self, num: f64, xf_idx: usize) -> String {
        let num_fmt_id = self.xf_num_fmts.get(xf_idx).copied().unwrap_or(0);
        if num_fmt_id == 0 {
            return format_xls_number(num);
        }
        if let Some(custom) = self.formats.get(&num_fmt_id) {
            return super::xlsx::format_excel_number(num, custom, self.date_1904);
        }
        if let Some(builtin) = builtin_xls_format(num_fmt_id) {
            return super::xlsx::format_excel_number(num, builtin, self.date_1904);
        }
        format_xls_number(num)
    }
}

const fn builtin_xls_format(id: u16) -> Option<&'static str> {
    match id {
        1 => Some("0"),
        2 => Some("0.00"),
        3 => Some("#,##0"),
        4 => Some("#,##0.00"),
        9 => Some("0%"),
        10 => Some("0.00%"),
        11 => Some("0.00E+00"),
        12 => Some("# ?/?"),
        13 => Some("# ??/??"),
        14 => Some("yyyy-mm-dd"),
        15 => Some("d-mmm-yy"),
        16 => Some("d-mmm"),
        17 => Some("mmm-yy"),
        18 => Some("h:mm AM/PM"),
        19 => Some("h:mm:ss AM/PM"),
        20 => Some("h:mm"),
        21 => Some("h:mm:ss"),
        22 => Some("yyyy-mm-dd h:mm"),
        37 => Some("#,##0;(#,##0)"),
        38 => Some("#,##0;[Red](#,##0)"),
        39 => Some("#,##0.00;(#,##0.00)"),
        40 => Some("#,##0.00;[Red](#,##0.00)"),
        45 => Some("mm:ss"),
        46 => Some("[h]:mm:ss"),
        47 => Some("mm:ss.0"),
        48 => Some("##0.0E+0"),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct BiffRecord<'a> {
    id: u16,
    payload: &'a [u8],
}

fn iter_biff_records(stream: &[u8], start: usize) -> Vec<BiffRecord<'_>> {
    let mut records = Vec::new();
    let mut at = start;
    while at + 4 <= stream.len() {
        let id = u16_le(stream, at).unwrap_or(0);
        let len = usize::from(u16_le(stream, at + 2).unwrap_or(0));
        let end = at + 4 + len;
        if end > stream.len() {
            break;
        }
        records.push(BiffRecord {
            id,
            payload: &stream[at + 4..end],
        });
        at = end;
    }
    records
}

fn parse_biff_workbook(
    stream: &[u8],
    is_book_stream: bool,
    include_hidden: bool,
    limit: usize,
    diagnostics: &Diagnostics,
) -> Result<Vec<XlsSheet>, ReflowError> {
    const REC_BOF: u16 = 0x0809;
    const REC_EOF: u16 = 0x000A;
    const REC_DATEMODE: u16 = 0x0022;
    const REC_FILEPASS: u16 = 0x002F;
    const REC_BOUNDSHEET: u16 = 0x0085;
    const REC_XF: u16 = 0x00E0;
    const REC_SST: u16 = 0x00FC;
    const REC_CONTINUE: u16 = 0x003C;
    const REC_FORMAT: u16 = 0x041E;

    let records = iter_biff_records(stream, 0);
    let mut bound_sheets: Vec<BoundSheetInfo> = Vec::new();
    let mut sst: Vec<Arc<str>> = Vec::new();
    let mut total_bytes = 0_usize;
    let mut fmt_table = BiffFormatTable {
        is_biff8: !is_book_stream,
        ..BiffFormatTable::default()
    };

    let mut i = 0;
    let mut bof_depth = 0_usize;
    while i < records.len() {
        let rec = records[i];
        match rec.id {
            REC_FILEPASS => return Err(ReflowError::Encrypted),
            REC_BOF => {
                if bof_depth == 0
                    && let Some(vers) = u16_le(rec.payload, 0)
                    && vers != 0
                {
                    fmt_table.is_biff8 = vers >= 0x0600;
                }
                bof_depth += 1;
            }
            REC_EOF => {
                bof_depth = bof_depth.saturating_sub(1);
                if bof_depth == 0 {
                    break;
                }
            }
            REC_DATEMODE if rec.payload.len() >= 2 => {
                fmt_table.date_1904 = u16_le(rec.payload, 0) == Some(1);
            }
            REC_FORMAT if rec.payload.len() >= 4 => {
                let ifmt = u16_le(rec.payload, 0).unwrap_or(0);
                let fmt_str = if fmt_table.is_biff8 && rec.payload.len() >= 5 {
                    let cch = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                    let flags = rec.payload[4];
                    decode_biff8_chars(&rec.payload[5..], cch, (flags & 1) != 0)
                } else {
                    let cch = usize::from(rec.payload[2]);
                    decode_biff8_chars(&rec.payload[3..], cch, false)
                };
                if !fmt_str.is_empty() {
                    fmt_table.formats.insert(ifmt, fmt_str);
                }
            }
            REC_XF if rec.payload.len() >= 4 => {
                let ifmt = u16_le(rec.payload, 2).unwrap_or(0);
                fmt_table.xf_num_fmts.push(ifmt);
            }
            REC_BOUNDSHEET if rec.payload.len() >= 7 && bound_sheets.len() < MAX_SHEETS => {
                let offset = u32_le(rec.payload, 0).unwrap_or(0) as usize;
                let visibility = rec.payload[4] & 0x03;
                let sheet_type = rec.payload[5];
                let cch = usize::from(rec.payload[6]);
                let name = if fmt_table.is_biff8 && rec.payload.len() >= 8 {
                    let flags = rec.payload[7];
                    decode_biff8_chars(&rec.payload[8..], cch, (flags & 1) != 0)
                } else {
                    decode_biff8_chars(&rec.payload[7..], cch, false)
                };
                bound_sheets.push(BoundSheetInfo {
                    name,
                    offset,
                    hidden: visibility != 0,
                    sheet_type,
                });
            }
            REC_SST => {
                let mut chunks = vec![rec.payload];
                while i + 1 < records.len() && records[i + 1].id == REC_CONTINUE {
                    i += 1;
                    chunks.push(records[i].payload);
                }
                sst = parse_biff8_sst(&chunks, limit, &mut total_bytes)?;
            }
            _ => {}
        }
        i += 1;
    }

    let mut out = Vec::new();
    if bound_sheets.is_empty() {
        let ws = parse_biff_worksheet(
            stream,
            0,
            &sst,
            &fmt_table,
            "Sheet1",
            limit,
            &mut total_bytes,
            diagnostics,
        )?;
        out.push(XlsSheet {
            name: "Sheet1".to_owned(),
            cells: ws.cells,
            col_widths_pt: ws.col_widths_pt,
            hidden_cols: ws.hidden_cols,
            print_setup: ws.print_setup,
        });
        return Ok(out);
    }

    let mut seen_offsets: HashSet<usize> = HashSet::new();
    for info in bound_sheets {
        if info.sheet_type != 0 || (info.hidden && !include_hidden) {
            continue;
        }
        if info.offset >= stream.len() || !seen_offsets.insert(info.offset) {
            continue;
        }
        let sheet_name = if info.name.is_empty() {
            format!("Sheet{}", out.len() + 1)
        } else {
            info.name
        };
        let ws = parse_biff_worksheet(
            stream,
            info.offset,
            &sst,
            &fmt_table,
            &sheet_name,
            limit,
            &mut total_bytes,
            diagnostics,
        )?;
        out.push(XlsSheet {
            name: sheet_name,
            cells: ws.cells,
            col_widths_pt: ws.col_widths_pt,
            hidden_cols: ws.hidden_cols,
            print_setup: ws.print_setup,
        });
    }
    Ok(out)
}

#[expect(
    clippy::too_many_arguments,
    reason = "BIFF worksheet stream decoding state and resource limits"
)]
fn parse_biff_worksheet(
    stream: &[u8],
    start: usize,
    sst: &[Arc<str>],
    fmt_table: &BiffFormatTable,
    sheet_name: &str,
    limit: usize,
    total_bytes: &mut usize,
    diagnostics: &Diagnostics,
) -> Result<BiffWorksheetData, ReflowError> {
    const REC_BOF: u16 = 0x0809;
    const REC_EOF: u16 = 0x000A;
    const REC_FORMULA: u16 = 0x0006;
    const REC_LEFTMARGIN: u16 = 0x0026;
    const REC_RIGHTMARGIN: u16 = 0x0027;
    const REC_COLINFO: u16 = 0x007D;
    const REC_WSBOOL: u16 = 0x0081;
    const REC_SETUP: u16 = 0x00A1;
    const REC_STRING: u16 = 0x0207;
    const REC_MULRK: u16 = 0x00BD;
    const REC_LABELSST: u16 = 0x00FD;
    const REC_NUMBER: u16 = 0x0203;
    const REC_LABEL: u16 = 0x0204;
    const REC_BOOLERR: u16 = 0x0205;
    const REC_RK: u16 = 0x027E;
    const CELL_ENTRY_OVERHEAD: usize = 32;

    let records = iter_biff_records(stream, start);
    let mut cells: BTreeMap<(usize, usize), Arc<str>> = BTreeMap::new();
    let mut col_widths_pt: HashMap<usize, f32> = HashMap::new();
    let mut hidden_cols: HashSet<usize> = HashSet::new();
    let mut print_setup = SheetPrintSetup::default();
    let mut left_margin_pt: Option<f32> = None;
    let mut right_margin_pt: Option<f32> = None;
    let mut depth = 0_usize;
    let mut pending_formula_cell: Option<(usize, usize)> = None;
    let mut truncated_rows = 0_usize;
    let mut truncated_cols = false;
    let mut truncated_cells = false;

    let mut charge = |bytes: usize| -> Result<(), ReflowError> {
        *total_bytes = total_bytes.saturating_add(bytes);
        if *total_bytes > limit {
            return Err(ReflowError::LimitExceeded("XLS workbook cells"));
        }
        Ok(())
    };

    for rec in records {
        match rec.id {
            REC_BOF => {
                depth += 1;
                continue;
            }
            REC_EOF => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
                continue;
            }
            REC_WSBOOL if rec.payload.len() >= 2 => {
                let grbit = u16_le(rec.payload, 0).unwrap_or(0);
                if (grbit & 0x0100) != 0 {
                    print_setup.fit_to_page = true;
                }
                continue;
            }
            REC_SETUP if rec.payload.len() >= 12 => {
                let paper = u16_le(rec.payload, 0).unwrap_or(0);
                let scale = u16_le(rec.payload, 2).unwrap_or(0);
                let fit_w = u16_le(rec.payload, 6).unwrap_or(0);
                let fit_h = u16_le(rec.payload, 8).unwrap_or(0);
                let grbit = u16_le(rec.payload, 10).unwrap_or(0);
                let no_pls = (grbit & 0x0004) != 0;
                if !no_pls {
                    if paper > 0 {
                        print_setup.paper_pt = Some(paper_size_pt(u32::from(paper)));
                    }
                    print_setup.orientation = Some(if (grbit & 0x0002) != 0 {
                        SheetOrientation::Portrait
                    } else {
                        SheetOrientation::Landscape
                    });
                    if (10..=400).contains(&scale) {
                        print_setup.scale_pct = Some(u32::from(scale));
                    }
                }
                print_setup.fit_to_width = Some(u32::from(fit_w));
                print_setup.fit_to_height = Some(u32::from(fit_h));
                continue;
            }
            REC_COLINFO if rec.payload.len() >= 10 => {
                let col_first = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col_last = usize::from(u16_le(rec.payload, 2).unwrap_or(0)).min(MAX_COLS - 1);
                let coldx = u16_le(rec.payload, 4).unwrap_or(0);
                let grbit = u16_le(rec.payload, 8).unwrap_or(0);
                let is_hidden = (grbit & 0x0001) != 0;
                let width_pt =
                    (coldx > 0).then(|| (f32::from(coldx) / 256.0 * 5.25).clamp(16.0, 360.0));
                if col_first <= col_last {
                    for c in col_first..=col_last {
                        if is_hidden {
                            hidden_cols.insert(c);
                        } else if let Some(w) = width_pt {
                            col_widths_pt.insert(c, w);
                        }
                    }
                }
                continue;
            }
            REC_LEFTMARGIN if rec.payload.len() >= 8 => {
                let inches = f64::from_le_bytes([
                    rec.payload[0],
                    rec.payload[1],
                    rec.payload[2],
                    rec.payload[3],
                    rec.payload[4],
                    rec.payload[5],
                    rec.payload[6],
                    rec.payload[7],
                ]);
                if inches.is_finite() && inches >= 0.0 {
                    left_margin_pt = Some((inches as f32 * 72.0).clamp(12.0, 72.0));
                }
                continue;
            }
            REC_RIGHTMARGIN if rec.payload.len() >= 8 => {
                let inches = f64::from_le_bytes([
                    rec.payload[0],
                    rec.payload[1],
                    rec.payload[2],
                    rec.payload[3],
                    rec.payload[4],
                    rec.payload[5],
                    rec.payload[6],
                    rec.payload[7],
                ]);
                if inches.is_finite() && inches >= 0.0 {
                    right_margin_pt = Some((inches as f32 * 72.0).clamp(12.0, 72.0));
                }
                continue;
            }
            _ => {}
        }
        if cells.len() >= MAX_CELLS {
            truncated_cells = true;
            continue;
        }
        match rec.id {
            REC_LABELSST if rec.payload.len() >= 10 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let idx = u32_le(rec.payload, 6).unwrap_or(0) as usize;
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else if col >= MAX_COLS {
                    truncated_cols = true;
                } else if let Some(val) = sst.get(idx) {
                    charge(CELL_ENTRY_OVERHEAD)?;
                    cells.insert((row, col), Arc::clone(val));
                }
            }
            REC_LABEL if rec.payload.len() >= 8 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let cch = usize::from(u16_le(rec.payload, 6).unwrap_or(0));
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else if col >= MAX_COLS {
                    truncated_cols = true;
                } else {
                    let val = if fmt_table.is_biff8 && rec.payload.len() >= 9 {
                        let flags = rec.payload[8];
                        decode_biff8_chars(&rec.payload[9..], cch, (flags & 1) != 0)
                    } else {
                        decode_biff8_chars(&rec.payload[8..], cch, false)
                    };
                    charge(CELL_ENTRY_OVERHEAD.saturating_add(val.len()))?;
                    cells.insert((row, col), Arc::from(val));
                }
            }
            REC_NUMBER if rec.payload.len() >= 14 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let xf = usize::from(u16_le(rec.payload, 4).unwrap_or(0));
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else if col >= MAX_COLS {
                    truncated_cols = true;
                } else if let Some(bytes) = rec.payload.get(6..14) {
                    let num = f64::from_le_bytes([
                        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6],
                        bytes[7],
                    ]);
                    let val = fmt_table.format_number(num, xf);
                    charge(CELL_ENTRY_OVERHEAD.saturating_add(val.len()))?;
                    cells.insert((row, col), Arc::from(val));
                }
            }
            REC_RK if rec.payload.len() >= 10 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let xf = usize::from(u16_le(rec.payload, 4).unwrap_or(0));
                let rk = u32_le(rec.payload, 6).unwrap_or(0);
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else if col >= MAX_COLS {
                    truncated_cols = true;
                } else {
                    let val = fmt_table.format_number(decode_rk(rk), xf);
                    charge(CELL_ENTRY_OVERHEAD.saturating_add(val.len()))?;
                    cells.insert((row, col), Arc::from(val));
                }
            }
            REC_MULRK if rec.payload.len() >= 12 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col_first = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let count = (rec.payload.len() - 6) / 6;
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else {
                    for k in 0..count {
                        let col = col_first + k;
                        if col >= MAX_COLS {
                            truncated_cols = true;
                            continue;
                        }
                        if cells.len() >= MAX_CELLS {
                            truncated_cells = true;
                            break;
                        }
                        let xf = usize::from(u16_le(rec.payload, 4 + k * 6).unwrap_or(0));
                        let rk = u32_le(rec.payload, 4 + k * 6 + 2).unwrap_or(0);
                        let val = fmt_table.format_number(decode_rk(rk), xf);
                        charge(CELL_ENTRY_OVERHEAD.saturating_add(val.len()))?;
                        cells.insert((row, col), Arc::from(val));
                    }
                }
            }
            REC_BOOLERR if rec.payload.len() >= 8 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let val = rec.payload[6];
                let is_err = rec.payload[7] != 0;
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else if col >= MAX_COLS {
                    truncated_cols = true;
                } else {
                    let text: &str = if is_err {
                        xls_error_name(val)
                    } else if val != 0 {
                        "TRUE"
                    } else {
                        "FALSE"
                    };
                    charge(CELL_ENTRY_OVERHEAD.saturating_add(text.len()))?;
                    cells.insert((row, col), Arc::from(text));
                }
            }
            REC_FORMULA if rec.payload.len() >= 14 => {
                let row = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                let col = usize::from(u16_le(rec.payload, 2).unwrap_or(0));
                let xf = usize::from(u16_le(rec.payload, 4).unwrap_or(0));
                pending_formula_cell = None;
                if row >= MAX_ROWS {
                    truncated_rows += 1;
                } else if col >= MAX_COLS {
                    truncated_cols = true;
                } else {
                    let res = &rec.payload[6..14];
                    if res[6] == 0xFF && res[7] == 0xFF {
                        match res[0] {
                            0 => pending_formula_cell = Some((row, col)),
                            1 => {
                                let text = if res[2] != 0 { "TRUE" } else { "FALSE" };
                                charge(CELL_ENTRY_OVERHEAD.saturating_add(text.len()))?;
                                cells.insert((row, col), Arc::from(text));
                            }
                            2 => {
                                let text = xls_error_name(res[2]);
                                charge(CELL_ENTRY_OVERHEAD.saturating_add(text.len()))?;
                                cells.insert((row, col), Arc::from(text));
                            }
                            _ => {}
                        }
                    } else {
                        let num = f64::from_le_bytes([
                            res[0], res[1], res[2], res[3], res[4], res[5], res[6], res[7],
                        ]);
                        let val = fmt_table.format_number(num, xf);
                        charge(CELL_ENTRY_OVERHEAD.saturating_add(val.len()))?;
                        cells.insert((row, col), Arc::from(val));
                    }
                }
            }
            REC_STRING if rec.payload.len() >= 2 => {
                if let Some(pos) = pending_formula_cell.take() {
                    let cch = usize::from(u16_le(rec.payload, 0).unwrap_or(0));
                    let val = if fmt_table.is_biff8 && rec.payload.len() >= 3 {
                        let flags = rec.payload[2];
                        decode_biff8_chars(&rec.payload[3..], cch, (flags & 1) != 0)
                    } else {
                        decode_biff8_chars(&rec.payload[2..], cch, false)
                    };
                    charge(CELL_ENTRY_OVERHEAD.saturating_add(val.len()))?;
                    cells.insert(pos, Arc::from(val));
                }
            }
            _ => {}
        }
    }
    if let (Some(l), Some(r)) = (left_margin_pt, right_margin_pt) {
        print_setup.margin_pt = Some((l + r) * 0.5);
    } else if let Some(m) = left_margin_pt.or(right_margin_pt) {
        print_setup.margin_pt = Some(m);
    }
    if truncated_rows > 0 {
        diagnostics.warn(format!(
            "xls sheet '{sheet_name}': truncated {truncated_rows} cell record(s) past row limit {MAX_ROWS}"
        ));
    }
    if truncated_cols {
        diagnostics.warn(format!(
            "xls sheet '{sheet_name}': truncated column(s) exceeding limit {MAX_COLS}"
        ));
    }
    if truncated_cells {
        diagnostics.warn(format!(
            "xls sheet '{sheet_name}': truncated cells exceeding limit {MAX_CELLS}"
        ));
    }
    Ok(BiffWorksheetData {
        cells,
        col_widths_pt,
        hidden_cols,
        print_setup,
    })
}

struct SstCursor<'a> {
    chunks: &'a [&'a [u8]],
    chunk_idx: usize,
    pos: usize,
}

impl<'a> SstCursor<'a> {
    const fn new(chunks: &'a [&'a [u8]]) -> Self {
        Self {
            chunks,
            chunk_idx: 0,
            pos: 0,
        }
    }

    fn current(&self) -> Option<&'a [u8]> {
        self.chunks.get(self.chunk_idx).copied()
    }

    fn advance_chunk_if_end(&mut self) -> bool {
        while let Some(c) = self.current() {
            if self.pos < c.len() {
                return true;
            }
            self.chunk_idx += 1;
            self.pos = 0;
        }
        false
    }

    fn read_u8(&mut self) -> Option<u8> {
        if !self.advance_chunk_if_end() {
            return None;
        }
        let b = self.chunks[self.chunk_idx][self.pos];
        self.pos += 1;
        Some(b)
    }

    fn read_u16(&mut self) -> Option<u16> {
        let lo = self.read_u8()?;
        let hi = self.read_u8()?;
        Some(u16::from_le_bytes([lo, hi]))
    }

    fn read_u32(&mut self) -> Option<u32> {
        let b0 = self.read_u8()?;
        let b1 = self.read_u8()?;
        let b2 = self.read_u8()?;
        let b3 = self.read_u8()?;
        Some(u32::from_le_bytes([b0, b1, b2, b3]))
    }

    fn skip(&mut self, mut count: usize) {
        while count > 0 && self.advance_chunk_if_end() {
            let avail = self.chunks[self.chunk_idx].len() - self.pos;
            let step = avail.min(count);
            self.pos += step;
            count -= step;
        }
    }

    fn read_biff8_string(&mut self) -> Option<String> {
        let cch = usize::from(self.read_u16()?);
        let flags = self.read_u8()?;
        let mut high_byte = (flags & 0x01) != 0;
        let has_ext = (flags & 0x04) != 0;
        let has_rich = (flags & 0x08) != 0;
        let rich_runs = if has_rich {
            usize::from(self.read_u16()?)
        } else {
            0
        };
        let ext_bytes = if has_ext {
            self.read_u32()? as usize
        } else {
            0
        };

        let mut remaining = cch;
        let mut out = String::with_capacity(cch);
        while remaining > 0 {
            if let Some(c) = self.current()
                && self.pos >= c.len()
            {
                self.chunk_idx += 1;
                self.pos = 0;
                // Crossing into a `CONTINUE` record inside string data carries a 1-byte
                // compression flag at byte 0 of the continuation chunk.
                let cont_flag = self.read_u8()?;
                high_byte = (cont_flag & 0x01) != 0;
            }
            let Some(chunk) = self.current() else {
                break;
            };
            let avail_bytes = chunk.len() - self.pos;
            let char_width = if high_byte { 2 } else { 1 };
            let take_chars = (avail_bytes / char_width).min(remaining);
            if take_chars == 0 {
                self.pos = chunk.len();
                continue;
            }
            let take_bytes = take_chars * char_width;
            out.push_str(&decode_biff8_chars(
                &chunk[self.pos..self.pos + take_bytes],
                take_chars,
                high_byte,
            ));
            self.pos += take_bytes;
            remaining -= take_chars;
        }

        self.skip(rich_runs.saturating_mul(4));
        self.skip(ext_bytes);
        Some(out)
    }
}

fn parse_biff8_sst(
    chunks: &[&[u8]],
    limit: usize,
    total_bytes: &mut usize,
) -> Result<Vec<Arc<str>>, ReflowError> {
    let mut cursor = SstCursor::new(chunks);
    let _total = cursor.read_u32();
    let Some(unique) = cursor.read_u32() else {
        return Ok(Vec::new());
    };
    let count = (unique as usize).min(MAX_CELLS);
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let Some(s) = cursor.read_biff8_string() else {
            break;
        };
        *total_bytes = total_bytes.saturating_add(s.len().saturating_add(16));
        if *total_bytes > limit {
            return Err(ReflowError::LimitExceeded("XLS shared string table"));
        }
        out.push(Arc::from(s));
    }
    Ok(out)
}

fn decode_biff8_chars(bytes: &[u8], char_count: usize, utf16: bool) -> String {
    if utf16 {
        let byte_len = char_count.saturating_mul(2).min(bytes.len());
        decode(&bytes[..byte_len], Encoding::Utf16Le)
    } else {
        let byte_len = char_count.min(bytes.len());
        decode(&bytes[..byte_len], Encoding::Windows1252)
    }
}

fn decode_rk(rk: u32) -> f64 {
    let div100 = (rk & 0x01) != 0;
    let is_int = (rk & 0x02) != 0;
    let val = if is_int {
        f64::from((rk as i32) >> 2)
    } else {
        let bits = u64::from(rk & 0xFFFF_FFFC) << 32;
        f64::from_bits(bits)
    };
    if div100 { val / 100.0 } else { val }
}

fn format_xls_number(num: f64) -> String {
    if !num.is_finite() {
        return String::new();
    }
    if (num - num.round()).abs() < 1e-9 && num.abs() < 1e15 {
        format!("{}", num.round() as i64)
    } else {
        format!("{num}")
    }
}

const fn xls_error_name(code: u8) -> &'static str {
    match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        _ => "#ERROR!",
    }
}

// ===========================================================================
// 5. Legacy Binary Microsoft PowerPoint (`.ppt` / `CFB`)
// ===========================================================================

/// Opens a legacy binary Microsoft `PowerPoint` presentation (`.ppt`, `CFB` / `[MS-PPT]`).
///
/// Walks the `PowerPoint Document` record tree (`recVer`, `recInstance`, `recType`), extracting
/// `TextCharsAtom` (`0x0FA0`, `UTF-16LE`) and `TextBytesAtom` (`0x0FA8`, `Windows-1252`) within
/// each `Slide` (`0x03EE`) container and rendering slide chapters into a paginated [`Book`].
///
/// # Errors
///
/// Returns [`ReflowError::Archive`] for unreadable `CFB` containers or [`ReflowError::Corrupt`]
/// if the `PowerPoint Document` stream is missing or empty.
pub fn open_legacy_ppt(
    data: Arc<[u8]>,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let archive = CfbArchive::new(data)?;
    let limit = options.limits.max_decoded_stream;
    let stream = archive
        .read("PowerPoint Document", limit)
        .map_err(map_cfb_err)?;
    if stream.len() < 8 {
        return Err(ReflowError::Corrupt("PowerPoint Document stream too short"));
    }
    let current_user = archive.read("Current User", limit).ok();

    let slides = extract_ppt_slides_full(&stream, current_user.as_deref(), Some(&archive), limit)?;
    if slides.is_empty() {
        return Err(ReflowError::Corrupt(
            "PowerPoint Document contains no readable slides",
        ));
    }

    let mut chapters = Vec::with_capacity(slides.len());
    for (idx, slide) in slides.iter().enumerate() {
        let slide_num = idx + 1;
        let heading = format!("Slide {slide_num}");
        let mut body = format!("<section class=\"slide\"><h2>{heading}</h2>");
        if let Some(hdr) = &slide.header {
            body.push_str("<div class=\"slide-header\">");
            push_text(&mut body, hdr);
            body.push_str("</div>");
        }
        for para in &slide.paragraphs {
            if body.len() >= MAX_CHAPTER_HTML_BYTES {
                break;
            }
            for line in para.split(['\r', '\n', '\u{000B}']) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                body.push_str("<p>");
                push_text(&mut body, trimmed);
                body.push_str("</p>");
            }
        }
        for chart_lines in &slide.chart_blocks {
            if body.len() >= MAX_CHAPTER_HTML_BYTES {
                break;
            }
            if chart_lines.is_empty() {
                continue;
            }
            body.push_str("<div class=\"slide-chart\">");
            for line in chart_lines {
                if body.len() >= MAX_CHAPTER_HTML_BYTES {
                    break;
                }
                body.push_str("<p>");
                push_text(&mut body, line);
                body.push_str("</p>");
            }
            body.push_str("</div>");
        }
        let mut footer_parts: Vec<String> = Vec::new();
        if let Some(dt) = &slide.date {
            footer_parts.push(dt.clone());
        }
        if let Some(ftr) = &slide.footer {
            footer_parts.push(ftr.clone());
        }
        if let Some(num) = slide.slide_number {
            footer_parts.push(num.to_string());
        }
        if !footer_parts.is_empty() {
            body.push_str("<div class=\"slide-footer\">");
            push_text(&mut body, &footer_parts.join(" | "));
            body.push_str("</div>");
        }
        body.push_str("</section>");
        let html = markup::document(&heading, None, "", &body);
        let mut source = HtmlSource::xhtml(html, format!("ppt/slide_{idx}.xhtml"));
        source.css.push(LEGACY_OFFICE_STYLE.to_owned());
        chapters.push(Chapter::new(source));
    }

    let book = Book::builder(DocumentFormat::Ppt)
        .chapters(chapters)
        .build(options);
    Ok(Arc::new(book))
}

#[derive(Debug, Clone, Default)]
struct PptHeadersFooters {
    has_date: bool,
    has_user_date: bool,
    has_slide_number: bool,
    has_header: bool,
    has_footer: bool,
    user_date: Option<String>,
    header: Option<String>,
    footer: Option<String>,
}

impl PptHeadersFooters {
    fn merged_over(&self, base: &Self) -> Self {
        Self {
            has_date: self.has_date,
            has_user_date: self.has_user_date,
            has_slide_number: self.has_slide_number,
            has_header: self.has_header,
            has_footer: self.has_footer,
            user_date: self.user_date.clone().or_else(|| base.user_date.clone()),
            header: self.header.clone().or_else(|| base.header.clone()),
            footer: self.footer.clone().or_else(|| base.footer.clone()),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct PptSlideContent {
    paragraphs: Vec<String>,
    chart_blocks: Vec<Vec<String>>,
    header: Option<String>,
    footer: Option<String>,
    date: Option<String>,
    slide_number: Option<usize>,
}

fn parse_ppt_headers_footers(container_body: &[u8]) -> PptHeadersFooters {
    const RT_HEADERS_FOOTERS_ATOM: u16 = 0x0FDA;
    const RT_CSTRING: u16 = 0x0FBA;

    let mut out = PptHeadersFooters::default();
    let mut at = 0_usize;
    while at + 8 <= container_body.len() {
        let ver_inst = u16_le(container_body, at).unwrap_or(0);
        let rec_inst = ver_inst >> 4;
        let rec_type = u16_le(container_body, at + 2).unwrap_or(0);
        let rec_len = u32_le(container_body, at + 4).unwrap_or(0) as usize;
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > container_body.len() {
            break;
        }
        let body = &container_body[at + 8..end];
        match rec_type {
            RT_HEADERS_FOOTERS_ATOM if body.len() >= 4 => {
                let flags = u16_le(body, 2).unwrap_or(0);
                out.has_date = (flags & 0x0001) != 0;
                out.has_user_date = (flags & 0x0004) != 0;
                out.has_slide_number = (flags & 0x0008) != 0;
                out.has_header = (flags & 0x0010) != 0;
                out.has_footer = (flags & 0x0020) != 0;
            }
            RT_CSTRING => {
                let text = decode(body, Encoding::Utf16Le).trim().to_owned();
                if !text.is_empty() {
                    match rec_inst {
                        0 => out.user_date = Some(text),
                        1 => out.header = Some(text),
                        2 => out.footer = Some(text),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        at = end;
    }
    out
}

fn find_ppt_slide_hf(slice: &[u8]) -> Option<PptHeadersFooters> {
    const RT_HEADERS_FOOTERS: u16 = 0x0FD9;
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_inst = ver_inst >> 4;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        // `recInstance == 0` (per-slide) or `3` (document slide defaults); `4` is notes.
        if rec_ver == 0x0F && rec_type == RT_HEADERS_FOOTERS && (rec_inst == 0 || rec_inst == 3) {
            return Some(parse_ppt_headers_footers(&slice[at + 8..end]));
        }
        at = end;
    }
    None
}

fn ppt_slide_shows_master_objects(slide_body: &[u8]) -> bool {
    const RT_SLIDE_ATOM: u16 = 0x03EF;
    let mut at = 0_usize;
    while at + 8 <= slide_body.len() {
        let rec_type = u16_le(slide_body, at + 2).unwrap_or(0);
        let rec_len = u32_le(slide_body, at + 4).unwrap_or(0) as usize;
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slide_body.len() {
            break;
        }
        if rec_type == RT_SLIDE_ATOM && rec_len >= 22 {
            let slide_flags = u16_le(slide_body, at + 8 + 20).unwrap_or(0xFFFF);
            return (slide_flags & 0x0001) != 0;
        }
        at = end;
    }
    true
}

fn is_ppt_master_boilerplate(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("click to edit master")
        || matches!(
            lower.as_str(),
            "master title"
                | "second level"
                | "third level"
                | "fourth level"
                | "fifth level"
                | "*"
                | "\u{2039}#\u{203a}"
                | "<#>"
                | "\u{2039}date/time\u{203a}"
                | "\u{2039}footer\u{203a}"
                | "\u{2039}header\u{203a}"
        )
}

/// Collects author-placed (non-placeholder) text from a `MainMaster` (`0x03F8`) container.
fn collect_ppt_master_non_placeholder_text(
    slice: &[u8],
    depth: usize,
    limit: usize,
    total_bytes: &mut usize,
    out: &mut Vec<String>,
) -> Result<(), ReflowError> {
    const RT_OFFICE_ART_SP_CONTAINER: u16 = 0xF004;
    const RT_OE_PLACEHOLDER_ATOM: u16 = 0x0BC3;

    if depth >= MAX_DEPTH {
        return Ok(());
    }
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        let body = &slice[at + 8..end];
        if rec_ver == 0x0F {
            if rec_type == RT_OFFICE_ART_SP_CONTAINER {
                if !ppt_shape_has_prompt_placeholder(body, 0, RT_OE_PLACEHOLDER_ATOM) {
                    let mut shape_texts = Vec::new();
                    collect_ppt_text_atoms(body, depth + 1, limit, total_bytes, &mut shape_texts)?;
                    for t in shape_texts {
                        if !is_ppt_master_boilerplate(&t) {
                            out.push(t);
                        }
                    }
                }
            } else {
                collect_ppt_master_non_placeholder_text(body, depth + 1, limit, total_bytes, out)?;
            }
        }
        at = end;
    }
    Ok(())
}

fn ppt_shape_has_prompt_placeholder(slice: &[u8], depth: usize, ph_rec_type: u16) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        let body = &slice[at + 8..end];
        if rec_type == ph_rec_type && body.len() >= 5 {
            let ph_id = body[4];
            if ph_id != 0 {
                return true;
            }
        } else if rec_ver == 0x0F && ppt_shape_has_prompt_placeholder(body, depth + 1, ph_rec_type)
        {
            return true;
        }
        at = end;
    }
    false
}

/// Collects `ExOleObjAtom` (`0x0FC3`) mappings `exObjId -> persistIdRef` from `ExObjList` (`0x0409`).
fn collect_ppt_ex_ole_map(slice: &[u8], depth: usize, out: &mut HashMap<u32, u32>) {
    const RT_EX_OLE_OBJ_ATOM: u16 = 0x0FC3;
    if depth >= MAX_DEPTH {
        return;
    }
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        let body = &slice[at + 8..end];
        if rec_type == RT_EX_OLE_OBJ_ATOM && body.len() >= 20 {
            let ex_obj_id = u32_le(body, 8).unwrap_or(0);
            let persist_id = u32_le(body, 16).unwrap_or(0);
            if ex_obj_id != 0 && persist_id != 0 {
                out.insert(ex_obj_id, persist_id);
            }
        } else if rec_ver == 0x0F {
            collect_ppt_ex_ole_map(body, depth + 1, out);
        }
        at = end;
    }
}

/// Collects `ExObjRefAtom` (`0x0EEB`) object IDs referenced by shapes inside a `Slide` container.
fn collect_ppt_ex_obj_refs(slice: &[u8], depth: usize, out: &mut Vec<u32>) {
    const RT_EX_OBJ_REF_ATOM: u16 = 0x0EEB;
    if depth >= MAX_DEPTH {
        return;
    }
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        let body = &slice[at + 8..end];
        if rec_type == RT_EX_OBJ_REF_ATOM && body.len() >= 4 {
            let id = u32_le(body, 0).unwrap_or(0);
            if id != 0 && !out.contains(&id) {
                out.push(id);
            }
        } else if rec_ver == 0x0F {
            collect_ppt_ex_obj_refs(body, depth + 1, out);
        }
        at = end;
    }
}

/// Decodes an `ExOleObjStg` (`0x1011`) record into embedded `BIFF8` chart/table strings.
fn extract_ppt_ole_storage_chart_lines(
    stream: &[u8],
    stg_offset: usize,
    limit: usize,
) -> Vec<String> {
    const RT_EX_OLE_OBJ_STG: u16 = 0x1011;
    if stg_offset + 8 > stream.len() {
        return Vec::new();
    }
    let ver_inst = u16_le(stream, stg_offset).unwrap_or(0);
    let rec_inst = ver_inst >> 4;
    let rec_type = u16_le(stream, stg_offset + 2).unwrap_or(0);
    let rec_len = u32_le(stream, stg_offset + 4).unwrap_or(0) as usize;
    if rec_type != RT_EX_OLE_OBJ_STG {
        return Vec::new();
    }
    let Some(body) =
        stream.get(stg_offset + 8..stg_offset.saturating_add(8).saturating_add(rec_len))
    else {
        return Vec::new();
    };
    let cap = limit.min(8 << 20);
    let raw_ole: Vec<u8> = if rec_inst == 1 {
        let Some(zlib_bytes) = body.get(4..) else {
            return Vec::new();
        };
        let decoded = rupdf_codec::decode(
            zlib_bytes,
            &rupdf_codec::Filter::Flate(rupdf_codec::Predictor::default()),
            cap,
        );
        if decoded.data.is_empty() {
            return Vec::new();
        }
        decoded.data
    } else {
        body[..body.len().min(cap)].to_vec()
    };

    let Ok(inner_cfb) = CfbArchive::new(Arc::from(raw_ole)) else {
        return Vec::new();
    };
    extract_cfb_embedded_chart_lines(&inner_cfb, cap)
}

/// Extracts chart titles (`SeriesText` `0x100D`) and worksheet cell text from an embedded
/// `BIFF8` / `MSGraph` `Workbook` or `Book` stream inside a `CfbArchive`.
fn extract_cfb_embedded_chart_lines(cfb: &CfbArchive, limit: usize) -> Vec<String> {
    let wb_stream = cfb
        .read("Workbook", limit)
        .map(|s| (s, false))
        .or_else(|_| cfb.read("Book", limit).map(|s| (s, true)));
    let Ok((bytes, is_book)) = wb_stream else {
        return Vec::new();
    };
    extract_biff_chart_strings(&bytes, is_book, limit)
}

fn extract_biff_chart_strings(stream: &[u8], is_book: bool, limit: usize) -> Vec<String> {
    const REC_SERIESTEXT: u16 = 0x100D;

    let mut lines: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for rec in iter_biff_records(stream, 0) {
        if rec.id == REC_SERIESTEXT && rec.payload.len() >= 4 {
            let cch = usize::from(rec.payload[2]);
            let text = if !is_book {
                let flags = rec.payload[3];
                decode_biff8_chars(&rec.payload[4..], cch, (flags & 1) != 0)
            } else {
                decode_biff8_chars(&rec.payload[3..], cch, false)
            };
            let trimmed = text.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
                lines.push(trimmed.to_owned());
            }
        }
    }

    let diag = Diagnostics::new();
    if let Ok(sheets) = parse_biff_workbook(stream, is_book, false, limit, &diag) {
        for sheet in sheets {
            let mut by_row: BTreeMap<usize, Vec<String>> = BTreeMap::new();
            for ((r, _c), val) in sheet.cells {
                let t = val.trim();
                if !t.is_empty() {
                    by_row.entry(r).or_default().push(t.to_owned());
                }
            }
            for (_r, vals) in by_row {
                let row_line = vals.join(" | ");
                if !row_line.is_empty() && seen.insert(row_line.clone()) {
                    lines.push(row_line);
                }
            }
        }
    }
    lines
}

fn apply_ppt_hf_to_slide(slide: &mut PptSlideContent, hf: &PptHeadersFooters, slide_num: usize) {
    if hf.has_header
        && let Some(hdr) = &hf.header
    {
        slide.header = Some(hdr.clone());
    }
    if hf.has_date
        && hf.has_user_date
        && let Some(dt) = &hf.user_date
    {
        slide.date = Some(dt.clone());
    }
    if hf.has_footer
        && let Some(ftr) = &hf.footer
    {
        slide.footer = Some(ftr.clone());
    }
    if hf.has_slide_number {
        slide.slide_number = Some(slide_num);
    }
}

#[cfg(test)]
fn extract_ppt_slides(
    stream: &[u8],
    current_user: Option<&[u8]>,
    limit: usize,
) -> Result<Vec<Vec<String>>, ReflowError> {
    let full = extract_ppt_slides_full(stream, current_user, None, limit)?;
    Ok(full
        .into_iter()
        .map(|s| {
            let mut out = s.paragraphs;
            for block in s.chart_blocks {
                out.extend(block);
            }
            if let Some(h) = s.header {
                out.push(h);
            }
            if let Some(d) = s.date {
                out.push(d);
            }
            if let Some(f) = s.footer {
                out.push(f);
            }
            if let Some(n) = s.slide_number {
                out.push(n.to_string());
            }
            out
        })
        .collect())
}

/// Extracts slides in active presentation order by following `Current User` -> `UserEditAtom`
/// (`0x0FF5`) -> `PersistPtrIncrementalBlock` (`0x1772`) -> `Document` (`0x03E8`) ->
/// `SlideListWithText` (`0x0FF0`, instance 0) + `SlidePersistAtom` (`0x03F3`), resolving
/// `HeadersFootersContainer` (`0x0FD9`), non-placeholder `MainMaster` text, and embedded OLE
/// chart workbooks (`ExOleObjStg` `0x1011` and `CFB` sub-storages).
fn extract_ppt_slides_full(
    stream: &[u8],
    current_user: Option<&[u8]>,
    archive: Option<&CfbArchive>,
    limit: usize,
) -> Result<Vec<PptSlideContent>, ReflowError> {
    const RT_DOCUMENT: u16 = 0x03E8;
    const RT_SLIDE: u16 = 0x03EE;
    const RT_SLIDE_PERSIST_ATOM: u16 = 0x03F3;
    const RT_MAIN_MASTER: u16 = 0x03F8;
    const RT_EX_OBJ_LIST: u16 = 0x0409;
    const RT_SLIDE_LIST_WITH_TEXT: u16 = 0x0FF0;
    const RT_USER_EDIT_ATOM: u16 = 0x0FF5;
    const RT_CURRENT_USER_ATOM: u16 = 0x0FF6;
    const RT_TEXT_CHARS_ATOM: u16 = 0x0FA0;
    const RT_TEXT_BYTES_ATOM: u16 = 0x0FA8;
    const RT_PERSIST_PTR_FULL: u16 = 0x1771;
    const RT_PERSIST_PTR_INC: u16 = 0x1772;
    const ENCRYPTED_HEADER_TOKEN: u32 = 0xF3D1_C4DF;

    // 1. Locate the newest `UserEditAtom` offset via `Current User` or scanning top-level records.
    let mut latest_edit_off: Option<usize> = None;
    if let Some(cu) = current_user {
        let mut at = 0_usize;
        while at + 8 <= cu.len() {
            let Some(rec_type) = u16_le(cu, at + 2) else {
                break;
            };
            let Some(rec_len) = u32_le(cu, at + 4).map(|v| v as usize) else {
                break;
            };
            let end = at.saturating_add(8).saturating_add(rec_len);
            if end > cu.len() {
                break;
            }
            if rec_type == RT_CURRENT_USER_ATOM && rec_len >= 12 {
                if u32_le(cu, at + 8 + 4) == Some(ENCRYPTED_HEADER_TOKEN) {
                    return Err(ReflowError::Encrypted);
                }
                latest_edit_off = u32_le(cu, at + 8 + 8).map(|v| v as usize);
                break;
            }
            at = end;
        }
    }
    if latest_edit_off.is_none() {
        let mut at = 0_usize;
        while at + 8 <= stream.len() {
            let ver_inst = u16_le(stream, at).unwrap_or(0);
            let rec_type = u16_le(stream, at + 2).unwrap_or(0);
            let rec_len = u32_le(stream, at + 4).unwrap_or(0) as usize;
            if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
                break;
            }
            let end = at.saturating_add(8).saturating_add(rec_len);
            if end > stream.len() {
                break;
            }
            if rec_type == RT_USER_EDIT_ATOM {
                latest_edit_off = Some(at);
            }
            at = end;
        }
    }

    // 2. Walk `UserEditAtom` chain from newest to oldest to build the live persist directory.
    let mut persist_dir: HashMap<u32, usize> = HashMap::new();
    let mut doc_persist_id: Option<u32> = None;
    let mut cur_edit = latest_edit_off;
    let mut visited_edits = 0_usize;
    while let Some(edit_off) = cur_edit {
        if visited_edits >= 256 || edit_off + 8 > stream.len() {
            break;
        }
        visited_edits += 1;
        let rec_type = u16_le(stream, edit_off + 2).unwrap_or(0);
        let rec_len = u32_le(stream, edit_off + 4).unwrap_or(0) as usize;
        let Some(body) =
            stream.get(edit_off + 8..edit_off.saturating_add(8).saturating_add(rec_len))
        else {
            break;
        };
        if rec_type != RT_USER_EDIT_ATOM || body.len() < 20 {
            break;
        }
        let offset_last_edit = u32_le(body, 8).unwrap_or(0) as usize;
        let offset_persist_dir = u32_le(body, 12).unwrap_or(0) as usize;
        let doc_id = u32_le(body, 16).unwrap_or(0);
        if doc_persist_id.is_none() && doc_id != 0 {
            doc_persist_id = Some(doc_id);
        }

        if offset_persist_dir + 8 <= stream.len() {
            let p_type = u16_le(stream, offset_persist_dir + 2).unwrap_or(0);
            let p_len = u32_le(stream, offset_persist_dir + 4).unwrap_or(0) as usize;
            if matches!(p_type, RT_PERSIST_PTR_FULL | RT_PERSIST_PTR_INC)
                && let Some(p_body) = stream.get(
                    offset_persist_dir + 8
                        ..offset_persist_dir.saturating_add(8).saturating_add(p_len),
                )
            {
                let mut pos = 0_usize;
                while pos + 4 <= p_body.len() {
                    let info = u32_le(p_body, pos).unwrap_or(0);
                    pos += 4;
                    let start_id = info & 0x000F_FFFF;
                    let count = ((info >> 20) & 0x0FFF) as usize;
                    for k in 0..count {
                        let Some(off) = u32_le(p_body, pos) else {
                            break;
                        };
                        pos += 4;
                        let id = start_id.saturating_add(k as u32);
                        persist_dir.entry(id).or_insert(off as usize);
                    }
                }
            }
        }

        cur_edit =
            (offset_last_edit != 0 && offset_last_edit != edit_off).then_some(offset_last_edit);
    }

    let mut total_text_bytes = 0_usize;

    // 3. Find the active `Document` (`0x03E8`) container and parse its `SlideListWithText` (`0x0FF0`),
    //    `HeadersFootersContainer` (`0x0FD9`), `MainMaster`s, and `ExObjList` (`0x0409`).
    let doc_body: Option<&[u8]> = doc_persist_id
        .and_then(|id| persist_dir.get(&id).copied())
        .and_then(|off| {
            let rec_type = u16_le(stream, off + 2)?;
            let rec_len = u32_le(stream, off + 4)? as usize;
            if rec_type == RT_DOCUMENT {
                stream.get(off + 8..off.saturating_add(8).saturating_add(rec_len))
            } else {
                None
            }
        })
        .or_else(|| {
            let mut at = 0_usize;
            while at + 8 <= stream.len() {
                let ver_inst = u16_le(stream, at).unwrap_or(0);
                let rec_type = u16_le(stream, at + 2).unwrap_or(0);
                let rec_len = u32_le(stream, at + 4).unwrap_or(0) as usize;
                if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
                    break;
                }
                let end = at.saturating_add(8).saturating_add(rec_len);
                if end > stream.len() {
                    break;
                }
                if rec_type == RT_DOCUMENT && (ver_inst & 0x000F) == 0x0F {
                    return Some(&stream[at + 8..end]);
                }
                at = end;
            }
            None
        });

    let mut result: Vec<PptSlideContent> = Vec::new();
    let mut attached_ole_persists: HashSet<u32> = HashSet::new();

    if let Some(doc_slice) = doc_body {
        let doc_hf = find_ppt_slide_hf(doc_slice);
        let mut slwt_slides: Vec<(u32, Vec<String>)> = Vec::new();
        let mut master_persist_ids: Vec<u32> = Vec::new();
        let mut ex_ole_map: HashMap<u32, u32> = HashMap::new();
        let mut seen_persist_ids: HashSet<u32> = HashSet::new();
        let mut skip_duplicate_slide = false;
        let mut at = 0_usize;
        while at + 8 <= doc_slice.len() {
            let ver_inst = u16_le(doc_slice, at).unwrap_or(0);
            let rec_ver = ver_inst & 0x000F;
            let rec_inst = ver_inst >> 4;
            let rec_type = u16_le(doc_slice, at + 2).unwrap_or(0);
            let rec_len = u32_le(doc_slice, at + 4).unwrap_or(0) as usize;
            let end = at.saturating_add(8).saturating_add(rec_len);
            if end > doc_slice.len() {
                break;
            }
            if rec_ver == 0x0F && rec_type == RT_EX_OBJ_LIST {
                collect_ppt_ex_ole_map(&doc_slice[at + 8..end], 0, &mut ex_ole_map);
            } else if rec_ver == 0x0F && rec_type == RT_SLIDE_LIST_WITH_TEXT && rec_inst == 1 {
                // Master list (`recInstance == 1`).
                let slwt = &doc_slice[at + 8..end];
                let mut pos = 0_usize;
                while pos + 8 <= slwt.len() {
                    let s_type = u16_le(slwt, pos + 2).unwrap_or(0);
                    let s_len = u32_le(slwt, pos + 4).unwrap_or(0) as usize;
                    let s_end = pos.saturating_add(8).saturating_add(s_len);
                    if s_end > slwt.len() {
                        break;
                    }
                    if s_type == RT_SLIDE_PERSIST_ATOM && s_len >= 4 {
                        let pid = u32_le(&slwt[pos + 8..s_end], 0).unwrap_or(0);
                        if pid != 0 && !master_persist_ids.contains(&pid) {
                            master_persist_ids.push(pid);
                        }
                    }
                    pos = s_end;
                }
            } else if rec_ver == 0x0F && rec_type == RT_SLIDE_LIST_WITH_TEXT && rec_inst == 0 {
                let slwt = &doc_slice[at + 8..end];
                let mut pos = 0_usize;
                while pos + 8 <= slwt.len() {
                    let s_type = u16_le(slwt, pos + 2).unwrap_or(0);
                    let s_len = u32_le(slwt, pos + 4).unwrap_or(0) as usize;
                    let s_end = pos.saturating_add(8).saturating_add(s_len);
                    if s_end > slwt.len() {
                        break;
                    }
                    let s_body = &slwt[pos + 8..s_end];
                    match s_type {
                        RT_SLIDE_PERSIST_ATOM if s_body.len() >= 4 => {
                            let persist_id = u32_le(s_body, 0).unwrap_or(0);
                            if persist_id != 0 && !seen_persist_ids.insert(persist_id) {
                                skip_duplicate_slide = true;
                            } else if slwt_slides.len() < MAX_SLIDES {
                                skip_duplicate_slide = false;
                                slwt_slides.push((persist_id, Vec::new()));
                            } else {
                                skip_duplicate_slide = true;
                            }
                        }
                        RT_TEXT_CHARS_ATOM if !skip_duplicate_slide => {
                            let text = decode(s_body, Encoding::Utf16Le);
                            if !text.trim().is_empty()
                                && let Some((_, texts)) = slwt_slides.last_mut()
                            {
                                total_text_bytes = total_text_bytes.saturating_add(text.len());
                                if total_text_bytes > limit {
                                    return Err(ReflowError::LimitExceeded(
                                        "PowerPoint slide text",
                                    ));
                                }
                                texts.push(text);
                            }
                        }
                        RT_TEXT_BYTES_ATOM if !skip_duplicate_slide => {
                            let text = decode(s_body, Encoding::Windows1252);
                            if !text.trim().is_empty()
                                && let Some((_, texts)) = slwt_slides.last_mut()
                            {
                                total_text_bytes = total_text_bytes.saturating_add(text.len());
                                if total_text_bytes > limit {
                                    return Err(ReflowError::LimitExceeded(
                                        "PowerPoint slide text",
                                    ));
                                }
                                texts.push(text);
                            }
                        }
                        _ => {}
                    }
                    pos = s_end;
                }
            }
            at = end;
        }

        // Collect non-placeholder master text (company footers/banners placed on MainMaster).
        let mut master_texts: Vec<String> = Vec::new();
        let mut master_hf: Option<PptHeadersFooters> = None;
        for pid in master_persist_ids {
            if let Some(&m_off) = persist_dir.get(&pid)
                && m_off + 8 <= stream.len()
            {
                let m_ver = u16_le(stream, m_off).unwrap_or(0) & 0x000F;
                let m_type = u16_le(stream, m_off + 2).unwrap_or(0);
                let m_len = u32_le(stream, m_off + 4).unwrap_or(0) as usize;
                if m_ver == 0x0F
                    && m_type == RT_MAIN_MASTER
                    && let Some(m_body) =
                        stream.get(m_off + 8..m_off.saturating_add(8).saturating_add(m_len))
                {
                    if master_hf.is_none() {
                        master_hf = find_ppt_slide_hf(m_body);
                    }
                    let mut extra = Vec::new();
                    let mut b = total_text_bytes;
                    collect_ppt_master_non_placeholder_text(m_body, 0, limit, &mut b, &mut extra)?;
                    for t in extra {
                        if !master_texts.contains(&t) {
                            master_texts.push(t);
                        }
                    }
                }
            }
        }
        let default_hf = doc_hf.or(master_hf);

        if !slwt_slides.is_empty() {
            let mut seen_slide_offsets: HashSet<usize> = HashSet::new();
            for (idx, (persist_id, mut texts)) in slwt_slides.into_iter().enumerate() {
                let mut slide_hf: Option<PptHeadersFooters> = None;
                let mut chart_blocks: Vec<Vec<String>> = Vec::new();
                let mut show_master_objs = true;

                if let Some(&slide_off) = persist_dir.get(&persist_id)
                    && seen_slide_offsets.insert(slide_off)
                    && slide_off + 8 <= stream.len()
                {
                    let s_ver = u16_le(stream, slide_off).unwrap_or(0) & 0x000F;
                    let s_type = u16_le(stream, slide_off + 2).unwrap_or(0);
                    let s_len = u32_le(stream, slide_off + 4).unwrap_or(0) as usize;
                    if s_ver == 0x0F
                        && s_type == RT_SLIDE
                        && let Some(s_body) = stream
                            .get(slide_off + 8..slide_off.saturating_add(8).saturating_add(s_len))
                    {
                        show_master_objs = ppt_slide_shows_master_objects(s_body);
                        slide_hf = find_ppt_slide_hf(s_body);

                        let mut extra = Vec::new();
                        let mut extra_bytes = total_text_bytes;
                        collect_ppt_text_atoms(s_body, 0, limit, &mut extra_bytes, &mut extra)?;
                        let mut seen_texts: HashSet<String> = texts.iter().cloned().collect();
                        for t in extra {
                            if seen_texts.insert(t.clone()) {
                                total_text_bytes = total_text_bytes.saturating_add(t.len());
                                if total_text_bytes > limit {
                                    return Err(ReflowError::LimitExceeded(
                                        "PowerPoint slide text",
                                    ));
                                }
                                texts.push(t);
                            }
                        }

                        // Resolve embedded OLE charts referenced from this slide via `ExObjRefAtom`.
                        let mut obj_refs = Vec::new();
                        collect_ppt_ex_obj_refs(s_body, 0, &mut obj_refs);
                        for ex_id in obj_refs {
                            if let Some(&ole_pid) = ex_ole_map.get(&ex_id)
                                && let Some(&stg_off) = persist_dir.get(&ole_pid)
                            {
                                attached_ole_persists.insert(ole_pid);
                                let lines =
                                    extract_ppt_ole_storage_chart_lines(stream, stg_off, limit);
                                if !lines.is_empty() {
                                    chart_blocks.push(lines);
                                }
                            }
                        }
                    }
                }

                if show_master_objs {
                    for mt in &master_texts {
                        if !texts.contains(mt) {
                            texts.push(mt.clone());
                        }
                    }
                }

                let mut slide = PptSlideContent {
                    paragraphs: texts,
                    chart_blocks,
                    ..PptSlideContent::default()
                };
                let effective_hf = match (&slide_hf, &default_hf) {
                    (Some(s), Some(d)) => Some(s.merged_over(d)),
                    (Some(s), None) => Some(s.clone()),
                    (None, Some(d)) => Some(d.clone()),
                    (None, None) => None,
                };
                if let Some(hf) = &effective_hf {
                    apply_ppt_hf_to_slide(&mut slide, hf, idx + 1);
                }
                result.push(slide);
            }
        }
    }

    // 4. Fallback for minimal `.ppt` streams without `Document`/`SlideListWithText`.
    if result.is_empty() {
        let default_hf = find_ppt_slide_hf(stream);
        let mut slides: Vec<(Vec<String>, Option<PptHeadersFooters>)> = Vec::new();
        let mut loose_texts: Vec<String> = Vec::new();
        walk_ppt_records(
            stream,
            0,
            None,
            limit,
            &mut total_text_bytes,
            &mut slides,
            &mut loose_texts,
        )?;
        if slides.is_empty() && !loose_texts.is_empty() {
            slides.push((loose_texts, None));
        }
        for (idx, (paragraphs, slide_hf)) in slides.into_iter().enumerate() {
            let mut slide = PptSlideContent {
                paragraphs,
                ..PptSlideContent::default()
            };
            let effective_hf = match (&slide_hf, &default_hf) {
                (Some(s), Some(d)) => Some(s.merged_over(d)),
                (Some(s), None) => Some(s.clone()),
                (None, Some(d)) => Some(d.clone()),
                (None, None) => None,
            };
            if let Some(hf) = &effective_hf {
                apply_ppt_hf_to_slide(&mut slide, hf, idx + 1);
            }
            result.push(slide);
        }
    }

    // 5. Attach any embedded `Workbook`/`Book` sub-storages stored directly inside the `.ppt` CFB
    //    (e.g. `MBDxxxxxxxx/Workbook` or `ObjectPool/.../Workbook`) or unlinked `ExOleObjStg`.
    if let Some(last_slide) = result.last_mut() {
        for (&pid, &off) in &persist_dir {
            if !attached_ole_persists.contains(&pid) {
                let lines = extract_ppt_ole_storage_chart_lines(stream, off, limit);
                if !lines.is_empty() {
                    last_slide.chart_blocks.push(lines);
                }
            }
        }
        if let Some(cfb) = archive {
            let cap = limit.min(8 << 20);
            let mut sub_streams: Vec<String> = cfb
                .names()
                .into_iter()
                .filter(|n| {
                    let lower = n.to_ascii_lowercase();
                    lower.ends_with("/workbook") || lower.ends_with("/book")
                })
                .collect();
            sub_streams.sort();
            for name in sub_streams {
                if let Ok(bytes) = cfb.read(&name, cap) {
                    let is_book = name.to_ascii_lowercase().ends_with("/book");
                    let lines = extract_biff_chart_strings(&bytes, is_book, cap);
                    if !lines.is_empty() {
                        last_slide.chart_blocks.push(lines);
                    }
                }
            }
        }
    }

    Ok(result)
}

fn collect_ppt_text_atoms(
    slice: &[u8],
    depth: usize,
    limit: usize,
    total_bytes: &mut usize,
    out: &mut Vec<String>,
) -> Result<(), ReflowError> {
    const RT_TEXT_CHARS_ATOM: u16 = 0x0FA0;
    const RT_TEXT_BYTES_ATOM: u16 = 0x0FA8;

    if depth >= MAX_DEPTH {
        return Ok(());
    }
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        let body = &slice[at + 8..end];
        if rec_ver == 0x0F {
            collect_ppt_text_atoms(body, depth + 1, limit, total_bytes, out)?;
        } else {
            let text = match rec_type {
                RT_TEXT_CHARS_ATOM => Some(decode(body, Encoding::Utf16Le)),
                RT_TEXT_BYTES_ATOM => Some(decode(body, Encoding::Windows1252)),
                _ => None,
            };
            if let Some(t) = text
                && !t.trim().is_empty()
            {
                *total_bytes = total_bytes.saturating_add(t.len());
                if *total_bytes > limit {
                    return Err(ReflowError::LimitExceeded("PowerPoint slide text"));
                }
                out.push(t);
            }
        }
        at = end;
    }
    Ok(())
}

fn walk_ppt_records(
    slice: &[u8],
    depth: usize,
    active_slide: Option<usize>,
    limit: usize,
    total_bytes: &mut usize,
    slides: &mut Vec<(Vec<String>, Option<PptHeadersFooters>)>,
    loose: &mut Vec<String>,
) -> Result<(), ReflowError> {
    const RT_SLIDE: u16 = 0x03EE;
    const RT_NOTES: u16 = 0x03F0;
    const RT_MAIN_MASTER: u16 = 0x03F8;
    const RT_HEADERS_FOOTERS: u16 = 0x0FD9;
    const RT_TEXT_CHARS_ATOM: u16 = 0x0FA0;
    const RT_TEXT_BYTES_ATOM: u16 = 0x0FA8;

    if depth >= MAX_DEPTH {
        return Ok(());
    }
    let mut at = 0_usize;
    while at + 8 <= slice.len() {
        let ver_inst = u16_le(slice, at).unwrap_or(0);
        let rec_ver = ver_inst & 0x000F;
        let rec_inst = ver_inst >> 4;
        let rec_type = u16_le(slice, at + 2).unwrap_or(0);
        let rec_len = u32_le(slice, at + 4).unwrap_or(0) as usize;
        if ver_inst == 0 && rec_type == 0 && rec_len == 0 {
            break;
        }
        let end = at.saturating_add(8).saturating_add(rec_len);
        if end > slice.len() {
            break;
        }
        let body = &slice[at + 8..end];

        if rec_ver == 0x0F {
            // Container record.
            match rec_type {
                RT_SLIDE => {
                    if slides.len() < MAX_SLIDES {
                        let idx = slides.len();
                        slides.push((Vec::new(), None));
                        walk_ppt_records(
                            body,
                            depth + 1,
                            Some(idx),
                            limit,
                            total_bytes,
                            slides,
                            loose,
                        )?;
                    }
                }
                RT_HEADERS_FOOTERS if rec_inst == 0 || rec_inst == 3 => {
                    if let Some(idx) = active_slide
                        && let Some((_, hf_slot)) = slides.get_mut(idx)
                    {
                        *hf_slot = Some(parse_ppt_headers_footers(body));
                    }
                }
                RT_MAIN_MASTER | RT_NOTES => {
                    // Skip master/notes boilerplate when collecting slide text.
                }
                _ => {
                    walk_ppt_records(
                        body,
                        depth + 1,
                        active_slide,
                        limit,
                        total_bytes,
                        slides,
                        loose,
                    )?;
                }
            }
        } else {
            let text = match rec_type {
                RT_TEXT_CHARS_ATOM => Some(decode(body, Encoding::Utf16Le)),
                RT_TEXT_BYTES_ATOM => Some(decode(body, Encoding::Windows1252)),
                _ => None,
            };
            if let Some(t) = text
                && !t.trim().is_empty()
            {
                *total_bytes = total_bytes.saturating_add(t.len());
                if *total_bytes > limit {
                    return Err(ReflowError::LimitExceeded("PowerPoint slide text"));
                }
                if let Some(idx) = active_slide {
                    if let Some((slot, _)) = slides.get_mut(idx) {
                        slot.push(t);
                    }
                } else {
                    loose.push(t);
                }
            }
        }
        at = end;
    }
    Ok(())
}

// ===========================================================================
// Shared Low-Level Helpers
// ===========================================================================

fn map_cfb_err(err: ArchiveError) -> ReflowError {
    match err {
        ArchiveError::Encrypted { .. } => ReflowError::Encrypted,
        ArchiveError::TooLarge { .. } => ReflowError::LimitExceeded("CFB stream"),
        other => ReflowError::Archive(other),
    }
}

fn strip_bom_and_ws(data: &[u8]) -> &[u8] {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    data.trim_ascii_start()
}

const fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn u16_le(data: &[u8], at: usize) -> Option<u16> {
    let b = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn u32_le(data: &[u8], at: usize) -> Option<u32> {
    let b = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(test)]
mod tests {
    use rupdf_core::CancelToken;
    use rupdf_display::PageOptions;

    use super::*;

    /// Builds a minimal valid 512-byte-sector `CFB` archive holding named streams (`>= 4096` bytes
    /// each so they live directly in regular FAT sectors).
    fn build_synthetic_cfb(streams: &[(&str, &[u8])]) -> Vec<u8> {
        const FREE: u32 = u32::MAX;
        const END: u32 = 0xFFFF_FFFE;
        const FAT_SECT: u32 = 0xFFFF_FFFD;

        fn dir_entry(
            name: &str,
            kind: u8,
            links: [u32; 3],
            first_sector: u32,
            size: u64,
        ) -> Vec<u8> {
            let mut out: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let name_len = (out.len() + 2) as u16;
            out.resize(64, 0);
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&[kind, 1]);
            for link in links {
                out.extend_from_slice(&link.to_le_bytes());
            }
            out.resize(116, 0);
            out.extend_from_slice(&first_sector.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out
        }

        // Sector 0 = FAT, Sector 1 = Directory, Sector 2+ = stream data (padded to >= 4096 bytes).
        let mut fat = vec![FAT_SECT, END];
        let mut data_sectors: Vec<u8> = Vec::new();
        let mut dir_bytes = Vec::new();
        dir_bytes.extend(dir_entry(
            "Root Entry",
            5,
            [FREE, FREE, if streams.is_empty() { FREE } else { 1 }],
            END,
            0,
        ));

        for (idx, &(name, content)) in streams.iter().enumerate() {
            let padded_len = content.len().max(4096).next_multiple_of(512);
            let n_sects = padded_len / 512;
            let first_sect = fat.len() as u32;
            for k in 0..n_sects {
                let next = if k + 1 == n_sects {
                    END
                } else {
                    first_sect + (k as u32) + 1
                };
                fat.push(next);
            }
            data_sectors.extend_from_slice(content);
            data_sectors.resize(data_sectors.len() + (padded_len - content.len()), 0);

            let right = if idx + 1 < streams.len() {
                (idx + 2) as u32
            } else {
                FREE
            };
            // Store logical size >= 4096? We store actual size only when >= 4096, so pad to 4096
            // with trailing zeros if shorter (all tested formats stop at FIB/EOF/record end).
            let stored_size = content.len().max(4096) as u64;
            dir_bytes.extend(dir_entry(
                name,
                2,
                [FREE, right, FREE],
                first_sect,
                stored_size,
            ));
        }

        assert!(fat.len() <= 128, "test CFB fits in single FAT sector");
        fat.resize(128, FREE);
        dir_bytes.resize(512, 0);

        let mut header = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1".to_vec();
        header.resize(24, 0);
        for val in [0x003E_u16, 3, 0xFFFE, 9, 6] {
            header.extend_from_slice(&val.to_le_bytes());
        }
        header.resize(44, 0);
        for val in [1_u32, 1, 0, 4096, END, 0, END, 0, 0] {
            header.extend_from_slice(&val.to_le_bytes());
        }
        header.resize(512, 0xFF);

        let mut out = header;
        for entry in fat {
            out.extend_from_slice(&entry.to_le_bytes());
        }
        out.extend(dir_bytes);
        out.extend(data_sectors);
        out
    }

    #[test]
    fn parses_rtf_formatting_unicode_hex_and_tables() {
        let rtf = br#"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Times;}}{\info{\title Quarterly Note}{\author Ada}}{\*\generator Hidden}
{\b Hello} {\i World} caf\'e9 \u945? \par
\trowd\cellx1000\cellx2000 Cell A\cell Cell B\cell\row
}"#;
        let parsed = parse_rtf(rtf).expect("RTF parses");
        assert_eq!(parsed.title.as_deref(), Some("Quarterly Note"));
        assert_eq!(parsed.author.as_deref(), Some("Ada"));
        assert!(!parsed.body_html.contains("Hidden"));
        assert!(parsed.body_html.contains("Hello"));
        assert!(parsed.body_html.contains("caf\u{00E9}"));
        assert!(parsed.body_html.contains('\u{03B1}'));
        assert!(
            parsed
                .body_html
                .contains("<table><tr><td>Cell A</td><td>Cell B</td></tr></table>")
        );

        let doc = open_rtf(Arc::from(rtf.as_slice()), &OpenOptions::default()).expect("RTF opens");
        assert_eq!(doc.format(), DocumentFormat::Rtf);
        assert_eq!(
            doc.metadata(MetadataKey::Title).as_deref(),
            Some("Quarterly Note")
        );
        assert!(doc.page_count(&CancelToken::new()).expect("pages") >= 1);
    }

    #[test]
    fn parses_rfc5322_multipart_email_with_rfc2047_and_encodings() {
        let eml = concat!(
            "From: =?UTF-8?Q?Ada_Lovelace?= <ada@example.org>\r\n",
            "To: team@example.org\r\n",
            "Subject: =?UTF-8?B?UmVwb3J0OiBRNA==?=\r\n",
            "Date: Sat, 26 Dec 2026 12:00:00 +0000\r\n",
            "Content-Type: multipart/mixed; boundary=\"BOUND123\"\r\n",
            "\r\n",
            "--BOUND123\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "Hello=20Team,\r\nCaf=C3=A9 ready.\r\n",
            "--BOUND123\r\n",
            "Content-Type: application/pdf; name=\"invoice.pdf\"\r\n",
            "Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjc=\r\n",
            "--BOUND123--\r\n"
        );
        let doc = open_eml(Arc::from(eml.as_bytes()), &OpenOptions::default()).expect("EML opens");
        assert_eq!(doc.format(), DocumentFormat::Eml);
        assert_eq!(
            doc.metadata(MetadataKey::Title).as_deref(),
            Some("Report: Q4")
        );
        assert_eq!(
            doc.metadata(MetadataKey::Author).as_deref(),
            Some("Ada Lovelace <ada@example.org>")
        );
        assert!(doc.page_count(&CancelToken::new()).expect("pages") >= 1);
        let _ = doc
            .display_list(0, &PageOptions::default())
            .expect("renders");
    }

    #[test]
    fn opens_synthetic_legacy_cfb_doc_with_cp1252_and_utf16_pieces() {
        // Construct WordDocument FIB + compressed CP1252 piece + UTF-16LE piece.
        let cp1252_text = b"Hello Word\r";
        let utf16_text: Vec<u8> = "Unicode \u{03A9}\r"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let total_chars = (cp1252_text.len() + "Unicode \u{03A9}\r".chars().count()) as u32;

        let mut word_doc = vec![0_u8; 2048];
        word_doc[0..2].copy_from_slice(&0xA5EC_u16.to_le_bytes()); // wIdent
        word_doc[2..4].copy_from_slice(&0x00C1_u16.to_le_bytes()); // nFib (Word 97)
        word_doc[0x000A..0x000C].copy_from_slice(&0x0200_u16.to_le_bytes()); // fWhichTblStm = 1Table
        // FibRgW: csw = 14 at 0x20
        word_doc[32..34].copy_from_slice(&14_u16.to_le_bytes());
        // FibRgLw: cslw = 22 at 32 + 2 + 28 = 62; ccpText at 62 + 2 + 12 = 76
        word_doc[62..64].copy_from_slice(&22_u16.to_le_bytes());
        word_doc[76..80].copy_from_slice(&total_chars.to_le_bytes());
        // FibRgFcLcb: cbRgFcLcb = 93 at 64 + 88 = 152; fcClx/lcbClx at 154 + 33*8 = 418
        word_doc[152..154].copy_from_slice(&93_u16.to_le_bytes());

        let cp1252_off = 1024_u32;
        let utf16_off = 1200_u32;
        word_doc[cp1252_off as usize..cp1252_off as usize + cp1252_text.len()]
            .copy_from_slice(cp1252_text);
        word_doc[utf16_off as usize..utf16_off as usize + utf16_text.len()]
            .copy_from_slice(&utf16_text);

        // Build PlcPcd with 2 pieces inside 1Table.
        let mut table = Vec::new();
        let plc_len = (3 * 4 + 2 * 8) as u32;
        table.push(0x02); // Pcdt
        table.extend_from_slice(&plc_len.to_le_bytes());
        table.extend_from_slice(&0_u32.to_le_bytes());
        table.extend_from_slice(&(cp1252_text.len() as u32).to_le_bytes());
        table.extend_from_slice(&total_chars.to_le_bytes());
        // Piece 0: compressed CP1252 (`fc = (byte_off * 2) | 0x4000_0000`)
        let fc0 = (cp1252_off * 2) | 0x4000_0000;
        table.extend_from_slice(&0_u16.to_le_bytes());
        table.extend_from_slice(&fc0.to_le_bytes());
        table.extend_from_slice(&0_u16.to_le_bytes());
        // Piece 1: UTF-16LE (`fc = byte_off`)
        table.extend_from_slice(&0_u16.to_le_bytes());
        table.extend_from_slice(&utf16_off.to_le_bytes());
        table.extend_from_slice(&0_u16.to_le_bytes());

        word_doc[418..422].copy_from_slice(&0_u32.to_le_bytes()); // fcClx = 0
        word_doc[422..426].copy_from_slice(&(table.len() as u32).to_le_bytes()); // lcbClx

        let cfb = build_synthetic_cfb(&[("WordDocument", &word_doc), ("1Table", &table)]);
        let doc =
            open_legacy_doc(Arc::from(cfb), &OpenOptions::default()).expect("legacy DOC opens");
        assert_eq!(doc.format(), DocumentFormat::Doc);
        assert!(doc.page_count(&CancelToken::new()).expect("pages") >= 1);
    }

    #[test]
    fn opens_synthetic_legacy_cfb_xls_biff8_workbook() {
        fn rec(id: u16, payload: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(4 + payload.len());
            v.extend_from_slice(&id.to_le_bytes());
            v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            v.extend_from_slice(payload);
            v
        }

        // Build worksheet first to know its offset after workbook globals.
        let mut sst_payload = Vec::new();
        sst_payload.extend_from_slice(&1_u32.to_le_bytes()); // total
        sst_payload.extend_from_slice(&1_u32.to_le_bytes()); // unique
        sst_payload.extend_from_slice(&5_u16.to_le_bytes()); // cch = 5
        sst_payload.push(0); // compressed CP1252
        sst_payload.extend_from_slice(b"Total");

        let bof_global = rec(0x0809, &[0; 16]);
        let sst_rec = rec(0x00FC, &sst_payload);
        let eof_rec = rec(0x000A, &[]);

        // Sheet name = "Sales" (5 bytes) -> BOUNDSHEET payload = 4 + 1 + 1 + 1 + 1 + 5 = 13 bytes.
        let sheet_offset = (bof_global.len() + 4 + 13 + sst_rec.len() + eof_rec.len()) as u32;
        let mut bs_payload = Vec::new();
        bs_payload.extend_from_slice(&sheet_offset.to_le_bytes());
        bs_payload.push(0); // visible
        bs_payload.push(0); // worksheet
        bs_payload.push(5); // cch
        bs_payload.push(0); // compressed
        bs_payload.extend_from_slice(b"Sales");
        let bs_rec = rec(0x0085, &bs_payload);

        let mut labelsst = Vec::new();
        labelsst.extend_from_slice(&0_u16.to_le_bytes()); // row 0
        labelsst.extend_from_slice(&0_u16.to_le_bytes()); // col 0
        labelsst.extend_from_slice(&0_u16.to_le_bytes()); // xf
        labelsst.extend_from_slice(&0_u32.to_le_bytes()); // sst index 0 ("Total")

        let mut rk_payload = Vec::new();
        rk_payload.extend_from_slice(&0_u16.to_le_bytes()); // row 0
        rk_payload.extend_from_slice(&1_u16.to_le_bytes()); // col 1
        rk_payload.extend_from_slice(&0_u16.to_le_bytes()); // xf
        let rk_val = (42_u32 << 2) | 0x02; // integer 42
        rk_payload.extend_from_slice(&rk_val.to_le_bytes());

        let mut num_payload = Vec::new();
        num_payload.extend_from_slice(&1_u16.to_le_bytes()); // row 1
        num_payload.extend_from_slice(&1_u16.to_le_bytes()); // col 1
        num_payload.extend_from_slice(&0_u16.to_le_bytes()); // xf
        num_payload.extend_from_slice(&99.5_f64.to_le_bytes());

        let mut wb = Vec::new();
        wb.extend(bof_global);
        wb.extend(bs_rec);
        wb.extend(sst_rec);
        wb.extend(&eof_rec);
        wb.extend(rec(0x0809, &[0; 16]));
        wb.extend(rec(0x00FD, &labelsst));
        wb.extend(rec(0x027E, &rk_payload));
        wb.extend(rec(0x0203, &num_payload));
        wb.extend(&eof_rec);

        let sheets = parse_biff_workbook(&wb, false, false, 64 << 20, &Diagnostics::new())
            .expect("BIFF8 parses");
        assert_eq!(sheets.len(), 1);
        assert_eq!(sheets[0].name, "Sales");
        assert_eq!(sheets[0].cells.get(&(0, 0)).map(Arc::as_ref), Some("Total"));
        assert_eq!(sheets[0].cells.get(&(0, 1)).map(Arc::as_ref), Some("42"));
        assert_eq!(sheets[0].cells.get(&(1, 1)).map(Arc::as_ref), Some("99.5"));

        let cfb = build_synthetic_cfb(&[("Workbook", &wb)]);
        let doc =
            open_legacy_xls(Arc::from(cfb), &OpenOptions::default()).expect("legacy XLS opens");
        assert_eq!(doc.format(), DocumentFormat::Xls);
        assert!(doc.page_count(&CancelToken::new()).expect("pages") >= 1);
    }

    #[test]
    fn opens_synthetic_legacy_cfb_ppt_slides() {
        fn ppt_rec(ver: u16, rec_type: u16, body: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(8 + body.len());
            out.extend_from_slice(&ver.to_le_bytes());
            out.extend_from_slice(&rec_type.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(body);
            out
        }

        let utf16: Vec<u8> = "Slide One Title"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let mut slide1_body = ppt_rec(0, 0x0FA0, &utf16);
        slide1_body.extend(ppt_rec(0, 0x0FA8, b"Bullet text"));
        let slide1 = ppt_rec(0x0F, 0x03EE, &slide1_body);
        let slide2 = ppt_rec(0x0F, 0x03EE, &ppt_rec(0, 0x0FA8, b"Second slide"));

        let mut ppt_stream = slide1;
        ppt_stream.extend(slide2);

        let cfb = build_synthetic_cfb(&[("PowerPoint Document", &ppt_stream)]);
        let doc =
            open_legacy_ppt(Arc::from(cfb), &OpenOptions::default()).expect("legacy PPT opens");
        assert_eq!(doc.format(), DocumentFormat::Ppt);
        assert!(doc.page_count(&CancelToken::new()).expect("pages") >= 2);
    }

    #[test]
    fn rtf_preserves_typographic_escapes_and_multiparagraph_table_cells() {
        let rtf = br#"{\rtf1\ansi don\rquote t \lquote hi\rquote \ldblquote quote\rdblquote  10\endash 12\emdash \bullet \enspace\emspace A\~B C\_D E\-F\par
\trowd\intbl Line 1\par Line 2\cell Second cell\cell\row
\pard After table\par
}"#;
        let parsed = parse_rtf(rtf).expect("RTF parses");
        assert!(
            parsed.body_html.contains("don\u{2019}t"),
            "rquote: {}",
            parsed.body_html
        );
        assert!(
            parsed.body_html.contains("\u{2018}hi\u{2019}"),
            "lquote: {}",
            parsed.body_html
        );
        assert!(
            parsed.body_html.contains("\u{201C}quote\u{201D}"),
            "dblquote: {}",
            parsed.body_html
        );
        assert!(
            parsed.body_html.contains("10\u{2013}12\u{2014}\u{2022}"),
            "dashes/bullet: {}",
            parsed.body_html
        );
        assert!(
            parsed.body_html.contains("\u{2002}\u{2003}"),
            "enspace/emspace: {}",
            parsed.body_html
        );
        assert!(
            parsed
                .body_html
                .contains("A\u{00A0}B C\u{2011}D E\u{00AD}F"),
            "nbsp/nbhy/shy: {}",
            parsed.body_html
        );
        assert!(
            parsed.body_html.contains(
                "<table><tr><td>Line 1<br/>Line 2</td><td>Second cell</td></tr></table><p>After table</p>"
            ),
            "multi-paragraph table cell broke table: {}",
            parsed.body_html
        );
    }

    #[test]
    fn eml_keeps_mixed_parts_prefers_html_in_alternative_renders_rfc822_and_handles_missing_end() {
        let eml = concat!(
            "From: sender@example.org\r\n",
            "Subject: Mixed Test\r\n",
            "Content-Type: multipart/mixed; boundary=\"MIX\"\r\n",
            "\r\n",
            "--MIX\r\n",
            "Content-Type: multipart/alternative; boundary=\"ALT\"\r\n",
            "\r\n",
            "--ALT\r\n",
            "Content-Type: text/plain\r\n",
            "\r\n",
            "PlainAlternativeShouldBeSkipped\r\n",
            "--ALT\r\n",
            "Content-Type: text/html\r\n",
            "\r\n",
            "<p>RichHtmlAlternative</p>\r\n",
            "--ALT--\r\n",
            "--MIX\r\n",
            "Content-Type: message/rfc822\r\n",
            "\r\n",
            "From: inner@example.org\r\n",
            "Subject: Forwarded Note\r\n",
            "Content-Type: text/plain\r\n",
            "\r\n",
            "ForwardedBodyContent\r\n",
            "--MIX\r\n",
            "Content-Type: text/plain\r\n",
            "\r\n",
            "TrailingFooterWithoutClosingBoundary"
        );
        let (raw_headers, raw_body) = split_header_body(eml.as_bytes());
        let headers = parse_rfc5322_headers(raw_headers);
        let mut extracted = ExtractedEmail::default();
        extract_mime_part(&headers, raw_body, 0, &mut extracted);
        let joined = extracted.fragments.join("\n");
        assert!(joined.contains("RichHtmlAlternative"), "got: {joined}");
        assert!(
            !joined.contains("PlainAlternativeShouldBeSkipped"),
            "alternative plain should not duplicate html: {joined}"
        );
        assert!(
            joined.contains("Forwarded Note"),
            "forwarded header missing: {joined}"
        );
        assert!(
            joined.contains("ForwardedBodyContent"),
            "forwarded body missing: {joined}"
        );
        assert!(
            joined.contains("TrailingFooterWithoutClosingBoundary"),
            "mixed plain part or unclosed final part dropped: {joined}"
        );
        assert!(
            extracted.attachments.is_empty(),
            "message/rfc822 should render inline, not as part.bin: {:?}",
            extracted.attachments.len()
        );
    }

    #[test]
    fn doc_preserves_empty_cells_multiparagraph_cells_and_skips_deleted_runs() {
        // Row with empty middle cell `["A", "", "C"]` + multi-paragraph first cell using PAPX flags.
        let text = "L1\rL2\u{0007}\u{0007}C\u{0007}\u{0007}After\r";
        let chars: Vec<char> = text.chars().collect();
        let mut flags = vec![WordParaFlags::default(); chars.len()];
        // Indices: 0='L',1='1',2='\r',3='L',4='2',5='\x07', 6='\x07'(empty cell), 7='C',8='\x07', 9='\x07'(TTP)
        for slot in &mut flags[0..10] {
            slot.in_table = true;
        }
        flags[9].is_ttp = true;
        let html = word_text_to_html(text, &flags);
        assert_eq!(
            html,
            "<table><tr><td>L1<br/>L2</td><td></td><td>C</td></tr></table><p>After</p>"
        );

        // Verify SPRM scanner detects `sprmCFRMarkDel` (0x0800) and `sprmCFVanish` (0x0802).
        assert!(scan_grpprl_chpx_deleted_or_hidden(&[0x00, 0x08, 0x01]));
        assert!(scan_grpprl_chpx_deleted_or_hidden(&[0x02, 0x08, 0x01]));
        assert!(!scan_grpprl_chpx_deleted_or_hidden(&[0x00, 0x08, 0x00]));
    }

    #[test]
    fn xls_applies_date_percentage_formats_biff5_short_strings_and_caps_sparse_cells() {
        fn rec(id: u16, payload: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(4 + payload.len());
            v.extend_from_slice(&id.to_le_bytes());
            v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            v.extend_from_slice(payload);
            v
        }

        // BIFF5 Book stream (`vers = 0x0500`) with XF 0 = built-in date (14), XF 1 = built-in pct (9),
        // and a BIFF5 LABEL record (no flags byte).
        let mut bof5 = vec![0_u8; 8];
        bof5[0..2].copy_from_slice(&0x0500_u16.to_le_bytes());

        let mut xf_date = vec![0_u8; 16];
        xf_date[2..4].copy_from_slice(&14_u16.to_le_bytes());
        let mut xf_pct = vec![0_u8; 16];
        xf_pct[2..4].copy_from_slice(&9_u16.to_le_bytes());

        let bof_global = rec(0x0809, &bof5);
        let xf0_rec = rec(0x00E0, &xf_date);
        let xf1_rec = rec(0x00E0, &xf_pct);
        let eof_rec = rec(0x000A, &[]);

        // BIFF5 BOUNDSHEET: 4-byte off + vis + type + 1-byte cch + raw ASCII name (no flags byte!).
        let sheet_off =
            (bof_global.len() + 4 + 12 + xf0_rec.len() + xf1_rec.len() + eof_rec.len()) as u32;
        let mut bs = Vec::new();
        bs.extend_from_slice(&sheet_off.to_le_bytes());
        bs.push(0);
        bs.push(0);
        bs.push(5);
        bs.extend_from_slice(b"Biff5");
        let bs_rec = rec(0x0085, &bs);

        let mut lbl = Vec::new();
        lbl.extend_from_slice(&0_u16.to_le_bytes());
        lbl.extend_from_slice(&0_u16.to_le_bytes());
        lbl.extend_from_slice(&0_u16.to_le_bytes());
        lbl.extend_from_slice(&5_u16.to_le_bytes());
        lbl.extend_from_slice(b"Hello");

        let mut date_num = Vec::new();
        date_num.extend_from_slice(&0_u16.to_le_bytes());
        date_num.extend_from_slice(&1_u16.to_le_bytes());
        date_num.extend_from_slice(&0_u16.to_le_bytes()); // xf 0 -> fmt 14 (yyyy-mm-dd)
        date_num.extend_from_slice(&45_292.0_f64.to_le_bytes()); // 2024-01-01

        let mut pct_num = Vec::new();
        pct_num.extend_from_slice(&0_u16.to_le_bytes());
        pct_num.extend_from_slice(&2_u16.to_le_bytes());
        pct_num.extend_from_slice(&1_u16.to_le_bytes()); // xf 1 -> fmt 9 (0%)
        pct_num.extend_from_slice(&0.25_f64.to_le_bytes());

        // Row past MAX_ROWS (50_005) triggers truncation diagnostic.
        let mut far_num = Vec::new();
        far_num.extend_from_slice(&50_005_u16.to_le_bytes());
        far_num.extend_from_slice(&0_u16.to_le_bytes());
        far_num.extend_from_slice(&0_u16.to_le_bytes());
        far_num.extend_from_slice(&1.0_f64.to_le_bytes());

        let mut wb = Vec::new();
        wb.extend(bof_global);
        wb.extend(bs_rec);
        wb.extend(xf0_rec);
        wb.extend(xf1_rec);
        wb.extend(&eof_rec);
        wb.extend(rec(0x0809, &bof5));
        wb.extend(rec(0x0204, &lbl));
        wb.extend(rec(0x0203, &date_num));
        wb.extend(rec(0x0203, &pct_num));
        wb.extend(rec(0x0203, &far_num));
        wb.extend(&eof_rec);

        let diag = Diagnostics::new();
        let sheets = parse_biff_workbook(&wb, true, false, 64 << 20, &diag).expect("BIFF5 parses");
        assert_eq!(sheets[0].name, "Biff5");
        assert_eq!(sheets[0].cells.get(&(0, 0)).map(Arc::as_ref), Some("Hello"));
        assert_eq!(
            sheets[0].cells.get(&(0, 1)).map(Arc::as_ref),
            Some("2024-01-01")
        );
        assert_eq!(sheets[0].cells.get(&(0, 2)).map(Arc::as_ref), Some("25%"));
        let warnings = diag.take();
        assert!(
            warnings.iter().any(|w| w.contains("row limit")),
            "expected row truncation warning, got {warnings:?}"
        );
    }

    #[test]
    fn ppt_uses_slidelistwithtext_and_user_edit_persist_dir_skipping_deleted_slides() {
        fn ppt_rec(ver_inst: u16, rec_type: u16, body: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(8 + body.len());
            out.extend_from_slice(&ver_inst.to_le_bytes());
            out.extend_from_slice(&rec_type.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(body);
            out
        }

        // Deleted slide from an older save (offset 0, never referenced by active persist dir).
        let deleted_slide = ppt_rec(0x000F, 0x03EE, &ppt_rec(0, 0x0FA8, b"DeletedOldSlide"));

        // Live slide 1 container (free text box only; title/bullets live in SlideListWithText).
        let live_slide_off = deleted_slide.len() as u32;
        let live_slide = ppt_rec(0x000F, 0x03EE, &ppt_rec(0, 0x0FA8, b"FreeBoxText"));

        // Document container (persist id 1) containing SlideListWithText (0x0FF0, instance 0).
        let doc_off = live_slide_off + live_slide.len() as u32;
        let mut spa_body = vec![0_u8; 20];
        spa_body[0..4].copy_from_slice(&2_u32.to_le_bytes()); // persistIdRef = 2 -> live_slide
        let mut slwt_body = ppt_rec(0, 0x03F3, &spa_body);
        slwt_body.extend(ppt_rec(0, 0x0FA8, b"RealSlideTitle"));
        slwt_body.extend(ppt_rec(0, 0x0FA8, b"RealBulletPoint"));
        let slwt = ppt_rec(0x000F, 0x0FF0, &slwt_body);
        let doc_rec = ppt_rec(0x000F, 0x03E8, &slwt);

        // PersistPtrIncrementalBlock mapping id 1 -> doc_off, id 2 -> live_slide_off.
        let persist_off = doc_off + doc_rec.len() as u32;
        let mut persist_body = Vec::new();
        let header: u32 = 1 | (2 << 20); // start_id = 1, count = 2
        persist_body.extend_from_slice(&header.to_le_bytes());
        persist_body.extend_from_slice(&doc_off.to_le_bytes());
        persist_body.extend_from_slice(&live_slide_off.to_le_bytes());
        let persist_rec = ppt_rec(0, 0x1772, &persist_body);

        // UserEditAtom per [MS-PPT] §2.3.3: offsetLastEdit at 8..12, offsetPersistDir at 12..16,
        // docPersistIdRef at 16..20.
        let mut ue_body = vec![0_u8; 24];
        ue_body[8..12].copy_from_slice(&0_u32.to_le_bytes()); // offsetLastEdit = 0
        ue_body[12..16].copy_from_slice(&persist_off.to_le_bytes());
        ue_body[16..20].copy_from_slice(&1_u32.to_le_bytes()); // docPersistIdRef = 1
        let ue_rec = ppt_rec(0, 0x0FF5, &ue_body);

        let mut stream = Vec::new();
        stream.extend(deleted_slide);
        stream.extend(live_slide);
        stream.extend(doc_rec);
        stream.extend(persist_rec);
        stream.extend(ue_rec);

        let slides = extract_ppt_slides(&stream, None, 64 << 20).expect("extracts PPT slides");
        assert_eq!(slides.len(), 1, "deleted slide must be skipped: {slides:?}");
        assert!(
            slides[0].iter().any(|s| s == "RealSlideTitle"),
            "{slides:?}"
        );
        assert!(
            slides[0].iter().any(|s| s == "RealBulletPoint"),
            "{slides:?}"
        );
        assert!(slides[0].iter().any(|s| s == "FreeBoxText"), "{slides:?}");
        assert!(
            !slides[0].iter().any(|s| s == "DeletedOldSlide"),
            "{slides:?}"
        );
    }

    #[test]
    fn rtf_raw_high_bytes_use_ansicpg_and_eml_prefix_boundaries_and_escaping() {
        // CP1251 raw high bytes 0xCF 0xF0 0xE8 0xE2 0xE5 0xF2 = "Привет"
        let mut rtf = b"{\\rtf1\\ansi\\ansicpg1251 ".to_vec();
        rtf.extend_from_slice(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]);
        rtf.push(b'}');
        let parsed = parse_rtf(&rtf).expect("RTF parses");
        assert!(
            parsed.body_html.contains("Привет"),
            "CP1251 high bytes failed: {}",
            parsed.body_html
        );

        // Nested multipart where outer boundary `BOUND` is a prefix of inner `BOUND_alt`,
        // plus an attachment whose media_type contains HTML metacharacters.
        let eml = concat!(
            "From: a@example.org\r\n",
            "Subject: Nested\r\n",
            "Content-Type: multipart/mixed; boundary=\"BOUND\"\r\n",
            "\r\n",
            "--BOUND\r\n",
            "Content-Type: multipart/alternative; boundary=\"BOUND_alt\"\r\n",
            "\r\n",
            "--BOUND_alt\r\n",
            "Content-Type: text/plain\r\n",
            "\r\n",
            "InnerPlain\r\n",
            "--BOUND_alt\r\n",
            "Content-Type: text/html\r\n",
            "\r\n",
            "<p>InnerHtmlPreserved</p>\r\n",
            "--BOUND_alt--\r\n",
            "--BOUND\r\n",
            "Content-Type: application/x-<bad>&test; name=\"f.bin\"\r\n",
            "Content-Disposition: attachment; filename=\"f.bin\"\r\n",
            "\r\n",
            "abc\r\n",
            "--BOUND--\r\n"
        );
        let (raw_hdr, raw_body) = split_header_body(eml.as_bytes());
        let hdrs = parse_rfc5322_headers(raw_hdr);
        let mut ext = ExtractedEmail::default();
        extract_mime_part(&hdrs, raw_body, 0, &mut ext);
        let joined = ext.fragments.join("\n");
        assert!(
            joined.contains("InnerHtmlPreserved"),
            "prefix boundary shredded inner multipart: {joined}"
        );
        assert_eq!(ext.attachments.len(), 1);
        let doc = open_eml(Arc::from(eml.as_bytes()), &OpenOptions::default()).expect("opens EML");
        assert!(doc.page_count(&CancelToken::new()).expect("pages") >= 1);
    }

    #[test]
    fn doc_clx_preserves_surrogate_pairs_and_stops_at_ccp_text_with_skips() {
        // Main body: "Hi" + deleted "DEL" (3 CPs) + "\u{1F600}" (2 UTF-16 CPs) => 7 CPs total.
        // Footnote immediately after at CP 7..11: "FOOT".
        let mut word_doc = vec![0_u8; 64];
        let body_units: Vec<u16> = "HiDEL\u{1F600}FOOT".encode_utf16().collect();
        let utf16_bytes: Vec<u8> = body_units.iter().flat_map(|u| u.to_le_bytes()).collect();
        word_doc[0..utf16_bytes.len()].copy_from_slice(&utf16_bytes);

        // Single UTF-16LE piece covering all 11 CPs starting at fc = 0.
        let mut clx = Vec::new();
        let plc_len = (2 * 4 + 8) as u32;
        clx.push(0x02);
        clx.extend_from_slice(&plc_len.to_le_bytes());
        clx.extend_from_slice(&0_u32.to_le_bytes());
        clx.extend_from_slice(&(body_units.len() as u32).to_le_bytes());
        clx.extend_from_slice(&0_u16.to_le_bytes());
        clx.extend_from_slice(&0_u32.to_le_bytes()); // fc = 0 (UTF-16LE)
        clx.extend_from_slice(&0_u16.to_le_bytes());

        // Skip "DEL" at byte offsets 4..10 (3 UTF-16 code units).
        let skips = [FcSkipRange { start: 4, end: 10 }];
        let extracted =
            parse_word_clx(&word_doc, &clx, 1 << 20, 7, &skips, &[]).expect("CLX parses");
        assert_eq!(extracted.text, "Hi\u{1F600}");
    }

    #[test]
    fn ppt_detects_encrypted_current_user_and_deduplicates_slide_persist_ids() {
        fn ppt_rec(ver_inst: u16, rec_type: u16, body: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(8 + body.len());
            out.extend_from_slice(&ver_inst.to_le_bytes());
            out.extend_from_slice(&rec_type.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(body);
            out
        }

        // CurrentUserAtom with encrypted headerToken = 0xF3D1C4DF.
        let mut cu_body = vec![0_u8; 20];
        cu_body[0..4].copy_from_slice(&20_u32.to_le_bytes());
        cu_body[4..8].copy_from_slice(&0xF3D1_C4DF_u32.to_le_bytes());
        let cu = ppt_rec(0, 0x0FF6, &cu_body);
        assert!(matches!(
            extract_ppt_slides(&[], Some(&cu), 1 << 20),
            Err(ReflowError::Encrypted)
        ));

        // Duplicate SlidePersistAtom referencing persist_id = 2 twice must deduplicate.
        let slide = ppt_rec(0x000F, 0x03EE, &ppt_rec(0, 0x0FA8, b"SharedSlideBody"));
        let doc_off = slide.len() as u32;
        let mut spa_body = vec![0_u8; 20];
        spa_body[0..4].copy_from_slice(&2_u32.to_le_bytes());
        let mut slwt_body = ppt_rec(0, 0x03F3, &spa_body);
        slwt_body.extend(ppt_rec(0, 0x03F3, &spa_body));
        let doc_rec = ppt_rec(0x000F, 0x03E8, &ppt_rec(0x000F, 0x0FF0, &slwt_body));
        let persist_off = doc_off + doc_rec.len() as u32;
        let mut persist_body = Vec::new();
        persist_body.extend_from_slice(&(1_u32 | (2 << 20)).to_le_bytes());
        persist_body.extend_from_slice(&doc_off.to_le_bytes());
        persist_body.extend_from_slice(&0_u32.to_le_bytes());
        let persist_rec = ppt_rec(0, 0x1772, &persist_body);
        let mut ue_body = vec![0_u8; 20];
        ue_body[12..16].copy_from_slice(&persist_off.to_le_bytes());
        ue_body[16..20].copy_from_slice(&1_u32.to_le_bytes());
        let ue_rec = ppt_rec(0, 0x0FF5, &ue_body);
        let mut stream = slide;
        stream.extend(doc_rec);
        stream.extend(persist_rec);
        stream.extend(ue_rec);

        let slides = extract_ppt_slides(&stream, None, 1 << 20).expect("extracts PPT");
        assert_eq!(
            slides.len(),
            1,
            "duplicate persist_id must collapse: {slides:?}"
        );
    }

    #[test]
    fn xls_shares_sst_arc_deduplicates_boundsheets_and_enforces_limit() {
        fn rec(id: u16, payload: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(4 + payload.len());
            v.extend_from_slice(&id.to_le_bytes());
            v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            v.extend_from_slice(payload);
            v
        }

        let big_str = "A".repeat(4096);
        let mut sst_payload = Vec::new();
        sst_payload.extend_from_slice(&20_u32.to_le_bytes());
        sst_payload.extend_from_slice(&1_u32.to_le_bytes());
        sst_payload.extend_from_slice(&(big_str.len() as u16).to_le_bytes());
        sst_payload.push(0);
        sst_payload.extend_from_slice(big_str.as_bytes());

        let bof_global = rec(0x0809, &[0; 16]);
        let sst_rec = rec(0x00FC, &sst_payload);
        let eof_rec = rec(0x000A, &[]);

        // Two BOUNDSHEET entries pointing to the EXACT same worksheet offset must deduplicate to 1.
        let bs_len = 4 + 4 + 1 + 1 + 1 + 1 + 2; // 14 bytes per record
        let sheet_offset = (bof_global.len() + 2 * bs_len + sst_rec.len() + eof_rec.len()) as u32;
        let make_bs = |name: &[u8]| {
            let mut p = Vec::new();
            p.extend_from_slice(&sheet_offset.to_le_bytes());
            p.push(0);
            p.push(0);
            p.push(name.len() as u8);
            p.push(0);
            p.extend_from_slice(name);
            rec(0x0085, &p)
        };

        let mut wb = Vec::new();
        wb.extend(bof_global);
        wb.extend(make_bs(b"S1"));
        wb.extend(make_bs(b"S2"));
        wb.extend(sst_rec);
        wb.extend(&eof_rec);
        wb.extend(rec(0x0809, &[0; 16]));
        for row in 0..20_u16 {
            let mut ls = Vec::new();
            ls.extend_from_slice(&row.to_le_bytes());
            ls.extend_from_slice(&0_u16.to_le_bytes());
            ls.extend_from_slice(&0_u16.to_le_bytes());
            ls.extend_from_slice(&0_u32.to_le_bytes());
            wb.extend(rec(0x00FD, &ls));
        }
        wb.extend(&eof_rec);

        // Under a 16 KiB limit, 20 references to one 4 KiB SST string succeed because `Arc<str>`
        // is shared (instead of allocating 80 KiB), and duplicate BOUNDSHEET offset collapses to 1.
        let sheets =
            parse_biff_workbook(&wb, false, false, 16_384, &Diagnostics::new()).expect("parses");
        assert_eq!(sheets.len(), 1);
        let a = sheets[0].cells.get(&(0, 0)).expect("row 0");
        let b = sheets[0].cells.get(&(1, 0)).expect("row 1");
        assert!(Arc::ptr_eq(a, b), "LABELSST cells must share Arc<str>");

        // Under a tiny 2 KiB limit, SST exceeds limit cleanly.
        assert!(matches!(
            parse_biff_workbook(&wb, false, false, 2048, &Diagnostics::new()),
            Err(ReflowError::LimitExceeded(_))
        ));
    }

    #[test]
    fn xls_wide_15_column_sheet_paginates_all_columns_without_clipping() {
        use rupdf_display::Event;
        use rupdf_font::FontLibrary;

        fn rec(id: u16, payload: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(4 + payload.len());
            v.extend_from_slice(&id.to_le_bytes());
            v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            v.extend_from_slice(payload);
            v
        }

        let bof_global = rec(
            0x0809,
            &[0x00, 0x06, 0x05, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        let eof_rec = rec(0x000A, &[]);
        let bs_len = 4 + 4 + 1 + 1 + 1 + 1 + 6; // "Wide15"
        let sheet_offset = (bof_global.len() + bs_len + eof_rec.len()) as u32;
        let mut bs = Vec::new();
        bs.extend_from_slice(&sheet_offset.to_le_bytes());
        bs.push(0);
        bs.push(0);
        bs.push(6);
        bs.push(0);
        bs.extend_from_slice(b"Wide15");

        let mut wb = Vec::new();
        wb.extend(bof_global);
        wb.extend(rec(0x0085, &bs));
        wb.extend(&eof_rec);

        // Worksheet BOF + COLINFO (cols 0..=14 width = 22 chars = 22*256 = 5632 -> 115.5pt each).
        wb.extend(rec(
            0x0809,
            &[0x00, 0x06, 0x10, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ));
        let mut colinfo = Vec::new();
        colinfo.extend_from_slice(&0_u16.to_le_bytes());
        colinfo.extend_from_slice(&14_u16.to_le_bytes());
        colinfo.extend_from_slice(&(22_u16 * 256).to_le_bytes());
        colinfo.extend_from_slice(&0_u16.to_le_bytes());
        colinfo.extend_from_slice(&0_u16.to_le_bytes());
        colinfo.extend_from_slice(&0_u16.to_le_bytes());
        wb.extend(rec(0x007D, &colinfo));

        for c in 0..15_u16 {
            let hdr = format!("ColHdr{:02}", c + 1);
            let mut l1 = Vec::new();
            l1.extend_from_slice(&0_u16.to_le_bytes());
            l1.extend_from_slice(&c.to_le_bytes());
            l1.extend_from_slice(&0_u16.to_le_bytes());
            l1.extend_from_slice(&(hdr.len() as u16).to_le_bytes());
            l1.push(0);
            l1.extend_from_slice(hdr.as_bytes());
            wb.extend(rec(0x0204, &l1));

            let val = format!("ValCell{:02}", c + 1);
            let mut l2 = Vec::new();
            l2.extend_from_slice(&1_u16.to_le_bytes());
            l2.extend_from_slice(&c.to_le_bytes());
            l2.extend_from_slice(&0_u16.to_le_bytes());
            l2.extend_from_slice(&(val.len() as u16).to_le_bytes());
            l2.push(0);
            l2.extend_from_slice(val.as_bytes());
            wb.extend(rec(0x0204, &l2));
        }
        wb.extend(&eof_rec);

        let cfb = build_synthetic_cfb(&[("Workbook", &wb)]);
        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };
        let doc = open_legacy_xls(Arc::from(cfb), &opts).expect("opens wide XLS");
        let page_count = doc.page_count(&CancelToken::new()).expect("pages");
        assert!(
            page_count >= 2,
            "15 wide XLS columns must paginate across >= 2 landscape bands, got {page_count}"
        );

        let mut all_text = String::new();
        for p in 0..page_count {
            let (pw, ph) = doc.page_size(p).expect("page size");
            assert!(pw > ph, "wide XLS page {p} should be landscape: {pw}x{ph}");
            let list = doc
                .display_list(p, &PageOptions::default())
                .expect("renders page");
            for event in list.events() {
                if let Event::FillText {
                    text: run,
                    transform,
                    ..
                } = event
                {
                    for span in &run.spans {
                        let tx = span.matrix.concat(*transform).e;
                        assert!(
                            tx <= pw + 2.0,
                            "text '{}' at x={tx} clipped past page width {pw}",
                            span.text()
                        );
                        all_text.push_str(span.text());
                    }
                    all_text.push(' ');
                }
            }
        }
        for c in 1..=15 {
            let hdr = format!("ColHdr{c:02}");
            let val = format!("ValCell{c:02}");
            assert!(all_text.contains(&hdr), "missing {hdr} in: {all_text}");
            assert!(all_text.contains(&val), "missing {val} in: {all_text}");
        }
    }

    #[test]
    fn ppt_renders_headers_footers_dates_slide_numbers_and_embedded_ole_charts() {
        use rupdf_display::Event;
        use rupdf_font::FontLibrary;

        fn ppt_rec(ver_inst: u16, rec_type: u16, body: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(8 + body.len());
            out.extend_from_slice(&ver_inst.to_le_bytes());
            out.extend_from_slice(&rec_type.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(body);
            out
        }
        fn biff_rec(id: u16, payload: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(4 + payload.len());
            v.extend_from_slice(&id.to_le_bytes());
            v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
            v.extend_from_slice(payload);
            v
        }
        fn utf16_bytes(s: &str) -> Vec<u8> {
            s.encode_utf16().flat_map(u16::to_le_bytes).collect()
        }

        // Build an embedded BIFF8 chart CFB workbook containing `SeriesText` (`0x100D`) + cells.
        let mut chart_wb = Vec::new();
        chart_wb.extend(biff_rec(
            0x0809,
            &[0x00, 0x06, 0x05, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ));
        let mut st_title = vec![0_u8, 0, 14, 0];
        st_title.extend_from_slice(b"Embedded Chart");
        chart_wb.extend(biff_rec(0x100D, &st_title));
        let mut lbl = Vec::new();
        lbl.extend_from_slice(&0_u16.to_le_bytes());
        lbl.extend_from_slice(&0_u16.to_le_bytes());
        lbl.extend_from_slice(&0_u16.to_le_bytes());
        lbl.extend_from_slice(&7_u16.to_le_bytes());
        lbl.push(0);
        lbl.extend_from_slice(b"Q1Sales");
        chart_wb.extend(biff_rec(0x0204, &lbl));
        chart_wb.extend(biff_rec(0x000A, &[]));
        let chart_cfb = build_synthetic_cfb(&[("Workbook", &chart_wb)]);
        let chart_zlib = rupdf_codec::encode_flate(&chart_cfb, 6);
        let mut ole_stg_body = (chart_cfb.len() as u32).to_le_bytes().to_vec();
        ole_stg_body.extend_from_slice(&chart_zlib);
        // `ExOleObjStg` (`0x1011`), `recInstance = 1` (compressed -> ver_inst = 0x0010).
        let ole_stg_rec = ppt_rec(0x0010, 0x1011, &ole_stg_body);

        // MainMaster (persistId = 4) with a non-placeholder author banner shape.
        let master_off = ole_stg_rec.len() as u32;
        let master_shape = ppt_rec(0x000F, 0xF004, &ppt_rec(0, 0x0FA8, b"Master Banner"));
        let master_rec = ppt_rec(0x000F, 0x03F8, &master_shape);

        // Slide 1 (persistId = 2) with `SlideAtom` (`fMasterObjects = 1`) and `ExObjRefAtom` (`exObjId = 1`).
        let slide1_off = master_off + master_rec.len() as u32;
        let mut slide_atom_body = vec![0_u8; 24];
        slide_atom_body[20..22].copy_from_slice(&0x0007_u16.to_le_bytes()); // fMasterObjects|Scheme|Bg
        let mut slide1_body = ppt_rec(0, 0x03EF, &slide_atom_body);
        slide1_body.extend(ppt_rec(0, 0x0FA8, b"Revenue Slide"));
        slide1_body.extend(ppt_rec(0, 0x0EEB, &1_u32.to_le_bytes()));
        let slide1_rec = ppt_rec(0x000F, 0x03EE, &slide1_body);

        // Document (persistId = 1) with `HeadersFootersContainer` (`0x0FD9`, instance 3 -> 0x003F),
        // `ExObjList` (`0x0409`) mapping `exObjId=1 -> persistIdRef=3`, Master `SlideListWithText`
        // (`recInstance = 1` -> `0x001F`), and Slide `SlideListWithText` (`recInstance = 0`).
        let doc_off = slide1_off + slide1_rec.len() as u32;
        let mut hf_atom = Vec::new();
        hf_atom.extend_from_slice(&0_u16.to_le_bytes());
        // fHasDate | fHasUserDate | fHasSlideNumber | fHasHeader | fHasFooter = 0x003D
        hf_atom.extend_from_slice(&0x003D_u16.to_le_bytes());
        let mut hf_body = ppt_rec(0, 0x0FDA, &hf_atom);
        hf_body.extend(ppt_rec(0x0000, 0x0FBA, &utf16_bytes("2026-12-31"))); // inst 0: userDate
        hf_body.extend(ppt_rec(0x0010, 0x0FBA, &utf16_bytes("Board Header"))); // inst 1: header
        hf_body.extend(ppt_rec(0x0020, 0x0FBA, &utf16_bytes("Corp Footer"))); // inst 2: footer
        let hf_rec = ppt_rec(0x003F, 0x0FD9, &hf_body);

        let mut ole_atom = vec![0_u8; 24];
        ole_atom[8..12].copy_from_slice(&1_u32.to_le_bytes()); // exObjId = 1
        ole_atom[16..20].copy_from_slice(&3_u32.to_le_bytes()); // persistIdRef = 3 -> ole_stg_rec
        let ex_obj_list = ppt_rec(0x000F, 0x0409, &ppt_rec(0, 0x0FC3, &ole_atom));

        let mut master_spa = vec![0_u8; 20];
        master_spa[0..4].copy_from_slice(&4_u32.to_le_bytes()); // persistIdRef = 4 -> master_rec
        let master_slwt = ppt_rec(0x001F, 0x0FF0, &ppt_rec(0, 0x03F3, &master_spa));

        let mut spa_body = vec![0_u8; 20];
        spa_body[0..4].copy_from_slice(&2_u32.to_le_bytes()); // persistIdRef = 2 -> slide1_rec
        let slwt = ppt_rec(0x000F, 0x0FF0, &ppt_rec(0, 0x03F3, &spa_body));

        let mut doc_body = hf_rec;
        doc_body.extend(ex_obj_list);
        doc_body.extend(master_slwt);
        doc_body.extend(slwt);
        let doc_rec = ppt_rec(0x000F, 0x03E8, &doc_body);

        // PersistPtrIncrementalBlock: id 1 -> doc_off, id 2 -> slide1_off, id 3 -> 0 (ole), id 4 -> master_off.
        let persist_off = doc_off + doc_rec.len() as u32;
        let mut persist_body = Vec::new();
        persist_body.extend_from_slice(&(1_u32 | (4 << 20)).to_le_bytes());
        persist_body.extend_from_slice(&doc_off.to_le_bytes());
        persist_body.extend_from_slice(&slide1_off.to_le_bytes());
        persist_body.extend_from_slice(&0_u32.to_le_bytes());
        persist_body.extend_from_slice(&master_off.to_le_bytes());
        let persist_rec = ppt_rec(0, 0x1772, &persist_body);

        let mut ue_body = vec![0_u8; 24];
        ue_body[12..16].copy_from_slice(&persist_off.to_le_bytes());
        ue_body[16..20].copy_from_slice(&1_u32.to_le_bytes());
        let ue_rec = ppt_rec(0, 0x0FF5, &ue_body);

        let mut ppt_stream = ole_stg_rec;
        ppt_stream.extend(master_rec);
        ppt_stream.extend(slide1_rec);
        ppt_stream.extend(doc_rec);
        ppt_stream.extend(persist_rec);
        ppt_stream.extend(ue_rec);

        let cfb = build_synthetic_cfb(&[("PowerPoint Document", &ppt_stream)]);
        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };
        let doc = open_legacy_ppt(Arc::from(cfb), &opts).expect("opens PPT with HF + OLE chart");
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("slide 0 renders");
        let mut text = String::new();
        for event in list.events() {
            if let Event::FillText { text: run, .. } = event {
                for span in &run.spans {
                    text.push_str(span.text());
                }
                text.push(' ');
            }
        }
        assert!(text.contains("Revenue Slide"), "slide text: {text}");
        assert!(
            text.contains("Master Banner"),
            "master text missing: {text}"
        );
        assert!(text.contains("Board Header"), "header missing: {text}");
        assert!(
            text.contains("2026-12-31") && text.contains("Corp Footer | 1"),
            "date/footer/slide number missing: {text}"
        );
        assert!(
            text.contains("Embedded Chart"),
            "SeriesText missing: {text}"
        );
        assert!(
            text.contains("Q1Sales"),
            "embedded BIFF cell missing: {text}"
        );
    }
}
