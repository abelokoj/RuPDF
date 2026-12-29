//! Bounded pure-Rust `Encapsulated PostScript` (`EPS` / `EPSF`) graphics subset reader.
//!
//! Opens ASCII `%!PS-Adobe-... EPSF-...` files and binary `DOS EPSF` (`C5 D0 D3 C6`) wrappers as
//! single-page [`PagedDocument`]s. Parses `DSC` `%%BoundingBox` / `%%HiResBoundingBox` metadata
//! and executes a strictly bounded, non-Turing-complete `PostScript` drawing subset covering
//! paths, arcs, fills, strokes, dashes, color spaces, transforms, clipping, fonts/text, and
//! inline `image` / `colorimage` bitmaps under [`Limits`] and [`CancelToken`]. Arbitrary
//! Turing-complete `PostScript` constructs return [`ReflowError::Unsupported`].

use std::collections::HashMap;
use std::sync::Arc;

use rupdf_codec::{CodecError, Filter, Predictor, decode as decode_filter};
use rupdf_color::{ColorParams, ColorSpace};
use rupdf_core::{CancelToken, Diagnostics, DocumentFormat, Limits, Matrix, Path, Point, Rect};
use rupdf_display::{
    DisplayList, DisplayListBuilder, Event, FillRule, Image, ImageKind, ImageRequest, ImageSource,
    ImageSourceError, LineCap, LineJoin, Link, MetadataKey, PageError, PageOptions, PagedDocument,
    Paint, Raster, RasterSamples, StrokeStyle, Text, TextFont, TextSpan,
};
use rupdf_font::{FallbackQuery, Font, FontLibrary, WritingMode};

use crate::{OpenOptions, ReflowError};

/// Maximum `EPS` page width or height in points (200 inches).
const MAX_PAGE_SIDE_PT: f32 = 144_000.0;

/// Maximum entries allowed in the user shorthand dictionary.
const MAX_USER_DEFS: usize = 512;

/// Maximum tokens stored in one inline procedure literal `{ ... }`.
const MAX_PROC_TOKENS: usize = 1024;

/// Maximum recursion depth for user-defined shorthand procedures.
const MAX_PROC_DEPTH: usize = 16;

/// Maximum operator steps executed for one `EPS` page (further capped by `Limits::max_script_steps`).
const MAX_STEPS_CAP: u64 = 2_000_000;

/// Maximum number of cubic segments emitted for a single `arc` / `arcn` call.
const MAX_ARC_SEGMENTS: usize = 16;

/// Maximum characters emitted in one `show` string.
const MAX_SHOW_BYTES: usize = 65_536;

/// Opens an `EPS` / `EPSF` document using a fresh [`CancelToken`].
///
/// # Errors
///
/// Returns [`ReflowError::Corrupt`] for invalid headers or truncated binary `DOS EPS` wrappers,
/// [`ReflowError::Unsupported`] for `PostScript` constructs outside the safe graphics subset, or
/// [`ReflowError::LimitExceeded`] when `options.limits` are exceeded.
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    open_with_cancel(data, options, &CancelToken::new())
}

/// Opens an `EPS` / `EPSF` document with cooperative cancellation support.
///
/// # Errors
///
/// Returns [`ReflowError::Cancelled`] if `cancel` is triggered, [`ReflowError::Corrupt`] for
/// malformed headers, [`ReflowError::Unsupported`] for unsupported `PostScript` operators, or
/// [`ReflowError::LimitExceeded`] if resource limits are exceeded.
pub fn open_with_cancel(
    data: Arc<[u8]>,
    options: &OpenOptions,
    cancel: &CancelToken,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    cancel.check()?;
    if data.len() > options.limits.max_decoded_stream {
        return Err(ReflowError::LimitExceeded("EPS file size"));
    }
    let ps = strip_dos_eps_wrapper(&data)?;
    let ps = ps.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(ps);
    if !ps.starts_with(b"%!") {
        return Err(ReflowError::Corrupt("missing PostScript %! header"));
    }

    let dsc = parse_dsc(ps);
    let bbox = match dsc.hires_bbox.or(dsc.bbox) {
        Some(rect) => rect,
        None => {
            options
                .diagnostics
                .warn("EPS missing %%BoundingBox; defaulting to 612x792");
            Rect::new(0.0, 0.0, 612.0, 792.0)
        }
    };
    let width = bbox.width();
    let height = bbox.height();
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return Err(ReflowError::Corrupt("invalid EPS bounding box"));
    }
    if width > MAX_PAGE_SIDE_PT || height > MAX_PAGE_SIDE_PT {
        return Err(ReflowError::LimitExceeded("EPS bounding box"));
    }

    let list = interpret_eps(ps, bbox, options, cancel)?;
    Ok(Arc::new(EpsDocument {
        size: (width, height),
        list: Arc::new(list),
        meta: dsc.meta,
        diagnostics: options.diagnostics.clone(),
    }))
}

/// Strips the 30-byte binary `DOS EPSF` header (`C5 D0 D3 C6`) when present and returns the
/// embedded `PostScript` byte slice.
fn strip_dos_eps_wrapper(data: &[u8]) -> Result<&[u8], ReflowError> {
    if !data.starts_with(b"\xC5\xD0\xD3\xC6") {
        return Ok(data);
    }
    if data.len() < 30 {
        return Err(ReflowError::Corrupt("truncated binary DOS EPS header"));
    }
    let ps_offset = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let ps_length = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    let end = ps_offset
        .checked_add(ps_length)
        .ok_or(ReflowError::Corrupt("overflow in binary DOS EPS header"))?;
    if ps_offset < 30 || ps_length == 0 || end > data.len() {
        return Err(ReflowError::Corrupt(
            "invalid binary DOS EPS section bounds",
        ));
    }
    Ok(&data[ps_offset..end])
}

#[derive(Debug, Default)]
struct EpsMeta {
    title: Option<String>,
    creator: Option<String>,
    creation_date: Option<String>,
}

#[derive(Debug, Default)]
struct DscInfo {
    bbox: Option<Rect>,
    hires_bbox: Option<Rect>,
    meta: EpsMeta,
}

/// Parses `DSC` comments from the header and trailer of `ps`.
fn parse_dsc(ps: &[u8]) -> DscInfo {
    let mut info = DscInfo::default();
    let mut in_preview = false;
    for raw_line in ps.split(|&b| b == b'\n' || b == b'\r') {
        let line = trim_ascii(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with(b"%%BeginPreview:") {
            in_preview = true;
            continue;
        }
        if line.starts_with(b"%%EndPreview") {
            in_preview = false;
            continue;
        }
        if in_preview || !line.starts_with(b"%%") {
            continue;
        }
        if let Some(rest) = line.strip_prefix(b"%%HiResBoundingBox:") {
            if let Some(rect) = parse_bbox_numbers(rest) {
                info.hires_bbox = Some(rect);
            }
        } else if let Some(rest) = line.strip_prefix(b"%%BoundingBox:") {
            if let Some(rect) = parse_bbox_numbers(rest) {
                info.bbox = Some(rect);
            }
        } else if let Some(rest) = line.strip_prefix(b"%%Title:") {
            let text = String::from_utf8_lossy(trim_ascii(rest)).into_owned();
            if !text.is_empty() && info.meta.title.is_none() {
                info.meta.title = Some(text);
            }
        } else if let Some(rest) = line.strip_prefix(b"%%Creator:") {
            let text = String::from_utf8_lossy(trim_ascii(rest)).into_owned();
            if !text.is_empty() && info.meta.creator.is_none() {
                info.meta.creator = Some(text);
            }
        } else if let Some(rest) = line.strip_prefix(b"%%CreationDate:") {
            let text = String::from_utf8_lossy(trim_ascii(rest)).into_owned();
            if !text.is_empty() && info.meta.creation_date.is_none() {
                info.meta.creation_date = Some(text);
            }
        }
    }
    info
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map_or(start, |idx| idx + 1);
    &bytes[start..end]
}

fn parse_bbox_numbers(bytes: &[u8]) -> Option<Rect> {
    let text = std::str::from_utf8(trim_ascii(bytes)).ok()?;
    if text.starts_with("(atend)") {
        return None;
    }
    let mut nums = text.split_whitespace().map(|tok| tok.parse::<f32>().ok());
    let llx = nums.next()??;
    let lly = nums.next()??;
    let urx = nums.next()??;
    let ury = nums.next()??;
    if llx.is_finite()
        && lly.is_finite()
        && urx.is_finite()
        && ury.is_finite()
        && urx > llx
        && ury > lly
    {
        Some(Rect::new(llx, lly, urx, ury))
    } else {
        None
    }
}

struct EpsDocument {
    size: (f32, f32),
    list: Arc<DisplayList>,
    meta: EpsMeta,
    diagnostics: Diagnostics,
}

impl PagedDocument for EpsDocument {
    fn format(&self) -> DocumentFormat {
        DocumentFormat::Eps
    }

    fn page_count(&self, _cancel: &CancelToken) -> Result<usize, PageError> {
        Ok(1)
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32), PageError> {
        if page != 0 {
            return Err(PageError::NoSuchPage(page));
        }
        Ok(self.size)
    }

    fn display_list(
        &self,
        page: usize,
        options: &PageOptions,
    ) -> Result<Arc<DisplayList>, PageError> {
        options.cancel.check()?;
        if page != 0 {
            return Err(PageError::NoSuchPage(page));
        }
        Ok(Arc::clone(&self.list))
    }

    fn links(&self, page: usize) -> Result<Vec<Link>, PageError> {
        if page != 0 {
            return Err(PageError::NoSuchPage(page));
        }
        Ok(Vec::new())
    }

    fn metadata(&self, key: MetadataKey) -> Option<String> {
        match key {
            MetadataKey::Format => Some("EPS".to_owned()),
            MetadataKey::Title => self.meta.title.clone(),
            MetadataKey::Creator => self.meta.creator.clone(),
            MetadataKey::CreationDate => self.meta.creation_date.clone(),
            _ => None,
        }
    }

    fn take_warnings(&self) -> Vec<String> {
        self.diagnostics.take()
    }
}

// ---------------------------------------------------------------------------
// Bounded PostScript Token Stream
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Token {
    Number(f64),
    LiteralName(String),
    Operator(String),
    String(Vec<u8>),
    ArrayStart,
    ArrayEnd,
    DictStart,
    DictEnd,
    Proc(Vec<Token>),
}

struct Lexer<'a> {
    data: &'a [u8],
    pos: usize,
    max_depth: usize,
}

impl<'a> Lexer<'a> {
    const fn new(data: &'a [u8], max_depth: usize) -> Self {
        Self {
            data,
            pos: 0,
            max_depth,
        }
    }

    fn skip_ws_and_comments(&mut self) {
        while let Some(&b) = self.data.get(self.pos) {
            if b.is_ascii_whitespace() || b == 0 {
                self.pos += 1;
            } else if b == b'%' {
                while let Some(&c) = self.data.get(self.pos) {
                    self.pos += 1;
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn next_token(&mut self, depth: usize) -> Result<Option<Token>, ReflowError> {
        self.skip_ws_and_comments();
        let Some(&b) = self.data.get(self.pos) else {
            return Ok(None);
        };
        match b {
            b'(' => Ok(Some(Token::String(self.read_paren_string()?))),
            b'<' => {
                if self.data.get(self.pos + 1) == Some(&b'<') {
                    self.pos += 2;
                    Ok(Some(Token::DictStart))
                } else if self.data.get(self.pos + 1) == Some(&b'~') {
                    Ok(Some(Token::String(self.read_ascii85_string()?)))
                } else {
                    Ok(Some(Token::String(self.read_hex_string()?)))
                }
            }
            b'>' if self.data.get(self.pos + 1) == Some(&b'>') => {
                self.pos += 2;
                Ok(Some(Token::DictEnd))
            }
            b'[' => {
                self.pos += 1;
                Ok(Some(Token::ArrayStart))
            }
            b']' => {
                self.pos += 1;
                Ok(Some(Token::ArrayEnd))
            }
            b'{' => {
                if depth >= self.max_depth {
                    return Err(ReflowError::LimitExceeded("EPS procedure nesting depth"));
                }
                self.pos += 1;
                let mut body = Vec::new();
                loop {
                    self.skip_ws_and_comments();
                    match self.data.get(self.pos) {
                        Some(&b'}') => {
                            self.pos += 1;
                            break;
                        }
                        None => return Err(ReflowError::Corrupt("unterminated EPS procedure")),
                        Some(_) => {
                            if body.len() >= MAX_PROC_TOKENS {
                                return Err(ReflowError::LimitExceeded("EPS procedure size"));
                            }
                            if let Some(tok) = self.next_token(depth + 1)? {
                                body.push(tok);
                            }
                        }
                    }
                }
                Ok(Some(Token::Proc(body)))
            }
            b'}' => Err(ReflowError::Corrupt("unexpected '}' in EPS stream")),
            b'/' => {
                self.pos += 1;
                // Immediately evaluated names `//name` are treated as literal names in the safe subset.
                if self.data.get(self.pos) == Some(&b'/') {
                    self.pos += 1;
                }
                let word = self.read_word();
                Ok(Some(Token::LiteralName(word)))
            }
            _ => {
                let word = self.read_word();
                if let Some(num) = parse_ps_number(&word) {
                    Ok(Some(Token::Number(num)))
                } else {
                    Ok(Some(Token::Operator(word)))
                }
            }
        }
    }

    fn read_word(&mut self) -> String {
        let start = self.pos;
        while let Some(&b) = self.data.get(self.pos) {
            if is_ps_delimiter(b) {
                break;
            }
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.data[start..self.pos]).into_owned()
    }

    fn read_paren_string(&mut self) -> Result<Vec<u8>, ReflowError> {
        self.pos += 1; // skip '('
        let mut out = Vec::new();
        let mut depth = 1_usize;
        while let Some(&b) = self.data.get(self.pos) {
            self.pos += 1;
            if out.len() >= MAX_SHOW_BYTES {
                return Err(ReflowError::LimitExceeded("EPS string length"));
            }
            match b {
                b'(' => {
                    depth += 1;
                    out.push(b'(');
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    out.push(b')');
                }
                b'\\' => {
                    let Some(&esc) = self.data.get(self.pos) else {
                        break;
                    };
                    self.pos += 1;
                    match esc {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'\\' | b'(' | b')' => out.push(esc),
                        b'\r' => {
                            if self.data.get(self.pos) == Some(&b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut val = u32::from(esc - b'0');
                            for _ in 0..2 {
                                if let Some(&d @ b'0'..=b'7') = self.data.get(self.pos) {
                                    self.pos += 1;
                                    val = val * 8 + u32::from(d - b'0');
                                } else {
                                    break;
                                }
                            }
                            out.push((val & 0xFF) as u8);
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
        Err(ReflowError::Corrupt("unterminated EPS string"))
    }

    fn read_hex_string(&mut self) -> Result<Vec<u8>, ReflowError> {
        self.pos += 1; // skip '<'
        let mut out = Vec::new();
        let mut hi: Option<u8> = None;
        while let Some(&b) = self.data.get(self.pos) {
            self.pos += 1;
            if b == b'>' {
                if let Some(nibble) = hi {
                    out.push(nibble << 4);
                }
                return Ok(out);
            }
            if b.is_ascii_whitespace() {
                continue;
            }
            let Some(val) = hex_nibble(b) else {
                return Err(ReflowError::Corrupt("invalid hex digit in EPS string"));
            };
            if out.len() >= MAX_SHOW_BYTES {
                return Err(ReflowError::LimitExceeded("EPS hex string length"));
            }
            if let Some(first) = hi.take() {
                out.push((first << 4) | val);
            } else {
                hi = Some(val);
            }
        }
        Err(ReflowError::Corrupt("unterminated EPS hex string"))
    }

    fn read_ascii85_string(&mut self) -> Result<Vec<u8>, ReflowError> {
        self.pos += 2; // skip '<~'
        let start = self.pos;
        while self.pos + 1 < self.data.len() {
            if self.data[self.pos] == b'~' && self.data[self.pos + 1] == b'>' {
                let slice = &self.data[start..self.pos + 2];
                self.pos += 2;
                let decoded = decode_filter(slice, &Filter::Ascii85, MAX_SHOW_BYTES);
                if matches!(decoded.error, Some(CodecError::LimitExceeded)) {
                    return Err(ReflowError::LimitExceeded("EPS ASCII85 string"));
                }
                return Ok(decoded.data);
            }
            self.pos += 1;
        }
        Err(ReflowError::Corrupt("unterminated EPS ASCII85 string"))
    }

    /// Reads inline filtered image data up to the filter's EOD marker (`~>` for `ASCII85`, `>` for
    /// `ASCIIHex`) and runs the filter chain in order.
    fn read_filtered_stream(
        &mut self,
        filters: &[ImageFilterKind],
        expected_len: usize,
        limit: usize,
    ) -> Result<Vec<u8>, ReflowError> {
        // Consume optional spaces and one newline separator immediately after `image`.
        while matches!(self.data.get(self.pos), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
        if self.data.get(self.pos) == Some(&b'\r') {
            self.pos += 1;
        }
        if self.data.get(self.pos) == Some(&b'\n') {
            self.pos += 1;
        }

        let Some(first) = filters.first() else {
            return self.read_raw_bytes(expected_len, limit);
        };
        let raw_slice = match first {
            ImageFilterKind::Ascii85 => {
                let start = self.pos;
                let mut found = None;
                while self.pos + 1 < self.data.len() {
                    if self.data[self.pos] == b'~' && self.data[self.pos + 1] == b'>' {
                        let end = self.pos + 2;
                        self.pos = end;
                        found = Some(&self.data[start..end]);
                        break;
                    }
                    self.pos += 1;
                }
                found.ok_or(ReflowError::Corrupt(
                    "unterminated EPS ASCII85 image stream",
                ))?
            }
            ImageFilterKind::AsciiHex => {
                let start = self.pos;
                let mut found = None;
                while self.pos < self.data.len() {
                    if self.data[self.pos] == b'>' {
                        let end = self.pos + 1;
                        self.pos = end;
                        found = Some(&self.data[start..end]);
                        break;
                    }
                    self.pos += 1;
                }
                found.ok_or(ReflowError::Corrupt(
                    "unterminated EPS ASCIIHex image stream",
                ))?
            }
            ImageFilterKind::Flate | ImageFilterKind::RunLength => {
                return Err(ReflowError::Unsupported(
                    "binary-only inline image stream without ASCII filter",
                ));
            }
        };

        let mut buf = raw_slice.to_vec();
        for kind in filters {
            let filter = match kind {
                ImageFilterKind::Ascii85 => Filter::Ascii85,
                ImageFilterKind::AsciiHex => Filter::AsciiHex,
                ImageFilterKind::Flate => Filter::Flate(Predictor::default()),
                ImageFilterKind::RunLength => Filter::RunLength,
            };
            let decoded = decode_filter(&buf, &filter, limit);
            if matches!(decoded.error, Some(CodecError::LimitExceeded)) {
                return Err(ReflowError::LimitExceeded("EPS image stream"));
            }
            buf = decoded.data;
        }
        Ok(buf)
    }

    fn read_inline_hex(&mut self, byte_count: usize, limit: usize) -> Result<Vec<u8>, ReflowError> {
        if byte_count > limit {
            return Err(ReflowError::LimitExceeded("EPS image data"));
        }
        let mut out = Vec::with_capacity(byte_count);
        let mut hi: Option<u8> = None;
        while out.len() < byte_count {
            let Some(&b) = self.data.get(self.pos) else {
                break;
            };
            if b == b'%' {
                while let Some(&c) = self.data.get(self.pos) {
                    self.pos += 1;
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                }
                continue;
            }
            self.pos += 1;
            if b.is_ascii_whitespace() {
                continue;
            }
            let Some(val) = hex_nibble(b) else {
                return Err(ReflowError::Corrupt("invalid hex digit in EPS image data"));
            };
            if let Some(first) = hi.take() {
                out.push((first << 4) | val);
            } else {
                hi = Some(val);
            }
        }
        out.resize(byte_count, 0);
        Ok(out)
    }

    fn read_raw_bytes(&mut self, byte_count: usize, limit: usize) -> Result<Vec<u8>, ReflowError> {
        if byte_count > limit {
            return Err(ReflowError::LimitExceeded("EPS image data"));
        }
        let end = self.pos.saturating_add(byte_count).min(self.data.len());
        let mut out = self.data[self.pos..end].to_vec();
        self.pos = end;
        out.resize(byte_count, 0);
        Ok(out)
    }
}

const fn is_ps_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || b == 0
        || matches!(
            b,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_ps_number(word: &str) -> Option<f64> {
    if let Some((base_str, digits)) = word.split_once('#') {
        let base: u32 = base_str.parse().ok()?;
        if (2..=36).contains(&base) && !digits.is_empty() {
            let val = i64::from_str_radix(digits, base).ok()?;
            return Some(val as f64);
        }
        return None;
    }
    let val: f64 = word.parse().ok()?;
    val.is_finite().then_some(val)
}

// ---------------------------------------------------------------------------
// Interpreter State & Safe Execution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageFilterKind {
    Ascii85,
    AsciiHex,
    Flate,
    RunLength,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorMode {
    Gray,
    Rgb,
    Cmyk,
}

#[derive(Debug, Clone)]
struct FontSpec {
    name: String,
    matrix: Matrix,
}

#[derive(Debug, Clone)]
enum PsValue {
    Number(f64),
    Bool(bool),
    Null,
    Mark,
    Save,
    Name(String),
    String(Vec<u8>),
    Array(Vec<PsValue>),
    Dict(Vec<(String, PsValue)>),
    Proc(Vec<Token>),
    Font(FontSpec),
    CurrentFile(Vec<ImageFilterKind>),
}

impl PsValue {
    fn as_f32(&self) -> Option<f32> {
        match *self {
            Self::Number(n) if n.is_finite() => Some(n as f32),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Number(n) if n.is_finite() => Some(n),
            _ => None,
        }
    }

    fn as_matrix(&self) -> Option<Matrix> {
        let Self::Array(items) = self else {
            return None;
        };
        if items.len() != 6 {
            return None;
        }
        Some(Matrix::new(
            items[0].as_f32()?,
            items[1].as_f32()?,
            items[2].as_f32()?,
            items[3].as_f32()?,
            items[4].as_f32()?,
            items[5].as_f32()?,
        ))
    }
}

#[derive(Debug, Clone)]
struct GState {
    ctm: Matrix,
    paint: Paint,
    color_mode: ColorMode,
    stroke: StrokeStyle,
    font: Option<FontSpec>,
    clip_depth: usize,
}

impl GState {
    fn new(base_ctm: Matrix) -> Self {
        Self {
            ctm: base_ctm,
            paint: Paint::gray(0.0),
            color_mode: ColorMode::Gray,
            stroke: StrokeStyle::default(),
            font: None,
            clip_depth: 0,
        }
    }
}

struct Interpreter<'a> {
    limits: Limits,
    max_operand_stack: usize,
    max_gstack: usize,
    max_steps: u64,
    steps: u64,
    cancel: &'a CancelToken,
    fonts: Arc<FontLibrary>,
    fallback_fonts: Option<FontLibrary>,
    diagnostics: Diagnostics,
    base_ctm: Matrix,
    state: GState,
    gstack: Vec<GState>,
    ostack: Vec<PsValue>,
    defs: HashMap<String, PsValue>,
    path: Path,
    current_point: Option<Point>,
    total_clips: usize,
    builder: DisplayListBuilder,
    finished: bool,
}

fn interpret_eps(
    ps: &[u8],
    bbox: Rect,
    options: &OpenOptions,
    cancel: &CancelToken,
) -> Result<DisplayList, ReflowError> {
    let page_bounds = Rect::new(0.0, 0.0, bbox.width(), bbox.height());
    let base_ctm = Matrix::new(1.0, 0.0, 0.0, -1.0, -bbox.x0, bbox.y1);
    let max_gstack = options.limits.max_depth.clamp(1, 512);
    let max_operand_stack = options.limits.max_depth.saturating_mul(8).clamp(32, 4096);
    let max_steps = options.limits.max_script_steps.min(MAX_STEPS_CAP).max(1);

    let mut interp = Interpreter {
        limits: options.limits,
        max_operand_stack,
        max_gstack,
        max_steps,
        steps: 0,
        cancel,
        fonts: Arc::clone(&options.fonts),
        fallback_fonts: None,
        diagnostics: options.diagnostics.clone(),
        base_ctm,
        state: GState::new(base_ctm),
        gstack: Vec::new(),
        ostack: Vec::new(),
        defs: HashMap::new(),
        path: Path::new(),
        current_point: None,
        total_clips: 0,
        builder: DisplayList::builder(page_bounds),
        finished: false,
    };

    let mut lexer = Lexer::new(ps, max_gstack.min(32));
    while !interp.finished {
        let Some(token) = lexer.next_token(0)? else {
            break;
        };
        interp.exec_token(token, Some(&mut lexer), 0)?;
    }

    while interp.total_clips > 0 {
        interp.builder.push(Event::PopClip);
        interp.total_clips -= 1;
    }
    Ok(interp.builder.finish())
}

impl Interpreter<'_> {
    fn tick(&mut self) -> Result<(), ReflowError> {
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err(ReflowError::LimitExceeded("EPS interpreter steps"));
        }
        if self.steps.is_multiple_of(256) {
            self.cancel.check()?;
        }
        Ok(())
    }

    fn push(&mut self, value: PsValue) -> Result<(), ReflowError> {
        if self.ostack.len() >= self.max_operand_stack {
            return Err(ReflowError::LimitExceeded("EPS operand stack"));
        }
        self.ostack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> Result<PsValue, ReflowError> {
        self.ostack
            .pop()
            .ok_or(ReflowError::Corrupt("EPS operand stack underflow"))
    }

    fn pop_f32(&mut self) -> Result<f32, ReflowError> {
        self.pop()?
            .as_f32()
            .ok_or(ReflowError::Corrupt("expected number on EPS operand stack"))
    }

    fn pop_point(&mut self) -> Result<Point, ReflowError> {
        let y = self.pop_f32()?;
        let x = self.pop_f32()?;
        Ok(Point::new(x, y))
    }

    fn exec_token(
        &mut self,
        token: Token,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        self.tick()?;
        match token {
            Token::Number(n) => self.push(PsValue::Number(n)),
            Token::LiteralName(name) => self.push(PsValue::Name(name)),
            Token::String(bytes) => self.push(PsValue::String(bytes)),
            Token::ArrayStart | Token::DictStart => self.push(PsValue::Mark),
            Token::ArrayEnd => self.close_array(),
            Token::DictEnd => self.close_dict(),
            Token::Proc(body) => self.push(PsValue::Proc(body)),
            Token::Operator(op) => self.exec_operator(&op, lexer.as_deref_mut(), proc_depth),
        }
    }

    fn close_array(&mut self) -> Result<(), ReflowError> {
        let mark_pos = self
            .ostack
            .iter()
            .rposition(|v| matches!(v, PsValue::Mark))
            .ok_or(ReflowError::Corrupt("unmatched ']' in EPS"))?;
        let items = self.ostack.drain(mark_pos + 1..).collect();
        let _ = self.ostack.pop(); // remove mark
        self.push(PsValue::Array(items))
    }

    fn close_dict(&mut self) -> Result<(), ReflowError> {
        let mark_pos = self
            .ostack
            .iter()
            .rposition(|v| matches!(v, PsValue::Mark))
            .ok_or(ReflowError::Corrupt("unmatched '>>' in EPS"))?;
        let raw: Vec<PsValue> = self.ostack.drain(mark_pos + 1..).collect();
        let _ = self.ostack.pop(); // remove mark
        if !raw.len().is_multiple_of(2) {
            return Err(ReflowError::Corrupt(
                "odd key/value count in EPS dictionary",
            ));
        }
        let mut pairs = Vec::with_capacity(raw.len() / 2);
        let mut iter = raw.into_iter();
        while let (Some(k), Some(v)) = (iter.next(), iter.next()) {
            let key = match k {
                PsValue::Name(name) => name,
                PsValue::String(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                _ => return Err(ReflowError::Corrupt("non-name key in EPS dictionary")),
            };
            pairs.push((key, v));
        }
        self.push(PsValue::Dict(pairs))
    }

    fn exec_operator(
        &mut self,
        op: &str,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        if let Some(bound) = self.defs.get(op).cloned() {
            return match bound {
                PsValue::Proc(tokens) => {
                    if proc_depth >= MAX_PROC_DEPTH.min(self.max_gstack) {
                        return Err(ReflowError::LimitExceeded("EPS procedure call depth"));
                    }
                    for tok in tokens {
                        if self.finished {
                            break;
                        }
                        self.exec_token(tok, lexer.as_deref_mut(), proc_depth + 1)?;
                    }
                    Ok(())
                }
                other => self.push(other),
            };
        }

        match op {
            // --- Path construction ---
            "newpath" => {
                self.path = Path::new();
                self.current_point = None;
            }
            "moveto" => {
                let p = self.pop_point()?;
                self.path.move_to(p);
                self.current_point = Some(p);
            }
            "rmoveto" => {
                let d = self.pop_point()?;
                let cur = self
                    .current_point
                    .ok_or(ReflowError::Corrupt("rmoveto without current point"))?;
                let next = Point::new(cur.x + d.x, cur.y + d.y);
                self.path.move_to(next);
                self.current_point = Some(next);
            }
            "lineto" => {
                let p = self.pop_point()?;
                self.path.line_to(p);
                self.current_point = Some(p);
            }
            "rlineto" => {
                let d = self.pop_point()?;
                let cur = self
                    .current_point
                    .ok_or(ReflowError::Corrupt("rlineto without current point"))?;
                let next = Point::new(cur.x + d.x, cur.y + d.y);
                self.path.line_to(next);
                self.current_point = Some(next);
            }
            "curveto" => {
                let end = self.pop_point()?;
                let c2 = self.pop_point()?;
                let c1 = self.pop_point()?;
                self.path.curve_to(c1, c2, end);
                self.current_point = Some(end);
            }
            "rcurveto" => {
                let de = self.pop_point()?;
                let d2 = self.pop_point()?;
                let d1 = self.pop_point()?;
                let cur = self
                    .current_point
                    .ok_or(ReflowError::Corrupt("rcurveto without current point"))?;
                let c1 = Point::new(cur.x + d1.x, cur.y + d1.y);
                let c2 = Point::new(cur.x + d2.x, cur.y + d2.y);
                let end = Point::new(cur.x + de.x, cur.y + de.y);
                self.path.curve_to(c1, c2, end);
                self.current_point = Some(end);
            }
            "closepath" => {
                self.path.close();
                self.current_point = self.path.current_point();
            }
            "arc" => self.op_arc(ArcDirection::CounterClockwise)?,
            "arcn" => self.op_arc(ArcDirection::Clockwise)?,
            "rectfill" => {
                let rect = self.pop_rect()?;
                let mut p = Path::new();
                p.rect(rect);
                self.builder.push(Event::FillPath {
                    path: Arc::new(p),
                    rule: FillRule::NonZero,
                    transform: self.state.ctm,
                    paint: self.state.paint.clone(),
                });
            }
            "rectstroke" => {
                let rect = self.pop_rect()?;
                let mut p = Path::new();
                p.rect(rect);
                self.builder.push(Event::StrokePath {
                    path: Arc::new(p),
                    style: Arc::new(self.state.stroke.clone()),
                    transform: self.state.ctm,
                    paint: self.state.paint.clone(),
                });
            }
            "rectclip" => {
                let rect = self.pop_rect()?;
                let mut p = Path::new();
                p.rect(rect);
                self.builder.push(Event::ClipPath {
                    path: Arc::new(p),
                    rule: FillRule::NonZero,
                    transform: self.state.ctm,
                });
                self.total_clips += 1;
            }

            // --- Painting ---
            "fill" => {
                if !self.path.is_empty() {
                    let path = std::mem::take(&mut self.path);
                    self.builder.push(Event::FillPath {
                        path: Arc::new(path),
                        rule: FillRule::NonZero,
                        transform: self.state.ctm,
                        paint: self.state.paint.clone(),
                    });
                }
                self.current_point = None;
            }
            "eofill" => {
                if !self.path.is_empty() {
                    let path = std::mem::take(&mut self.path);
                    self.builder.push(Event::FillPath {
                        path: Arc::new(path),
                        rule: FillRule::EvenOdd,
                        transform: self.state.ctm,
                        paint: self.state.paint.clone(),
                    });
                }
                self.current_point = None;
            }
            "stroke" => {
                if !self.path.is_empty() {
                    let path = std::mem::take(&mut self.path);
                    self.builder.push(Event::StrokePath {
                        path: Arc::new(path),
                        style: Arc::new(self.state.stroke.clone()),
                        transform: self.state.ctm,
                        paint: self.state.paint.clone(),
                    });
                }
                self.current_point = None;
            }

            // --- Clipping (preserves current path per PostScript PLRM) ---
            "clip" => {
                if !self.path.is_empty() {
                    self.builder.push(Event::ClipPath {
                        path: Arc::new(self.path.clone()),
                        rule: FillRule::NonZero,
                        transform: self.state.ctm,
                    });
                    self.total_clips += 1;
                }
            }
            "eoclip" => {
                if !self.path.is_empty() {
                    self.builder.push(Event::ClipPath {
                        path: Arc::new(self.path.clone()),
                        rule: FillRule::EvenOdd,
                        transform: self.state.ctm,
                    });
                    self.total_clips += 1;
                }
            }

            // --- Color ---
            "setgray" => {
                let g = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::gray(g);
                self.state.color_mode = ColorMode::Gray;
            }
            "setrgbcolor" => {
                let b = self.pop_f32()?.clamp(0.0, 1.0);
                let g = self.pop_f32()?.clamp(0.0, 1.0);
                let r = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::rgb(r, g, b);
                self.state.color_mode = ColorMode::Rgb;
            }
            "setcmykcolor" => {
                let k = self.pop_f32()?.clamp(0.0, 1.0);
                let y = self.pop_f32()?.clamp(0.0, 1.0);
                let m = self.pop_f32()?.clamp(0.0, 1.0);
                let c = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::cmyk(c, m, y, k);
                self.state.color_mode = ColorMode::Cmyk;
            }
            "setcolorspace" => {
                let val = self.pop()?;
                let name = match &val {
                    PsValue::Name(n) => n.as_str(),
                    PsValue::Array(items) => match items.first() {
                        Some(PsValue::Name(n)) => n.as_str(),
                        _ => "",
                    },
                    _ => "",
                };
                self.state.color_mode = match name {
                    "DeviceGray" => ColorMode::Gray,
                    "DeviceRGB" => ColorMode::Rgb,
                    "DeviceCMYK" => ColorMode::Cmyk,
                    _ => {
                        return Err(ReflowError::Unsupported(
                            "unsupported PostScript color space",
                        ));
                    }
                };
            }
            "setcolor" => match self.state.color_mode {
                ColorMode::Gray => {
                    let g = self.pop_f32()?.clamp(0.0, 1.0);
                    self.state.paint = Paint::gray(g);
                }
                ColorMode::Rgb => {
                    let b = self.pop_f32()?.clamp(0.0, 1.0);
                    let g = self.pop_f32()?.clamp(0.0, 1.0);
                    let r = self.pop_f32()?.clamp(0.0, 1.0);
                    self.state.paint = Paint::rgb(r, g, b);
                }
                ColorMode::Cmyk => {
                    let k = self.pop_f32()?.clamp(0.0, 1.0);
                    let y = self.pop_f32()?.clamp(0.0, 1.0);
                    let m = self.pop_f32()?.clamp(0.0, 1.0);
                    let c = self.pop_f32()?.clamp(0.0, 1.0);
                    self.state.paint = Paint::cmyk(c, m, y, k);
                }
            },

            // --- Stroke parameters ---
            "setlinewidth" => {
                let w = self.pop_f32()?.abs();
                self.state.stroke.width = w;
            }
            "setlinecap" => {
                let cap = match self.pop_f32()?.round() as i32 {
                    1 => LineCap::Round,
                    2 => LineCap::Square,
                    _ => LineCap::Butt,
                };
                self.state.stroke.start_cap = cap;
                self.state.stroke.dash_cap = cap;
                self.state.stroke.end_cap = cap;
            }
            "setlinejoin" => {
                self.state.stroke.join = match self.pop_f32()?.round() as i32 {
                    1 => LineJoin::Round,
                    2 => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                };
            }
            "setmiterlimit" => {
                let limit = self.pop_f32()?.max(1.0);
                self.state.stroke.miter_limit = limit;
            }
            "setdash" => {
                let phase = self.pop_f32()?;
                let arr = self.pop()?;
                let PsValue::Array(items) = arr else {
                    return Err(ReflowError::Corrupt("expected dash array for setdash"));
                };
                let mut dashes = Vec::with_capacity(items.len());
                for item in items {
                    let d = item
                        .as_f32()
                        .ok_or(ReflowError::Corrupt("non-numeric dash length"))?;
                    dashes.push(d.max(0.0));
                }
                self.state.stroke.dashes = dashes.into();
                self.state.stroke.dash_phase = phase;
            }

            // --- Graphics state & transforms ---
            "gsave" => self.push_gstate()?,
            "grestore" => self.pop_gstate(),
            "save" => {
                self.push_gstate()?;
                self.push(PsValue::Save)?;
            }
            "restore" => {
                let _ = self.pop()?;
                self.pop_gstate();
            }
            "initgraphics" => {
                self.pop_clips_to(0);
                self.state = GState::new(self.base_ctm);
                self.path = Path::new();
                self.current_point = None;
            }
            "initclip" => self.pop_clips_to(0),
            "translate" => {
                let ty = self.pop_f32()?;
                let tx = self.pop_f32()?;
                self.state.ctm = Matrix::translate(tx, ty).concat(self.state.ctm);
            }
            "scale" => {
                let sy = self.pop_f32()?;
                let sx = self.pop_f32()?;
                self.state.ctm = Matrix::scale(sx, sy).concat(self.state.ctm);
            }
            "rotate" => {
                let angle = self.pop_f32()?;
                self.state.ctm = Matrix::rotate(angle).concat(self.state.ctm);
            }
            "concat" => {
                let val = self.pop()?;
                let m = val
                    .as_matrix()
                    .ok_or(ReflowError::Corrupt("expected 6-element matrix for concat"))?;
                self.state.ctm = m.concat(self.state.ctm);
            }

            // --- Fonts & text ---
            "findfont" => {
                let key = self.pop()?;
                let name = match key {
                    PsValue::Name(n) => n,
                    PsValue::String(b) => String::from_utf8_lossy(&b).into_owned(),
                    _ => return Err(ReflowError::Corrupt("expected font name for findfont")),
                };
                self.push(PsValue::Font(FontSpec {
                    name,
                    matrix: Matrix::IDENTITY,
                }))?;
            }
            "scalefont" => {
                let scale = self.pop_f32()?;
                let PsValue::Font(mut spec) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected font for scalefont"));
                };
                spec.matrix = Matrix::scale(scale, scale).concat(spec.matrix);
                self.push(PsValue::Font(spec))?;
            }
            "makefont" => {
                let mat_val = self.pop()?;
                let m = mat_val
                    .as_matrix()
                    .ok_or(ReflowError::Corrupt("expected matrix for makefont"))?;
                let PsValue::Font(mut spec) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected font for makefont"));
                };
                spec.matrix = m.concat(spec.matrix);
                self.push(PsValue::Font(spec))?;
            }
            "setfont" => {
                let PsValue::Font(spec) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected font for setfont"));
                };
                self.state.font = Some(spec);
            }
            "selectfont" => {
                let scale_or_mat = self.pop()?;
                let key = self.pop()?;
                let name = match key {
                    PsValue::Name(n) => n,
                    PsValue::String(b) => String::from_utf8_lossy(&b).into_owned(),
                    _ => return Err(ReflowError::Corrupt("expected font name for selectfont")),
                };
                let matrix = match scale_or_mat {
                    PsValue::Number(s) if s.is_finite() => Matrix::scale(s as f32, s as f32),
                    other => other.as_matrix().ok_or(ReflowError::Corrupt(
                        "expected scale or matrix for selectfont",
                    ))?,
                };
                self.state.font = Some(FontSpec { name, matrix });
            }
            "show" => {
                let PsValue::String(bytes) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for show"));
                };
                self.op_show(&bytes, Point::default())?;
            }
            "ashow" => {
                let PsValue::String(bytes) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for ashow"));
                };
                let ay = self.pop_f32()?;
                let ax = self.pop_f32()?;
                self.op_show(&bytes, Point::new(ax, ay))?;
            }
            "stringwidth" => {
                let PsValue::String(bytes) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for stringwidth"));
                };
                let (wx, wy) = self.measure_string(&bytes);
                self.push(PsValue::Number(f64::from(wx)))?;
                self.push(PsValue::Number(f64::from(wy)))?;
            }

            // --- Images ---
            "image" => self.op_image(lexer.as_deref_mut())?,
            "colorimage" => self.op_colorimage(lexer.as_deref_mut())?,

            // --- Page end ---
            "showpage" => {
                self.finished = true;
            }

            // --- Safe stack, arithmetic, dict/filter helpers ---
            "pop" => {
                let _ = self.pop()?;
            }
            "dup" => {
                let top = self
                    .ostack
                    .last()
                    .cloned()
                    .ok_or(ReflowError::Corrupt("dup on empty EPS stack"))?;
                self.push(top)?;
            }
            "exch" => {
                let b = self.pop()?;
                let a = self.pop()?;
                self.push(b)?;
                self.push(a)?;
            }
            "clear" => self.ostack.clear(),
            "mark" => self.push(PsValue::Mark)?,
            "cleartomark" => {
                let pos = self
                    .ostack
                    .iter()
                    .rposition(|v| matches!(v, PsValue::Mark))
                    .ok_or(ReflowError::Corrupt("cleartomark without mark"))?;
                self.ostack.truncate(pos);
            }
            "count" => {
                let n = self.ostack.len() as f64;
                self.push(PsValue::Number(n))?;
            }
            "index" => {
                let idx = self.pop_f32()?.round();
                if idx < 0.0 || idx as usize >= self.ostack.len() {
                    return Err(ReflowError::Corrupt("index out of range on EPS stack"));
                }
                let pos = self.ostack.len() - 1 - idx as usize;
                let val = self.ostack[pos].clone();
                self.push(val)?;
            }
            "roll" => {
                let shift = self.pop_f32()?.round() as isize;
                let n = self.pop_f32()?.round() as isize;
                if n < 0 || (n as usize) > self.ostack.len() {
                    return Err(ReflowError::Corrupt("invalid roll count"));
                }
                let n = n as usize;
                if n > 1 {
                    let start = self.ostack.len() - n;
                    let k = shift.rem_euclid(n as isize) as usize;
                    self.ostack[start..].rotate_right(k);
                }
            }
            "neg" => {
                let a = self.pop_f32()?;
                self.push(PsValue::Number(f64::from(-a)))?;
            }
            "abs" => {
                let a = self.pop_f32()?;
                self.push(PsValue::Number(f64::from(a.abs())))?;
            }
            "add" => {
                let b = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("add"))?;
                let a = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("add"))?;
                self.push(PsValue::Number(a + b))?;
            }
            "sub" => {
                let b = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("sub"))?;
                let a = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("sub"))?;
                self.push(PsValue::Number(a - b))?;
            }
            "mul" => {
                let b = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("mul"))?;
                let a = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("mul"))?;
                self.push(PsValue::Number(a * b))?;
            }
            "div" => {
                let b = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("div"))?;
                let a = self.pop()?.as_f64().ok_or(ReflowError::Corrupt("div"))?;
                if b == 0.0 {
                    return Err(ReflowError::Corrupt("division by zero in EPS"));
                }
                self.push(PsValue::Number(a / b))?;
            }
            "true" => self.push(PsValue::Bool(true))?,
            "false" => self.push(PsValue::Bool(false))?,
            "null" => self.push(PsValue::Null)?,
            "bind" => {}
            "def" => {
                let val = self.pop()?;
                let key = self.pop()?;
                let PsValue::Name(name) = key else {
                    return Err(ReflowError::Corrupt("expected literal name for def"));
                };
                if !self.defs.contains_key(&name) && self.defs.len() >= MAX_USER_DEFS {
                    return Err(ReflowError::LimitExceeded("EPS dictionary definitions"));
                }
                self.defs.insert(name, val);
            }
            "dict" => {
                let _cap = self.pop()?;
                self.push(PsValue::Dict(Vec::new()))?;
            }
            "begin" => {
                let _dict = self.pop()?;
            }
            "end" => {}
            "string" => {
                let len = self.pop_f32()?.round().clamp(0.0, MAX_SHOW_BYTES as f32) as usize;
                self.push(PsValue::String(vec![0_u8; len]))?;
            }
            "currentfile" => {
                self.push(PsValue::CurrentFile(Vec::new()))?;
            }
            "filter" => {
                let name_val = self.pop()?;
                let PsValue::Name(filter_name) = name_val else {
                    return Err(ReflowError::Unsupported("unsupported filter target in EPS"));
                };
                let kind = match filter_name.as_str() {
                    "ASCII85Decode" => ImageFilterKind::Ascii85,
                    "ASCIIHexDecode" => ImageFilterKind::AsciiHex,
                    "FlateDecode" => ImageFilterKind::Flate,
                    "RunLengthDecode" => ImageFilterKind::RunLength,
                    _ => return Err(ReflowError::Unsupported("unsupported PostScript filter")),
                };
                let src = self.pop()?;
                match src {
                    PsValue::CurrentFile(mut chain) => {
                        chain.push(kind);
                        self.push(PsValue::CurrentFile(chain))?;
                    }
                    _ => return Err(ReflowError::Unsupported("filter on non-currentfile source")),
                }
            }
            "setflat" | "setoverprint" | "setstrokeadjust" | "setpagedevice" => {
                let _ = self.pop()?;
            }

            // --- Explicitly unsupported Turing-complete / arbitrary PostScript ---
            "loop" | "for" | "repeat" | "forall" | "if" | "ifelse" | "exec" | "cvx" | "stopped"
            | "run" | "file" | "deletefile" | "renamefile" | "status" | "filenameforall"
            | "definefont" | "buildglyph" | "pathforall" | "exit" | "kshow" | "cshow" => {
                return Err(ReflowError::Unsupported(
                    "Turing-complete or dynamic PostScript construct outside safe EPS subset",
                ));
            }
            _ => {
                return Err(ReflowError::Unsupported(
                    "PostScript operator outside safe EPS graphics subset",
                ));
            }
        }
        Ok(())
    }

    fn push_gstate(&mut self) -> Result<(), ReflowError> {
        if self.gstack.len() >= self.max_gstack {
            return Err(ReflowError::LimitExceeded("EPS graphics state stack"));
        }
        let mut saved = self.state.clone();
        saved.clip_depth = self.total_clips;
        self.gstack.push(saved);
        Ok(())
    }

    fn pop_gstate(&mut self) {
        if let Some(saved) = self.gstack.pop() {
            self.pop_clips_to(saved.clip_depth);
            self.state = saved;
        }
    }

    fn pop_clips_to(&mut self, target: usize) {
        while self.total_clips > target {
            self.builder.push(Event::PopClip);
            self.total_clips -= 1;
        }
    }

    fn pop_rect(&mut self) -> Result<Rect, ReflowError> {
        let h = self.pop_f32()?;
        let w = self.pop_f32()?;
        let y = self.pop_f32()?;
        let x = self.pop_f32()?;
        Ok(Rect::new(x, y, x + w, y + h))
    }

    fn op_arc(&mut self, direction: ArcDirection) -> Result<(), ReflowError> {
        let mut a2 = f64::from(self.pop_f32()?);
        let a1 = f64::from(self.pop_f32()?);
        let r = f64::from(self.pop_f32()?);
        let yc = f64::from(self.pop_f32()?);
        let xc = f64::from(self.pop_f32()?);
        if r < 0.0 || !r.is_finite() {
            return Err(ReflowError::Corrupt("negative or non-finite arc radius"));
        }
        match direction {
            ArcDirection::CounterClockwise => {
                while a2 < a1 {
                    a2 += 360.0;
                }
            }
            ArcDirection::Clockwise => {
                while a2 > a1 {
                    a2 -= 360.0;
                }
            }
        }
        let r1 = a1.to_radians();
        let start = Point::new((xc + r * r1.cos()) as f32, (yc + r * r1.sin()) as f32);
        if self.current_point.is_some() {
            self.path.line_to(start);
        } else {
            self.path.move_to(start);
        }

        let sweep = (a2 - a1).clamp(-1440.0, 1440.0).to_radians();
        if sweep.abs() > 1e-6 && r > 0.0 {
            let count = ((sweep.abs() / std::f64::consts::FRAC_PI_2).ceil() as usize)
                .clamp(1, MAX_ARC_SEGMENTS);
            let dt = sweep / (count as f64);
            let k = (4.0 / 3.0) * (dt / 4.0).tan();
            for i in 0..count {
                let t0 = r1 + dt * (i as f64);
                let t1 = t0 + dt;
                let (s0, c0) = t0.sin_cos();
                let (s1, c1) = t1.sin_cos();
                let p1 = Point::new(
                    (xc + r * (c0 - k * s0)) as f32,
                    (yc + r * (s0 + k * c0)) as f32,
                );
                let p2 = Point::new(
                    (xc + r * (c1 + k * s1)) as f32,
                    (yc + r * (s1 - k * c1)) as f32,
                );
                let end = Point::new((xc + r * c1) as f32, (yc + r * s1) as f32);
                self.path.curve_to(p1, p2, end);
            }
            self.current_point = self.path.current_point();
        } else {
            self.current_point = Some(start);
        }
        Ok(())
    }

    fn resolve_font(&mut self, name: &str) -> Option<Font> {
        let query = FallbackQuery::default();
        if let Some(font) = self
            .fonts
            .find(name, &query)
            .or_else(|| self.fonts.standard14(name))
            .or_else(|| self.fonts.standard14("Helvetica"))
        {
            return Some(font);
        }
        let bundled = self.fallback_fonts.get_or_insert_with(FontLibrary::bundled);
        bundled
            .find(name, &query)
            .or_else(|| bundled.standard14("Helvetica"))
    }

    fn op_show(&mut self, bytes: &[u8], extra_shift: Point) -> Result<(), ReflowError> {
        let Some(cur) = self.current_point else {
            return Err(ReflowError::Corrupt("show without current point"));
        };
        let Some(spec) = self.state.font.clone() else {
            self.diagnostics
                .warn("EPS show operator invoked without an active font");
            return Ok(());
        };
        let Some(font) = self.resolve_font(&spec.name) else {
            self.diagnostics
                .warn(format!("EPS font {:?} unavailable", spec.name));
            return Ok(());
        };
        let text_str: String = bytes.iter().map(|&b| char::from(b)).collect();
        let mut span = TextSpan::new(
            TextFont::Font(font.clone()),
            spec.matrix,
            WritingMode::Horizontal,
        );
        let mut cursor = cur;
        for ch in text_str.chars() {
            let gid = font.glyph_for_char(ch);
            let adv = gid.map_or(0.5, |id| font.advance(id, WritingMode::Horizontal));
            let mut utf8 = [0_u8; 4];
            span.push(gid, cursor, adv, u32::from(ch), ch.encode_utf8(&mut utf8));
            let delta = spec.matrix.transform_vector(Point::new(adv, 0.0));
            cursor = Point::new(
                cursor.x + delta.x + extra_shift.x,
                cursor.y + delta.y + extra_shift.y,
            );
        }
        if !span.glyphs.is_empty() {
            self.builder.push(Event::FillText {
                text: Arc::new(Text { spans: vec![span] }),
                transform: self.state.ctm,
                paint: self.state.paint.clone(),
            });
        }
        self.current_point = Some(cursor);
        Ok(())
    }

    fn measure_string(&mut self, bytes: &[u8]) -> (f32, f32) {
        let Some(spec) = self.state.font.clone() else {
            return (0.0, 0.0);
        };
        let Some(font) = self.resolve_font(&spec.name) else {
            return (0.0, 0.0);
        };
        let mut total = Point::default();
        for &b in bytes {
            let ch = char::from(b);
            let adv = font
                .glyph_for_char(ch)
                .map_or(0.5, |id| font.advance(id, WritingMode::Horizontal));
            let delta = spec.matrix.transform_vector(Point::new(adv, 0.0));
            total.x += delta.x;
            total.y += delta.y;
        }
        (total.x, total.y)
    }

    fn op_image(&mut self, lexer: Option<&mut Lexer<'_>>) -> Result<(), ReflowError> {
        let top = self.pop()?;
        if let PsValue::Dict(entries) = top {
            return self.op_image_dict(&entries, lexer);
        }
        // Level 1 5-operand grayscale image: `width height bits matrix proc image`.
        let proc_val = top;
        let matrix = self
            .pop()?
            .as_matrix()
            .ok_or(ReflowError::Corrupt("expected ImageMatrix for image"))?;
        let bpc = self.pop_f32()?.round() as u32;
        let height = self.pop_f32()?.round() as u32;
        let width = self.pop_f32()?.round() as u32;
        self.emit_ps_image(
            width,
            height,
            bpc,
            matrix,
            ColorMode::Gray,
            &proc_val,
            lexer,
        )
    }

    fn op_colorimage(&mut self, lexer: Option<&mut Lexer<'_>>) -> Result<(), ReflowError> {
        // Level 1 `width height bits matrix proc multi ncomp colorimage`.
        let ncomp = self.pop_f32()?.round() as u32;
        let multi = match self.pop()? {
            PsValue::Bool(flag) => flag,
            _ => {
                return Err(ReflowError::Corrupt(
                    "expected boolean multi for colorimage",
                ));
            }
        };
        if multi {
            return Err(ReflowError::Unsupported(
                "multi-source planar colorimage in EPS",
            ));
        }
        let color_mode = match ncomp {
            1 => ColorMode::Gray,
            3 => ColorMode::Rgb,
            4 => ColorMode::Cmyk,
            _ => {
                return Err(ReflowError::Corrupt(
                    "invalid component count in colorimage",
                ));
            }
        };
        let proc_val = self.pop()?;
        let matrix = self
            .pop()?
            .as_matrix()
            .ok_or(ReflowError::Corrupt("expected ImageMatrix for colorimage"))?;
        let bpc = self.pop_f32()?.round() as u32;
        let height = self.pop_f32()?.round() as u32;
        let width = self.pop_f32()?.round() as u32;
        self.emit_ps_image(width, height, bpc, matrix, color_mode, &proc_val, lexer)
    }

    fn op_image_dict(
        &mut self,
        entries: &[(String, PsValue)],
        lexer: Option<&mut Lexer<'_>>,
    ) -> Result<(), ReflowError> {
        let find = |key: &str| entries.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let width = find("Width")
            .and_then(PsValue::as_f32)
            .ok_or(ReflowError::Corrupt("missing /Width in EPS image dict"))?
            .round() as u32;
        let height = find("Height")
            .and_then(PsValue::as_f32)
            .ok_or(ReflowError::Corrupt("missing /Height in EPS image dict"))?
            .round() as u32;
        let bpc = find("BitsPerComponent")
            .and_then(PsValue::as_f32)
            .ok_or(ReflowError::Corrupt(
                "missing /BitsPerComponent in EPS image dict",
            ))?
            .round() as u32;
        let matrix =
            find("ImageMatrix")
                .and_then(PsValue::as_matrix)
                .ok_or(ReflowError::Corrupt(
                    "missing /ImageMatrix in EPS image dict",
                ))?;
        let source = find("DataSource").ok_or(ReflowError::Corrupt(
            "missing /DataSource in EPS image dict",
        ))?;
        self.emit_ps_image(
            width,
            height,
            bpc,
            matrix,
            self.state.color_mode,
            source,
            lexer,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "PostScript image operator parameters"
    )]
    fn emit_ps_image(
        &mut self,
        width: u32,
        height: u32,
        bpc: u32,
        image_matrix: Matrix,
        color_mode: ColorMode,
        source: &PsValue,
        lexer: Option<&mut Lexer<'_>>,
    ) -> Result<(), ReflowError> {
        if width == 0 || height == 0 || !matches!(bpc, 1 | 2 | 4 | 8) {
            return Err(ReflowError::Corrupt(
                "invalid EPS image geometry or bit depth",
            ));
        }
        let comps: usize = match color_mode {
            ColorMode::Gray => 1,
            ColorMode::Rgb => 3,
            ColorMode::Cmyk => 4,
        };
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or(ReflowError::LimitExceeded("EPS image dimensions"))?;
        let decoded_bytes = pixels
            .checked_mul(comps)
            .filter(|&n| n <= self.limits.max_bitmap)
            .ok_or(ReflowError::LimitExceeded("EPS image bitmap"))?;
        let bits_per_row = (width as usize)
            .checked_mul(comps)
            .and_then(|v| v.checked_mul(bpc as usize))
            .ok_or(ReflowError::LimitExceeded("EPS image row width"))?;
        let row_bytes = bits_per_row.div_ceil(8);
        let raw_needed = row_bytes
            .checked_mul(height as usize)
            .filter(|&n| n <= self.limits.max_decoded_stream)
            .ok_or(ReflowError::LimitExceeded("EPS image stream"))?;

        let raw = match source {
            PsValue::String(bytes) => {
                let mut out = bytes.clone();
                out.resize(raw_needed, 0);
                out
            }
            PsValue::CurrentFile(filters) => {
                let lex = lexer.ok_or(ReflowError::Unsupported(
                    "inline image data inside nested procedure",
                ))?;
                let mut out =
                    lex.read_filtered_stream(filters, raw_needed, self.limits.max_decoded_stream)?;
                out.resize(raw_needed, 0);
                out
            }
            PsValue::Proc(tokens) => {
                if let Some(Token::String(bytes)) = tokens.first()
                    && tokens.len() == 1
                {
                    let mut out = bytes.clone();
                    out.resize(raw_needed, 0);
                    out
                } else {
                    let lex = lexer.ok_or(ReflowError::Unsupported(
                        "inline image data inside nested procedure",
                    ))?;
                    let is_hex = tokens
                        .iter()
                        .any(|t| matches!(t, Token::Operator(op) if op == "readhexstring"));
                    let is_raw = tokens
                        .iter()
                        .any(|t| matches!(t, Token::Operator(op) if op == "readstring"));
                    if is_hex {
                        lex.read_inline_hex(raw_needed, self.limits.max_decoded_stream)?
                    } else if is_raw {
                        lex.read_raw_bytes(raw_needed, self.limits.max_decoded_stream)?
                    } else {
                        return Err(ReflowError::Unsupported(
                            "unsupported PostScript image data procedure",
                        ));
                    }
                }
            }
            _ => {
                return Err(ReflowError::Unsupported(
                    "unsupported PostScript image DataSource",
                ));
            }
        };

        let samples = unpack_image_samples(&raw, width, height, comps, bpc, decoded_bytes);
        let space = match color_mode {
            ColorMode::Gray => ColorSpace::device_gray(),
            ColorMode::Rgb => ColorSpace::device_rgb(),
            ColorMode::Cmyk => ColorSpace::device_cmyk(),
        };
        let Some(inv) = image_matrix.invert() else {
            return Ok(());
        };
        // DisplayList image unit square has top row at y=1, bottom row at y=0.
        let unit_to_img = Matrix::new(width as f32, 0.0, 0.0, -(height as f32), 0.0, height as f32);
        let transform = unit_to_img.concat(inv).concat(self.state.ctm);
        let raster = Arc::new(Raster {
            width,
            height,
            components: comps as u8,
            has_alpha: false,
            samples: RasterSamples::Eight(samples),
        });
        let image = Image::new(
            (width, height),
            8,
            ImageKind::Color(space),
            Arc::new(EpsImageSource { raster }),
        );
        self.builder.push(Event::FillImage {
            image,
            transform,
            alpha: 1.0,
            params: ColorParams::default(),
        });
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArcDirection {
    CounterClockwise,
    Clockwise,
}

fn unpack_image_samples(
    raw: &[u8],
    width: u32,
    height: u32,
    comps: usize,
    bpc: u32,
    expected_len: usize,
) -> Vec<u8> {
    if bpc == 8 {
        let mut out = raw[..raw.len().min(expected_len)].to_vec();
        out.resize(expected_len, 0);
        return out;
    }
    let samples_per_row = (width as usize).saturating_mul(comps);
    let row_bytes = samples_per_row.saturating_mul(bpc as usize).div_ceil(8);
    let max_val = (1_u32 << bpc) - 1;
    let mut out = Vec::with_capacity(expected_len);
    for y in 0..height as usize {
        let row_start = y * row_bytes;
        let row = raw
            .get(row_start..row_start + row_bytes)
            .unwrap_or_default();
        for s in 0..samples_per_row {
            let bit_pos = s * (bpc as usize);
            let byte = row.get(bit_pos / 8).copied().unwrap_or(0);
            let shift = 8 - (bpc as usize) - (bit_pos % 8);
            let val = u32::from((byte >> shift) & (max_val as u8));
            out.push(((val * 255 + max_val / 2) / max_val) as u8);
        }
    }
    out
}

struct EpsImageSource {
    raster: Arc<Raster>,
}

impl ImageSource for EpsImageSource {
    fn decode(
        &self,
        _request: ImageRequest,
        cancel: &CancelToken,
    ) -> Result<Arc<Raster>, ImageSourceError> {
        cancel.check()?;
        Ok(Arc::clone(&self.raster))
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<EpsDocument>();
    assert_send_sync::<EpsImageSource>();
};

#[cfg(test)]
mod tests {
    use super::*;

    fn open_eps(src: &[u8]) -> Arc<dyn PagedDocument> {
        open(Arc::from(src), &OpenOptions::default()).expect("EPS opens")
    }

    #[test]
    fn parses_vector_paths_colors_transforms_and_clips() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 10 20 210 120\n\
%%HiResBoundingBox: 10.0 20.0 210.5 120.25\n\
%%Title: Test Vector Plot\n\
%%EndComments\n\
gsave\n\
10 20 translate\n\
0 0 100 50 rectclip\n\
0.2 0.4 0.8 setrgbcolor\n\
0 0 80 40 rectfill\n\
0 1 1 0 setcmykcolor\n\
2.5 setlinewidth 1 setlinecap 2 setlinejoin [4 2] 1 setdash\n\
newpath 10 10 moveto 40 10 lineto 50 20 60 30 70 40 curveto closepath stroke\n\
0.5 setgray\n\
newpath 50 50 15 0 180 arc fill\n\
grestore\n\
showpage\n\
%%EOF\n";

        let doc = open_eps(eps);
        assert_eq!(doc.format(), DocumentFormat::Eps);
        assert_eq!(doc.page_count(&CancelToken::new()).expect("count"), 1);
        let (w, h) = doc.page_size(0).expect("page 0 size");
        assert!((w - 200.5).abs() < 1e-3 && (h - 100.25).abs() < 1e-3);
        assert_eq!(
            doc.metadata(MetadataKey::Title).as_deref(),
            Some("Test Vector Plot")
        );
        assert_eq!(doc.metadata(MetadataKey::Format).as_deref(), Some("EPS"));

        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        let events: Vec<&Event> = list.events().collect();
        assert!(events.iter().any(|e| matches!(e, Event::ClipPath { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::PopClip)));
        assert!(events.iter().any(|e| matches!(e, Event::FillPath { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::StrokePath { .. })));
    }

    #[test]
    fn strips_binary_dos_eps_wrapper_and_renders_text_and_images() {
        let ps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 120 60\n\
%%EndComments\n\
/Helvetica 12 selectfont\n\
0 0 0 setrgbcolor\n\
10 30 moveto (Hello EPS) show\n\
gsave\n\
20 10 translate 40 20 scale\n\
2 1 8 [2 0 0 -1 0 1] {currentfile 6 string readhexstring pop} false 3 colorimage\n\
ff00000000ff\n\
grestore\n\
%%EOF\n";

        let mut dos = Vec::with_capacity(30 + ps.len() + 16);
        dos.extend_from_slice(b"\xC5\xD0\xD3\xC6");
        dos.extend_from_slice(&30_u32.to_le_bytes());
        dos.extend_from_slice(&(ps.len() as u32).to_le_bytes());
        dos.extend_from_slice(&[0_u8; 18]);
        dos.extend_from_slice(ps);
        // Trailing fake TIFF preview ignored cleanly.
        dos.extend_from_slice(b"II*\0trailingprev");

        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };
        let doc = open(Arc::from(dos), &opts).expect("DOS EPS opens");
        assert_eq!(doc.page_size(0).expect("size"), (120.0, 60.0));
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        let has_text = list.events().any(|e| matches!(e, Event::FillText { .. }));
        let has_image = list.events().any(|e| matches!(e, Event::FillImage { .. }));
        assert!(has_text, "expected FillText from show");
        assert!(has_image, "expected FillImage from colorimage");
    }

    #[test]
    fn reads_level2_ascii85_image_dictionary() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
%%EndComments\n\
10 10 scale\n\
/DeviceRGB setcolorspace\n\
<< /ImageType 1 /Width 2 /Height 1 /BitsPerComponent 8\n\
/Decode [0 1 0 1 0 1] /ImageMatrix [2 0 0 -1 0 1]\n\
/DataSource currentfile /ASCII85Decode filter >> image\n\
s4IA0!<<~>\n\
%%EOF\n";
        let doc = open_eps(eps);
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        assert!(list.events().any(|e| matches!(e, Event::FillImage { .. })));
    }

    #[test]
    fn rejects_turing_complete_postscript_and_enforces_stack_limits() {
        // Arbitrary loop construct returns ReflowError::Unsupported.
        let turing = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n{ 1 pop } loop\n";
        assert!(matches!(
            open(Arc::from(&turing[..]), &OpenOptions::default()),
            Err(ReflowError::Unsupported(_))
        ));

        // Graphics stack overflow returns ReflowError::LimitExceeded.
        let mut gsave_bomb = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n".to_vec();
        for _ in 0..40 {
            gsave_bomb.extend_from_slice(b"gsave ");
        }
        let mut limits = Limits::default();
        limits.max_depth = 8;
        let opts = OpenOptions {
            limits,
            ..OpenOptions::default()
        };
        assert!(matches!(
            open(Arc::from(gsave_bomb), &opts),
            Err(ReflowError::LimitExceeded(_))
        ));

        // Operand stack overflow returns ReflowError::LimitExceeded.
        let mut ostack_bomb = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n".to_vec();
        for _ in 0..200 {
            ostack_bomb.extend_from_slice(b"1 ");
        }
        assert!(matches!(
            open(Arc::from(ostack_bomb), &opts),
            Err(ReflowError::LimitExceeded(_))
        ));

        // Pre-cancelled token stops immediately with ReflowError::Cancelled.
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(matches!(
            open_with_cancel(
                Arc::from(&b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n"[..]),
                &OpenOptions::default(),
                &cancel
            ),
            Err(ReflowError::Cancelled)
        ));
    }

    #[test]
    fn supports_shorthand_prolog_definitions_and_atend_bbox() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: (atend)\n\
%%BeginProlog\n\
/m { moveto } bind def\n\
/l { lineto } bind def\n\
/S { stroke } bind def\n\
%%EndProlog\n\
0 0 m 40 30 l S\n\
%%Trailer\n\
%%BoundingBox: 0 0 50 40\n\
%%EOF\n";
        let doc = open_eps(eps);
        assert_eq!(doc.page_size(0).expect("size"), (50.0, 40.0));
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        assert!(list.events().any(|e| matches!(e, Event::StrokePath { .. })));
    }
}
