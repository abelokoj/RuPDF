//! Bounded pure-Rust `Encapsulated PostScript` (`EPS` / `EPSF`) graphics subset reader.
//!
//! Opens ASCII `%!PS-Adobe-... EPSF-...` files and binary `DOS EPSF` (`C5 D0 D3 C6`) wrappers as
//! single-page [`PagedDocument`]s. Parses `DSC` `%%BoundingBox` / `%%HiResBoundingBox` metadata
//! and executes a strictly step-, depth-, and memory-bounded `PostScript` drawing subset covering
//! paths, arcs, fills, strokes, dashes, color spaces, transforms, clipping, fonts/text, inline
//! `image` / `colorimage` / `imagemask` bitmaps, stack/dictionary/array/string prolog operators
//! (including `copy`), and bounded control flow (`if`, `ifelse`, `for`, `repeat`, `loop`,
//! `forall`, `exit`, `exec`, `cvx`, `stopped`) under [`Limits`] and [`CancelToken`]. Unsupported
//! or unsafe `PostScript` constructs return [`ReflowError::Unsupported`] naming the exact
//! offending operator.

use std::collections::BTreeMap;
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

/// Maximum dictionary objects allocated in one `EPS` execution.
const MAX_DICTS: usize = 512;

/// Maximum total dictionary entries across all dictionaries in one `EPS` execution.
const MAX_DICT_ENTRIES: usize = 16_384;

/// Maximum dictionary stack depth (`begin` nesting).
const MAX_DSTACK: usize = 64;

/// Maximum array allocations in one `EPS` execution.
const MAX_ARRAYS: usize = 8_192;

/// Maximum total array elements allocated in one `EPS` execution.
const MAX_ARRAY_ELEMS: usize = 131_072;

/// Maximum string allocations in one `EPS` execution.
const MAX_STRINGS: usize = 16_384;

/// Maximum total string bytes allocated in one `EPS` execution (further capped by `Limits`).
const MAX_STRING_BYTES_CAP: usize = 4 * 1024 * 1024;

/// Maximum filtered stream objects allocated in one `EPS` execution.
const MAX_STREAMS: usize = 65_536;

/// Maximum total path segments retained across saved graphics states.
const MAX_GSTACK_SEGMENTS: usize = 1_000_000;

/// Maximum tokens stored in one inline procedure literal `{ ... }`.
const MAX_PROC_TOKENS: usize = 4_096;

/// Maximum recursion / nesting depth for procedures and control-flow blocks.
const MAX_PROC_DEPTH: usize = 64;

/// Maximum operator steps executed for one `EPS` page (further capped by `Limits::max_script_steps`).
const MAX_STEPS_CAP: u64 = 2_000_000;

/// Maximum drawing events emitted for one `EPS` page.
const MAX_EPS_EVENTS: usize = 500_000;

/// Maximum number of cubic segments emitted for a single `arc` / `arcn` call.
const MAX_ARC_SEGMENTS: usize = 16;

/// Maximum characters emitted in one string literal or `show` string.
const MAX_SHOW_BYTES: usize = 65_536;

/// Reserved dictionary IDs initialized at interpreter startup.
const SYSTEM_DICT_ID: DictId = DictId(0);
const USER_DICT_ID: DictId = DictId(1);
const GLOBAL_DICT_ID: DictId = DictId(2);
const STATUS_DICT_ID: DictId = DictId(3);
const ERROR_DICT_ID: DictId = DictId(4);
const FONT_DICT_ID: DictId = DictId(5);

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
    ImmediateName(String),
    Operator(String),
    String(Vec<u8>),
    ArrayStart,
    ArrayEnd,
    DictStart,
    DictEnd,
    Proc(Vec<Self>),
}

struct Lexer<'a> {
    data: &'a [u8],
    pos: usize,
    max_depth: usize,
    /// `true` when `pos` sits immediately after a word token whose terminating delimiter has not
    /// yet been consumed (used for `PostScript` `currentfile` positioning).
    at_token_delim: bool,
}

impl<'a> Lexer<'a> {
    const fn new(data: &'a [u8], max_depth: usize) -> Self {
        Self {
            data,
            pos: 0,
            max_depth,
            at_token_delim: false,
        }
    }

    fn skip_ws_and_comments(&mut self) {
        self.at_token_delim = false;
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
                if self.data.get(self.pos) == Some(&b'/') {
                    self.pos += 1;
                    let word = self.read_word();
                    Ok(Some(Token::ImmediateName(word)))
                } else {
                    let word = self.read_word();
                    Ok(Some(Token::LiteralName(word)))
                }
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
        self.at_token_delim = true;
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

    /// Reads one inline filtered stream directly from `currentfile` up to the filter's EOD marker
    /// (`~>` for `ASCII85Decode`, `>` for `ASCIIHexDecode`, `0x80` for `RunLengthDecode`, or
    /// `EODCount`/`EODString` for `SubFileDecode`) and decodes it.
    fn read_single_filtered_stream(
        &mut self,
        filter: &ImageFilterKind,
        limit: usize,
    ) -> Result<Vec<u8>, ReflowError> {
        self.consume_single_token_delimiter();
        match filter {
            ImageFilterKind::Ascii85 => {
                while matches!(self.data.get(self.pos), Some(b' ' | b'\t' | b'\r' | b'\n')) {
                    self.pos += 1;
                }
                let start = self.pos;
                let mut found = None;
                while self.pos + 1 < self.data.len() {
                    if self.data[self.pos] == b'~' && self.data[self.pos + 1] == b'>' {
                        let end = self.pos + 2;
                        self.pos = end;
                        self.at_token_delim = false;
                        found = Some(&self.data[start..end]);
                        break;
                    }
                    self.pos += 1;
                }
                let raw = found.ok_or(ReflowError::Corrupt(
                    "unterminated EPS ASCII85 image stream",
                ))?;
                decode_codec_filter(raw, &Filter::Ascii85, limit)
            }
            ImageFilterKind::AsciiHex => {
                while matches!(self.data.get(self.pos), Some(b' ' | b'\t' | b'\r' | b'\n')) {
                    self.pos += 1;
                }
                let start = self.pos;
                let mut found = None;
                while self.pos < self.data.len() {
                    if self.data[self.pos] == b'>' {
                        let end = self.pos + 1;
                        self.pos = end;
                        self.at_token_delim = false;
                        found = Some(&self.data[start..end]);
                        break;
                    }
                    self.pos += 1;
                }
                let raw = found.ok_or(ReflowError::Corrupt(
                    "unterminated EPS ASCIIHex image stream",
                ))?;
                decode_codec_filter(raw, &Filter::AsciiHex, limit)
            }
            ImageFilterKind::RunLength => {
                let consumed = scan_rle_stream_len(&self.data[self.pos..]);
                let raw = &self.data[self.pos..self.pos + consumed];
                self.pos += consumed;
                self.at_token_delim = false;
                decode_codec_filter(raw, &Filter::RunLength, limit)
            }
            ImageFilterKind::SubFile {
                eod_count,
                eod_string,
            } => {
                let (payload_end, consumed) =
                    scan_subfile_slice(&self.data[self.pos..], *eod_count, eod_string, limit)?;
                let out = self.data[self.pos..self.pos + payload_end].to_vec();
                self.pos += consumed;
                self.at_token_delim = false;
                Ok(out)
            }
            ImageFilterKind::Flate(_) | ImageFilterKind::Lzw { .. } => {
                Err(ReflowError::unsupported(
                    "binary-only inline FlateDecode/LZWDecode stream without ASCII or SubFile filter",
                ))
            }
        }
    }

    fn read_inline_hex_available(
        &mut self,
        byte_count: usize,
        limit: usize,
    ) -> Result<Vec<u8>, ReflowError> {
        if byte_count > limit {
            return Err(ReflowError::LimitExceeded("EPS image data"));
        }
        self.at_token_delim = false;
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
            // Per PostScript PLRM §8.2 (`readhexstring`), non-hex characters are ignored.
            let Some(val) = hex_nibble(b) else {
                continue;
            };
            if let Some(first) = hi.take() {
                out.push((first << 4) | val);
            } else {
                hi = Some(val);
            }
        }
        if out.len() < byte_count
            && let Some(first) = hi.take()
        {
            out.push(first << 4);
        }
        Ok(out)
    }

    fn read_inline_hex(&mut self, byte_count: usize, limit: usize) -> Result<Vec<u8>, ReflowError> {
        let mut out = self.read_inline_hex_available(byte_count, limit)?;
        out.resize(byte_count, 0);
        Ok(out)
    }

    fn read_raw_bytes_available(
        &mut self,
        byte_count: usize,
        limit: usize,
    ) -> Result<Vec<u8>, ReflowError> {
        if byte_count > limit {
            return Err(ReflowError::LimitExceeded("EPS image data"));
        }
        self.at_token_delim = false;
        let end = self.pos.saturating_add(byte_count).min(self.data.len());
        let out = self.data[self.pos..end].to_vec();
        self.pos = end;
        Ok(out)
    }

    fn read_raw_bytes(&mut self, byte_count: usize, limit: usize) -> Result<Vec<u8>, ReflowError> {
        let mut out = self.read_raw_bytes_available(byte_count, limit)?;
        out.resize(byte_count, 0);
        Ok(out)
    }

    /// Consumes the single whitespace delimiter that terminated the preceding word token
    /// (`\r\n`, `\n`, `\r`, ` `, or `\t`), matching `PostScript` `currentfile` stream positioning.
    /// Idempotent until the next word token is read.
    fn consume_single_token_delimiter(&mut self) {
        if !self.at_token_delim {
            return;
        }
        self.at_token_delim = false;
        match self.data.get(self.pos) {
            Some(b'\r') => {
                self.pos += 1;
                if self.data.get(self.pos) == Some(&b'\n') {
                    self.pos += 1;
                }
            }
            Some(b'\n' | b' ' | b'\t') => {
                self.pos += 1;
            }
            _ => {}
        }
    }

    fn read_line_into(&mut self, max_len: usize) -> (Vec<u8>, bool) {
        self.at_token_delim = false;
        let mut out = Vec::new();
        while let Some(&b) = self.data.get(self.pos) {
            self.pos += 1;
            if b == b'\n' {
                return (out, true);
            }
            if b == b'\r' {
                if self.data.get(self.pos) == Some(&b'\n') {
                    self.pos += 1;
                }
                return (out, true);
            }
            if out.len() < max_len {
                out.push(b);
            }
        }
        (out, false)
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
// Interpreter State & Bounded Arenas
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum ImageFilterKind {
    Ascii85,
    AsciiHex,
    Flate(Predictor),
    Lzw {
        early_change: bool,
        predictor: Predictor,
    },
    RunLength,
    SubFile {
        eod_count: usize,
        eod_string: Vec<u8>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct StreamId(usize);

#[derive(Debug, Clone)]
enum StreamSource {
    CurrentFile,
    Bytes(Vec<u8>),
    Parent(StreamId),
    Proc(ArraySlice),
}

#[derive(Debug, Clone)]
struct FilteredStream {
    source: StreamSource,
    filter: ImageFilterKind,
    decoded: Option<Vec<u8>>,
    cursor: usize,
    closed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeviceColorMode {
    Gray,
    Rgb,
    Cmyk,
}

impl DeviceColorMode {
    const fn components(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb => 3,
            Self::Cmyk => 4,
        }
    }

    fn to_color_space(self) -> ColorSpace {
        match self {
            Self::Gray => ColorSpace::device_gray(),
            Self::Rgb => ColorSpace::device_rgb(),
            Self::Cmyk => ColorSpace::device_cmyk(),
        }
    }

    fn paint_from(self, values: [f32; 4]) -> Paint {
        match self {
            Self::Gray => Paint::gray(values[0]),
            Self::Rgb => Paint::rgb(values[0], values[1], values[2]),
            Self::Cmyk => Paint::cmyk(values[0], values[1], values[2], values[3]),
        }
    }
}

#[derive(Debug, Clone)]
struct SeparationSpec {
    name: String,
    alternate: DeviceColorMode,
    tint_transform: PsValue,
    raw_space: PsValue,
}

#[derive(Debug, Clone)]
enum ColorMode {
    Gray,
    Rgb,
    Cmyk,
    Separation(SeparationSpec),
}

#[derive(Debug, Clone, Copy)]
struct PsImageGeometry {
    width: u32,
    height: u32,
    bpc: u32,
    matrix: Matrix,
}

#[derive(Debug, Clone)]
struct PsImageSpec {
    geom: PsImageGeometry,
    color_mode: ColorMode,
    mask_polarity: Option<bool>,
    decode_pair: Option<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum DictKey {
    Name(String),
    Int(i64),
    Bool(bool),
}

impl DictKey {
    fn to_ps_value(&self) -> PsValue {
        match self {
            Self::Name(s) => PsValue::Name(s.clone()),
            Self::Int(n) => PsValue::Number(*n as f64),
            Self::Bool(b) => PsValue::Bool(*b),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct DictId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ArrayId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct StringId(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ArraySlice {
    id: ArrayId,
    start: usize,
    len: usize,
    executable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StringSlice {
    id: StringId,
    start: usize,
    len: usize,
    executable: bool,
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
    GState(Box<GState>),
    Name(String),
    ExecName(String),
    Operator(String),
    String(StringSlice),
    Array(ArraySlice),
    Dict(DictId),
    Font(FontSpec),
    CurrentFile,
    FilterStream(StreamId, bool),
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

    fn as_usize(&self) -> Option<usize> {
        let n = self.as_f64()?;
        if n < 0.0 || n.fract() != 0.0 || n > usize::MAX as f64 {
            return None;
        }
        Some(n as usize)
    }

    fn as_i64(&self) -> Option<i64> {
        let n = self.as_f64()?;
        if n.fract() != 0.0 || n < i64::MIN as f64 || n > i64::MAX as f64 {
            return None;
        }
        Some(n as i64)
    }

    const fn type_name(&self) -> &'static str {
        match self {
            Self::Number(n) => {
                if n.fract() == 0.0 && *n >= i32::MIN as f64 && *n <= i32::MAX as f64 {
                    "integertype"
                } else {
                    "realtype"
                }
            }
            Self::Bool(_) => "booleantype",
            Self::Null => "nulltype",
            Self::Mark => "marktype",
            Self::Save => "savetype",
            Self::GState(_) => "gstatetype",
            Self::Name(_) | Self::ExecName(_) => "nametype",
            Self::Operator(_) => "operatortype",
            Self::String(_) => "stringtype",
            Self::Array(_) => "arraytype",
            Self::Dict(_) => "dicttype",
            Self::Font(_) => "fonttype",
            Self::CurrentFile | Self::FilterStream(_, _) => "filetype",
        }
    }

    const fn is_executable(&self) -> bool {
        matches!(
            self,
            Self::ExecName(_)
                | Self::Operator(_)
                | Self::Array(ArraySlice {
                    executable: true,
                    ..
                })
                | Self::String(StringSlice {
                    executable: true,
                    ..
                })
                | Self::FilterStream(_, true)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Normal,
    Exit,
    Stop,
}

#[derive(Debug, Clone)]
struct GState {
    ctm: Matrix,
    paint: Paint,
    color_mode: ColorMode,
    color_values: [f32; 4],
    resolved_alt: (DeviceColorMode, [f32; 4]),
    stroke: StrokeStyle,
    font: Option<FontSpec>,
    /// Current path in device/page space (coordinates transformed at construction time per
    /// `PostScript` PLRM §4.4).
    path: Path,
    /// Current point in device/page space.
    current_point: Option<Point>,
    clip_depth: usize,
    flatness: f32,
    overprint: bool,
    overprint_mode: i32,
    stroke_adjust: bool,
}

impl GState {
    fn new(base_ctm: Matrix) -> Self {
        Self {
            ctm: base_ctm,
            paint: Paint::gray(0.0),
            color_mode: ColorMode::Gray,
            color_values: [0.0, 0.0, 0.0, 0.0],
            resolved_alt: (DeviceColorMode::Gray, [0.0, 0.0, 0.0, 0.0]),
            stroke: StrokeStyle::default(),
            font: None,
            path: Path::new(),
            current_point: None,
            clip_depth: 0,
            flatness: 1.0,
            overprint: false,
            overprint_mode: 0,
            stroke_adjust: false,
        }
    }

    fn is_none_colorant(&self) -> bool {
        matches!(&self.color_mode, ColorMode::Separation(spec) if spec.name == "None")
    }
}

struct Interpreter<'a> {
    limits: Limits,
    max_operand_stack: usize,
    max_gstack: usize,
    max_proc_depth: usize,
    max_steps: u64,
    max_string_bytes: usize,
    steps: u64,
    events_emitted: usize,
    cancel: &'a CancelToken,
    fonts: Arc<FontLibrary>,
    fallback_fonts: Option<FontLibrary>,
    diagnostics: Diagnostics,
    page_bounds: Rect,
    base_ctm: Matrix,
    state: GState,
    gstack: Vec<GState>,
    gstack_segments: usize,
    ostack: Vec<PsValue>,
    dstack: Vec<DictId>,
    dicts: Vec<BTreeMap<DictKey, PsValue>>,
    total_dict_entries: usize,
    arrays: Vec<Vec<PsValue>>,
    total_array_elems: usize,
    strings: Vec<Vec<u8>>,
    total_string_bytes: usize,
    streams: Vec<FilteredStream>,
    defined_fonts: BTreeMap<String, FontSpec>,
    resources: BTreeMap<(String, String), PsValue>,
    standard_encoding: Option<ArraySlice>,
    iso_latin1_encoding: Option<ArraySlice>,
    global_alloc: bool,
    packing: bool,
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
    let max_proc_depth = MAX_PROC_DEPTH.min(max_gstack);
    let max_operand_stack = if options.limits.max_depth >= 64 {
        options
            .limits
            .max_depth
            .saturating_mul(64)
            .clamp(32, 16_384)
    } else {
        options.limits.max_depth.saturating_mul(8).clamp(32, 4096)
    };
    let max_steps = options.limits.max_script_steps.clamp(1, MAX_STEPS_CAP);
    let max_string_bytes = options
        .limits
        .max_script_memory
        .clamp(MAX_SHOW_BYTES, MAX_STRING_BYTES_CAP);

    // Initialize reserved dictionaries: systemdict(0), userdict(1), globaldict(2),
    // statusdict(3), errordict(4), FontDirectory(5).
    let dicts = vec![BTreeMap::new(); 6];

    let mut interp = Interpreter {
        limits: options.limits,
        max_operand_stack,
        max_gstack,
        max_proc_depth,
        max_steps,
        max_string_bytes,
        steps: 0,
        events_emitted: 0,
        cancel,
        fonts: Arc::clone(&options.fonts),
        fallback_fonts: None,
        diagnostics: options.diagnostics.clone(),
        page_bounds,
        base_ctm,
        state: GState::new(base_ctm),
        gstack: Vec::new(),
        gstack_segments: 0,
        ostack: Vec::new(),
        dstack: vec![SYSTEM_DICT_ID, USER_DICT_ID],
        dicts,
        total_dict_entries: 0,
        arrays: Vec::new(),
        total_array_elems: 0,
        strings: Vec::new(),
        total_string_bytes: 0,
        streams: Vec::new(),
        defined_fonts: BTreeMap::new(),
        resources: BTreeMap::new(),
        standard_encoding: None,
        iso_latin1_encoding: None,
        global_alloc: false,
        packing: false,
        total_clips: 0,
        builder: DisplayList::builder(page_bounds),
        finished: false,
    };
    interp.init_system_dict()?;

    let mut lexer = Lexer::new(ps, max_gstack.min(32));
    while !interp.finished {
        let Some(token) = lexer.next_token(0)? else {
            break;
        };
        match interp.exec_token(token, Some(&mut lexer), 0)? {
            Flow::Normal => {}
            Flow::Exit => return Err(ReflowError::Corrupt("exit outside loop in EPS")),
            Flow::Stop => break,
        }
    }

    while interp.total_clips > 0 {
        interp.builder.push(Event::PopClip);
        interp.total_clips -= 1;
    }
    Ok(interp.builder.finish())
}

/// Returns `true` when `op` is a built-in operator handled by this bounded `EPS` interpreter.
fn is_builtin_operator(op: &str) -> bool {
    matches!(
        op,
        // Path construction
        "newpath"
            | "moveto"
            | "rmoveto"
            | "lineto"
            | "rlineto"
            | "curveto"
            | "rcurveto"
            | "closepath"
            | "arc"
            | "arcn"
            | "arct"
            | "arcto"
            | "rectfill"
            | "rectstroke"
            | "rectclip"
            | "currentpoint"
            | "pathbbox"
            | "flattenpath"
            | "clippath"
            | "strokepath"
            | "reversepath"
            | "initclip"
            | "initgraphics"
            // Painting & clipping
            | "fill"
            | "eofill"
            | "stroke"
            | "clip"
            | "eoclip"
            // Color
            | "setgray"
            | "currentgray"
            | "setrgbcolor"
            | "currentrgbcolor"
            | "setcmykcolor"
            | "currentcmykcolor"
            | "sethsbcolor"
            | "setcolorspace"
            | "currentcolorspace"
            | "setcolor"
            | "currentcolor"
            // Stroke & graphics state
            | "setlinewidth"
            | "currentlinewidth"
            | "setlinecap"
            | "currentlinecap"
            | "setlinejoin"
            | "currentlinejoin"
            | "setmiterlimit"
            | "currentmiterlimit"
            | "setdash"
            | "currentdash"
            | "gsave"
            | "grestore"
            | "grestoreall"
            | "gstate"
            | "setgstate"
            | "save"
            | "restore"
            | "setflat"
            | "currentflat"
            | "setoverprint"
            | "currentoverprint"
            | "setoverprintmode"
            | "currentoverprintmode"
            | "setstrokeadjust"
            | "currentstrokeadjust"
            | "setpagedevice"
            | "currentpagedevice"
            | "setblackgeneration"
            | "currentblackgeneration"
            | "setundercolorremoval"
            | "currentundercolorremoval"
            | "settransfer"
            | "currenttransfer"
            | "setcolortransfer"
            | "currentcolortransfer"
            | "setscreen"
            | "sethalftone"
            | "currenthalftone"
            | "setcolorscreen"
            | "setsmoothness"
            | "currentsmoothness"
            | "setcachedevice"
            | "setcharwidth"
            // Transforms & matrices
            | "matrix"
            | "identmatrix"
            | "defaultmatrix"
            | "currentmatrix"
            | "setmatrix"
            | "translate"
            | "scale"
            | "rotate"
            | "concat"
            | "concatmatrix"
            | "invertmatrix"
            | "transform"
            | "dtransform"
            | "itransform"
            | "idtransform"
            // Fonts & text
            | "findfont"
            | "scalefont"
            | "makefont"
            | "setfont"
            | "selectfont"
            | "currentfont"
            | "definefont"
            | "undefinefont"
            | "defineresource"
            | "findresource"
            | "resourcestatus"
            | "show"
            | "ashow"
            | "widthshow"
            | "awidthshow"
            | "xshow"
            | "yshow"
            | "xyshow"
            | "cshow"
            | "stringwidth"
            | "charpath"
            | "glyphshow"
            | "ISOLatin1Encoding"
            | "StandardEncoding"
            | "FontDirectory"
            // Images
            | "image"
            | "colorimage"
            | "imagemask"
            // Page end
            | "showpage"
            | "copypage"
            | "erasepage"
            | "quit"
            // Stack & delimiters
            | "["
            | "]"
            | "<<"
            | ">>"
            | "pop"
            | "dup"
            | "exch"
            | "copy"
            | "index"
            | "roll"
            | "clear"
            | "count"
            | "mark"
            | "cleartomark"
            | "counttomark"
            // Bounded control flow
            | "if"
            | "ifelse"
            | "for"
            | "repeat"
            | "loop"
            | "forall"
            | "exit"
            | "exec"
            | "cvx"
            | "cvlit"
            | "stopped"
            | "stop"
            // Dictionaries
            | "dict"
            | "begin"
            | "end"
            | "def"
            | "store"
            | "load"
            | "where"
            | "known"
            | "undef"
            | "currentdict"
            | "countdictstack"
            | "dictstack"
            | "cleardictstack"
            | "maxlength"
            | "userdict"
            | "systemdict"
            | "globaldict"
            | "statusdict"
            | "errordict"
            // Collections & types
            | "array"
            | "packedarray"
            | "string"
            | "get"
            | "put"
            | "getinterval"
            | "putinterval"
            | "length"
            | "aload"
            | "astore"
            | "bind"
            | "readonly"
            | "executeonly"
            | "noaccess"
            | "rcheck"
            | "wcheck"
            | "xcheck"
            | "gcheck"
            | "type"
            | "cvi"
            | "cvr"
            | "cvn"
            | "cvs"
            | "cvrs"
            | "search"
            | "anchorsearch"
            | "token"
            // Math & logic
            | "add"
            | "sub"
            | "mul"
            | "div"
            | "idiv"
            | "mod"
            | "neg"
            | "abs"
            | "ceiling"
            | "floor"
            | "round"
            | "truncate"
            | "sqrt"
            | "sin"
            | "cos"
            | "atan"
            | "exp"
            | "ln"
            | "log"
            | "eq"
            | "ne"
            | "lt"
            | "le"
            | "gt"
            | "ge"
            | "and"
            | "or"
            | "xor"
            | "not"
            | "bitshift"
            | "true"
            | "false"
            | "null"
            // Environment, VM & streams
            | "languagelevel"
            | "version"
            | "product"
            | "revision"
            | "serialnumber"
            | "currentglobal"
            | "setglobal"
            | "currentpacking"
            | "setpacking"
            | "currentuserparams"
            | "setuserparams"
            | "vmstatus"
            | "vmreclaim"
            | "print"
            | "="
            | "=="
            | "flush"
            | "currentfile"
            | "filter"
            | "closefile"
            | "flushfile"
            | "read"
            | "readstring"
            | "readhexstring"
            | "readline"
    )
}

impl Interpreter<'_> {
    fn init_system_dict(&mut self) -> Result<(), ReflowError> {
        let version_str = self.alloc_string(b"3010".to_vec())?;
        let product_str = self.alloc_string(b"RuPDF".to_vec())?;
        let std_enc = self.standard_encoding()?;
        let iso_enc = self.iso_latin1_encoding()?;
        let entries: [(&str, PsValue); 16] = [
            ("languagelevel", PsValue::Number(3.0)),
            ("revision", PsValue::Number(1.0)),
            ("serialnumber", PsValue::Number(0.0)),
            ("true", PsValue::Bool(true)),
            ("false", PsValue::Bool(false)),
            ("null", PsValue::Null),
            ("systemdict", PsValue::Dict(SYSTEM_DICT_ID)),
            ("userdict", PsValue::Dict(USER_DICT_ID)),
            ("globaldict", PsValue::Dict(GLOBAL_DICT_ID)),
            ("statusdict", PsValue::Dict(STATUS_DICT_ID)),
            ("errordict", PsValue::Dict(ERROR_DICT_ID)),
            ("FontDirectory", PsValue::Dict(FONT_DICT_ID)),
            ("version", PsValue::String(version_str)),
            ("product", PsValue::String(product_str)),
            ("StandardEncoding", PsValue::Array(std_enc)),
            ("ISOLatin1Encoding", PsValue::Array(iso_enc)),
        ];
        for (key, value) in entries {
            self.dict_insert_name(SYSTEM_DICT_ID, key, value)?;
        }
        Ok(())
    }

    fn standard_encoding(&mut self) -> Result<ArraySlice, ReflowError> {
        if let Some(slice) = self.standard_encoding {
            return Ok(slice);
        }
        let items: Vec<PsValue> = STANDARD_ENCODING
            .iter()
            .map(|&name| PsValue::Name(name.to_owned()))
            .collect();
        let slice = self.alloc_array(items)?;
        self.standard_encoding = Some(slice);
        Ok(slice)
    }

    fn iso_latin1_encoding(&mut self) -> Result<ArraySlice, ReflowError> {
        if let Some(slice) = self.iso_latin1_encoding {
            return Ok(slice);
        }
        let items: Vec<PsValue> = ISO_LATIN1_ENCODING
            .iter()
            .map(|&name| PsValue::Name(name.to_owned()))
            .collect();
        let slice = self.alloc_array(items)?;
        self.iso_latin1_encoding = Some(slice);
        Ok(slice)
    }

    fn alloc_stream(&mut self, stream: FilteredStream) -> Result<StreamId, ReflowError> {
        if self.streams.len() >= MAX_STREAMS {
            return Err(ReflowError::LimitExceeded("EPS stream count"));
        }
        let id = StreamId(self.streams.len());
        self.streams.push(stream);
        Ok(id)
    }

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

    fn emit_event(&mut self, event: Event) -> Result<(), ReflowError> {
        if self.events_emitted >= MAX_EPS_EVENTS {
            return Err(ReflowError::LimitExceeded("EPS drawing events"));
        }
        self.events_emitted += 1;
        self.builder.push(event);
        Ok(())
    }

    fn alloc_dict(&mut self) -> Result<DictId, ReflowError> {
        if self.dicts.len() >= MAX_DICTS {
            return Err(ReflowError::LimitExceeded("EPS dictionary count"));
        }
        let id = DictId(self.dicts.len());
        self.dicts.push(BTreeMap::new());
        Ok(id)
    }

    fn dict_insert(&mut self, id: DictId, key: DictKey, value: PsValue) -> Result<(), ReflowError> {
        let map = self
            .dicts
            .get_mut(id.0)
            .ok_or(ReflowError::Corrupt("invalid EPS dictionary handle"))?;
        let is_new = !map.contains_key(&key);
        if is_new && self.total_dict_entries >= MAX_DICT_ENTRIES {
            return Err(ReflowError::LimitExceeded("EPS dictionary entries"));
        }
        map.insert(key, value);
        if is_new {
            self.total_dict_entries += 1;
        }
        Ok(())
    }

    fn dict_insert_name(
        &mut self,
        id: DictId,
        key: &str,
        value: PsValue,
    ) -> Result<(), ReflowError> {
        self.dict_insert(id, DictKey::Name(key.to_owned()), value)
    }

    fn dict_get(&self, id: DictId, key: &DictKey) -> Option<PsValue> {
        if let Some(val) = self.dicts.get(id.0).and_then(|m| m.get(key)) {
            return Some(val.clone());
        }
        if id == SYSTEM_DICT_ID
            && let DictKey::Name(name) = key
            && is_builtin_operator(name)
        {
            return Some(PsValue::Operator(name.clone()));
        }
        None
    }

    fn dict_get_name(&self, id: DictId, key: &str) -> Option<PsValue> {
        self.dict_get(id, &DictKey::Name(key.to_owned()))
    }

    fn dict_contains(&self, id: DictId, key: &DictKey) -> bool {
        if self.dicts.get(id.0).is_some_and(|m| m.contains_key(key)) {
            return true;
        }
        id == SYSTEM_DICT_ID && matches!(key, DictKey::Name(name) if is_builtin_operator(name))
    }

    fn lookup_dstack_key(&self, key: &DictKey) -> Option<(DictId, PsValue)> {
        for &id in self.dstack.iter().rev() {
            if let Some(val) = self.dict_get(id, key) {
                return Some((id, val));
            }
        }
        None
    }

    fn lookup_dstack(&self, key: &str) -> Option<(DictId, PsValue)> {
        self.lookup_dstack_key(&DictKey::Name(key.to_owned()))
    }

    fn current_dict(&self) -> DictId {
        self.dstack.last().copied().unwrap_or(USER_DICT_ID)
    }

    fn alloc_array(&mut self, items: Vec<PsValue>) -> Result<ArraySlice, ReflowError> {
        if self.arrays.len() >= MAX_ARRAYS {
            return Err(ReflowError::LimitExceeded("EPS array count"));
        }
        let len = items.len();
        let new_total = self
            .total_array_elems
            .checked_add(len)
            .filter(|&n| n <= MAX_ARRAY_ELEMS)
            .ok_or(ReflowError::LimitExceeded("EPS array elements"))?;
        let id = ArrayId(self.arrays.len());
        self.arrays.push(items);
        self.total_array_elems = new_total;
        Ok(ArraySlice {
            id,
            start: 0,
            len,
            executable: false,
        })
    }

    fn alloc_proc(&mut self, items: Vec<PsValue>) -> Result<ArraySlice, ReflowError> {
        let mut slice = self.alloc_array(items)?;
        slice.executable = true;
        Ok(slice)
    }

    fn array_slice(&self, slice: ArraySlice) -> Result<&[PsValue], ReflowError> {
        self.arrays
            .get(slice.id.0)
            .and_then(|arr| arr.get(slice.start..slice.start + slice.len))
            .ok_or(ReflowError::Corrupt("invalid EPS array slice"))
    }

    fn array_slice_mut(&mut self, slice: ArraySlice) -> Result<&mut [PsValue], ReflowError> {
        self.arrays
            .get_mut(slice.id.0)
            .and_then(|arr| arr.get_mut(slice.start..slice.start + slice.len))
            .ok_or(ReflowError::Corrupt("invalid EPS array slice"))
    }

    fn alloc_string(&mut self, bytes: Vec<u8>) -> Result<StringSlice, ReflowError> {
        if self.strings.len() >= MAX_STRINGS {
            return Err(ReflowError::LimitExceeded("EPS string count"));
        }
        let len = bytes.len();
        let new_total = self
            .total_string_bytes
            .checked_add(len)
            .filter(|&n| n <= self.max_string_bytes)
            .ok_or(ReflowError::LimitExceeded("EPS string memory"))?;
        let id = StringId(self.strings.len());
        self.strings.push(bytes);
        self.total_string_bytes = new_total;
        Ok(StringSlice {
            id,
            start: 0,
            len,
            executable: false,
        })
    }

    fn string_bytes(&self, slice: StringSlice) -> Result<&[u8], ReflowError> {
        self.strings
            .get(slice.id.0)
            .and_then(|buf| buf.get(slice.start..slice.start + slice.len))
            .ok_or(ReflowError::Corrupt("invalid EPS string slice"))
    }

    fn string_bytes_mut(&mut self, slice: StringSlice) -> Result<&mut [u8], ReflowError> {
        self.strings
            .get_mut(slice.id.0)
            .and_then(|buf| buf.get_mut(slice.start..slice.start + slice.len))
            .ok_or(ReflowError::Corrupt("invalid EPS string slice"))
    }

    fn value_as_matrix(&self, val: &PsValue) -> Option<Matrix> {
        let PsValue::Array(slice) = *val else {
            return None;
        };
        let items = self.array_slice(slice).ok()?;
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

    fn write_matrix_to_array(&mut self, slice: ArraySlice, m: Matrix) -> Result<(), ReflowError> {
        let items = self.array_slice_mut(slice)?;
        if items.len() != 6 {
            return Err(ReflowError::Corrupt("expected 6-element EPS matrix array"));
        }
        items[0] = PsValue::Number(f64::from(m.a));
        items[1] = PsValue::Number(f64::from(m.b));
        items[2] = PsValue::Number(f64::from(m.c));
        items[3] = PsValue::Number(f64::from(m.d));
        items[4] = PsValue::Number(f64::from(m.e));
        items[5] = PsValue::Number(f64::from(m.f));
        Ok(())
    }

    fn alloc_matrix(&mut self, m: Matrix) -> Result<ArraySlice, ReflowError> {
        self.alloc_array(vec![
            PsValue::Number(f64::from(m.a)),
            PsValue::Number(f64::from(m.b)),
            PsValue::Number(f64::from(m.c)),
            PsValue::Number(f64::from(m.d)),
            PsValue::Number(f64::from(m.e)),
            PsValue::Number(f64::from(m.f)),
        ])
    }

    fn value_as_key(&self, val: &PsValue) -> Result<String, ReflowError> {
        match val {
            PsValue::Name(name) | PsValue::ExecName(name) | PsValue::Operator(name) => {
                Ok(name.clone())
            }
            PsValue::String(slice) => {
                Ok(String::from_utf8_lossy(self.string_bytes(*slice)?).into_owned())
            }
            _ => Err(ReflowError::Corrupt("expected name or string key in EPS")),
        }
    }

    fn value_as_dict_key(&self, val: &PsValue) -> Result<DictKey, ReflowError> {
        match val {
            PsValue::Name(name) | PsValue::ExecName(name) | PsValue::Operator(name) => {
                Ok(DictKey::Name(name.clone()))
            }
            PsValue::String(slice) => Ok(DictKey::Name(
                String::from_utf8_lossy(self.string_bytes(*slice)?).into_owned(),
            )),
            PsValue::Number(_) => val
                .as_i64()
                .map(DictKey::Int)
                .ok_or(ReflowError::Corrupt("non-integer numeric dict key in EPS")),
            PsValue::Bool(flag) => Ok(DictKey::Bool(*flag)),
            _ => Err(ReflowError::Corrupt("unsupported dictionary key in EPS")),
        }
    }

    fn resolve_immediate_name(&self, name: &str) -> Result<PsValue, ReflowError> {
        self.lookup_dstack(name)
            .map(|(_, val)| val)
            .ok_or_else(|| ReflowError::unsupported(format!("EPS operator '{name}'")))
    }

    fn materialize_proc(&mut self, tokens: &[Token], depth: usize) -> Result<PsValue, ReflowError> {
        if depth >= self.max_proc_depth {
            return Err(ReflowError::LimitExceeded("EPS procedure nesting depth"));
        }
        let mut items = Vec::with_capacity(tokens.len());
        for tok in tokens {
            let val = match tok {
                Token::Number(n) => PsValue::Number(*n),
                Token::LiteralName(name) => PsValue::Name(name.clone()),
                Token::ImmediateName(name) => self.resolve_immediate_name(name)?,
                Token::Operator(op) => PsValue::ExecName(op.clone()),
                Token::String(bytes) => PsValue::String(self.alloc_string(bytes.clone())?),
                Token::ArrayStart => PsValue::ExecName("[".to_owned()),
                Token::ArrayEnd => PsValue::ExecName("]".to_owned()),
                Token::DictStart => PsValue::ExecName("<<".to_owned()),
                Token::DictEnd => PsValue::ExecName(">>".to_owned()),
                Token::Proc(nested) => self.materialize_proc(nested, depth + 1)?,
            };
            items.push(val);
        }
        Ok(PsValue::Array(self.alloc_proc(items)?))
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

    fn pop_f64(&mut self) -> Result<f64, ReflowError> {
        self.pop()?
            .as_f64()
            .ok_or(ReflowError::Corrupt("expected number on EPS operand stack"))
    }

    fn pop_bool(&mut self) -> Result<bool, ReflowError> {
        match self.pop()? {
            PsValue::Bool(flag) => Ok(flag),
            _ => Err(ReflowError::Corrupt("expected boolean on EPS stack")),
        }
    }

    fn pop_point(&mut self) -> Result<Point, ReflowError> {
        let y = self.pop_f32()?;
        let x = self.pop_f32()?;
        Ok(Point::new(x, y))
    }

    fn pop_matrix(&mut self) -> Result<Matrix, ReflowError> {
        let val = self.pop()?;
        self.value_as_matrix(&val)
            .ok_or(ReflowError::Corrupt("expected 6-element matrix in EPS"))
    }

    fn exec_token(
        &mut self,
        token: Token,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        self.tick()?;
        match token {
            Token::Number(n) => {
                self.push(PsValue::Number(n))?;
                Ok(Flow::Normal)
            }
            Token::LiteralName(name) => {
                self.push(PsValue::Name(name))?;
                Ok(Flow::Normal)
            }
            Token::ImmediateName(name) => {
                let val = self.resolve_immediate_name(&name)?;
                match val {
                    PsValue::Operator(op) => self.exec_builtin(&op, lexer, proc_depth),
                    PsValue::ExecName(exec_name) => self.exec_name(&exec_name, lexer, proc_depth),
                    PsValue::String(s) if s.executable => {
                        let bytes = self.string_bytes(s)?.to_vec();
                        self.exec_bytes(&bytes, proc_depth)
                    }
                    PsValue::FilterStream(id, true) => self.exec_stream(id, lexer, proc_depth),
                    other => {
                        self.push(other)?;
                        Ok(Flow::Normal)
                    }
                }
            }
            Token::String(bytes) => {
                let slice = self.alloc_string(bytes)?;
                self.push(PsValue::String(slice))?;
                Ok(Flow::Normal)
            }
            Token::ArrayStart | Token::DictStart => {
                self.push(PsValue::Mark)?;
                Ok(Flow::Normal)
            }
            Token::ArrayEnd => {
                self.close_array()?;
                Ok(Flow::Normal)
            }
            Token::DictEnd => {
                self.close_dict()?;
                Ok(Flow::Normal)
            }
            Token::Proc(body) => {
                let proc_val = self.materialize_proc(&body, 0)?;
                self.push(proc_val)?;
                Ok(Flow::Normal)
            }
            Token::Operator(op) => self.exec_name(&op, lexer, proc_depth),
        }
    }

    fn exec_array_proc(
        &mut self,
        slice: ArraySlice,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        if proc_depth >= self.max_proc_depth {
            return Err(ReflowError::LimitExceeded("EPS procedure call depth"));
        }
        let items = self.array_slice(slice)?.to_vec();
        for item in items {
            if self.finished {
                break;
            }
            self.tick()?;
            // Per PLRM §3.5, executable arrays encountered inside a procedure are pushed rather
            // than auto-executed; operators, executable names, executable strings, and executable
            // streams execute immediately.
            let flow = match item {
                PsValue::Operator(op) => {
                    self.exec_builtin(&op, lexer.as_deref_mut(), proc_depth + 1)?
                }
                PsValue::ExecName(name) => {
                    self.exec_name(&name, lexer.as_deref_mut(), proc_depth + 1)?
                }
                PsValue::String(s) if s.executable => {
                    let bytes = self.string_bytes(s)?.to_vec();
                    self.exec_bytes(&bytes, proc_depth + 1)?
                }
                PsValue::FilterStream(id, true) => {
                    self.exec_stream(id, lexer.as_deref_mut(), proc_depth + 1)?
                }
                other => {
                    self.push(other)?;
                    Flow::Normal
                }
            };
            if flow != Flow::Normal {
                return Ok(flow);
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_bytes(&mut self, bytes: &[u8], proc_depth: usize) -> Result<Flow, ReflowError> {
        if proc_depth >= self.max_proc_depth {
            return Err(ReflowError::LimitExceeded("EPS procedure call depth"));
        }
        let mut sub = Lexer::new(bytes, self.max_gstack.min(32));
        while !self.finished {
            let Some(token) = sub.next_token(0)? else {
                break;
            };
            let flow = self.exec_token(token, Some(&mut sub), proc_depth + 1)?;
            if flow != Flow::Normal {
                return Ok(flow);
            }
        }
        Ok(Flow::Normal)
    }

    fn exec_stream(
        &mut self,
        id: StreamId,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        self.ensure_stream_decoded(id, lexer, 0)?;
        let bytes = {
            let stream = self
                .streams
                .get_mut(id.0)
                .ok_or(ReflowError::Corrupt("invalid EPS stream handle"))?;
            if stream.closed {
                Vec::new()
            } else if let Some(buf) = stream.decoded.as_ref() {
                let start = stream.cursor.min(buf.len());
                let out = buf[start..].to_vec();
                stream.cursor = buf.len();
                out
            } else {
                Vec::new()
            }
        };
        self.exec_bytes(&bytes, proc_depth)
    }

    fn exec_value(
        &mut self,
        val: PsValue,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        match val {
            PsValue::Array(slice) if slice.executable => {
                self.exec_array_proc(slice, lexer, proc_depth)
            }
            PsValue::Operator(name) => self.exec_builtin(&name, lexer, proc_depth),
            PsValue::ExecName(name) => self.exec_name(&name, lexer, proc_depth),
            PsValue::String(slice) if slice.executable => {
                let bytes = self.string_bytes(slice)?.to_vec();
                self.exec_bytes(&bytes, proc_depth)
            }
            PsValue::FilterStream(id, true) => self.exec_stream(id, lexer, proc_depth),
            other => {
                self.push(other)?;
                Ok(Flow::Normal)
            }
        }
    }

    fn exec_name(
        &mut self,
        name: &str,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        // Walk dictionaries top-down (including systemdict value entries) before built-in operators.
        let key = DictKey::Name(name.to_owned());
        for &id in self.dstack.iter().rev() {
            if let Some(bound) = self.dicts.get(id.0).and_then(|m| m.get(&key)).cloned() {
                return self.exec_value(bound, lexer, proc_depth);
            }
        }
        self.exec_builtin(name, lexer, proc_depth)
    }

    fn close_array(&mut self) -> Result<(), ReflowError> {
        let mark_pos = self
            .ostack
            .iter()
            .rposition(|v| matches!(v, PsValue::Mark))
            .ok_or(ReflowError::Corrupt("unmatched ']' in EPS"))?;
        let items: Vec<PsValue> = self.ostack.drain(mark_pos + 1..).collect();
        let _ = self.ostack.pop(); // remove mark
        let slice = self.alloc_array(items)?;
        self.push(PsValue::Array(slice))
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
        let id = self.alloc_dict()?;
        let mut iter = raw.into_iter();
        while let (Some(k), Some(v)) = (iter.next(), iter.next()) {
            let key = self.value_as_dict_key(&k)?;
            self.dict_insert(id, key, v)?;
        }
        self.push(PsValue::Dict(id))
    }

    fn exec_builtin(
        &mut self,
        op: &str,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        match op {
            // --- Path construction (stored in device/page space per PLRM §4.4) ---
            "newpath" => {
                self.state.path = Path::new();
                self.state.current_point = None;
            }
            "moveto" => {
                let p = self.state.ctm.transform_point(self.pop_point()?);
                self.state.path.move_to(p);
                self.state.current_point = Some(p);
            }
            "rmoveto" => {
                let d = self.state.ctm.transform_vector(self.pop_point()?);
                let cur = self
                    .state
                    .current_point
                    .ok_or(ReflowError::Corrupt("rmoveto without current point"))?;
                let next = Point::new(cur.x + d.x, cur.y + d.y);
                self.state.path.move_to(next);
                self.state.current_point = Some(next);
            }
            "lineto" => {
                let p = self.state.ctm.transform_point(self.pop_point()?);
                self.state.path.line_to(p);
                self.state.current_point = Some(p);
            }
            "rlineto" => {
                let d = self.state.ctm.transform_vector(self.pop_point()?);
                let cur = self
                    .state
                    .current_point
                    .ok_or(ReflowError::Corrupt("rlineto without current point"))?;
                let next = Point::new(cur.x + d.x, cur.y + d.y);
                self.state.path.line_to(next);
                self.state.current_point = Some(next);
            }
            "curveto" => {
                let end = self.state.ctm.transform_point(self.pop_point()?);
                let c2 = self.state.ctm.transform_point(self.pop_point()?);
                let c1 = self.state.ctm.transform_point(self.pop_point()?);
                self.state.path.curve_to(c1, c2, end);
                self.state.current_point = Some(end);
            }
            "rcurveto" => {
                let de = self.state.ctm.transform_vector(self.pop_point()?);
                let d2 = self.state.ctm.transform_vector(self.pop_point()?);
                let d1 = self.state.ctm.transform_vector(self.pop_point()?);
                let cur = self
                    .state
                    .current_point
                    .ok_or(ReflowError::Corrupt("rcurveto without current point"))?;
                let c1 = Point::new(cur.x + d1.x, cur.y + d1.y);
                let c2 = Point::new(cur.x + d2.x, cur.y + d2.y);
                let end = Point::new(cur.x + de.x, cur.y + de.y);
                self.state.path.curve_to(c1, c2, end);
                self.state.current_point = Some(end);
            }
            "closepath" => {
                self.state.path.close();
                self.state.current_point = self.state.path.current_point();
            }
            "arc" => self.op_arc(ArcDirection::CounterClockwise)?,
            "arcn" => self.op_arc(ArcDirection::Clockwise)?,
            "arct" => self.op_arct(false)?,
            "arcto" => self.op_arct(true)?,
            "rectfill" => {
                let rect = self.pop_rect()?;
                if !self.state.is_none_colorant() {
                    let mut p = Path::new();
                    p.rect(rect);
                    self.emit_event(Event::FillPath {
                        path: Arc::new(p),
                        rule: FillRule::NonZero,
                        transform: self.state.ctm,
                        paint: self.state.paint.clone(),
                    })?;
                }
            }
            "rectstroke" => {
                let rect = self.pop_rect()?;
                if !self.state.is_none_colorant() {
                    let mut p = Path::new();
                    p.rect(rect);
                    self.emit_event(Event::StrokePath {
                        path: Arc::new(p),
                        style: Arc::new(self.state.stroke.clone()),
                        transform: self.state.ctm,
                        paint: self.state.paint.clone(),
                    })?;
                }
            }
            "rectclip" => {
                let rect = self.pop_rect()?;
                let mut p = Path::new();
                p.rect(rect);
                self.emit_event(Event::ClipPath {
                    path: Arc::new(p),
                    rule: FillRule::NonZero,
                    transform: self.state.ctm,
                })?;
                self.total_clips += 1;
            }
            "currentpoint" => {
                let cur_dev = self
                    .state
                    .current_point
                    .ok_or(ReflowError::Corrupt("currentpoint without current point"))?;
                let inv = self
                    .state
                    .ctm
                    .invert()
                    .ok_or(ReflowError::Corrupt("non-invertible CTM in currentpoint"))?;
                let cur = inv.transform_point(cur_dev);
                self.push(PsValue::Number(f64::from(cur.x)))?;
                self.push(PsValue::Number(f64::from(cur.y)))?;
            }
            "pathbbox" => {
                let inv = self
                    .state
                    .ctm
                    .invert()
                    .ok_or(ReflowError::Corrupt("non-invertible CTM in pathbbox"))?;
                let user_path = self.state.path.transformed(inv);
                let b = user_path.bounds();
                let rect = if b.is_valid() {
                    b
                } else if let Some(cur_dev) = self.state.current_point {
                    let cur = inv.transform_point(cur_dev);
                    Rect::new(cur.x, cur.y, cur.x, cur.y)
                } else {
                    return Err(ReflowError::Corrupt("pathbbox on empty path"));
                };
                self.push(PsValue::Number(f64::from(rect.x0)))?;
                self.push(PsValue::Number(f64::from(rect.y0)))?;
                self.push(PsValue::Number(f64::from(rect.x1)))?;
                self.push(PsValue::Number(f64::from(rect.y1)))?;
            }
            "flattenpath" | "strokepath" | "reversepath" => {}
            "clippath" => {
                self.state.path = Path::new();
                self.state.path.rect(self.page_bounds);
                self.state.current_point = self.state.path.current_point();
            }

            // --- Painting ---
            "fill" => {
                if !self.state.path.is_empty() {
                    let path = std::mem::take(&mut self.state.path);
                    if !self.state.is_none_colorant() {
                        self.emit_event(Event::FillPath {
                            path: Arc::new(path),
                            rule: FillRule::NonZero,
                            transform: Matrix::IDENTITY,
                            paint: self.state.paint.clone(),
                        })?;
                    }
                }
                self.state.current_point = None;
            }
            "eofill" => {
                if !self.state.path.is_empty() {
                    let path = std::mem::take(&mut self.state.path);
                    if !self.state.is_none_colorant() {
                        self.emit_event(Event::FillPath {
                            path: Arc::new(path),
                            rule: FillRule::EvenOdd,
                            transform: Matrix::IDENTITY,
                            paint: self.state.paint.clone(),
                        })?;
                    }
                }
                self.state.current_point = None;
            }
            "stroke" => {
                if !self.state.path.is_empty() {
                    let path_dev = std::mem::take(&mut self.state.path);
                    if !self.state.is_none_colorant() {
                        // Map vertices through `ctm^-1` and paint with `transform = ctm` so
                        // vertices remain fixed in device space while stroke width, pen
                        // anisotropy, and dashes reflect the paint-time CTM per PLRM §4.5.2.
                        let (path, transform) = if let Some(inv) = self.state.ctm.invert() {
                            (path_dev.transformed(inv), self.state.ctm)
                        } else {
                            (path_dev, Matrix::IDENTITY)
                        };
                        self.emit_event(Event::StrokePath {
                            path: Arc::new(path),
                            style: Arc::new(self.state.stroke.clone()),
                            transform,
                            paint: self.state.paint.clone(),
                        })?;
                    }
                }
                self.state.current_point = None;
            }

            // --- Clipping (preserves current path per PostScript PLRM) ---
            "clip" => {
                if !self.state.path.is_empty() {
                    let path = Arc::new(self.state.path.clone());
                    self.emit_event(Event::ClipPath {
                        path,
                        rule: FillRule::NonZero,
                        transform: Matrix::IDENTITY,
                    })?;
                    self.total_clips += 1;
                }
            }
            "eoclip" => {
                if !self.state.path.is_empty() {
                    let path = Arc::new(self.state.path.clone());
                    self.emit_event(Event::ClipPath {
                        path,
                        rule: FillRule::EvenOdd,
                        transform: Matrix::IDENTITY,
                    })?;
                    self.total_clips += 1;
                }
            }

            // --- Color ---
            "setgray" => {
                let g = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::gray(g);
                self.state.color_mode = ColorMode::Gray;
                self.state.color_values = [g, 0.0, 0.0, 0.0];
                self.state.resolved_alt = (DeviceColorMode::Gray, [g, 0.0, 0.0, 0.0]);
            }
            "currentgray" => {
                let (mode, vals) = self.state.resolved_alt;
                let g = match mode {
                    DeviceColorMode::Gray => vals[0],
                    DeviceColorMode::Rgb => 0.3 * vals[0] + 0.59 * vals[1] + 0.11 * vals[2],
                    DeviceColorMode::Cmyk => {
                        let [c, m, y, k] = vals;
                        (1.0 - (0.3 * c + 0.59 * m + 0.11 * y + k)).clamp(0.0, 1.0)
                    }
                };
                self.push(PsValue::Number(f64::from(g)))?;
            }
            "setrgbcolor" => {
                let b = self.pop_f32()?.clamp(0.0, 1.0);
                let g = self.pop_f32()?.clamp(0.0, 1.0);
                let r = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::rgb(r, g, b);
                self.state.color_mode = ColorMode::Rgb;
                self.state.color_values = [r, g, b, 0.0];
                self.state.resolved_alt = (DeviceColorMode::Rgb, [r, g, b, 0.0]);
            }
            "currentrgbcolor" => {
                let (mode, vals) = self.state.resolved_alt;
                let [r, g, b] = match mode {
                    DeviceColorMode::Gray => [vals[0]; 3],
                    DeviceColorMode::Rgb => [vals[0], vals[1], vals[2]],
                    DeviceColorMode::Cmyk => {
                        let [c, m, y, k] = vals;
                        [
                            (1.0 - (c + k).min(1.0)).clamp(0.0, 1.0),
                            (1.0 - (m + k).min(1.0)).clamp(0.0, 1.0),
                            (1.0 - (y + k).min(1.0)).clamp(0.0, 1.0),
                        ]
                    }
                };
                self.push(PsValue::Number(f64::from(r)))?;
                self.push(PsValue::Number(f64::from(g)))?;
                self.push(PsValue::Number(f64::from(b)))?;
            }
            "setcmykcolor" => {
                let k = self.pop_f32()?.clamp(0.0, 1.0);
                let y = self.pop_f32()?.clamp(0.0, 1.0);
                let m = self.pop_f32()?.clamp(0.0, 1.0);
                let c = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::cmyk(c, m, y, k);
                self.state.color_mode = ColorMode::Cmyk;
                self.state.color_values = [c, m, y, k];
                self.state.resolved_alt = (DeviceColorMode::Cmyk, [c, m, y, k]);
            }
            "currentcmykcolor" => {
                let (mode, vals) = self.state.resolved_alt;
                let [c, m, y, k] = match mode {
                    DeviceColorMode::Cmyk => vals,
                    DeviceColorMode::Gray => [0.0, 0.0, 0.0, 1.0 - vals[0]],
                    DeviceColorMode::Rgb => {
                        let [r, g, b, _] = vals;
                        let k = 1.0 - r.max(g).max(b);
                        [1.0 - r - k, 1.0 - g - k, 1.0 - b - k, k]
                    }
                };
                self.push(PsValue::Number(f64::from(c)))?;
                self.push(PsValue::Number(f64::from(m)))?;
                self.push(PsValue::Number(f64::from(y)))?;
                self.push(PsValue::Number(f64::from(k)))?;
            }
            "sethsbcolor" => {
                let bri = self.pop_f32()?.clamp(0.0, 1.0);
                let sat = self.pop_f32()?.clamp(0.0, 1.0);
                let hue = self.pop_f32()?.rem_euclid(1.0);
                let (r, g, b) = hsb_to_rgb(hue, sat, bri);
                self.state.paint = Paint::rgb(r, g, b);
                self.state.color_mode = ColorMode::Rgb;
                self.state.color_values = [r, g, b, 0.0];
                self.state.resolved_alt = (DeviceColorMode::Rgb, [r, g, b, 0.0]);
            }
            "setcolorspace" => self.op_setcolorspace(proc_depth)?,
            "currentcolorspace" => {
                let val = match &self.state.color_mode {
                    ColorMode::Gray => PsValue::Array(
                        self.alloc_array(vec![PsValue::Name("DeviceGray".to_owned())])?,
                    ),
                    ColorMode::Rgb => PsValue::Array(
                        self.alloc_array(vec![PsValue::Name("DeviceRGB".to_owned())])?,
                    ),
                    ColorMode::Cmyk => PsValue::Array(
                        self.alloc_array(vec![PsValue::Name("DeviceCMYK".to_owned())])?,
                    ),
                    ColorMode::Separation(spec) => spec.raw_space.clone(),
                };
                self.push(val)?;
            }
            "setcolor" => self.op_setcolor(proc_depth)?,
            "currentcolor" => {
                let count = match self.state.color_mode {
                    ColorMode::Gray | ColorMode::Separation(_) => 1,
                    ColorMode::Rgb => 3,
                    ColorMode::Cmyk => 4,
                };
                for idx in 0..count {
                    self.push(PsValue::Number(f64::from(self.state.color_values[idx])))?;
                }
            }

            // --- Stroke parameters ---
            "setlinewidth" => {
                let w = self.pop_f32()?.abs();
                self.state.stroke.width = w;
            }
            "currentlinewidth" => {
                self.push(PsValue::Number(f64::from(self.state.stroke.width)))?;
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
            "currentlinecap" => {
                let n = match self.state.stroke.start_cap {
                    LineCap::Butt => 0.0,
                    LineCap::Round => 1.0,
                    LineCap::Square | LineCap::Triangle => 2.0,
                };
                self.push(PsValue::Number(n))?;
            }
            "setlinejoin" => {
                self.state.stroke.join = match self.pop_f32()?.round() as i32 {
                    1 => LineJoin::Round,
                    2 => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                };
            }
            "currentlinejoin" => {
                let n = match self.state.stroke.join {
                    LineJoin::Miter | LineJoin::MiterClip => 0.0,
                    LineJoin::Round => 1.0,
                    LineJoin::Bevel => 2.0,
                };
                self.push(PsValue::Number(n))?;
            }
            "setmiterlimit" => {
                let limit = self.pop_f32()?.max(1.0);
                self.state.stroke.miter_limit = limit;
            }
            "currentmiterlimit" => {
                self.push(PsValue::Number(f64::from(self.state.stroke.miter_limit)))?;
            }
            "setdash" => {
                let phase = self.pop_f32()?;
                let arr = self.pop()?;
                let PsValue::Array(slice) = arr else {
                    return Err(ReflowError::Corrupt("expected dash array for setdash"));
                };
                let items = self.array_slice(slice)?;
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
            "currentdash" => {
                let items: Vec<PsValue> = self
                    .state
                    .stroke
                    .dashes
                    .iter()
                    .map(|&d| PsValue::Number(f64::from(d)))
                    .collect();
                let arr = self.alloc_array(items)?;
                self.push(PsValue::Array(arr))?;
                self.push(PsValue::Number(f64::from(self.state.stroke.dash_phase)))?;
            }

            // --- Graphics state & transforms ---
            "gsave" => self.push_gstate()?,
            "grestore" => self.pop_gstate(),
            "grestoreall" => {
                while !self.gstack.is_empty() {
                    self.pop_gstate();
                }
            }
            "gstate" => {
                let mut saved = self.state.clone();
                saved.clip_depth = self.total_clips;
                self.push(PsValue::GState(Box::new(saved)))?;
            }
            "setgstate" => {
                let PsValue::GState(saved) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected gstate for setgstate"));
                };
                if self.total_clips > saved.clip_depth {
                    self.pop_clips_to(saved.clip_depth);
                }
                self.state = *saved;
            }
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
            }
            "initclip" => self.pop_clips_to(0),
            "matrix" => {
                let m = self.alloc_matrix(Matrix::IDENTITY)?;
                self.push(PsValue::Array(m))?;
            }
            "identmatrix" => {
                let PsValue::Array(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected matrix for identmatrix"));
                };
                self.write_matrix_to_array(slice, Matrix::IDENTITY)?;
                self.push(PsValue::Array(slice))?;
            }
            "defaultmatrix" => {
                let PsValue::Array(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected matrix for defaultmatrix"));
                };
                self.write_matrix_to_array(slice, self.base_ctm)?;
                self.push(PsValue::Array(slice))?;
            }
            "currentmatrix" => {
                let PsValue::Array(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected matrix for currentmatrix"));
                };
                self.write_matrix_to_array(slice, self.state.ctm)?;
                self.push(PsValue::Array(slice))?;
            }
            "setmatrix" => {
                self.state.ctm = self.pop_matrix()?;
            }
            "translate" => {
                if matches!(self.ostack.last(), Some(PsValue::Array(_))) {
                    let PsValue::Array(slice) = self.pop()? else {
                        return Err(ReflowError::Corrupt("expected matrix for translate"));
                    };
                    let ty = self.pop_f32()?;
                    let tx = self.pop_f32()?;
                    self.write_matrix_to_array(slice, Matrix::translate(tx, ty))?;
                    self.push(PsValue::Array(slice))?;
                } else {
                    let ty = self.pop_f32()?;
                    let tx = self.pop_f32()?;
                    self.state.ctm = Matrix::translate(tx, ty).concat(self.state.ctm);
                }
            }
            "scale" => {
                if matches!(self.ostack.last(), Some(PsValue::Array(_))) {
                    let PsValue::Array(slice) = self.pop()? else {
                        return Err(ReflowError::Corrupt("expected matrix for scale"));
                    };
                    let sy = self.pop_f32()?;
                    let sx = self.pop_f32()?;
                    self.write_matrix_to_array(slice, Matrix::scale(sx, sy))?;
                    self.push(PsValue::Array(slice))?;
                } else {
                    let sy = self.pop_f32()?;
                    let sx = self.pop_f32()?;
                    self.state.ctm = Matrix::scale(sx, sy).concat(self.state.ctm);
                }
            }
            "rotate" => {
                if matches!(self.ostack.last(), Some(PsValue::Array(_))) {
                    let PsValue::Array(slice) = self.pop()? else {
                        return Err(ReflowError::Corrupt("expected matrix for rotate"));
                    };
                    let angle = self.pop_f32()?;
                    self.write_matrix_to_array(slice, Matrix::rotate(angle))?;
                    self.push(PsValue::Array(slice))?;
                } else {
                    let angle = self.pop_f32()?;
                    self.state.ctm = Matrix::rotate(angle).concat(self.state.ctm);
                }
            }
            "concat" => {
                let m = self.pop_matrix()?;
                self.state.ctm = m.concat(self.state.ctm);
            }
            "concatmatrix" => {
                let PsValue::Array(dst) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected matrix3 for concatmatrix"));
                };
                let m2 = self.pop_matrix()?;
                let m1 = self.pop_matrix()?;
                self.write_matrix_to_array(dst, m1.concat(m2))?;
                self.push(PsValue::Array(dst))?;
            }
            "invertmatrix" => {
                let PsValue::Array(dst) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected matrix2 for invertmatrix"));
                };
                let m1 = self.pop_matrix()?;
                let inv = m1
                    .invert()
                    .ok_or(ReflowError::Corrupt("non-invertible matrix in EPS"))?;
                self.write_matrix_to_array(dst, inv)?;
                self.push(PsValue::Array(dst))?;
            }
            "transform" => self.op_transform(false, false)?,
            "dtransform" => self.op_transform(true, false)?,
            "itransform" => self.op_transform(false, true)?,
            "idtransform" => self.op_transform(true, true)?,

            // --- Fonts & text ---
            "findfont" => {
                let key = self.pop()?;
                let name = self.value_as_key(&key)?;
                let spec = self.defined_fonts.get(&name).cloned().unwrap_or(FontSpec {
                    name,
                    matrix: Matrix::IDENTITY,
                });
                self.push(PsValue::Font(spec))?;
            }
            "definefont" => {
                let font_val = self.pop()?;
                let key_val = self.pop()?;
                let key = self.value_as_key(&key_val)?;
                let spec = match font_val {
                    PsValue::Font(spec) => spec,
                    PsValue::Dict(id) => {
                        let base_name = self
                            .dict_get_name(id, "FontName")
                            .and_then(|v| self.value_as_key(&v).ok())
                            .unwrap_or_else(|| key.clone());
                        let matrix = self
                            .dict_get_name(id, "FontMatrix")
                            .and_then(|v| self.value_as_matrix(&v))
                            .unwrap_or(Matrix::IDENTITY);
                        FontSpec {
                            name: base_name,
                            matrix,
                        }
                    }
                    _ => return Err(ReflowError::Corrupt("expected font dict for definefont")),
                };
                if !self.defined_fonts.contains_key(&key) && self.defined_fonts.len() >= MAX_DICTS {
                    return Err(ReflowError::LimitExceeded("EPS defined font count"));
                }
                self.defined_fonts.insert(key.clone(), spec.clone());
                let _ = self.dict_insert_name(FONT_DICT_ID, &key, PsValue::Font(spec.clone()));
                self.push(PsValue::Font(spec))?;
            }
            "undefinefont" => {
                let key_val = self.pop()?;
                let key = self.value_as_key(&key_val)?;
                self.defined_fonts.remove(&key);
                if let Some(map) = self.dicts.get_mut(FONT_DICT_ID.0)
                    && map.remove(&DictKey::Name(key)).is_some()
                {
                    self.total_dict_entries = self.total_dict_entries.saturating_sub(1);
                }
            }
            "defineresource" => self.op_defineresource()?,
            "findresource" => self.op_findresource()?,
            "resourcestatus" => self.op_resourcestatus()?,
            "scalefont" => {
                let scale = self.pop_f32()?;
                let PsValue::Font(mut spec) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected font for scalefont"));
                };
                spec.matrix = Matrix::scale(scale, scale).concat(spec.matrix);
                self.push(PsValue::Font(spec))?;
            }
            "makefont" => {
                let m = self.pop_matrix()?;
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
            "currentfont" => {
                let spec = self.state.font.clone().unwrap_or(FontSpec {
                    name: "Helvetica".to_owned(),
                    matrix: Matrix::IDENTITY,
                });
                self.push(PsValue::Font(spec))?;
            }
            "selectfont" => {
                let scale_or_mat = self.pop()?;
                let key = self.pop()?;
                let name = self.value_as_key(&key)?;
                let base_spec = self.defined_fonts.get(&name).cloned().unwrap_or(FontSpec {
                    name,
                    matrix: Matrix::IDENTITY,
                });
                let matrix = match scale_or_mat {
                    PsValue::Number(s) if s.is_finite() => Matrix::scale(s as f32, s as f32),
                    other => self.value_as_matrix(&other).ok_or(ReflowError::Corrupt(
                        "expected scale or matrix for selectfont",
                    ))?,
                };
                self.state.font = Some(FontSpec {
                    name: base_spec.name,
                    matrix: matrix.concat(base_spec.matrix),
                });
            }
            "ISOLatin1Encoding" => {
                let arr = self.iso_latin1_encoding()?;
                self.push(PsValue::Array(arr))?;
            }
            "StandardEncoding" => {
                let arr = self.standard_encoding()?;
                self.push(PsValue::Array(arr))?;
            }
            "FontDirectory" => self.push(PsValue::Dict(FONT_DICT_ID))?,
            "show" => {
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for show"));
                };
                let bytes = self.string_bytes(slice)?.to_vec();
                self.op_show(&bytes, Point::default(), None)?;
            }
            "ashow" => {
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for ashow"));
                };
                let ay = self.pop_f32()?;
                let ax = self.pop_f32()?;
                let bytes = self.string_bytes(slice)?.to_vec();
                self.op_show(&bytes, Point::new(ax, ay), None)?;
            }
            "widthshow" => {
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for widthshow"));
                };
                let ch_code = self.pop_f32()?.round() as u32;
                let cy = self.pop_f32()?;
                let cx = self.pop_f32()?;
                let bytes = self.string_bytes(slice)?.to_vec();
                self.op_show(
                    &bytes,
                    Point::default(),
                    Some((ch_code, Point::new(cx, cy))),
                )?;
            }
            "awidthshow" => {
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for awidthshow"));
                };
                let ay = self.pop_f32()?;
                let ax = self.pop_f32()?;
                let ch_code = self.pop_f32()?.round() as u32;
                let cy = self.pop_f32()?;
                let cx = self.pop_f32()?;
                let bytes = self.string_bytes(slice)?.to_vec();
                self.op_show(
                    &bytes,
                    Point::new(ax, ay),
                    Some((ch_code, Point::new(cx, cy))),
                )?;
            }
            "xshow" | "yshow" | "xyshow" => self.op_xyshow(op)?,
            "cshow" => return self.op_cshow(lexer, proc_depth),
            "glyphshow" => {
                let key = self.pop()?;
                let name = self.value_as_key(&key)?;
                let ch = glyph_name_to_char(&name).unwrap_or(' ');
                let bytes = [ch as u8];
                self.op_show(&bytes, Point::default(), None)?;
            }
            "charpath" => {
                let _bool_flag = self.pop()?;
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for charpath"));
                };
                let bytes = self.string_bytes(slice)?.to_vec();
                let (wx, wy) = self.measure_string(&bytes);
                if let Some(cur) = self.state.current_point {
                    let d_dev = self.state.ctm.transform_vector(Point::new(wx, wy));
                    let end = Point::new(cur.x + d_dev.x, cur.y + d_dev.y);
                    self.state.path.move_to(cur);
                    self.state.path.line_to(end);
                    self.state.current_point = Some(end);
                }
            }
            "stringwidth" => {
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for stringwidth"));
                };
                let bytes = self.string_bytes(slice)?.to_vec();
                let (wx, wy) = self.measure_string(&bytes);
                self.push(PsValue::Number(f64::from(wx)))?;
                self.push(PsValue::Number(f64::from(wy)))?;
            }

            // --- Images ---
            "image" => self.op_image(lexer, proc_depth)?,
            "colorimage" => self.op_colorimage(lexer, proc_depth)?,
            "imagemask" => self.op_imagemask(lexer, proc_depth)?,

            // --- Page end ---
            "showpage" | "quit" => {
                self.finished = true;
            }
            "copypage" | "erasepage" => {}

            // --- Stack manipulation & delimiters ---
            "[" | "<<" => self.push(PsValue::Mark)?,
            "]" => self.close_array()?,
            ">>" => self.close_dict()?,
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
            "copy" => self.op_copy()?,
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
            "counttomark" => {
                let pos = self
                    .ostack
                    .iter()
                    .rposition(|v| matches!(v, PsValue::Mark))
                    .ok_or(ReflowError::Corrupt("counttomark without mark"))?;
                let count = self.ostack.len() - 1 - pos;
                self.push(PsValue::Number(count as f64))?;
            }
            "count" => {
                let n = self.ostack.len() as f64;
                self.push(PsValue::Number(n))?;
            }
            "index" => {
                let idx = self
                    .pop()?
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("invalid index on EPS stack"))?;
                if idx >= self.ostack.len() {
                    return Err(ReflowError::Corrupt("index out of range on EPS stack"));
                }
                let pos = self.ostack.len() - 1 - idx;
                let val = self.ostack[pos].clone();
                self.push(val)?;
            }
            "roll" => {
                let shift = self.pop_f64()?.round() as isize;
                let n = self
                    .pop()?
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("invalid roll count"))?;
                if n > self.ostack.len() {
                    return Err(ReflowError::Corrupt("roll count exceeds EPS stack"));
                }
                if n > 1 {
                    let start = self.ostack.len() - n;
                    let k = shift.rem_euclid(n as isize) as usize;
                    self.ostack[start..].rotate_right(k);
                }
            }

            // --- Bounded control flow ---
            "if" => return self.op_if(lexer, proc_depth),
            "ifelse" => return self.op_ifelse(lexer, proc_depth),
            "for" => return self.op_for(lexer, proc_depth),
            "repeat" => return self.op_repeat(lexer, proc_depth),
            "loop" => return self.op_loop(lexer, proc_depth),
            "forall" => return self.op_forall(lexer, proc_depth),
            "exit" => return Ok(Flow::Exit),
            "stop" => return Ok(Flow::Stop),
            "exec" => {
                let val = self.pop()?;
                return self.exec_value(val, lexer, proc_depth);
            }
            "stopped" => return self.op_stopped(lexer, proc_depth),
            "cvx" => self.op_cvx()?,
            "cvlit" => {
                let val = self.pop()?;
                let lit = match val {
                    PsValue::ExecName(name) | PsValue::Operator(name) => PsValue::Name(name),
                    PsValue::Array(mut slice) => {
                        slice.executable = false;
                        PsValue::Array(slice)
                    }
                    PsValue::String(mut slice) => {
                        slice.executable = false;
                        PsValue::String(slice)
                    }
                    PsValue::FilterStream(id, _) => PsValue::FilterStream(id, false),
                    other => other,
                };
                self.push(lit)?;
            }

            // --- Dictionaries & lookup ---
            "dict" => {
                let _cap = self.pop()?;
                let id = self.alloc_dict()?;
                self.push(PsValue::Dict(id))?;
            }
            "begin" => {
                let PsValue::Dict(id) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected dictionary for begin"));
                };
                if self.dstack.len() >= MAX_DSTACK {
                    return Err(ReflowError::LimitExceeded("EPS dictionary stack"));
                }
                self.dstack.push(id);
            }
            "end" => {
                if self.dstack.len() <= 2 {
                    return Err(ReflowError::Corrupt("EPS dictionary stack underflow"));
                }
                let _ = self.dstack.pop();
            }
            "def" => {
                let val = self.pop()?;
                let key_val = self.pop()?;
                let key = self.value_as_dict_key(&key_val)?;
                let target = self.current_dict();
                self.dict_insert(target, key, val)?;
            }
            "store" => {
                let val = self.pop()?;
                let key_val = self.pop()?;
                let key = self.value_as_dict_key(&key_val)?;
                let target = self
                    .dstack
                    .iter()
                    .rev()
                    .copied()
                    .find(|&id| id != SYSTEM_DICT_ID && self.dict_contains(id, &key))
                    .unwrap_or_else(|| self.current_dict());
                self.dict_insert(target, key, val)?;
            }
            "load" => {
                let key_val = self.pop()?;
                let key = self.value_as_dict_key(&key_val)?;
                if let Some((_, val)) = self.lookup_dstack_key(&key) {
                    self.push(val)?;
                } else {
                    let label = self.format_ps_value(&key_val)?;
                    return Err(ReflowError::unsupported(format!("EPS operator '{label}'")));
                }
            }
            "where" => {
                let key_val = self.pop()?;
                let key = self.value_as_dict_key(&key_val)?;
                if let Some((id, _)) = self.lookup_dstack_key(&key) {
                    self.push(PsValue::Dict(id))?;
                    self.push(PsValue::Bool(true))?;
                } else {
                    self.push(PsValue::Bool(false))?;
                }
            }
            "known" => {
                let key_val = self.pop()?;
                let key = self.value_as_dict_key(&key_val)?;
                let found = match self.pop()? {
                    PsValue::Dict(id) => self.dict_contains(id, &key),
                    PsValue::Font(_) => matches!(
                        key,
                        DictKey::Name(ref s)
                            if matches!(
                                s.as_str(),
                                "FontName" | "FontMatrix" | "FontType" | "Encoding"
                            )
                    ),
                    _ => return Err(ReflowError::Corrupt("expected dictionary for known")),
                };
                self.push(PsValue::Bool(found))?;
            }
            "undef" => {
                let key_val = self.pop()?;
                let key = self.value_as_dict_key(&key_val)?;
                let PsValue::Dict(id) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected dictionary for undef"));
                };
                if let Some(map) = self.dicts.get_mut(id.0)
                    && map.remove(&key).is_some()
                {
                    self.total_dict_entries = self.total_dict_entries.saturating_sub(1);
                }
            }
            "currentdict" => {
                self.push(PsValue::Dict(self.current_dict()))?;
            }
            "countdictstack" => {
                self.push(PsValue::Number(self.dstack.len() as f64))?;
            }
            "dictstack" => {
                let PsValue::Array(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected array for dictstack"));
                };
                let count = self.dstack.len();
                if slice.len < count {
                    return Err(ReflowError::Corrupt("dictstack array too small"));
                }
                let entries: Vec<PsValue> =
                    self.dstack.iter().map(|&id| PsValue::Dict(id)).collect();
                let dst = self.array_slice_mut(slice)?;
                for (slot, val) in dst.iter_mut().zip(entries) {
                    *slot = val;
                }
                self.push(PsValue::Array(ArraySlice {
                    id: slice.id,
                    start: slice.start,
                    len: count,
                    executable: slice.executable,
                }))?;
            }
            "cleardictstack" => {
                self.dstack.truncate(2);
            }
            "maxlength" => {
                let _dict = self.pop()?;
                self.push(PsValue::Number(MAX_DICT_ENTRIES as f64))?;
            }
            "systemdict" => self.push(PsValue::Dict(SYSTEM_DICT_ID))?,
            "userdict" => self.push(PsValue::Dict(USER_DICT_ID))?,
            "globaldict" => self.push(PsValue::Dict(GLOBAL_DICT_ID))?,
            "statusdict" => self.push(PsValue::Dict(STATUS_DICT_ID))?,
            "errordict" => self.push(PsValue::Dict(ERROR_DICT_ID))?,

            // --- Arrays, strings, collections & type conversions ---
            "array" => {
                let len = self
                    .pop()?
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("invalid EPS array length"))?;
                if len > MAX_ARRAY_ELEMS {
                    return Err(ReflowError::LimitExceeded("EPS array elements"));
                }
                let slice = self.alloc_array(vec![PsValue::Null; len])?;
                self.push(PsValue::Array(slice))?;
            }
            "packedarray" => {
                let len = self
                    .pop()?
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("invalid packedarray length"))?;
                if len > self.ostack.len() {
                    return Err(ReflowError::Corrupt("packedarray underflow"));
                }
                let start = self.ostack.len() - len;
                let items: Vec<PsValue> = self.ostack.drain(start..).collect();
                let slice = self.alloc_array(items)?;
                self.push(PsValue::Array(slice))?;
            }
            "string" => {
                let len = self
                    .pop()?
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("invalid EPS string length"))?;
                if len > MAX_SHOW_BYTES {
                    return Err(ReflowError::LimitExceeded("EPS string length"));
                }
                let slice = self.alloc_string(vec![0_u8; len])?;
                self.push(PsValue::String(slice))?;
            }
            "get" => self.op_get()?,
            "put" => self.op_put()?,
            "getinterval" => self.op_getinterval()?,
            "putinterval" => self.op_putinterval()?,
            "length" => self.op_length()?,
            "aload" => {
                let PsValue::Array(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected array for aload"));
                };
                let items = self.array_slice(slice)?.to_vec();
                for item in items {
                    self.push(item)?;
                }
                self.push(PsValue::Array(slice))?;
            }
            "astore" => {
                let PsValue::Array(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected array for astore"));
                };
                if slice.len > self.ostack.len() {
                    return Err(ReflowError::Corrupt("astore operand stack underflow"));
                }
                let start = self.ostack.len() - slice.len;
                let items: Vec<PsValue> = self.ostack.drain(start..).collect();
                let dst = self.array_slice_mut(slice)?;
                for (slot, val) in dst.iter_mut().zip(items) {
                    *slot = val;
                }
                self.push(PsValue::Array(slice))?;
            }
            "bind" => self.op_bind()?,
            "readonly" | "executeonly" | "noaccess" => {}
            "rcheck" | "wcheck" | "gcheck" => {
                let _ = self.pop()?;
                self.push(PsValue::Bool(true))?;
            }
            "xcheck" => {
                let val = self.pop()?;
                self.push(PsValue::Bool(val.is_executable()))?;
            }
            "type" => {
                let val = self.pop()?;
                self.push(PsValue::Name(val.type_name().to_owned()))?;
            }
            "cvi" => {
                let val = self.pop()?;
                let n = match val {
                    PsValue::Number(v) if v.is_finite() => v.trunc(),
                    PsValue::String(slice) => {
                        let text = String::from_utf8_lossy(self.string_bytes(slice)?);
                        parse_ps_number(text.trim())
                            .ok_or(ReflowError::Corrupt("invalid string for cvi"))?
                            .trunc()
                    }
                    _ => return Err(ReflowError::Corrupt("expected number or string for cvi")),
                };
                self.push(PsValue::Number(n))?;
            }
            "cvr" => {
                let val = self.pop()?;
                let n = match val {
                    PsValue::Number(v) if v.is_finite() => v,
                    PsValue::String(slice) => {
                        let text = String::from_utf8_lossy(self.string_bytes(slice)?);
                        parse_ps_number(text.trim())
                            .ok_or(ReflowError::Corrupt("invalid string for cvr"))?
                    }
                    _ => return Err(ReflowError::Corrupt("expected number or string for cvr")),
                };
                self.push(PsValue::Number(n))?;
            }
            "cvn" => {
                let PsValue::String(slice) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected string for cvn"));
                };
                let name = String::from_utf8_lossy(self.string_bytes(slice)?).into_owned();
                self.push(PsValue::Name(name))?;
            }
            "cvs" => {
                let PsValue::String(dst) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected destination string for cvs"));
                };
                let val = self.pop()?;
                let rendered = self.format_ps_value(&val)?;
                let raw = rendered.as_bytes();
                if raw.len() > dst.len {
                    return Err(ReflowError::Corrupt("cvs destination string too small"));
                }
                let buf = self.string_bytes_mut(dst)?;
                buf[..raw.len()].copy_from_slice(raw);
                self.push(PsValue::String(StringSlice {
                    id: dst.id,
                    start: dst.start,
                    len: raw.len(),
                    executable: false,
                }))?;
            }
            "cvrs" => {
                let PsValue::String(dst) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected destination string for cvrs"));
                };
                let radix = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer radix for cvrs"))?;
                if !(2..=36).contains(&radix) {
                    return Err(ReflowError::Corrupt("invalid radix for cvrs"));
                }
                let num = self.pop_f64()?;
                let rendered = if radix == 10 {
                    self.format_ps_value(&PsValue::Number(num))?
                } else {
                    let bits = (num.trunc() as i64 as i32) as u32;
                    format_radix_u32(bits, radix as u32)
                };
                let raw = rendered.as_bytes();
                if raw.len() > dst.len {
                    return Err(ReflowError::Corrupt("cvrs destination string too small"));
                }
                let buf = self.string_bytes_mut(dst)?;
                buf[..raw.len()].copy_from_slice(raw);
                self.push(PsValue::String(StringSlice {
                    id: dst.id,
                    start: dst.start,
                    len: raw.len(),
                    executable: false,
                }))?;
            }
            "search" => self.op_search(false)?,
            "anchorsearch" => self.op_search(true)?,
            "token" => self.op_token(lexer)?,

            // --- Arithmetic, trigonometry, comparison, logic ---
            "neg" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(-a))?;
            }
            "abs" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a.abs()))?;
            }
            "ceiling" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a.ceil()))?;
            }
            "floor" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a.floor()))?;
            }
            "round" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number((a + 0.5).floor()))?;
            }
            "truncate" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a.trunc()))?;
            }
            "sqrt" => {
                let a = self.pop_f64()?;
                if a < 0.0 {
                    return Err(ReflowError::Corrupt("sqrt of negative number in EPS"));
                }
                self.push(PsValue::Number(a.sqrt()))?;
            }
            "sin" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a.to_radians().sin()))?;
            }
            "cos" => {
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a.to_radians().cos()))?;
            }
            "atan" => {
                let den = self.pop_f64()?;
                let num = self.pop_f64()?;
                let mut deg = num.atan2(den).to_degrees();
                if deg < 0.0 {
                    deg += 360.0;
                }
                self.push(PsValue::Number(deg))?;
            }
            "exp" => {
                let exponent = self.pop_f64()?;
                let base = self.pop_f64()?;
                let res = base.powf(exponent);
                if !res.is_finite() {
                    return Err(ReflowError::Corrupt("non-finite exp result in EPS"));
                }
                self.push(PsValue::Number(res))?;
            }
            "ln" => {
                let a = self.pop_f64()?;
                if a <= 0.0 {
                    return Err(ReflowError::Corrupt("ln of non-positive number in EPS"));
                }
                self.push(PsValue::Number(a.ln()))?;
            }
            "log" => {
                let a = self.pop_f64()?;
                if a <= 0.0 {
                    return Err(ReflowError::Corrupt("log of non-positive number in EPS"));
                }
                self.push(PsValue::Number(a.log10()))?;
            }
            "add" => {
                let b = self.pop_f64()?;
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a + b))?;
            }
            "sub" => {
                let b = self.pop_f64()?;
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a - b))?;
            }
            "mul" => {
                let b = self.pop_f64()?;
                let a = self.pop_f64()?;
                self.push(PsValue::Number(a * b))?;
            }
            "div" => {
                let b = self.pop_f64()?;
                let a = self.pop_f64()?;
                if b == 0.0 {
                    return Err(ReflowError::Corrupt("division by zero in EPS"));
                }
                self.push(PsValue::Number(a / b))?;
            }
            "idiv" => {
                let b = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer for idiv"))?;
                let a = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer for idiv"))?;
                if b == 0 {
                    return Err(ReflowError::Corrupt("integer division by zero in EPS"));
                }
                self.push(PsValue::Number(a.wrapping_div(b) as f64))?;
            }
            "mod" => {
                let b = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer for mod"))?;
                let a = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer for mod"))?;
                if b == 0 {
                    return Err(ReflowError::Corrupt("modulo by zero in EPS"));
                }
                self.push(PsValue::Number(a.wrapping_rem(b) as f64))?;
            }
            "eq" => {
                let b = self.pop()?;
                let a = self.pop()?;
                let eq = self.values_equal(&a, &b)?;
                self.push(PsValue::Bool(eq))?;
            }
            "ne" => {
                let b = self.pop()?;
                let a = self.pop()?;
                let eq = self.values_equal(&a, &b)?;
                self.push(PsValue::Bool(!eq))?;
            }
            "lt" | "le" | "gt" | "ge" => {
                let b = self.pop()?;
                let a = self.pop()?;
                let ord = self.values_cmp(&a, &b)?;
                let matched = match op {
                    "lt" => ord.is_lt(),
                    "le" => ord.is_le(),
                    "gt" => ord.is_gt(),
                    _ => ord.is_ge(),
                };
                self.push(PsValue::Bool(matched))?;
            }
            "and" | "or" | "xor" => {
                let b = self.pop()?;
                let a = self.pop()?;
                match (a, b) {
                    (PsValue::Bool(x), PsValue::Bool(y)) => {
                        let out = match op {
                            "and" => x && y,
                            "or" => x || y,
                            _ => x ^ y,
                        };
                        self.push(PsValue::Bool(out))?;
                    }
                    (x, y) => {
                        let ix = x
                            .as_i64()
                            .ok_or(ReflowError::Corrupt("invalid operand for bitwise op"))?;
                        let iy = y
                            .as_i64()
                            .ok_or(ReflowError::Corrupt("invalid operand for bitwise op"))?;
                        let out = match op {
                            "and" => ix & iy,
                            "or" => ix | iy,
                            _ => ix ^ iy,
                        };
                        self.push(PsValue::Number(out as f64))?;
                    }
                }
            }
            "not" => match self.pop()? {
                PsValue::Bool(x) => self.push(PsValue::Bool(!x))?,
                other => {
                    let ix = other
                        .as_i64()
                        .ok_or(ReflowError::Corrupt("invalid operand for not"))?;
                    self.push(PsValue::Number((!ix) as f64))?;
                }
            },
            "bitshift" => {
                let shift = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer shift for bitshift"))?;
                let val = self
                    .pop()?
                    .as_i64()
                    .ok_or(ReflowError::Corrupt("expected integer value for bitshift"))?
                    as u32;
                let shifted = if shift >= 0 {
                    val.checked_shl(shift as u32).unwrap_or(0)
                } else {
                    val.checked_shr(shift.unsigned_abs() as u32).unwrap_or(0)
                };
                self.push(PsValue::Number(f64::from(shifted as i32)))?;
            }
            "true" => self.push(PsValue::Bool(true))?,
            "false" => self.push(PsValue::Bool(false))?,
            "null" => self.push(PsValue::Null)?,

            // --- Environment & streams ---
            "languagelevel" => self.push(PsValue::Number(3.0))?,
            "version" => {
                let s = self.alloc_string(b"3010".to_vec())?;
                self.push(PsValue::String(s))?;
            }
            "product" => {
                let s = self.alloc_string(b"RuPDF".to_vec())?;
                self.push(PsValue::String(s))?;
            }
            "revision" => self.push(PsValue::Number(1.0))?,
            "serialnumber" => self.push(PsValue::Number(0.0))?,
            "currentglobal" => self.push(PsValue::Bool(self.global_alloc))?,
            "setglobal" => {
                self.global_alloc = self.pop_bool()?;
            }
            "currentpacking" => self.push(PsValue::Bool(self.packing))?,
            "setpacking" => {
                self.packing = self.pop_bool()?;
            }
            "currentuserparams" => {
                let id = self.alloc_dict()?;
                self.dict_insert_name(id, "VMReclaim", PsValue::Number(0.0))?;
                self.push(PsValue::Dict(id))?;
            }
            "setuserparams" | "vmreclaim" | "print" | "=" | "==" => {
                let _ = self.pop()?;
            }
            "flush" => {}
            "vmstatus" => {
                self.push(PsValue::Number(0.0))?;
                self.push(PsValue::Number(0.0))?;
                self.push(PsValue::Number(0.0))?;
            }
            "currentfile" => self.push(PsValue::CurrentFile)?,
            "closefile" => {
                if let PsValue::FilterStream(id, _) = self.pop()?
                    && let Some(stream) = self.streams.get_mut(id.0)
                {
                    stream.closed = true;
                    stream.decoded = Some(Vec::new());
                    stream.cursor = 0;
                }
            }
            "flushfile" => {
                if let PsValue::FilterStream(id, _) = self.pop()? {
                    let needs_decode = self
                        .streams
                        .get(id.0)
                        .is_some_and(|s| !s.closed && s.decoded.is_none());
                    if needs_decode && lexer.is_some() {
                        let _ = self.ensure_stream_decoded(id, lexer, 0);
                    }
                    if let Some(stream) = self.streams.get_mut(id.0) {
                        if let Some(buf) = stream.decoded.as_mut() {
                            buf.clear();
                            buf.shrink_to_fit();
                        }
                        stream.cursor = 0;
                    }
                }
            }
            "status" => match self.pop()? {
                PsValue::CurrentFile => self.push(PsValue::Bool(false))?,
                PsValue::FilterStream(id, _) => {
                    let open = self.streams.get(id.0).is_some_and(|s| !s.closed);
                    self.push(PsValue::Bool(open))?;
                }
                _ => {
                    return Err(ReflowError::unsupported("EPS operator 'status'"));
                }
            },
            "read" => self.op_read_byte(lexer)?,
            "readstring" => self.op_read_stream(lexer, false)?,
            "readhexstring" => self.op_read_stream(lexer, true)?,
            "readline" => self.op_readline(lexer)?,
            "filter" => self.op_filter()?,

            // --- Safe graphics-parameter state & benign no-ops ---
            "setflat" => {
                self.state.flatness = self.pop_f32()?.clamp(0.2, 100.0);
            }
            "currentflat" => self.push(PsValue::Number(f64::from(self.state.flatness)))?,
            "setoverprint" => {
                self.state.overprint = self.pop_bool()?;
            }
            "currentoverprint" => self.push(PsValue::Bool(self.state.overprint))?,
            "setoverprintmode" => {
                self.state.overprint_mode = self.pop_f32()?.round() as i32;
            }
            "currentoverprintmode" => {
                self.push(PsValue::Number(f64::from(self.state.overprint_mode)))?;
            }
            "setstrokeadjust" => {
                self.state.stroke_adjust = self.pop_bool()?;
            }
            "currentstrokeadjust" => self.push(PsValue::Bool(self.state.stroke_adjust))?,
            "setpagedevice"
            | "setblackgeneration"
            | "setundercolorremoval"
            | "settransfer"
            | "sethalftone"
            | "setsmoothness" => {
                let _ = self.pop()?;
            }
            "currentpagedevice" => {
                let id = self.alloc_dict()?;
                let size_arr = self.alloc_array(vec![
                    PsValue::Number(f64::from(self.page_bounds.width())),
                    PsValue::Number(f64::from(self.page_bounds.height())),
                ])?;
                let margins_arr = self.alloc_array(vec![
                    PsValue::Number(0.0),
                    PsValue::Number(0.0),
                    PsValue::Number(0.0),
                    PsValue::Number(0.0),
                ])?;
                self.dict_insert_name(id, "PageSize", PsValue::Array(size_arr))?;
                self.dict_insert_name(id, ".HWMargins", PsValue::Array(margins_arr))?;
                self.push(PsValue::Dict(id))?;
            }
            "currenthalftone" => {
                let id = self.alloc_dict()?;
                self.dict_insert_name(id, "HalftoneType", PsValue::Number(1.0))?;
                self.push(PsValue::Dict(id))?;
            }
            "currentblackgeneration" | "currentundercolorremoval" | "currenttransfer" => {
                let empty = self.alloc_proc(Vec::new())?;
                self.push(PsValue::Array(empty))?;
            }
            "currentcolortransfer" => {
                for _ in 0..4 {
                    let empty = self.alloc_proc(Vec::new())?;
                    self.push(PsValue::Array(empty))?;
                }
            }
            "currentsmoothness" => {
                self.push(PsValue::Number(0.0))?;
            }
            "setscreen" => {
                let _ = self.pop()?;
                let _ = self.pop()?;
                let _ = self.pop()?;
            }
            "setcolortransfer" => {
                for _ in 0..4 {
                    let _ = self.pop()?;
                }
            }
            "setcolorscreen" => {
                for _ in 0..12 {
                    let _ = self.pop()?;
                }
            }
            "setcharwidth" => {
                let _ = self.pop()?;
                let _ = self.pop()?;
            }
            "setcachedevice" => {
                for _ in 0..6 {
                    let _ = self.pop()?;
                }
            }

            // --- Explicitly unsupported / unsafe / unknown operators ---
            other => {
                return Err(ReflowError::unsupported(format!("EPS operator '{other}'")));
            }
        }
        Ok(Flow::Normal)
    }

    // -----------------------------------------------------------------------
    // Bounded Control-Flow Helpers
    // -----------------------------------------------------------------------

    fn op_if(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let proc_val = self.pop()?;
        let cond = self.pop_bool()?;
        if cond {
            self.exec_value(proc_val, lexer, proc_depth)
        } else {
            Ok(Flow::Normal)
        }
    }

    fn op_ifelse(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let false_proc = self.pop()?;
        let true_proc = self.pop()?;
        let cond = self.pop_bool()?;
        if cond {
            self.exec_value(true_proc, lexer, proc_depth)
        } else {
            self.exec_value(false_proc, lexer, proc_depth)
        }
    }

    fn op_repeat(
        &mut self,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let proc_val = self.pop()?;
        let count = self.pop()?.as_usize().ok_or(ReflowError::Corrupt(
            "expected non-negative count for repeat",
        ))?;
        for _ in 0..count {
            if self.finished {
                break;
            }
            self.tick()?;
            match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                Flow::Normal => {}
                Flow::Exit => break,
                Flow::Stop => return Ok(Flow::Stop),
            }
        }
        Ok(Flow::Normal)
    }

    fn op_loop(
        &mut self,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let proc_val = self.pop()?;
        while !self.finished {
            self.tick()?;
            match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                Flow::Normal => {}
                Flow::Exit => break,
                Flow::Stop => return Ok(Flow::Stop),
            }
        }
        Ok(Flow::Normal)
    }

    fn op_for(
        &mut self,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let proc_val = self.pop()?;
        let limit_val = self.pop()?;
        let inc_val = self.pop()?;
        let init_val = self.pop()?;

        // Use exact integer stepping whenever all three bounds are integers (PLRM 3rd ed., p. 594).
        if let (Some(mut cur), Some(inc), Some(limit)) =
            (init_val.as_i64(), inc_val.as_i64(), limit_val.as_i64())
        {
            while !self.finished {
                let in_range = if inc >= 0 { cur <= limit } else { cur >= limit };
                if !in_range {
                    break;
                }
                self.tick()?;
                self.push(PsValue::Number(cur as f64))?;
                match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                    Flow::Normal => {}
                    Flow::Exit => break,
                    Flow::Stop => return Ok(Flow::Stop),
                }
                let Some(next) = cur.checked_add(inc) else {
                    break;
                };
                cur = next;
            }
            return Ok(Flow::Normal);
        }

        let mut cur = init_val
            .as_f64()
            .ok_or(ReflowError::Corrupt("expected initial number for for"))?;
        let inc = inc_val
            .as_f64()
            .ok_or(ReflowError::Corrupt("expected increment number for for"))?;
        let limit = limit_val
            .as_f64()
            .ok_or(ReflowError::Corrupt("expected limit number for for"))?;
        while !self.finished {
            let in_range = if inc >= 0.0 {
                cur <= limit
            } else {
                cur >= limit
            };
            if !in_range {
                break;
            }
            self.tick()?;
            self.push(PsValue::Number(cur))?;
            match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                Flow::Normal => {}
                Flow::Exit => break,
                Flow::Stop => return Ok(Flow::Stop),
            }
            cur += inc;
            if !cur.is_finite() {
                break;
            }
        }
        Ok(Flow::Normal)
    }

    fn op_forall(
        &mut self,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let proc_val = self.pop()?;
        let target = self.pop()?;
        match target {
            PsValue::Array(slice) => {
                let items = self.array_slice(slice)?.to_vec();
                for item in items {
                    if self.finished {
                        break;
                    }
                    self.tick()?;
                    self.push(item)?;
                    match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                        Flow::Normal => {}
                        Flow::Exit => break,
                        Flow::Stop => return Ok(Flow::Stop),
                    }
                }
            }
            PsValue::String(slice) => {
                let bytes = self.string_bytes(slice)?.to_vec();
                for b in bytes {
                    if self.finished {
                        break;
                    }
                    self.tick()?;
                    self.push(PsValue::Number(f64::from(b)))?;
                    match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                        Flow::Normal => {}
                        Flow::Exit => break,
                        Flow::Stop => return Ok(Flow::Stop),
                    }
                }
            }
            PsValue::Dict(id) => {
                let entries: Vec<(DictKey, PsValue)> = self
                    .dicts
                    .get(id.0)
                    .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                    .unwrap_or_default();
                for (k, v) in entries {
                    if self.finished {
                        break;
                    }
                    self.tick()?;
                    self.push(k.to_ps_value())?;
                    self.push(v)?;
                    match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                        Flow::Normal => {}
                        Flow::Exit => break,
                        Flow::Stop => return Ok(Flow::Stop),
                    }
                }
            }
            PsValue::Font(spec) => {
                // Standard font re-encoding prologs iterate over the font dict via `forall`.
                let mat = self.alloc_matrix(spec.matrix)?;
                let enc = self.standard_encoding()?;
                let entries = [
                    ("FontName".to_owned(), PsValue::Name(spec.name)),
                    ("FontMatrix".to_owned(), PsValue::Array(mat)),
                    ("FontType".to_owned(), PsValue::Number(1.0)),
                    ("Encoding".to_owned(), PsValue::Array(enc)),
                ];
                for (k, v) in entries {
                    if self.finished {
                        break;
                    }
                    self.tick()?;
                    self.push(PsValue::Name(k))?;
                    self.push(v)?;
                    match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                        Flow::Normal => {}
                        Flow::Exit => break,
                        Flow::Stop => return Ok(Flow::Stop),
                    }
                }
            }
            _ => {
                return Err(ReflowError::Corrupt(
                    "expected array, string, or dict for forall",
                ));
            }
        }
        Ok(Flow::Normal)
    }

    fn op_stopped(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let proc_val = self.pop()?;
        match self.exec_value(proc_val, lexer, proc_depth) {
            Ok(Flow::Normal) => {
                self.push(PsValue::Bool(false))?;
                Ok(Flow::Normal)
            }
            Ok(Flow::Stop) | Err(ReflowError::Corrupt(_)) => {
                self.push(PsValue::Bool(true))?;
                Ok(Flow::Normal)
            }
            Ok(Flow::Exit) => Ok(Flow::Exit),
            // Never allow `stopped` to swallow resource limits, cancellation, or unsupported ops.
            Err(err) => Err(err),
        }
    }

    fn op_cvx(&mut self) -> Result<(), ReflowError> {
        let val = self.pop()?;
        let exec = match val {
            PsValue::Name(name) => PsValue::ExecName(name),
            PsValue::Array(mut slice) => {
                slice.executable = true;
                PsValue::Array(slice)
            }
            PsValue::String(mut slice) => {
                slice.executable = true;
                PsValue::String(slice)
            }
            PsValue::FilterStream(id, _) => PsValue::FilterStream(id, true),
            other => other,
        };
        self.push(exec)
    }

    fn op_bind(&mut self) -> Result<(), ReflowError> {
        let target = match self.ostack.last() {
            Some(PsValue::Array(slice)) if slice.executable => Some(*slice),
            _ => None,
        };
        if let Some(slice) = target {
            self.bind_array_proc(slice, 0)?;
        }
        Ok(())
    }

    fn bind_array_proc(&mut self, slice: ArraySlice, depth: usize) -> Result<(), ReflowError> {
        if depth >= self.max_proc_depth {
            return Ok(());
        }
        let mut items = self.array_slice(slice)?.to_vec();
        let mut updated = false;
        for item in &mut items {
            match item {
                PsValue::ExecName(name) => {
                    if let Some((_, PsValue::Operator(op))) = self.lookup_dstack(name) {
                        *item = PsValue::Operator(op);
                        updated = true;
                    }
                }
                PsValue::Array(inner) if inner.executable => {
                    self.bind_array_proc(*inner, depth + 1)?;
                }
                _ => {}
            }
        }
        if updated {
            let dst = self.array_slice_mut(slice)?;
            for (slot, val) in dst.iter_mut().zip(items) {
                *slot = val;
            }
        }
        Ok(())
    }

    fn op_defineresource(&mut self) -> Result<(), ReflowError> {
        let cat_val = self.pop()?;
        let cat = self.value_as_key(&cat_val)?;
        let instance = self.pop()?;
        let key_val = self.pop()?;
        let key = self.value_as_key(&key_val)?;
        let rk = (cat, key);
        if !self.resources.contains_key(&rk) && self.resources.len() >= MAX_DICTS {
            return Err(ReflowError::LimitExceeded("EPS resource count"));
        }
        self.resources.insert(rk, instance.clone());
        self.push(instance)
    }

    fn op_findresource(&mut self) -> Result<(), ReflowError> {
        let cat_val = self.pop()?;
        let cat = self.value_as_key(&cat_val)?;
        let key_val = self.pop()?;
        let key = self.value_as_key(&key_val)?;
        if let Some(val) = self.resources.get(&(cat.clone(), key.clone())).cloned() {
            return self.push(val);
        }
        match cat.as_str() {
            "Encoding" => {
                let val = match key.as_str() {
                    "StandardEncoding" => PsValue::Array(self.standard_encoding()?),
                    "ISOLatin1Encoding" => PsValue::Array(self.iso_latin1_encoding()?),
                    _ => match self.lookup_dstack(&key) {
                        Some((_, found)) => found,
                        None => PsValue::Array(self.standard_encoding()?),
                    },
                };
                self.push(val)
            }
            "Font" => {
                let spec = self.defined_fonts.get(&key).cloned().unwrap_or(FontSpec {
                    name: key,
                    matrix: Matrix::IDENTITY,
                });
                self.push(PsValue::Font(spec))
            }
            _ => Err(ReflowError::unsupported(format!(
                "EPS resource '{key}' in category '{cat}'"
            ))),
        }
    }

    fn op_resourcestatus(&mut self) -> Result<(), ReflowError> {
        let cat_val = self.pop()?;
        let cat = self.value_as_key(&cat_val)?;
        let key_val = self.pop()?;
        let key = self.value_as_key(&key_val)?;
        let found = self.resources.contains_key(&(cat.clone(), key.clone()))
            || cat == "Font"
            || (cat == "Encoding"
                && (matches!(key.as_str(), "StandardEncoding" | "ISOLatin1Encoding")
                    || self.lookup_dstack(&key).is_some()));
        if found {
            self.push(PsValue::Number(0.0))?;
            self.push(PsValue::Number(0.0))?;
            self.push(PsValue::Bool(true))
        } else {
            self.push(PsValue::Bool(false))
        }
    }

    fn op_cshow(
        &mut self,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Flow, ReflowError> {
        let PsValue::String(slice) = self.pop()? else {
            return Err(ReflowError::Corrupt("expected string for cshow"));
        };
        let proc_val = self.pop()?;
        let bytes = self.string_bytes(slice)?.to_vec();
        let spec = self.state.font.clone();
        let font = spec.as_ref().and_then(|s| self.resolve_font(&s.name));
        for &b in &bytes {
            if self.finished {
                break;
            }
            self.tick()?;
            let (wx, wy) = if let (Some(spec), Some(font)) = (spec.as_ref(), font.as_ref()) {
                let ch = char::from(b);
                let adv = font
                    .glyph_for_char(ch)
                    .map_or(0.5, |id| font.advance(id, WritingMode::Horizontal));
                let delta = spec.matrix.transform_vector(Point::new(adv, 0.0));
                (delta.x, delta.y)
            } else {
                (0.0, 0.0)
            };
            self.push(PsValue::Number(f64::from(b)))?;
            self.push(PsValue::Number(f64::from(wx)))?;
            self.push(PsValue::Number(f64::from(wy)))?;
            match self.exec_value(proc_val.clone(), lexer.as_deref_mut(), proc_depth)? {
                Flow::Normal => {}
                Flow::Exit => break,
                Flow::Stop => return Ok(Flow::Stop),
            }
        }
        Ok(Flow::Normal)
    }

    // -----------------------------------------------------------------------
    // Collection, Copy & Stream Helpers
    // -----------------------------------------------------------------------

    fn op_copy(&mut self) -> Result<(), ReflowError> {
        let top = self.pop()?;
        match top {
            PsValue::Number(_) => {
                let n = top
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("invalid count for copy"))?;
                if n > self.ostack.len() {
                    return Err(ReflowError::Corrupt("copy count exceeds EPS stack"));
                }
                if self.ostack.len().saturating_add(n) > self.max_operand_stack {
                    return Err(ReflowError::LimitExceeded("EPS operand stack"));
                }
                let start = self.ostack.len() - n;
                let dup: Vec<PsValue> = self.ostack[start..].to_vec();
                self.ostack.extend(dup);
                Ok(())
            }
            PsValue::Array(dst) => {
                let PsValue::Array(src) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected source array for copy"));
                };
                if src.len > dst.len {
                    return Err(ReflowError::Corrupt("destination array too small for copy"));
                }
                let items = self.array_slice(src)?.to_vec();
                let dst_slice = self.array_slice_mut(dst)?;
                for (slot, val) in dst_slice.iter_mut().zip(items) {
                    *slot = val;
                }
                self.push(PsValue::Array(ArraySlice {
                    id: dst.id,
                    start: dst.start,
                    len: src.len,
                    executable: dst.executable,
                }))
            }
            PsValue::String(dst) => {
                let PsValue::String(src) = self.pop()? else {
                    return Err(ReflowError::Corrupt("expected source string for copy"));
                };
                if src.len > dst.len {
                    return Err(ReflowError::Corrupt(
                        "destination string too small for copy",
                    ));
                }
                let bytes = self.string_bytes(src)?.to_vec();
                let dst_slice = self.string_bytes_mut(dst)?;
                dst_slice[..bytes.len()].copy_from_slice(&bytes);
                self.push(PsValue::String(StringSlice {
                    id: dst.id,
                    start: dst.start,
                    len: src.len,
                    executable: dst.executable,
                }))
            }
            PsValue::Dict(dst) => match self.pop()? {
                PsValue::Dict(src) => {
                    let entries: Vec<(DictKey, PsValue)> = self
                        .dicts
                        .get(src.0)
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                        .unwrap_or_default();
                    for (k, v) in entries {
                        self.dict_insert(dst, k, v)?;
                    }
                    self.push(PsValue::Dict(dst))
                }
                PsValue::Font(spec) => {
                    let mat = self.alloc_matrix(spec.matrix)?;
                    let enc = self.standard_encoding()?;
                    self.dict_insert_name(dst, "FontName", PsValue::Name(spec.name))?;
                    self.dict_insert_name(dst, "FontMatrix", PsValue::Array(mat))?;
                    self.dict_insert_name(dst, "FontType", PsValue::Number(1.0))?;
                    self.dict_insert_name(dst, "Encoding", PsValue::Array(enc))?;
                    self.push(PsValue::Dict(dst))
                }
                _ => Err(ReflowError::Corrupt("expected source dict for copy")),
            },
            _ => Err(ReflowError::Corrupt("invalid operand type for copy")),
        }
    }

    fn op_get(&mut self) -> Result<(), ReflowError> {
        let key = self.pop()?;
        let container = self.pop()?;
        match container {
            PsValue::Array(slice) => {
                let idx = key
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("expected integer index for array get"))?;
                let val = self
                    .array_slice(slice)?
                    .get(idx)
                    .cloned()
                    .ok_or(ReflowError::Corrupt("array index out of range in get"))?;
                self.push(val)
            }
            PsValue::String(slice) => {
                let idx = key.as_usize().ok_or(ReflowError::Corrupt(
                    "expected integer index for string get",
                ))?;
                let byte = self
                    .string_bytes(slice)?
                    .get(idx)
                    .copied()
                    .ok_or(ReflowError::Corrupt("string index out of range in get"))?;
                self.push(PsValue::Number(f64::from(byte)))
            }
            PsValue::Dict(id) => {
                let dict_key = self.value_as_dict_key(&key)?;
                let val = self
                    .dict_get(id, &dict_key)
                    .ok_or(ReflowError::Corrupt("undefined key in dict get"))?;
                self.push(val)
            }
            PsValue::Font(spec) => {
                let name = self.value_as_key(&key)?;
                match name.as_str() {
                    "FontName" => self.push(PsValue::Name(spec.name)),
                    "FontMatrix" => {
                        let mat = self.alloc_matrix(spec.matrix)?;
                        self.push(PsValue::Array(mat))
                    }
                    "FontType" => self.push(PsValue::Number(1.0)),
                    "Encoding" => {
                        let enc = self.standard_encoding()?;
                        self.push(PsValue::Array(enc))
                    }
                    _ => Err(ReflowError::Corrupt("undefined key in font get")),
                }
            }
            _ => Err(ReflowError::Corrupt(
                "expected array, string, or dict for get",
            )),
        }
    }

    fn op_put(&mut self) -> Result<(), ReflowError> {
        let val = self.pop()?;
        let key = self.pop()?;
        let container = self.pop()?;
        match container {
            PsValue::Array(slice) => {
                let idx = key
                    .as_usize()
                    .ok_or(ReflowError::Corrupt("expected integer index for array put"))?;
                let slot = self
                    .array_slice_mut(slice)?
                    .get_mut(idx)
                    .ok_or(ReflowError::Corrupt("array index out of range in put"))?;
                *slot = val;
                Ok(())
            }
            PsValue::String(slice) => {
                let idx = key.as_usize().ok_or(ReflowError::Corrupt(
                    "expected integer index for string put",
                ))?;
                let byte = val
                    .as_i64()
                    .filter(|&n| (0..=255).contains(&n))
                    .ok_or(ReflowError::Corrupt("expected byte 0..=255 for string put"))?
                    as u8;
                let slot = self
                    .string_bytes_mut(slice)?
                    .get_mut(idx)
                    .ok_or(ReflowError::Corrupt("string index out of range in put"))?;
                *slot = byte;
                Ok(())
            }
            PsValue::Dict(id) => {
                let dict_key = self.value_as_dict_key(&key)?;
                self.dict_insert(id, dict_key, val)
            }
            _ => Err(ReflowError::Corrupt(
                "expected array, string, or dict for put",
            )),
        }
    }

    fn op_getinterval(&mut self) -> Result<(), ReflowError> {
        let count = self
            .pop()?
            .as_usize()
            .ok_or(ReflowError::Corrupt("invalid count for getinterval"))?;
        let index = self
            .pop()?
            .as_usize()
            .ok_or(ReflowError::Corrupt("invalid index for getinterval"))?;
        match self.pop()? {
            PsValue::Array(slice) => {
                let _ = index
                    .checked_add(count)
                    .filter(|&e| e <= slice.len)
                    .ok_or(ReflowError::Corrupt("array getinterval out of range"))?;
                self.push(PsValue::Array(ArraySlice {
                    id: slice.id,
                    start: slice.start + index,
                    len: count,
                    executable: false,
                }))
            }
            PsValue::String(slice) => {
                let _ = index
                    .checked_add(count)
                    .filter(|&e| e <= slice.len)
                    .ok_or(ReflowError::Corrupt("string getinterval out of range"))?;
                self.push(PsValue::String(StringSlice {
                    id: slice.id,
                    start: slice.start + index,
                    len: count,
                    executable: false,
                }))
            }
            _ => Err(ReflowError::Corrupt(
                "expected array or string for getinterval",
            )),
        }
    }

    fn op_putinterval(&mut self) -> Result<(), ReflowError> {
        let src = self.pop()?;
        let index = self
            .pop()?
            .as_usize()
            .ok_or(ReflowError::Corrupt("invalid index for putinterval"))?;
        let dst = self.pop()?;
        match (dst, src) {
            (PsValue::Array(dst), PsValue::Array(src)) => {
                let end = index
                    .checked_add(src.len)
                    .filter(|&e| e <= dst.len)
                    .ok_or(ReflowError::Corrupt("array putinterval out of range"))?;
                let items = self.array_slice(src)?.to_vec();
                let dst_slice = self.array_slice_mut(dst)?;
                for (slot, val) in dst_slice[index..end].iter_mut().zip(items) {
                    *slot = val;
                }
                Ok(())
            }
            (PsValue::String(dst), PsValue::String(src)) => {
                let end = index
                    .checked_add(src.len)
                    .filter(|&e| e <= dst.len)
                    .ok_or(ReflowError::Corrupt("string putinterval out of range"))?;
                let bytes = self.string_bytes(src)?.to_vec();
                let dst_slice = self.string_bytes_mut(dst)?;
                dst_slice[index..end].copy_from_slice(&bytes);
                Ok(())
            }
            _ => Err(ReflowError::Corrupt(
                "mismatched operands for putinterval in EPS",
            )),
        }
    }

    fn op_length(&mut self) -> Result<(), ReflowError> {
        let len = match self.pop()? {
            PsValue::Array(slice) => slice.len,
            PsValue::String(slice) => slice.len,
            PsValue::Dict(id) => self.dicts.get(id.0).map_or(0, BTreeMap::len),
            PsValue::Name(name) | PsValue::ExecName(name) => name.len(),
            PsValue::Font(_) => 4,
            _ => {
                return Err(ReflowError::Corrupt(
                    "expected array, string, dict, or name for length",
                ));
            }
        };
        self.push(PsValue::Number(len as f64))
    }

    fn op_search(&mut self, anchored: bool) -> Result<(), ReflowError> {
        let PsValue::String(seek_slice) = self.pop()? else {
            return Err(ReflowError::Corrupt("expected seek string for search"));
        };
        let PsValue::String(src_slice) = self.pop()? else {
            return Err(ReflowError::Corrupt("expected source string for search"));
        };
        let seek = self.string_bytes(seek_slice)?.to_vec();
        let src = self.string_bytes(src_slice)?.to_vec();
        let found_pos = if seek.is_empty() {
            Some(0)
        } else if anchored {
            src.starts_with(&seek).then_some(0)
        } else {
            src.windows(seek.len()).position(|w| w == seek.as_slice())
        };
        if let Some(pos) = found_pos {
            let post = StringSlice {
                id: src_slice.id,
                start: src_slice.start + pos + seek.len(),
                len: src_slice.len - pos - seek.len(),
                executable: false,
            };
            let matched = StringSlice {
                id: src_slice.id,
                start: src_slice.start + pos,
                len: seek.len(),
                executable: false,
            };
            self.push(PsValue::String(post))?;
            self.push(PsValue::String(matched))?;
            if !anchored {
                let pre = StringSlice {
                    id: src_slice.id,
                    start: src_slice.start,
                    len: pos,
                    executable: false,
                };
                self.push(PsValue::String(pre))?;
            }
            self.push(PsValue::Bool(true))
        } else {
            self.push(PsValue::String(src_slice))?;
            self.push(PsValue::Bool(false))
        }
    }

    fn op_token(&mut self, lexer: Option<&mut Lexer<'_>>) -> Result<(), ReflowError> {
        match self.pop()? {
            PsValue::String(slice) => {
                let bytes = self.string_bytes(slice)?.to_vec();
                let mut sub = Lexer::new(&bytes, self.max_gstack.min(32));
                if let Some(tok) = sub.next_token(0)? {
                    let post = StringSlice {
                        id: slice.id,
                        start: slice.start + sub.pos,
                        len: slice.len.saturating_sub(sub.pos),
                        executable: false,
                    };
                    let val = self.token_to_ps_value(tok)?;
                    self.push(PsValue::String(post))?;
                    self.push(val)?;
                    self.push(PsValue::Bool(true))
                } else {
                    self.push(PsValue::Bool(false))
                }
            }
            PsValue::CurrentFile => {
                let Some(lex) = lexer else {
                    return self.push(PsValue::Bool(false));
                };
                if let Some(tok) = lex.next_token(0)? {
                    let val = self.token_to_ps_value(tok)?;
                    self.push(val)?;
                    self.push(PsValue::Bool(true))
                } else {
                    self.push(PsValue::Bool(false))
                }
            }
            PsValue::FilterStream(id, _) => {
                self.ensure_stream_decoded(id, lexer, 0)?;
                let (tok, new_cursor) = {
                    let stream = self
                        .streams
                        .get(id.0)
                        .ok_or(ReflowError::Corrupt("invalid EPS stream handle"))?;
                    if stream.closed {
                        (None, stream.cursor)
                    } else {
                        let buf = stream.decoded.as_deref().unwrap_or(&[]);
                        let start = stream.cursor.min(buf.len());
                        let mut sub = Lexer::new(&buf[start..], self.max_gstack.min(32));
                        let tok = sub.next_token(0)?;
                        (tok, start + sub.pos)
                    }
                };
                if let Some(stream) = self.streams.get_mut(id.0) {
                    stream.cursor = new_cursor;
                }
                if let Some(tok) = tok {
                    let val = self.token_to_ps_value(tok)?;
                    self.push(val)?;
                    self.push(PsValue::Bool(true))
                } else {
                    self.push(PsValue::Bool(false))
                }
            }
            _ => Err(ReflowError::Corrupt("expected string or file for token")),
        }
    }

    fn token_to_ps_value(&mut self, token: Token) -> Result<PsValue, ReflowError> {
        match token {
            Token::Number(n) => Ok(PsValue::Number(n)),
            Token::LiteralName(n) => Ok(PsValue::Name(n)),
            Token::ImmediateName(n) => self.resolve_immediate_name(&n),
            Token::Operator(op) => Ok(PsValue::ExecName(op)),
            Token::String(bytes) => Ok(PsValue::String(self.alloc_string(bytes)?)),
            Token::Proc(body) => self.materialize_proc(&body, 0),
            Token::ArrayStart => Ok(PsValue::ExecName("[".to_owned())),
            Token::ArrayEnd => Ok(PsValue::ExecName("]".to_owned())),
            Token::DictStart => Ok(PsValue::ExecName("<<".to_owned())),
            Token::DictEnd => Ok(PsValue::ExecName(">>".to_owned())),
        }
    }

    fn pop_filter_dict_and_source(&mut self) -> Result<(Option<DictId>, PsValue), ReflowError> {
        let next = self.pop()?;
        if let PsValue::Dict(id) = next {
            Ok((Some(id), self.pop()?))
        } else {
            Ok((None, next))
        }
    }

    fn parse_predictor_dict(&self, id: DictId) -> Predictor {
        let kind = self
            .dict_get_name(id, "Predictor")
            .and_then(|v| v.as_usize())
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(1);
        let colors = self
            .dict_get_name(id, "Colors")
            .and_then(|v| v.as_usize())
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(1);
        let bits_per_component = self
            .dict_get_name(id, "BitsPerComponent")
            .and_then(|v| v.as_usize())
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| matches!(v, 1 | 2 | 4 | 8 | 16))
            .unwrap_or(8);
        let columns = self
            .dict_get_name(id, "Columns")
            .and_then(|v| v.as_usize())
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(1);
        Predictor {
            kind,
            colors,
            bits_per_component,
            columns,
        }
    }

    fn op_filter(&mut self) -> Result<(), ReflowError> {
        let name_val = self.pop()?;
        let PsValue::Name(filter_name) = name_val else {
            return Err(ReflowError::unsupported("EPS filter target"));
        };
        let (kind, src) = match filter_name.as_str() {
            "ASCII85Decode" => {
                let (_, src) = self.pop_filter_dict_and_source()?;
                (ImageFilterKind::Ascii85, src)
            }
            "ASCIIHexDecode" => {
                let (_, src) = self.pop_filter_dict_and_source()?;
                (ImageFilterKind::AsciiHex, src)
            }
            "RunLengthDecode" => {
                let (_, src) = self.pop_filter_dict_and_source()?;
                (ImageFilterKind::RunLength, src)
            }
            "FlateDecode" => {
                let (dict_id, src) = self.pop_filter_dict_and_source()?;
                let predictor = dict_id
                    .map(|id| self.parse_predictor_dict(id))
                    .unwrap_or_default();
                (ImageFilterKind::Flate(predictor), src)
            }
            "LZWDecode" => {
                let (dict_id, src) = self.pop_filter_dict_and_source()?;
                let predictor = dict_id
                    .map(|id| self.parse_predictor_dict(id))
                    .unwrap_or_default();
                let early_change = dict_id
                    .and_then(|id| self.dict_get_name(id, "EarlyChange"))
                    .and_then(|v| v.as_i64())
                    .is_none_or(|v| v != 0);
                (
                    ImageFilterKind::Lzw {
                        early_change,
                        predictor,
                    },
                    src,
                )
            }
            "SubFileDecode" => match self.pop()? {
                PsValue::Dict(id) => {
                    let eod_count = self
                        .dict_get_name(id, "EODCount")
                        .and_then(|v| v.as_usize())
                        .unwrap_or(1);
                    let eod_string = match self.dict_get_name(id, "EODString") {
                        Some(PsValue::String(slice)) => self.string_bytes(slice)?.to_vec(),
                        _ => Vec::new(),
                    };
                    let src = self.pop()?;
                    (
                        ImageFilterKind::SubFile {
                            eod_count,
                            eod_string,
                        },
                        src,
                    )
                }
                PsValue::String(slice) => {
                    let eod_string = self.string_bytes(slice)?.to_vec();
                    let eod_count = self.pop()?.as_usize().ok_or(ReflowError::Corrupt(
                        "expected EODCount integer for SubFileDecode",
                    ))?;
                    let src = self.pop()?;
                    (
                        ImageFilterKind::SubFile {
                            eod_count,
                            eod_string,
                        },
                        src,
                    )
                }
                _ => {
                    return Err(ReflowError::Corrupt(
                        "expected EODString or parameter dict for SubFileDecode",
                    ));
                }
            },
            _ => {
                return Err(ReflowError::unsupported(format!(
                    "EPS filter '{filter_name}'"
                )));
            }
        };
        let source = match src {
            PsValue::CurrentFile => StreamSource::CurrentFile,
            PsValue::FilterStream(id, _) => StreamSource::Parent(id),
            PsValue::String(slice) => StreamSource::Bytes(self.string_bytes(slice)?.to_vec()),
            PsValue::Array(slice) if slice.executable => StreamSource::Proc(slice),
            _ => {
                return Err(ReflowError::unsupported(
                    "EPS filter on unsupported data source",
                ));
            }
        };
        let id = self.alloc_stream(FilteredStream {
            source,
            filter: kind,
            decoded: None,
            cursor: 0,
            closed: false,
        })?;
        self.push(PsValue::FilterStream(id, false))
    }

    fn ensure_stream_decoded(
        &mut self,
        id: StreamId,
        mut lexer: Option<&mut Lexer<'_>>,
        depth: usize,
    ) -> Result<(), ReflowError> {
        if depth >= self.max_proc_depth {
            return Err(ReflowError::LimitExceeded("EPS filter chain depth"));
        }
        let (source, filter) = {
            let stream = self
                .streams
                .get(id.0)
                .ok_or(ReflowError::Corrupt("invalid EPS stream handle"))?;
            if stream.decoded.is_some() || stream.closed {
                return Ok(());
            }
            (stream.source.clone(), stream.filter.clone())
        };
        let limit = self.limits.max_decoded_stream;
        let decoded = match source {
            StreamSource::CurrentFile => {
                let lex = lexer.ok_or_else(|| {
                    ReflowError::unsupported("inline filtered stream without active input stream")
                })?;
                lex.read_single_filtered_stream(&filter, limit)?
            }
            StreamSource::Bytes(raw) => decode_one_filter_from_slice(&raw, &filter, limit)?.0,
            StreamSource::Parent(parent_id) => {
                self.ensure_stream_decoded(parent_id, lexer, depth + 1)?;
                let (out, consumed) = {
                    let parent = self
                        .streams
                        .get(parent_id.0)
                        .ok_or(ReflowError::Corrupt("invalid EPS parent stream handle"))?;
                    let buf = parent.decoded.as_deref().unwrap_or(&[]);
                    let start = parent.cursor.min(buf.len());
                    decode_one_filter_from_slice(&buf[start..], &filter, limit)?
                };
                if let Some(parent) = self.streams.get_mut(parent_id.0) {
                    parent.cursor = parent.cursor.saturating_add(consumed);
                }
                out
            }
            StreamSource::Proc(proc_slice) => {
                let mut raw = Vec::new();
                loop {
                    self.tick()?;
                    let chunk = self.exec_image_source_proc(
                        &PsValue::Array(proc_slice),
                        lexer.as_deref_mut(),
                        depth,
                    )?;
                    if chunk.is_empty() {
                        break;
                    }
                    if raw.len().saturating_add(chunk.len()) > limit {
                        return Err(ReflowError::LimitExceeded("EPS procedure stream"));
                    }
                    raw.extend_from_slice(&chunk);
                }
                decode_one_filter_from_slice(&raw, &filter, limit)?.0
            }
        };
        if let Some(stream) = self.streams.get_mut(id.0) {
            stream.decoded = Some(decoded);
            stream.cursor = 0;
        }
        Ok(())
    }

    fn read_from_filter_stream(
        &mut self,
        id: StreamId,
        max_bytes: usize,
        hex: bool,
        lexer: Option<&mut Lexer<'_>>,
    ) -> Result<Vec<u8>, ReflowError> {
        self.ensure_stream_decoded(id, lexer, 0)?;
        let stream = self
            .streams
            .get_mut(id.0)
            .ok_or(ReflowError::Corrupt("invalid EPS stream handle"))?;
        if stream.closed {
            return Ok(Vec::new());
        }
        let Some(buf) = stream.decoded.as_mut() else {
            return Ok(Vec::new());
        };
        let start = stream.cursor.min(buf.len());
        let out = if hex {
            let (decoded, consumed) = read_hex_bytes_from_slice(&buf[start..], max_bytes);
            stream.cursor = start + consumed;
            decoded
        } else {
            let take = max_bytes.min(buf.len() - start);
            let slice = buf[start..start + take].to_vec();
            stream.cursor = start + take;
            slice
        };
        if stream.cursor >= buf.len() && matches!(stream.source, StreamSource::Parent(_)) {
            buf.clear();
            buf.shrink_to_fit();
            stream.cursor = 0;
        }
        Ok(out)
    }

    fn op_read_byte(&mut self, lexer: Option<&mut Lexer<'_>>) -> Result<(), ReflowError> {
        match self.pop()? {
            PsValue::CurrentFile => {
                let lex = lexer
                    .ok_or_else(|| ReflowError::unsupported("inline read without active stream"))?;
                lex.consume_single_token_delimiter();
                if let Some(&b) = lex.data.get(lex.pos) {
                    lex.pos += 1;
                    self.push(PsValue::Number(f64::from(b)))?;
                    self.push(PsValue::Bool(true))
                } else {
                    self.push(PsValue::Bool(false))
                }
            }
            PsValue::FilterStream(id, _) => {
                let bytes = self.read_from_filter_stream(id, 1, false, lexer)?;
                if let Some(&b) = bytes.first() {
                    self.push(PsValue::Number(f64::from(b)))?;
                    self.push(PsValue::Bool(true))
                } else {
                    self.push(PsValue::Bool(false))
                }
            }
            _ => Err(ReflowError::unsupported("read on non-file source")),
        }
    }

    fn op_read_stream(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        hex: bool,
    ) -> Result<(), ReflowError> {
        let PsValue::String(dst) = self.pop()? else {
            return Err(ReflowError::Corrupt("expected string for readstring"));
        };
        let data = match self.pop()? {
            PsValue::CurrentFile => {
                let lex = lexer.ok_or_else(|| {
                    ReflowError::unsupported("inline readstring without active stream")
                })?;
                if hex {
                    lex.read_inline_hex_available(dst.len, self.limits.max_decoded_stream)?
                } else {
                    lex.consume_single_token_delimiter();
                    lex.read_raw_bytes_available(dst.len, self.limits.max_decoded_stream)?
                }
            }
            PsValue::FilterStream(id, _) => {
                self.read_from_filter_stream(id, dst.len, hex, lexer)?
            }
            _ => return Err(ReflowError::unsupported("readstring on non-file source")),
        };
        let read_len = data.len().min(dst.len);
        let full = read_len == dst.len;
        let buf = self.string_bytes_mut(dst)?;
        buf[..read_len].copy_from_slice(&data[..read_len]);
        self.push(PsValue::String(StringSlice {
            id: dst.id,
            start: dst.start,
            len: read_len,
            executable: false,
        }))?;
        self.push(PsValue::Bool(full))
    }

    fn op_readline(&mut self, lexer: Option<&mut Lexer<'_>>) -> Result<(), ReflowError> {
        let PsValue::String(dst) = self.pop()? else {
            return Err(ReflowError::Corrupt("expected string for readline"));
        };
        let (line, ok) = match self.pop()? {
            PsValue::CurrentFile => {
                let lex = lexer.ok_or_else(|| {
                    ReflowError::unsupported("inline readline without active stream")
                })?;
                lex.consume_single_token_delimiter();
                lex.read_line_into(dst.len)
            }
            PsValue::FilterStream(id, _) => {
                self.ensure_stream_decoded(id, lexer, 0)?;
                let stream = self
                    .streams
                    .get_mut(id.0)
                    .ok_or(ReflowError::Corrupt("invalid EPS stream handle"))?;
                if stream.closed {
                    (Vec::new(), false)
                } else if let Some(buf) = stream.decoded.as_ref() {
                    let start = stream.cursor.min(buf.len());
                    let mut pos = start;
                    let mut out = Vec::new();
                    let mut found_eol = false;
                    while let Some(&b) = buf.get(pos) {
                        pos += 1;
                        if b == b'\n' {
                            found_eol = true;
                            break;
                        }
                        if b == b'\r' {
                            if buf.get(pos) == Some(&b'\n') {
                                pos += 1;
                            }
                            found_eol = true;
                            break;
                        }
                        if out.len() < dst.len {
                            out.push(b);
                        }
                    }
                    stream.cursor = pos;
                    (out, found_eol)
                } else {
                    (Vec::new(), false)
                }
            }
            _ => return Err(ReflowError::unsupported("readline on non-file source")),
        };
        let len = line.len().min(dst.len);
        let buf = self.string_bytes_mut(dst)?;
        buf[..len].copy_from_slice(&line[..len]);
        self.push(PsValue::String(StringSlice {
            id: dst.id,
            start: dst.start,
            len,
            executable: false,
        }))?;
        self.push(PsValue::Bool(ok))
    }

    fn values_equal(&self, a: &PsValue, b: &PsValue) -> Result<bool, ReflowError> {
        Ok(match (a, b) {
            (PsValue::Number(x), PsValue::Number(y)) => x == y,
            (PsValue::Bool(x), PsValue::Bool(y)) => x == y,
            (PsValue::Null, PsValue::Null)
            | (PsValue::Mark, PsValue::Mark)
            | (PsValue::CurrentFile, PsValue::CurrentFile) => true,
            (PsValue::Name(x) | PsValue::ExecName(x), PsValue::Name(y) | PsValue::ExecName(y)) => {
                x == y
            }
            (PsValue::Operator(x), PsValue::Operator(y)) => x == y,
            (PsValue::String(x), PsValue::String(y)) => {
                self.string_bytes(*x)? == self.string_bytes(*y)?
            }
            (PsValue::Name(n) | PsValue::ExecName(n), PsValue::String(s))
            | (PsValue::String(s), PsValue::Name(n) | PsValue::ExecName(n)) => {
                n.as_bytes() == self.string_bytes(*s)?
            }
            (PsValue::Dict(x), PsValue::Dict(y)) => x == y,
            (PsValue::Array(x), PsValue::Array(y)) => {
                (x.id, x.start, x.len) == (y.id, y.start, y.len)
            }
            (PsValue::FilterStream(x, _), PsValue::FilterStream(y, _)) => x == y,
            _ => false,
        })
    }

    fn values_cmp(&self, a: &PsValue, b: &PsValue) -> Result<std::cmp::Ordering, ReflowError> {
        match (a, b) {
            (PsValue::Number(x), PsValue::Number(y)) => x
                .partial_cmp(y)
                .ok_or(ReflowError::Corrupt("NaN in EPS comparison")),
            (PsValue::String(x), PsValue::String(y)) => {
                Ok(self.string_bytes(*x)?.cmp(self.string_bytes(*y)?))
            }
            (PsValue::Name(x) | PsValue::ExecName(x), PsValue::Name(y) | PsValue::ExecName(y)) => {
                Ok(x.as_bytes().cmp(y.as_bytes()))
            }
            (PsValue::Name(x) | PsValue::ExecName(x), PsValue::String(y)) => {
                Ok(x.as_bytes().cmp(self.string_bytes(*y)?))
            }
            (PsValue::String(x), PsValue::Name(y) | PsValue::ExecName(y)) => {
                Ok(self.string_bytes(*x)?.cmp(y.as_bytes()))
            }
            _ => Err(ReflowError::Corrupt("incomparable operands in EPS")),
        }
    }

    fn format_ps_value(&self, val: &PsValue) -> Result<String, ReflowError> {
        Ok(match val {
            PsValue::Number(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            PsValue::Bool(true) => "true".to_owned(),
            PsValue::Bool(false) => "false".to_owned(),
            PsValue::Name(n) | PsValue::ExecName(n) | PsValue::Operator(n) => n.clone(),
            PsValue::String(s) => String::from_utf8_lossy(self.string_bytes(*s)?).into_owned(),
            _ => "--nostringval--".to_owned(),
        })
    }

    // -----------------------------------------------------------------------
    // Graphics State, Transforms, Paths, Text & Images
    // -----------------------------------------------------------------------

    fn push_gstate(&mut self) -> Result<(), ReflowError> {
        if self.gstack.len() >= self.max_gstack {
            return Err(ReflowError::LimitExceeded("EPS graphics state stack"));
        }
        let segs = self.state.path.segments().len();
        let new_total = self
            .gstack_segments
            .checked_add(segs)
            .filter(|&n| n <= MAX_GSTACK_SEGMENTS)
            .ok_or(ReflowError::LimitExceeded("EPS saved path segments"))?;
        self.gstack_segments = new_total;
        let mut saved = self.state.clone();
        saved.clip_depth = self.total_clips;
        self.gstack.push(saved);
        Ok(())
    }

    fn pop_gstate(&mut self) {
        if let Some(saved) = self.gstack.pop() {
            self.gstack_segments = self
                .gstack_segments
                .saturating_sub(saved.path.segments().len());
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

    fn op_transform(&mut self, delta: bool, inverse: bool) -> Result<(), ReflowError> {
        let mat = if matches!(self.ostack.last(), Some(PsValue::Array(_))) {
            self.pop_matrix()?
        } else {
            self.state.ctm
        };
        let p = self.pop_point()?;
        let m = if inverse {
            mat.invert()
                .ok_or(ReflowError::Corrupt("non-invertible matrix in itransform"))?
        } else {
            mat
        };
        let out = if delta {
            m.transform_vector(p)
        } else {
            m.transform_point(p)
        };
        self.push(PsValue::Number(f64::from(out.x)))?;
        self.push(PsValue::Number(f64::from(out.y)))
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
        self.append_arc(xc, yc, r, a1, a2);
        Ok(())
    }

    fn op_arct(&mut self, push_tangents: bool) -> Result<(), ReflowError> {
        let r = f64::from(self.pop_f32()?);
        let y2 = f64::from(self.pop_f32()?);
        let x2 = f64::from(self.pop_f32()?);
        let y1 = f64::from(self.pop_f32()?);
        let x1 = f64::from(self.pop_f32()?);
        let cur_dev = self
            .state
            .current_point
            .ok_or(ReflowError::Corrupt("arct without current point"))?;
        let inv = self
            .state
            .ctm
            .invert()
            .ok_or(ReflowError::Corrupt("non-invertible CTM in arct"))?;
        let cur = inv.transform_point(cur_dev);
        if r < 0.0 || !r.is_finite() {
            return Err(ReflowError::Corrupt("invalid arct radius"));
        }
        let x0 = f64::from(cur.x);
        let y0 = f64::from(cur.y);
        let dx1 = x0 - x1;
        let dy1 = y0 - y1;
        let dx2 = x2 - x1;
        let dy2 = y2 - y1;
        let len1 = dx1.hypot(dy1);
        let len2 = dx2.hypot(dy2);
        if r == 0.0 || len1 < 1e-9 || len2 < 1e-9 {
            let p1 = self
                .state
                .ctm
                .transform_point(Point::new(x1 as f32, y1 as f32));
            self.state.path.line_to(p1);
            self.state.current_point = Some(p1);
            if push_tangents {
                for v in [x1, y1, x1, y1] {
                    self.push(PsValue::Number(v))?;
                }
            }
            return Ok(());
        }
        let ux1 = dx1 / len1;
        let uy1 = dy1 / len1;
        let ux2 = dx2 / len2;
        let uy2 = dy2 / len2;
        let cross = ux1 * uy2 - uy1 * ux2;
        if cross.abs() < 1e-9 {
            let p1 = self
                .state
                .ctm
                .transform_point(Point::new(x1 as f32, y1 as f32));
            self.state.path.line_to(p1);
            self.state.current_point = Some(p1);
            if push_tangents {
                for v in [x1, y1, x1, y1] {
                    self.push(PsValue::Number(v))?;
                }
            }
            return Ok(());
        }
        let dot = (ux1 * ux2 + uy1 * uy2).clamp(-1.0, 1.0);
        let half_angle = dot.acos() * 0.5;
        let dist = r / half_angle.tan();
        let xt1 = x1 + ux1 * dist;
        let yt1 = y1 + uy1 * dist;
        let xt2 = x1 + ux2 * dist;
        let yt2 = y1 + uy2 * dist;
        let bx = ux1 + ux2;
        let by = uy1 + uy2;
        let blen = bx.hypot(by);
        let center_dist = r / half_angle.sin();
        let cx = x1 + (bx / blen) * center_dist;
        let cy = y1 + (by / blen) * center_dist;
        let a1 = (yt1 - cy).atan2(xt1 - cx).to_degrees();
        let mut a2 = (yt2 - cy).atan2(xt2 - cx).to_degrees();
        if cross < 0.0 {
            while a2 < a1 {
                a2 += 360.0;
            }
        } else {
            while a2 > a1 {
                a2 -= 360.0;
            }
        }
        self.append_arc(cx, cy, r, a1, a2);
        if push_tangents {
            for v in [xt1, yt1, xt2, yt2] {
                self.push(PsValue::Number(v))?;
            }
        }
        Ok(())
    }

    fn append_arc(&mut self, xc: f64, yc: f64, r: f64, a1: f64, a2: f64) {
        let r1 = a1.to_radians();
        let ctm = self.state.ctm;
        let start = ctm.transform_point(Point::new(
            (xc + r * r1.cos()) as f32,
            (yc + r * r1.sin()) as f32,
        ));
        if self.state.current_point.is_some() {
            self.state.path.line_to(start);
        } else {
            self.state.path.move_to(start);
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
                let p1 = ctm.transform_point(Point::new(
                    (xc + r * (c0 - k * s0)) as f32,
                    (yc + r * (s0 + k * c0)) as f32,
                ));
                let p2 = ctm.transform_point(Point::new(
                    (xc + r * (c1 + k * s1)) as f32,
                    (yc + r * (s1 - k * c1)) as f32,
                ));
                let end =
                    ctm.transform_point(Point::new((xc + r * c1) as f32, (yc + r * s1) as f32));
                self.state.path.curve_to(p1, p2, end);
            }
            self.state.current_point = self.state.path.current_point();
        } else {
            self.state.current_point = Some(start);
        }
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

    fn op_show(
        &mut self,
        bytes: &[u8],
        extra_shift: Point,
        width_override: Option<(u32, Point)>,
    ) -> Result<(), ReflowError> {
        let Some(cur) = self.state.current_point else {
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
        let linear_ctm = Matrix {
            e: 0.0,
            f: 0.0,
            ..self.state.ctm
        };
        let span_matrix = spec.matrix.concat(linear_ctm);
        let mut span = TextSpan::new(
            TextFont::Font(font.clone()),
            span_matrix,
            WritingMode::Horizontal,
        );
        let mut cursor = cur;
        for &b in bytes {
            let ch = char::from(b);
            let gid = font.glyph_for_char(ch);
            let adv = gid.map_or(0.5, |id| font.advance(id, WritingMode::Horizontal));
            let mut utf8 = [0_u8; 4];
            span.push(gid, cursor, adv, u32::from(b), ch.encode_utf8(&mut utf8));
            let delta = spec.matrix.transform_vector(Point::new(adv, 0.0));
            let mut dx = delta.x + extra_shift.x;
            let mut dy = delta.y + extra_shift.y;
            if let Some((target, shift)) = width_override
                && u32::from(b) == target
            {
                dx += shift.x;
                dy += shift.y;
            }
            let dev_delta = self.state.ctm.transform_vector(Point::new(dx, dy));
            cursor = Point::new(cursor.x + dev_delta.x, cursor.y + dev_delta.y);
        }
        if !span.glyphs.is_empty() && !self.state.is_none_colorant() {
            self.emit_event(Event::FillText {
                text: Arc::new(Text { spans: vec![span] }),
                transform: Matrix::IDENTITY,
                paint: self.state.paint.clone(),
            })?;
        }
        self.state.current_point = Some(cursor);
        Ok(())
    }

    fn op_xyshow(&mut self, op: &str) -> Result<(), ReflowError> {
        let disp_val = self.pop()?;
        let PsValue::String(text_slice) = self.pop()? else {
            return Err(ReflowError::Corrupt("expected string for xyshow"));
        };
        let bytes = self.string_bytes(text_slice)?.to_vec();
        let disps: Vec<f32> = match disp_val {
            PsValue::Array(slice) => self
                .array_slice(slice)?
                .iter()
                .map(|v| v.as_f32().unwrap_or(0.0))
                .collect(),
            _ => Vec::new(),
        };
        let Some(cur) = self.state.current_point else {
            return Err(ReflowError::Corrupt("xyshow without current point"));
        };
        let Some(spec) = self.state.font.clone() else {
            return Ok(());
        };
        let Some(font) = self.resolve_font(&spec.name) else {
            return Ok(());
        };
        let linear_ctm = Matrix {
            e: 0.0,
            f: 0.0,
            ..self.state.ctm
        };
        let span_matrix = spec.matrix.concat(linear_ctm);
        let mut span = TextSpan::new(
            TextFont::Font(font.clone()),
            span_matrix,
            WritingMode::Horizontal,
        );
        let mut cursor = cur;
        for (idx, &b) in bytes.iter().enumerate() {
            let ch = char::from(b);
            let gid = font.glyph_for_char(ch);
            let adv = gid.map_or(0.5, |id| font.advance(id, WritingMode::Horizontal));
            let mut utf8 = [0_u8; 4];
            span.push(gid, cursor, adv, u32::from(b), ch.encode_utf8(&mut utf8));
            let (dx, dy) = match op {
                "xshow" => (disps.get(idx).copied().unwrap_or(0.0), 0.0),
                "yshow" => (0.0, disps.get(idx).copied().unwrap_or(0.0)),
                _ => (
                    disps.get(idx * 2).copied().unwrap_or(0.0),
                    disps.get(idx * 2 + 1).copied().unwrap_or(0.0),
                ),
            };
            let dev_delta = self.state.ctm.transform_vector(Point::new(dx, dy));
            cursor = Point::new(cursor.x + dev_delta.x, cursor.y + dev_delta.y);
        }
        if !span.glyphs.is_empty() && !self.state.is_none_colorant() {
            self.emit_event(Event::FillText {
                text: Arc::new(Text { spans: vec![span] }),
                transform: Matrix::IDENTITY,
                paint: self.state.paint.clone(),
            })?;
        }
        self.state.current_point = Some(cursor);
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

    fn parse_device_color_space(&self, val: &PsValue) -> Option<DeviceColorMode> {
        let name = match val {
            PsValue::Name(n) => n.as_str(),
            PsValue::Array(slice) => match self.array_slice(*slice).ok()?.first()? {
                PsValue::Name(n) => n.as_str(),
                _ => return None,
            },
            _ => return None,
        };
        match name {
            "DeviceGray" | "CalGray" | "CIEBasedA" => Some(DeviceColorMode::Gray),
            "DeviceRGB" | "CalRGB" | "CIEBasedABC" | "CIEBasedDEF" => Some(DeviceColorMode::Rgb),
            "DeviceCMYK" | "CIEBasedDEFG" => Some(DeviceColorMode::Cmyk),
            _ => None,
        }
    }

    fn op_setcolorspace(&mut self, proc_depth: usize) -> Result<(), ReflowError> {
        let val = self.pop()?;
        if let Some(dev) = self.parse_device_color_space(&val) {
            match dev {
                DeviceColorMode::Gray => {
                    self.state.color_mode = ColorMode::Gray;
                    self.state.paint = Paint::gray(0.0);
                    self.state.color_values = [0.0, 0.0, 0.0, 0.0];
                    self.state.resolved_alt = (DeviceColorMode::Gray, [0.0, 0.0, 0.0, 0.0]);
                }
                DeviceColorMode::Rgb => {
                    self.state.color_mode = ColorMode::Rgb;
                    self.state.paint = Paint::rgb(0.0, 0.0, 0.0);
                    self.state.color_values = [0.0, 0.0, 0.0, 0.0];
                    self.state.resolved_alt = (DeviceColorMode::Rgb, [0.0, 0.0, 0.0, 0.0]);
                }
                DeviceColorMode::Cmyk => {
                    self.state.color_mode = ColorMode::Cmyk;
                    self.state.paint = Paint::cmyk(0.0, 0.0, 0.0, 1.0);
                    self.state.color_values = [0.0, 0.0, 0.0, 1.0];
                    self.state.resolved_alt = (DeviceColorMode::Cmyk, [0.0, 0.0, 0.0, 1.0]);
                }
            }
            return Ok(());
        }

        if let PsValue::Array(slice) = &val {
            let slice = *slice;
            let items = self.array_slice(slice)?.to_vec();
            if let Some(PsValue::Name(space)) = items.first() {
                if space == "Separation" {
                    if items.len() < 4 {
                        return Err(ReflowError::Corrupt(
                            "EPS Separation color space requires 4 elements",
                        ));
                    }
                    let colorant = match &items[1] {
                        PsValue::Name(n) => n.clone(),
                        PsValue::String(s) => {
                            String::from_utf8_lossy(self.string_bytes(*s)?).into_owned()
                        }
                        _ => {
                            return Err(ReflowError::Corrupt(
                                "expected name or string for Separation colorant",
                            ));
                        }
                    };
                    let alternate = self.parse_device_color_space(&items[2]).ok_or_else(|| {
                        ReflowError::unsupported("EPS Separation alternate color space")
                    })?;
                    let tint_transform = items[3].clone();
                    if colorant != "None" && colorant != "All" && !tint_transform.is_executable() {
                        return Err(ReflowError::Corrupt(
                            "expected procedure for EPS Separation tint transform",
                        ));
                    }
                    let spec = SeparationSpec {
                        name: colorant,
                        alternate,
                        tint_transform,
                        raw_space: PsValue::Array(slice),
                    };
                    self.state.color_mode = ColorMode::Separation(spec);
                    // PostScript PLRM §4.8.4: initial Separation tint is 1.0.
                    return self.apply_separation_tint(1.0, proc_depth);
                }
                return Err(ReflowError::unsupported(format!(
                    "EPS color space '{space}'"
                )));
            }
        }

        let name = match &val {
            PsValue::Name(n) => n.as_str(),
            _ => "",
        };
        Err(ReflowError::unsupported(format!(
            "EPS color space '{name}'"
        )))
    }

    fn op_setcolor(&mut self, proc_depth: usize) -> Result<(), ReflowError> {
        match &self.state.color_mode {
            ColorMode::Gray => {
                let g = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::gray(g);
                self.state.color_values = [g, 0.0, 0.0, 0.0];
                self.state.resolved_alt = (DeviceColorMode::Gray, [g, 0.0, 0.0, 0.0]);
            }
            ColorMode::Rgb => {
                let b = self.pop_f32()?.clamp(0.0, 1.0);
                let g = self.pop_f32()?.clamp(0.0, 1.0);
                let r = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::rgb(r, g, b);
                self.state.color_values = [r, g, b, 0.0];
                self.state.resolved_alt = (DeviceColorMode::Rgb, [r, g, b, 0.0]);
            }
            ColorMode::Cmyk => {
                let k = self.pop_f32()?.clamp(0.0, 1.0);
                let y = self.pop_f32()?.clamp(0.0, 1.0);
                let m = self.pop_f32()?.clamp(0.0, 1.0);
                let c = self.pop_f32()?.clamp(0.0, 1.0);
                self.state.paint = Paint::cmyk(c, m, y, k);
                self.state.color_values = [c, m, y, k];
                self.state.resolved_alt = (DeviceColorMode::Cmyk, [c, m, y, k]);
            }
            ColorMode::Separation(_) => {
                let tint = self.pop_f32()?.clamp(0.0, 1.0);
                self.apply_separation_tint(tint, proc_depth)?;
            }
        }
        Ok(())
    }

    fn apply_separation_tint(&mut self, tint: f32, proc_depth: usize) -> Result<(), ReflowError> {
        let ColorMode::Separation(spec) = self.state.color_mode.clone() else {
            return Ok(());
        };
        let tint = tint.clamp(0.0, 1.0);
        self.state.color_values = [tint, 0.0, 0.0, 0.0];
        match spec.name.as_str() {
            "None" => {
                self.state.paint = Paint::gray(1.0);
                self.state.resolved_alt = (DeviceColorMode::Gray, [1.0, 0.0, 0.0, 0.0]);
            }
            "All" => {
                // PostScript PLRM §4.8.4: /All applies tint directly to all colorants.
                let gray = (1.0 - tint).clamp(0.0, 1.0);
                self.state.paint = Paint::gray(gray);
                self.state.resolved_alt = (DeviceColorMode::Gray, [gray, 0.0, 0.0, 0.0]);
            }
            _ => {
                let (alt, comps) = self.eval_separation_tint(&spec, tint, proc_depth)?;
                self.state.paint = alt.paint_from(comps);
                self.state.resolved_alt = (alt, comps);
            }
        }
        Ok(())
    }

    fn eval_separation_tint(
        &mut self,
        spec: &SeparationSpec,
        tint: f32,
        proc_depth: usize,
    ) -> Result<(DeviceColorMode, [f32; 4]), ReflowError> {
        let base_len = self.ostack.len();
        self.push(PsValue::Number(f64::from(tint)))?;
        let _flow = self.exec_value(spec.tint_transform.clone(), None, proc_depth + 1)?;
        let ncomp = spec.alternate.components();
        if self.ostack.len() < base_len + ncomp {
            self.ostack.truncate(base_len);
            return Err(ReflowError::Corrupt(
                "EPS Separation tint transform stack underflow",
            ));
        }
        let mut comps = [0.0_f32; 4];
        match spec.alternate {
            DeviceColorMode::Gray => {
                comps[0] = self.pop_f32()?.clamp(0.0, 1.0);
            }
            DeviceColorMode::Rgb => {
                comps[2] = self.pop_f32()?.clamp(0.0, 1.0);
                comps[1] = self.pop_f32()?.clamp(0.0, 1.0);
                comps[0] = self.pop_f32()?.clamp(0.0, 1.0);
            }
            DeviceColorMode::Cmyk => {
                comps[3] = self.pop_f32()?.clamp(0.0, 1.0);
                comps[2] = self.pop_f32()?.clamp(0.0, 1.0);
                comps[1] = self.pop_f32()?.clamp(0.0, 1.0);
                comps[0] = self.pop_f32()?.clamp(0.0, 1.0);
            }
        }
        self.ostack.truncate(base_len);
        Ok((spec.alternate, comps))
    }

    fn op_image(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        let top = self.pop()?;
        if let PsValue::Dict(id) = top {
            return self.op_image_dict(id, false, lexer, proc_depth);
        }
        // Level 1 5-operand grayscale image: `width height bits matrix proc image`.
        let proc_val = top;
        let matrix = self.pop_matrix()?;
        let bpc = self.pop_f32()?.round() as u32;
        let height = self.pop_f32()?.round() as u32;
        let width = self.pop_f32()?.round() as u32;
        self.emit_ps_image(
            PsImageSpec {
                geom: PsImageGeometry {
                    width,
                    height,
                    bpc,
                    matrix,
                },
                color_mode: ColorMode::Gray,
                mask_polarity: None,
                decode_pair: None,
            },
            &proc_val,
            lexer,
            proc_depth,
        )
    }

    fn op_imagemask(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        let top = self.pop()?;
        if let PsValue::Dict(id) = top {
            return self.op_image_dict(id, true, lexer, proc_depth);
        }
        // Level 1 5-operand stencil mask: `width height polarity matrix proc imagemask`.
        let proc_val = top;
        let matrix = self.pop_matrix()?;
        let polarity = self.pop_bool()?;
        let height = self.pop_f32()?.round() as u32;
        let width = self.pop_f32()?.round() as u32;
        self.emit_ps_image(
            PsImageSpec {
                geom: PsImageGeometry {
                    width,
                    height,
                    bpc: 1,
                    matrix,
                },
                color_mode: ColorMode::Gray,
                mask_polarity: Some(polarity),
                decode_pair: None,
            },
            &proc_val,
            lexer,
            proc_depth,
        )
    }

    fn op_colorimage(
        &mut self,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        // Level 1 `width height bits matrix proc0 [..procN-1] multi ncomp colorimage`.
        let ncomp = self.pop_f32()?.round() as u32;
        let multi = self.pop_bool()?;
        let dev_mode = match ncomp {
            1 => DeviceColorMode::Gray,
            3 => DeviceColorMode::Rgb,
            4 => DeviceColorMode::Cmyk,
            _ => {
                return Err(ReflowError::Corrupt(
                    "invalid component count in colorimage",
                ));
            }
        };
        if multi {
            let count = ncomp as usize;
            let mut sources = Vec::with_capacity(count);
            for _ in 0..count {
                sources.push(self.pop()?);
            }
            sources.reverse();
            let matrix = self.pop_matrix()?;
            let bpc = self.pop_f32()?.round() as u32;
            let height = self.pop_f32()?.round() as u32;
            let width = self.pop_f32()?.round() as u32;
            return self.emit_ps_multi_image(
                PsImageGeometry {
                    width,
                    height,
                    bpc,
                    matrix,
                },
                dev_mode,
                &sources,
                lexer,
                proc_depth,
            );
        }
        let color_mode = match dev_mode {
            DeviceColorMode::Gray => ColorMode::Gray,
            DeviceColorMode::Rgb => ColorMode::Rgb,
            DeviceColorMode::Cmyk => ColorMode::Cmyk,
        };
        let proc_val = self.pop()?;
        let matrix = self.pop_matrix()?;
        let bpc = self.pop_f32()?.round() as u32;
        let height = self.pop_f32()?.round() as u32;
        let width = self.pop_f32()?.round() as u32;
        self.emit_ps_image(
            PsImageSpec {
                geom: PsImageGeometry {
                    width,
                    height,
                    bpc,
                    matrix,
                },
                color_mode,
                mask_polarity: None,
                decode_pair: None,
            },
            &proc_val,
            lexer,
            proc_depth,
        )
    }

    fn op_image_dict(
        &mut self,
        id: DictId,
        is_mask: bool,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        let width = self
            .dict_get_name(id, "Width")
            .and_then(|v| v.as_f32())
            .ok_or(ReflowError::Corrupt("missing /Width in EPS image dict"))?
            .round() as u32;
        let height = self
            .dict_get_name(id, "Height")
            .and_then(|v| v.as_f32())
            .ok_or(ReflowError::Corrupt("missing /Height in EPS image dict"))?
            .round() as u32;
        let bpc = if is_mask {
            1
        } else {
            self.dict_get_name(id, "BitsPerComponent")
                .and_then(|v| v.as_f32())
                .ok_or(ReflowError::Corrupt(
                    "missing /BitsPerComponent in EPS image dict",
                ))?
                .round() as u32
        };
        let matrix = self
            .dict_get_name(id, "ImageMatrix")
            .and_then(|v| self.value_as_matrix(&v))
            .ok_or(ReflowError::Corrupt(
                "missing /ImageMatrix in EPS image dict",
            ))?;
        let source = self
            .dict_get_name(id, "DataSource")
            .ok_or(ReflowError::Corrupt(
                "missing /DataSource in EPS image dict",
            ))?;
        let decode_pair = self.dict_get_name(id, "Decode").and_then(|v| match v {
            PsValue::Array(slice) => {
                let items = self.array_slice(slice).ok()?;
                Some((items.first()?.as_f32()?, items.get(1)?.as_f32()?))
            }
            _ => None,
        });
        let mask_polarity = if is_mask {
            let invert = decode_pair.is_some_and(|(d0, _)| d0 == 1.0);
            Some(!invert)
        } else {
            None
        };
        let multi = self
            .dict_get_name(id, "MultipleDataSources")
            .and_then(|v| match v {
                PsValue::Bool(flag) => Some(flag),
                _ => None,
            })
            .unwrap_or(false);
        let color_mode = self.state.color_mode.clone();
        let geom = PsImageGeometry {
            width,
            height,
            bpc,
            matrix,
        };
        if !is_mask && multi {
            let PsValue::Array(slice) = source else {
                return Err(ReflowError::Corrupt(
                    "expected DataSource array for MultipleDataSources image dict",
                ));
            };
            let sources = self.array_slice(slice)?.to_vec();
            match &color_mode {
                ColorMode::Gray if sources.len() == 1 => {
                    return self.emit_ps_multi_image(
                        geom,
                        DeviceColorMode::Gray,
                        &sources,
                        lexer,
                        proc_depth,
                    );
                }
                ColorMode::Rgb if sources.len() == 3 => {
                    return self.emit_ps_multi_image(
                        geom,
                        DeviceColorMode::Rgb,
                        &sources,
                        lexer,
                        proc_depth,
                    );
                }
                ColorMode::Cmyk if sources.len() == 4 => {
                    return self.emit_ps_multi_image(
                        geom,
                        DeviceColorMode::Cmyk,
                        &sources,
                        lexer,
                        proc_depth,
                    );
                }
                ColorMode::Separation(_) if sources.len() == 1 => {
                    return self.emit_ps_image(
                        PsImageSpec {
                            geom,
                            color_mode,
                            mask_polarity: None,
                            decode_pair,
                        },
                        &sources[0],
                        lexer,
                        proc_depth,
                    );
                }
                _ => {
                    return Err(ReflowError::Corrupt(
                        "mismatched DataSource count for MultipleDataSources image dict",
                    ));
                }
            }
        }
        self.emit_ps_image(
            PsImageSpec {
                geom,
                color_mode,
                mask_polarity,
                decode_pair,
            },
            &source,
            lexer,
            proc_depth,
        )
    }

    fn emit_ps_image(
        &mut self,
        spec: PsImageSpec,
        source: &PsValue,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        let PsImageSpec {
            geom:
                PsImageGeometry {
                    width,
                    height,
                    bpc,
                    matrix: image_matrix,
                },
            color_mode,
            mask_polarity,
            decode_pair,
        } = spec;
        if width == 0 || height == 0 || !matches!(bpc, 1 | 2 | 4 | 8) {
            return Err(ReflowError::Corrupt(
                "invalid EPS image geometry or bit depth",
            ));
        }
        let comps: usize = if mask_polarity.is_some() {
            1
        } else {
            match &color_mode {
                ColorMode::Gray | ColorMode::Separation(_) => 1,
                ColorMode::Rgb => 3,
                ColorMode::Cmyk => 4,
            }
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

        let raw =
            self.read_single_image_source(source, row_bytes, raw_needed, lexer, proc_depth)?;
        let mut samples = unpack_image_samples(&raw, width, height, comps, bpc, decoded_bytes);
        let Some(inv) = image_matrix.invert() else {
            return Ok(());
        };
        // DisplayList image unit square has top row at y=1, bottom row at y=0.
        let unit_to_img = Matrix::new(width as f32, 0.0, 0.0, -(height as f32), 0.0, height as f32);
        let transform = unit_to_img.concat(inv).concat(self.state.ctm);

        if let Some(polarity) = mask_polarity {
            if self.state.is_none_colorant() {
                return Ok(());
            }
            if !polarity {
                for s in &mut samples {
                    *s = 255 - *s;
                }
            }
            let raster = Arc::new(Raster {
                width,
                height,
                components: 1,
                has_alpha: false,
                samples: RasterSamples::Eight(samples),
            });
            let image = Image::new(
                (width, height),
                8,
                ImageKind::Stencil,
                Arc::new(EpsImageSource { raster }),
            );
            self.emit_event(Event::FillStencil {
                image,
                transform,
                paint: self.state.paint.clone(),
            })?;
        } else if let ColorMode::Separation(spec) = color_mode {
            let (d0, d1) = decode_pair.unwrap_or((0.0, 1.0));
            match spec.name.as_str() {
                "None" => return Ok(()),
                "All" => {
                    for s in &mut samples {
                        let t = (d0 + (f32::from(*s) / 255.0) * (d1 - d0)).clamp(0.0, 1.0);
                        *s = ((1.0 - t) * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                    let raster = Arc::new(Raster {
                        width,
                        height,
                        components: 1,
                        has_alpha: false,
                        samples: RasterSamples::Eight(samples),
                    });
                    let image = Image::new(
                        (width, height),
                        8,
                        ImageKind::Color(ColorSpace::device_gray()),
                        Arc::new(EpsImageSource { raster }),
                    );
                    self.emit_event(Event::FillImage {
                        image,
                        transform,
                        alpha: 1.0,
                        params: ColorParams::default(),
                    })?;
                }
                _ => {
                    let alt_comps = spec.alternate.components();
                    let expanded_len = pixels
                        .checked_mul(alt_comps)
                        .filter(|&n| n <= self.limits.max_bitmap)
                        .ok_or(ReflowError::LimitExceeded("EPS image bitmap"))?;
                    let mut lut: [Option<[u8; 4]>; 256] = [None; 256];
                    let mut expanded = Vec::with_capacity(expanded_len);
                    for &s in &samples {
                        let idx = usize::from(s);
                        let mapped = if let Some(entry) = lut[idx] {
                            entry
                        } else {
                            let t = (d0 + (f32::from(s) / 255.0) * (d1 - d0)).clamp(0.0, 1.0);
                            let (_, vals) = self.eval_separation_tint(&spec, t, proc_depth)?;
                            let entry = [
                                (vals[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                                (vals[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                                (vals[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                                (vals[3] * 255.0).round().clamp(0.0, 255.0) as u8,
                            ];
                            lut[idx] = Some(entry);
                            entry
                        };
                        expanded.extend_from_slice(&mapped[..alt_comps]);
                    }
                    let raster = Arc::new(Raster {
                        width,
                        height,
                        components: alt_comps as u8,
                        has_alpha: false,
                        samples: RasterSamples::Eight(expanded),
                    });
                    let image = Image::new(
                        (width, height),
                        8,
                        ImageKind::Color(spec.alternate.to_color_space()),
                        Arc::new(EpsImageSource { raster }),
                    );
                    self.emit_event(Event::FillImage {
                        image,
                        transform,
                        alpha: 1.0,
                        params: ColorParams::default(),
                    })?;
                }
            }
        } else {
            let space = match color_mode {
                ColorMode::Gray => ColorSpace::device_gray(),
                ColorMode::Rgb => ColorSpace::device_rgb(),
                ColorMode::Cmyk => ColorSpace::device_cmyk(),
                ColorMode::Separation(_) => unreachable!(),
            };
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
            self.emit_event(Event::FillImage {
                image,
                transform,
                alpha: 1.0,
                params: ColorParams::default(),
            })?;
        }
        Ok(())
    }

    fn emit_ps_multi_image(
        &mut self,
        geom: PsImageGeometry,
        dev_mode: DeviceColorMode,
        sources: &[PsValue],
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<(), ReflowError> {
        let PsImageGeometry {
            width,
            height,
            bpc,
            matrix: image_matrix,
        } = geom;
        if width == 0 || height == 0 || !matches!(bpc, 1 | 2 | 4 | 8) {
            return Err(ReflowError::Corrupt(
                "invalid EPS colorimage geometry or bit depth",
            ));
        }
        let comps = dev_mode.components();
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or(ReflowError::LimitExceeded("EPS image dimensions"))?;
        let decoded_bytes = pixels
            .checked_mul(comps)
            .filter(|&n| n <= self.limits.max_bitmap)
            .ok_or(ReflowError::LimitExceeded("EPS image bitmap"))?;
        let plane_bits_per_row = (width as usize)
            .checked_mul(bpc as usize)
            .ok_or(ReflowError::LimitExceeded("EPS image row width"))?;
        let plane_row_bytes = plane_bits_per_row.div_ceil(8);
        let plane_bytes_needed = plane_row_bytes
            .checked_mul(height as usize)
            .ok_or(ReflowError::LimitExceeded("EPS image stream"))?;
        let _total_raw_needed = plane_bytes_needed
            .checked_mul(comps)
            .filter(|&n| n <= self.limits.max_decoded_stream)
            .ok_or(ReflowError::LimitExceeded("EPS image stream"))?;

        let planes = self.read_multi_channel_planes(
            sources,
            plane_row_bytes,
            plane_bytes_needed,
            lexer,
            proc_depth,
        )?;
        let Some(inv) = image_matrix.invert() else {
            return Ok(());
        };
        let mut samples = vec![0_u8; decoded_bytes];
        for (channel, plane) in planes.iter().enumerate() {
            unpack_plane_into_interleaved(plane, width, height, bpc, comps, channel, &mut samples);
        }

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
            ImageKind::Color(dev_mode.to_color_space()),
            Arc::new(EpsImageSource { raster }),
        );
        self.emit_event(Event::FillImage {
            image,
            transform,
            alpha: 1.0,
            params: ColorParams::default(),
        })
    }

    /// Returns `Some(true)` for a plain `{ currentfile ... readhexstring pop }` proc and
    /// `Some(false)` for `{ currentfile ... readstring pop }`, avoiding per-row string allocations
    /// while refusing to bypass procs that use `filter`, variables, or custom logic.
    fn is_simple_currentfile_read_proc(&self, items: &[PsValue]) -> Option<bool> {
        if items.len() < 3 || items.len() > 5 {
            return None;
        }
        let is_op = |val: &PsValue, target: &str| matches!(val, PsValue::ExecName(op) | PsValue::Operator(op) if op == target);
        if !items.first().is_some_and(|v| is_op(v, "currentfile")) {
            return None;
        }
        if !matches!(self.lookup_dstack("currentfile"), Some((SYSTEM_DICT_ID, _))) {
            return None;
        }
        if items.iter().any(|v| is_op(v, "filter")) {
            return None;
        }
        if items.iter().any(|v| is_op(v, "readhexstring")) {
            return Some(true);
        }
        if items.iter().any(|v| is_op(v, "readstring")) {
            return Some(false);
        }
        None
    }

    fn read_single_image_source(
        &mut self,
        source: &PsValue,
        row_bytes: usize,
        raw_needed: usize,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Vec<u8>, ReflowError> {
        match source {
            PsValue::String(slice) => {
                let mut out = self.string_bytes(*slice)?.to_vec();
                out.resize(raw_needed, 0);
                Ok(out)
            }
            PsValue::CurrentFile => {
                let lex = lexer.ok_or_else(|| {
                    ReflowError::unsupported("inline image data inside nested procedure")
                })?;
                lex.consume_single_token_delimiter();
                lex.read_raw_bytes(raw_needed, self.limits.max_decoded_stream)
            }
            PsValue::FilterStream(id, _) => {
                let mut out = self.read_from_filter_stream(*id, raw_needed, false, lexer)?;
                out.resize(raw_needed, 0);
                Ok(out)
            }
            PsValue::Array(slice) if slice.executable => {
                let items = self.array_slice(*slice)?;
                if let [PsValue::String(str_slice)] = items {
                    let mut out = self.string_bytes(*str_slice)?.to_vec();
                    out.resize(raw_needed, 0);
                    return Ok(out);
                }
                match self.is_simple_currentfile_read_proc(items) {
                    Some(true) => {
                        let lex = lexer.ok_or_else(|| {
                            ReflowError::unsupported("inline image data inside nested procedure")
                        })?;
                        lex.read_inline_hex(raw_needed, self.limits.max_decoded_stream)
                    }
                    Some(false) => {
                        let lex = lexer.ok_or_else(|| {
                            ReflowError::unsupported("inline image data inside nested procedure")
                        })?;
                        lex.consume_single_token_delimiter();
                        lex.read_raw_bytes(raw_needed, self.limits.max_decoded_stream)
                    }
                    None => {
                        let mut planes = self.read_multi_channel_planes(
                            std::slice::from_ref(source),
                            row_bytes,
                            raw_needed,
                            lexer,
                            proc_depth,
                        )?;
                        Ok(planes.pop().unwrap_or_else(|| vec![0_u8; raw_needed]))
                    }
                }
            }
            PsValue::ExecName(_) | PsValue::Operator(_) => {
                let mut planes = self.read_multi_channel_planes(
                    std::slice::from_ref(source),
                    row_bytes,
                    raw_needed,
                    lexer,
                    proc_depth,
                )?;
                Ok(planes.pop().unwrap_or_else(|| vec![0_u8; raw_needed]))
            }
            _ => Err(ReflowError::unsupported("EPS image DataSource")),
        }
    }

    fn read_multi_channel_planes(
        &mut self,
        sources: &[PsValue],
        plane_row_bytes: usize,
        plane_bytes_needed: usize,
        mut lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Vec<Vec<u8>>, ReflowError> {
        let mut planes: Vec<Vec<u8>> = (0..sources.len())
            .map(|_| Vec::with_capacity(plane_bytes_needed))
            .collect();
        let mut done = vec![false; sources.len()];

        let uses_stream_source = sources.iter().any(|src| match src {
            PsValue::Array(slice) if slice.executable => {
                !matches!(self.array_slice(*slice).ok(), Some([PsValue::String(_)]))
            }
            PsValue::ExecName(_)
            | PsValue::Operator(_)
            | PsValue::CurrentFile
            | PsValue::FilterStream(_, _) => true,
            _ => false,
        });
        if uses_stream_source && let Some(lex) = lexer.as_deref_mut() {
            lex.consume_single_token_delimiter();
        }

        while planes
            .iter()
            .zip(done.iter())
            .any(|(plane, &is_done)| !is_done && plane.len() < plane_bytes_needed)
        {
            self.tick()?;
            let mut made_progress = false;
            for (c, src) in sources.iter().enumerate() {
                if done[c] || planes[c].len() >= plane_bytes_needed {
                    done[c] = true;
                    continue;
                }
                match src {
                    PsValue::String(slice) => {
                        let bytes = self.string_bytes(*slice)?;
                        let take = bytes.len().min(plane_bytes_needed - planes[c].len());
                        planes[c].extend_from_slice(&bytes[..take]);
                        planes[c].resize(plane_bytes_needed, 0);
                        done[c] = true;
                        made_progress = true;
                    }
                    PsValue::CurrentFile => {
                        let lex = lexer.as_deref_mut().ok_or_else(|| {
                            ReflowError::unsupported("inline image data inside nested procedure")
                        })?;
                        let remaining = plane_bytes_needed - planes[c].len();
                        let chunk = plane_row_bytes.max(1).min(remaining);
                        let raw =
                            lex.read_raw_bytes_available(chunk, self.limits.max_decoded_stream)?;
                        if raw.is_empty() {
                            done[c] = true;
                        } else {
                            planes[c].extend_from_slice(&raw);
                            if planes[c].len() >= plane_bytes_needed {
                                done[c] = true;
                            }
                            made_progress = true;
                        }
                    }
                    PsValue::FilterStream(id, _) => {
                        let remaining = plane_bytes_needed - planes[c].len();
                        let chunk = plane_row_bytes.max(1).min(remaining);
                        let bytes =
                            self.read_from_filter_stream(*id, chunk, false, lexer.as_deref_mut())?;
                        if bytes.is_empty() {
                            done[c] = true;
                        } else {
                            planes[c].extend_from_slice(&bytes);
                            if planes[c].len() >= plane_bytes_needed {
                                done[c] = true;
                            }
                            made_progress = true;
                        }
                    }
                    PsValue::Array(slice) if slice.executable => {
                        let single_str = match self.array_slice(*slice)? {
                            [PsValue::String(str_slice)] => Some(*str_slice),
                            _ => None,
                        };
                        if let Some(str_slice) = single_str {
                            let bytes = self.string_bytes(str_slice)?;
                            let take = bytes.len().min(plane_bytes_needed - planes[c].len());
                            planes[c].extend_from_slice(&bytes[..take]);
                            planes[c].resize(plane_bytes_needed, 0);
                            done[c] = true;
                            made_progress = true;
                        } else {
                            let bytes =
                                self.exec_image_source_proc(src, lexer.as_deref_mut(), proc_depth)?;
                            if bytes.is_empty() {
                                done[c] = true;
                            } else {
                                let take = bytes.len().min(plane_bytes_needed - planes[c].len());
                                planes[c].extend_from_slice(&bytes[..take]);
                                if planes[c].len() >= plane_bytes_needed {
                                    done[c] = true;
                                }
                                made_progress = true;
                            }
                        }
                    }
                    PsValue::ExecName(_) | PsValue::Operator(_) => {
                        let bytes =
                            self.exec_image_source_proc(src, lexer.as_deref_mut(), proc_depth)?;
                        if bytes.is_empty() {
                            done[c] = true;
                        } else {
                            let take = bytes.len().min(plane_bytes_needed - planes[c].len());
                            planes[c].extend_from_slice(&bytes[..take]);
                            if planes[c].len() >= plane_bytes_needed {
                                done[c] = true;
                            }
                            made_progress = true;
                        }
                    }
                    _ => return Err(ReflowError::unsupported("EPS image DataSource")),
                }
            }
            if !made_progress {
                break;
            }
        }
        for plane in &mut planes {
            plane.resize(plane_bytes_needed, 0);
        }
        Ok(planes)
    }

    fn exec_image_source_proc(
        &mut self,
        src: &PsValue,
        lexer: Option<&mut Lexer<'_>>,
        proc_depth: usize,
    ) -> Result<Vec<u8>, ReflowError> {
        let base_len = self.ostack.len();
        let _flow = self.exec_value(src.clone(), lexer, proc_depth + 1)?;
        if self.ostack.len() <= base_len {
            return Err(ReflowError::Corrupt(
                "EPS colorimage data procedure did not return a string",
            ));
        }
        let returned = self.pop()?;
        self.ostack.truncate(base_len);
        let PsValue::String(slice) = returned else {
            return Err(ReflowError::Corrupt(
                "EPS colorimage data procedure did not return a string",
            ));
        };
        Ok(self.string_bytes(slice)?.to_vec())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArcDirection {
    CounterClockwise,
    Clockwise,
}

fn format_radix_u32(mut val: u32, radix: u32) -> String {
    const DIGITS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    if val == 0 {
        return "0".to_owned();
    }
    let mut digits = Vec::with_capacity(32);
    while val > 0 {
        digits.push(DIGITS[(val % radix) as usize]);
        val /= radix;
    }
    digits.into_iter().rev().map(char::from).collect()
}

/// Returns the encoded byte length of one `PostScript` `RunLengthDecode` packet sequence up to and
/// including its `0x80` EOD byte (or `data.len()` if truncated).
fn scan_rle_stream_len(data: &[u8]) -> usize {
    let mut pos = 0;
    while let Some(&header) = data.get(pos) {
        pos += 1;
        if header == 128 {
            return pos;
        }
        if header < 128 {
            let literal_len = usize::from(header) + 1;
            pos = pos.saturating_add(literal_len).min(data.len());
        } else {
            pos = pos.saturating_add(1).min(data.len());
        }
    }
    data.len()
}

/// Finds `(payload_end, consumed_end)` for a `PostScript` `SubFileDecode` filter on `data`.
fn scan_subfile_slice(
    data: &[u8],
    eod_count: usize,
    eod_string: &[u8],
    limit: usize,
) -> Result<(usize, usize), ReflowError> {
    if eod_string.is_empty() {
        if eod_count == 0 {
            if data.len() > limit {
                return Err(ReflowError::LimitExceeded("EPS SubFileDecode stream"));
            }
            return Ok((data.len(), data.len()));
        }
        if eod_count > limit {
            return Err(ReflowError::LimitExceeded("EPS SubFileDecode stream"));
        }
        let len = eod_count.min(data.len());
        return Ok((len, len));
    }
    let target_hits = eod_count.max(1);
    let needle_len = eod_string.len();
    let mut hits = 0_usize;
    let mut pos = 0_usize;
    while pos + needle_len <= data.len() {
        if &data[pos..pos + needle_len] == eod_string {
            hits += 1;
            if hits == target_hits {
                if pos > limit {
                    return Err(ReflowError::LimitExceeded("EPS SubFileDecode stream"));
                }
                return Ok((pos, pos + needle_len));
            }
            pos += needle_len;
        } else {
            pos += 1;
        }
    }
    Err(ReflowError::Corrupt(
        "unterminated EPS SubFileDecode stream",
    ))
}

fn decode_codec_filter(
    input: &[u8],
    filter: &Filter,
    limit: usize,
) -> Result<Vec<u8>, ReflowError> {
    let decoded = decode_filter(input, filter, limit);
    match decoded.error {
        Some(CodecError::LimitExceeded) => Err(ReflowError::LimitExceeded("EPS image stream")),
        Some(CodecError::Unsupported(what)) => {
            Err(ReflowError::unsupported(format!("EPS filter: {what}")))
        }
        _ => Ok(decoded.data),
    }
}

/// Applies one `ImageFilterKind` to a slice from an in-memory string or upstream `FilteredStream`,
/// returning `(decoded_bytes, source_bytes_consumed)`.
fn decode_one_filter_from_slice(
    input: &[u8],
    filter: &ImageFilterKind,
    limit: usize,
) -> Result<(Vec<u8>, usize), ReflowError> {
    match filter {
        ImageFilterKind::Ascii85 => {
            let consumed = input
                .windows(2)
                .position(|w| w == b"~>")
                .map_or(input.len(), |i| i + 2);
            let out = decode_codec_filter(&input[..consumed], &Filter::Ascii85, limit)?;
            Ok((out, consumed))
        }
        ImageFilterKind::AsciiHex => {
            let consumed = input
                .iter()
                .position(|&b| b == b'>')
                .map_or(input.len(), |i| i + 1);
            let out = decode_codec_filter(&input[..consumed], &Filter::AsciiHex, limit)?;
            Ok((out, consumed))
        }
        ImageFilterKind::RunLength => {
            let consumed = scan_rle_stream_len(input);
            let out = decode_codec_filter(&input[..consumed], &Filter::RunLength, limit)?;
            Ok((out, consumed))
        }
        ImageFilterKind::SubFile {
            eod_count,
            eod_string,
        } => {
            let (payload_end, consumed) = scan_subfile_slice(input, *eod_count, eod_string, limit)?;
            Ok((input[..payload_end].to_vec(), consumed))
        }
        ImageFilterKind::Flate(predictor) => {
            let out = decode_codec_filter(input, &Filter::Flate(*predictor), limit)?;
            Ok((out, input.len()))
        }
        ImageFilterKind::Lzw {
            early_change,
            predictor,
        } => {
            let out = decode_codec_filter(
                input,
                &Filter::Lzw {
                    early_change: *early_change,
                    predictor: *predictor,
                },
                limit,
            )?;
            Ok((out, input.len()))
        }
    }
}

/// Decodes up to `max_bytes` hex bytes from `input` per PLRM §8.2 (`readhexstring` ignores non-hex
/// characters), returning `(decoded_bytes, source_bytes_consumed)`.
fn read_hex_bytes_from_slice(input: &[u8], max_bytes: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(max_bytes.min(input.len() / 2 + 1));
    let mut hi: Option<u8> = None;
    let mut pos = 0;
    while out.len() < max_bytes {
        let Some(&b) = input.get(pos) else {
            break;
        };
        pos += 1;
        let Some(val) = hex_nibble(b) else {
            continue;
        };
        if let Some(first) = hi.take() {
            out.push((first << 4) | val);
        } else {
            hi = Some(val);
        }
    }
    if out.len() < max_bytes
        && let Some(first) = hi.take()
    {
        out.push(first << 4);
    }
    (out, pos)
}

fn hsb_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

const ASCII_GLYPHS: [&str; 95] = [
    "space",
    "exclam",
    "quotedbl",
    "numbersign",
    "dollar",
    "percent",
    "ampersand",
    "quoteright",
    "parenleft",
    "parenright",
    "asterisk",
    "plus",
    "comma",
    "hyphen",
    "period",
    "slash",
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "colon",
    "semicolon",
    "less",
    "equal",
    "greater",
    "question",
    "at",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "bracketleft",
    "backslash",
    "bracketright",
    "asciicircum",
    "underscore",
    "quoteleft",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "braceleft",
    "bar",
    "braceright",
    "asciitilde",
];

const STANDARD_ENCODING: [&str; 256] = build_standard_encoding();
const ISO_LATIN1_ENCODING: [&str; 256] = build_iso_latin1_encoding();

const fn build_standard_encoding() -> [&'static str; 256] {
    let mut table = [".notdef"; 256];
    let mut i = 0;
    while i < ASCII_GLYPHS.len() {
        table[32 + i] = ASCII_GLYPHS[i];
        i += 1;
    }
    let extra: &[(usize, &str)] = &[
        (161, "exclamdown"),
        (162, "cent"),
        (163, "sterling"),
        (164, "fraction"),
        (165, "yen"),
        (166, "florin"),
        (167, "section"),
        (168, "currency"),
        (169, "quotesingle"),
        (170, "quotedblleft"),
        (171, "guillemotleft"),
        (172, "guilsinglleft"),
        (173, "guilsinglright"),
        (174, "fi"),
        (175, "fl"),
        (177, "endash"),
        (178, "dagger"),
        (179, "daggerdbl"),
        (180, "periodcentered"),
        (182, "paragraph"),
        (183, "bullet"),
        (184, "quotesinglbase"),
        (185, "quotedblbase"),
        (186, "quotedblright"),
        (187, "guillemotright"),
        (188, "ellipsis"),
        (189, "perthousand"),
        (191, "questiondown"),
        (193, "grave"),
        (194, "acute"),
        (195, "circumflex"),
        (196, "tilde"),
        (197, "macron"),
        (198, "breve"),
        (199, "dotaccent"),
        (200, "dieresis"),
        (202, "ring"),
        (203, "cedilla"),
        (205, "hungarumlaut"),
        (206, "ogonek"),
        (207, "caron"),
        (208, "emdash"),
        (225, "AE"),
        (227, "ordfeminine"),
        (232, "Lslash"),
        (233, "Oslash"),
        (234, "OE"),
        (235, "ordmasculine"),
        (241, "ae"),
        (245, "dotlessi"),
        (248, "lslash"),
        (249, "oslash"),
        (250, "oe"),
        (251, "germandbls"),
    ];
    let mut k = 0;
    while k < extra.len() {
        table[extra[k].0] = extra[k].1;
        k += 1;
    }
    table
}

const fn build_iso_latin1_encoding() -> [&'static str; 256] {
    let mut table = [".notdef"; 256];
    let mut i = 0;
    while i < ASCII_GLYPHS.len() {
        table[32 + i] = ASCII_GLYPHS[i];
        i += 1;
    }
    table[45] = "minus";
    let extra: &[(usize, &str)] = &[
        (144, "dotlessi"),
        (145, "grave"),
        (146, "acute"),
        (147, "circumflex"),
        (148, "tilde"),
        (149, "macron"),
        (150, "breve"),
        (151, "dotaccent"),
        (152, "dieresis"),
        (154, "ring"),
        (155, "cedilla"),
        (157, "hungarumlaut"),
        (158, "ogonek"),
        (159, "caron"),
        (160, "space"),
        (161, "exclamdown"),
        (162, "cent"),
        (163, "sterling"),
        (164, "currency"),
        (165, "yen"),
        (166, "brokenbar"),
        (167, "section"),
        (168, "dieresis"),
        (169, "copyright"),
        (170, "ordfeminine"),
        (171, "guillemotleft"),
        (172, "logicalnot"),
        (173, "hyphen"),
        (174, "registered"),
        (175, "macron"),
        (176, "degree"),
        (177, "plusminus"),
        (178, "twosuperior"),
        (179, "threesuperior"),
        (180, "acute"),
        (181, "mu"),
        (182, "paragraph"),
        (183, "periodcentered"),
        (184, "cedilla"),
        (185, "onesuperior"),
        (186, "ordmasculine"),
        (187, "guillemotright"),
        (188, "onequarter"),
        (189, "onehalf"),
        (190, "threequarters"),
        (191, "questiondown"),
        (192, "Agrave"),
        (193, "Aacute"),
        (194, "Acircumflex"),
        (195, "Atilde"),
        (196, "Adieresis"),
        (197, "Aring"),
        (198, "AE"),
        (199, "Ccedilla"),
        (200, "Egrave"),
        (201, "Eacute"),
        (202, "Ecircumflex"),
        (203, "Edieresis"),
        (204, "Igrave"),
        (205, "Iacute"),
        (206, "Icircumflex"),
        (207, "Idieresis"),
        (208, "Eth"),
        (209, "Ntilde"),
        (210, "Ograve"),
        (211, "Oacute"),
        (212, "Ocircumflex"),
        (213, "Otilde"),
        (214, "Odieresis"),
        (215, "multiply"),
        (216, "Oslash"),
        (217, "Ugrave"),
        (218, "Uacute"),
        (219, "Ucircumflex"),
        (220, "Udieresis"),
        (221, "Yacute"),
        (222, "Thorn"),
        (223, "germandbls"),
        (224, "agrave"),
        (225, "aacute"),
        (226, "acircumflex"),
        (227, "atilde"),
        (228, "adieresis"),
        (229, "aring"),
        (230, "ae"),
        (231, "ccedilla"),
        (232, "egrave"),
        (233, "eacute"),
        (234, "ecircumflex"),
        (235, "edieresis"),
        (236, "igrave"),
        (237, "iacute"),
        (238, "icircumflex"),
        (239, "idieresis"),
        (240, "eth"),
        (241, "ntilde"),
        (242, "ograve"),
        (243, "oacute"),
        (244, "ocircumflex"),
        (245, "otilde"),
        (246, "odieresis"),
        (247, "divide"),
        (248, "oslash"),
        (249, "ugrave"),
        (250, "uacute"),
        (251, "ucircumflex"),
        (252, "udieresis"),
        (253, "yacute"),
        (254, "thorn"),
        (255, "ydieresis"),
    ];
    let mut k = 0;
    while k < extra.len() {
        table[extra[k].0] = extra[k].1;
        k += 1;
    }
    table
}

fn glyph_name_to_char(name: &str) -> Option<char> {
    if name.len() == 1 {
        return name.chars().next();
    }
    match name {
        "space" => Some(' '),
        "exclam" => Some('!'),
        "quotedbl" => Some('"'),
        "numbersign" => Some('#'),
        "dollar" => Some('$'),
        "percent" => Some('%'),
        "ampersand" => Some('&'),
        "quotesingle" | "quoteright" => Some('\''),
        "parenleft" => Some('('),
        "parenright" => Some(')'),
        "asterisk" => Some('*'),
        "plus" => Some('+'),
        "comma" => Some(','),
        "hyphen" | "minus" => Some('-'),
        "period" => Some('.'),
        "slash" => Some('/'),
        "zero" => Some('0'),
        "one" => Some('1'),
        "two" => Some('2'),
        "three" => Some('3'),
        "four" => Some('4'),
        "five" => Some('5'),
        "six" => Some('6'),
        "seven" => Some('7'),
        "eight" => Some('8'),
        "nine" => Some('9'),
        "colon" => Some(':'),
        "semicolon" => Some(';'),
        "less" => Some('<'),
        "equal" => Some('='),
        "greater" => Some('>'),
        "question" => Some('?'),
        "at" => Some('@'),
        "underscore" => Some('_'),
        _ => None,
    }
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

fn unpack_plane_into_interleaved(
    plane: &[u8],
    width: u32,
    height: u32,
    bpc: u32,
    comps: usize,
    channel: usize,
    out: &mut [u8],
) {
    let w = width as usize;
    let h = height as usize;
    if bpc == 8 {
        let count = (w * h).min(plane.len());
        for (px, &val) in plane[..count].iter().enumerate() {
            if let Some(slot) = out.get_mut(px * comps + channel) {
                *slot = val;
            }
        }
        return;
    }
    let row_bytes = w.saturating_mul(bpc as usize).div_ceil(8);
    let max_val = (1_u32 << bpc) - 1;
    for y in 0..h {
        let row_start = y * row_bytes;
        let row = plane
            .get(row_start..row_start + row_bytes)
            .unwrap_or_default();
        for x in 0..w {
            let bit_pos = x * (bpc as usize);
            let byte = row.get(bit_pos / 8).copied().unwrap_or(0);
            let shift = 8 - (bpc as usize) - (bit_pos % 8);
            let val = u32::from((byte >> shift) & (max_val as u8));
            let expanded = ((val * 255 + max_val / 2) / max_val) as u8;
            if let Some(slot) = out.get_mut((y * w + x) * comps + channel) {
                *slot = expanded;
            }
        }
    }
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
    fn supports_zint_style_copy_and_array_dict_string_copy() {
        // Zint barcode pattern: `2 copy` + `TR`/`TL`/`TE` prolog macros + array/dict/string copy.
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%Creator: Zint\n\
%%BoundingBox: 0 0 100 50\n\
%%EndComments\n\
/TL { setlinewidth moveto lineto stroke } bind def\n\
/TR { newpath 4 1 roll exch moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath fill } bind def\n\
/TB { 2 copy } bind def\n\
/TE { pop pop } bind def\n\
0 0 0 setrgbcolor\n\
% Stack `n copy`: duplicate (x, y) coordinates via TB\n\
10 5 TB 40 4 TR TE\n\
% Array copy & getinterval/putinterval\n\
/src [ 20 5 4 40 ] def\n\
/dst 4 array def\n\
src dst copy aload pop rectfill\n\
% Dict copy & known/get/put\n\
/d1 4 dict def d1 /barx 35 put\n\
/d2 4 dict def d1 d2 copy pop\n\
d2 /barx known { d2 /barx get 5 4 40 rectfill } if\n\
% String copy & get/put\n\
/s1 (BAR) def /s2 3 string def s1 s2 copy pop\n\
/Helvetica 8 selectfont\n\
10 42 moveto s2 show\n\
showpage\n\
%%EOF\n";

        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };
        let doc = open(Arc::from(&eps[..]), &opts).expect("Zint EPS opens");
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        let fills = list
            .events()
            .filter(|e| matches!(e, Event::FillPath { .. }))
            .count();
        assert_eq!(fills, 3, "expected 3 barcode bars from copy operations");
        assert!(list.events().any(|e| matches!(e, Event::FillText { .. })));
    }

    #[test]
    fn supports_bounded_control_flow_if_ifelse_for_repeat_loop_exit_and_stopped() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 200 100\n\
%%EndComments\n\
% `for` loop drawing 4 bars\n\
0 10 30 { 10 4 20 rectfill } for\n\
% `repeat` loop drawing 3 bars\n\
/rx 50 def\n\
3 { rx 10 4 20 rectfill /rx rx 10 add def } repeat\n\
% `loop` + `exit` drawing 2 bars\n\
/lx 90 def\n\
{ lx 110 ge { exit } if lx 10 4 20 rectfill /lx lx 10 add def } loop\n\
% `ifelse` choosing fill vs skipped branch\n\
1 2 lt { 120 10 4 20 rectfill } { 999 999 1 1 rectfill } ifelse\n\
% `stopped` catching explicit `stop` cleanly\n\
{ 130 10 4 20 rectfill stop 140 10 4 20 rectfill } stopped\n\
{ 150 10 4 20 rectfill } if\n\
% `cvx` + `exec`\n\
(160 10 4 20 rectfill) cvx exec\n\
showpage\n\
%%EOF\n";

        let doc = open_eps(eps);
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        let fills = list
            .events()
            .filter(|e| matches!(e, Event::FillPath { .. }))
            .count();
        // 4 (for) + 3 (repeat) + 2 (loop+exit) + 1 (ifelse) + 2 (stopped before stop + handler) + 1 (cvx exec) = 13
        assert_eq!(fills, 13, "expected 13 filled bars from control flow");
    }

    #[test]
    fn supports_cairo_and_illustrator_style_prologs() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%Creator: cairo / Illustrator test\n\
%%BoundingBox: 0 0 120 80\n\
%%BeginProlog\n\
50 dict begin\n\
/bdef { bind def } bind def\n\
/ldef { load def } bind def\n\
/q /gsave ldef\n\
/Q /grestore ldef\n\
/m /moveto ldef\n\
/l /lineto ldef\n\
/h /closepath ldef\n\
/f /fill ldef\n\
/cm { 6 array astore concat } bdef\n\
/re { exch dup neg 3 1 roll 5 3 roll moveto 0 rlineto 0 exch rlineto 0 rlineto closepath } bdef\n\
/cairo_store_point { /cairo_point_y exch def /cairo_point_x exch def } def\n\
/Td { matrix translate cairo_font_matrix matrix concatmatrix dup /cairo_font_matrix exch def dup 4 get exch 5 get cairo_store_point } bdef\n\
/lang /languagelevel where { pop languagelevel } { 1 } ifelse def\n\
systemdict /colorimage known { /has_ci true def } { /has_ci false def } ifelse\n\
/Helvetica findfont dup length dict begin { 1 index /FID ne { def } { pop pop } ifelse } forall /Encoding ISOLatin1Encoding def currentdict end /Helvetica-Latin1 exch definefont pop\n\
%%EndProlog\n\
q\n\
1 0 0 1 5 5 cm\n\
0 0 1 setrgbcolor\n\
10 10 30 20 re f\n\
/cairo_font_matrix [ 12 0 0 12 0 0 ] def\n\
10 40 Td\n\
/Helvetica-Latin1 12 selectfont\n\
cairo_point_x cairo_point_y moveto (Prolog OK) show\n\
Q\n\
end\n\
showpage\n\
%%EOF\n";

        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };
        let doc = open(Arc::from(&eps[..]), &opts).expect("Cairo/Illustrator EPS opens");
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        assert!(list.events().any(|e| matches!(e, Event::FillPath { .. })));
        assert!(list.events().any(|e| matches!(e, Event::FillText { .. })));
    }

    #[test]
    fn aborts_hostile_infinite_loops_and_names_offending_unsupported_operators() {
        // Hostile infinite loop aborts immediately with LimitExceeded (even inside `stopped`).
        let mut limits = Limits::default();
        limits.max_script_steps = 5_000;
        limits.max_depth = 8;
        let opts = OpenOptions {
            limits,
            ..OpenOptions::default()
        };

        let infinite = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n{ } loop\n";
        assert!(matches!(
            open(Arc::from(&infinite[..]), &opts),
            Err(ReflowError::LimitExceeded(_))
        ));

        let trapped_infinite =
            b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n{ { } loop } stopped pop\n";
        assert!(matches!(
            open(Arc::from(&trapped_infinite[..]), &opts),
            Err(ReflowError::LimitExceeded(_))
        ));

        // Unsupported operator error ALWAYS includes the exact offending operator name.
        let unknown = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n1 2 mystery_ps_op\n";
        let err = open(Arc::from(&unknown[..]), &opts)
            .err()
            .expect("unknown op fails");
        assert!(matches!(err, ReflowError::Unsupported(_)));
        assert!(
            err.to_string().contains("mystery_ps_op"),
            "error should name offending operator: {err}"
        );

        // Filesystem `status` with string filename is refused and names `status`.
        let fs_probe = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n(/etc/passwd) status\n";
        let fs_err = open(Arc::from(&fs_probe[..]), &opts)
            .err()
            .expect("fs status fails");
        assert!(matches!(fs_err, ReflowError::Unsupported(_)));
        assert!(
            fs_err.to_string().contains("status"),
            "error should name status: {fs_err}"
        );

        // Graphics stack overflow returns ReflowError::LimitExceeded.
        let mut gsave_bomb = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n".to_vec();
        for _ in 0..40 {
            gsave_bomb.extend_from_slice(b"gsave ");
        }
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

    #[test]
    fn supports_separation_colorspace_spot_all_none_and_images() {
        // 1. Named spot color with RGB tint transform + currentcolorspace / currentcolor +
        //    string colorant with [/DeviceCMYK] alternate + /All + /None + overprint queries.
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
true setoverprint currentoverprint pop\n\
1 setoverprintmode currentoverprintmode pop\n\
currentblackgeneration setblackgeneration\n\
currentundercolorremoval setundercolorremoval\n\
[ /Separation /SpotRed /DeviceRGB { dup 0.2 mul 1 exch sub exch dup 0.8 mul 1 exch sub exch 0.9 mul 1 exch sub } ] setcolorspace\n\
0.5 setcolor\n\
currentcolorspace pop\n\
currentcolor pop\n\
0 0 20 20 rectfill\n\
[ /Separation (PANTONE 286 C) [/DeviceCMYK] { dup 1.0 mul exch dup 0.6 mul exch dup 0.0 mul exch 0.0 mul } ] setcolorspace\n\
0.5 setcolor\n\
20 0 20 20 rectfill\n\
[ /Separation /All /DeviceGray { 1 exch sub } ] setcolorspace\n\
0.75 setcolor\n\
40 0 20 20 rectfill\n\
[ /Separation /None /DeviceCMYK { pop 0 0 0 0 } ] setcolorspace\n\
1.0 setcolor\n\
60 0 20 20 rectfill\n\
newpath 60 20 moveto 80 40 lineto stroke\n\
[ /Separation /SpotBlue /DeviceRGB { dup 0.0 mul exch dup 0.5 mul exch 1.0 mul } ] setcolorspace\n\
<< /ImageType 1 /Width 2 /Height 1 /BitsPerComponent 8 /Decode [0 1] /ImageMatrix [2 0 0 -1 0 1] /DataSource <00ff> >> image\n\
showpage\n";
        let doc = open_eps(eps);
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");

        let fills: Vec<&Paint> = list
            .events()
            .filter_map(|e| match e {
                Event::FillPath { paint, .. } => Some(paint),
                _ => None,
            })
            .collect();
        // /None rectfill and /None stroke must emit ZERO drawing events.
        assert_eq!(fills.len(), 3, "expected 3 visible fills (excluding /None)");
        assert!(
            !list.events().any(|e| matches!(e, Event::StrokePath { .. })),
            "/None stroke must emit no stroke event"
        );

        // SpotRed at tint 0.5 -> RGB(1 - 0.1, 1 - 0.4, 1 - 0.45) = (0.9, 0.6, 0.55)
        assert_eq!(fills[0].components.len(), 3);
        assert!((fills[0].components[0] - 0.9).abs() < 1e-4);
        assert!((fills[0].components[1] - 0.6).abs() < 1e-4);
        assert!((fills[0].components[2] - 0.55).abs() < 1e-4);

        // PANTONE 286 C at tint 0.5 -> CMYK(0.5, 0.3, 0.0, 0.0)
        assert_eq!(fills[1].components.len(), 4);
        assert!((fills[1].components[0] - 0.5).abs() < 1e-4);
        assert!((fills[1].components[1] - 0.3).abs() < 1e-4);
        assert!((fills[1].components[2] - 0.0).abs() < 1e-4);
        assert!((fills[1].components[3] - 0.0).abs() < 1e-4);

        // /All at tint 0.75 -> Gray(0.25)
        assert_eq!(fills[2].components.len(), 1);
        assert!((fills[2].components[0] - 0.25).abs() < 1e-4);

        // Separation image expanded to RGB: pixel 0 tint=0 -> (0,0,0), pixel 1 tint=1 -> (0,128,255)
        let img = list
            .events()
            .find_map(|e| match e {
                Event::FillImage { image, .. } => Some(image),
                _ => None,
            })
            .expect("expected Separation FillImage");
        let raster = img
            .decode(
                ImageRequest {
                    reduce: 0,
                    limit: usize::MAX,
                },
                &CancelToken::new(),
            )
            .expect("decode separation image");
        assert_eq!(raster.components, 3);
        let RasterSamples::Eight(px) = &raster.samples else {
            panic!("expected 8-bit samples");
        };
        assert_eq!(px.as_slice(), &[0, 0, 0, 0, 128, 255]);
    }

    #[test]
    fn supports_multi_source_planar_rgb_and_cmyk_colorimage() {
        // 1. 3-channel RGB planar row-interleaved hex `colorimage` (2x2, 8-bit).
        let rgb_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 20 20\n\
/rbuf 2 string def\n\
/gbuf 2 string def\n\
/bbuf 2 string def\n\
2 2 8 [2 0 0 -2 0 2]\n\
{ currentfile rbuf readhexstring pop }\n\
{ currentfile gbuf readhexstring pop }\n\
{ currentfile bbuf readhexstring pop }\n\
true 3 colorimage\n\
ff00\n\
00ff\n\
1020\n\
8040\n\
3060\n\
90c0\n\
showpage\n";
        let rgb_doc = open_eps(rgb_eps);
        let rgb_list = rgb_doc
            .display_list(0, &PageOptions::default())
            .expect("rgb planar display list");
        let rgb_img = rgb_list
            .events()
            .find_map(|e| match e {
                Event::FillImage { image, .. } => Some(image),
                _ => None,
            })
            .expect("expected RGB FillImage");
        let rgb_raster = rgb_img
            .decode(
                ImageRequest {
                    reduce: 0,
                    limit: usize::MAX,
                },
                &CancelToken::new(),
            )
            .expect("decode rgb planar");
        assert_eq!(
            (rgb_raster.width, rgb_raster.height, rgb_raster.components),
            (2, 2, 3)
        );
        let RasterSamples::Eight(rgb_px) = &rgb_raster.samples else {
            panic!("expected 8-bit samples");
        };
        assert_eq!(
            rgb_px.as_slice(),
            &[
                0xff, 0x00, 0x10, // (0,0)
                0x00, 0xff, 0x20, // (1,0)
                0x80, 0x30, 0x90, // (0,1)
                0x40, 0x60, 0xc0, // (1,1)
            ]
        );

        // 2. 4-channel CMYK planar 4-bit static-string `colorimage` (2x1).
        let cmyk_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 20 10\n\
2 1 4 [2 0 0 -1 0 1]\n\
<f0> <0f> <88> <00>\n\
true 4 colorimage\n\
showpage\n";
        let cmyk_doc = open_eps(cmyk_eps);
        let cmyk_list = cmyk_doc
            .display_list(0, &PageOptions::default())
            .expect("cmyk planar display list");
        let cmyk_img = cmyk_list
            .events()
            .find_map(|e| match e {
                Event::FillImage { image, .. } => Some(image),
                _ => None,
            })
            .expect("expected CMYK FillImage");
        let cmyk_raster = cmyk_img
            .decode(
                ImageRequest {
                    reduce: 0,
                    limit: usize::MAX,
                },
                &CancelToken::new(),
            )
            .expect("decode cmyk planar");
        assert_eq!(
            (
                cmyk_raster.width,
                cmyk_raster.height,
                cmyk_raster.components
            ),
            (2, 1, 4)
        );
        let RasterSamples::Eight(cmyk_px) = &cmyk_raster.samples else {
            panic!("expected 8-bit samples");
        };
        // 4-bit 0x8 -> (8 * 255 + 7) / 15 = 136.
        assert_eq!(
            cmyk_px.as_slice(),
            &[
                255, 0, 136, 0, // pixel 0
                0, 255, 136, 0, // pixel 1
            ]
        );

        // 3. Binary `readstring` multi-source RGB `colorimage` aligns after newline delimiter.
        let mut bin_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
/r 2 string def /g 2 string def /b 2 string def\n\
2 1 8 [2 0 0 -1 0 1]\n\
{ currentfile r readstring pop }\n\
{ currentfile g readstring pop }\n\
{ currentfile b readstring pop }\n\
true 3 colorimage\n"
            .to_vec();
        bin_eps.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        bin_eps.extend_from_slice(b"\nshowpage\n");
        let bin_doc = open(Arc::from(bin_eps), &OpenOptions::default()).expect("binary multi");
        let bin_list = bin_doc
            .display_list(0, &PageOptions::default())
            .expect("binary display list");
        let bin_img = bin_list
            .events()
            .find_map(|e| match e {
                Event::FillImage { image, .. } => Some(image),
                _ => None,
            })
            .expect("expected binary FillImage");
        let bin_raster = bin_img
            .decode(
                ImageRequest {
                    reduce: 0,
                    limit: usize::MAX,
                },
                &CancelToken::new(),
            )
            .expect("decode binary");
        let RasterSamples::Eight(bin_px) = &bin_raster.samples else {
            panic!("expected 8-bit samples");
        };
        assert_eq!(bin_px.as_slice(), &[10, 30, 50, 20, 40, 60]);
    }

    #[test]
    fn separation_tint_transform_and_colorimage_proc_honor_step_limits() {
        let mut limits = Limits::default();
        limits.max_script_steps = 5_000;
        limits.max_depth = 8;
        let opts = OpenOptions {
            limits,
            ..OpenOptions::default()
        };

        // Infinite loop inside a Separation tint-transform procedure aborts with LimitExceeded.
        let evil_sep = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
[ /Separation /EvilSpot /DeviceRGB { { } loop } ] setcolorspace\n\
0.5 setcolor\n";
        assert!(matches!(
            open(Arc::from(&evil_sep[..]), &opts),
            Err(ReflowError::LimitExceeded(_))
        ));

        // Infinite loop inside a multi-source colorimage procedure aborts with LimitExceeded.
        let evil_img = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
2 1 8 [2 0 0 -1 0 1] { { } loop } { <0000> } { <0000> } true 3 colorimage\n";
        assert!(matches!(
            open(Arc::from(&evil_img[..]), &opts),
            Err(ReflowError::LimitExceeded(_))
        ));
    }

    #[test]
    fn ctm_changes_after_moveto_preserve_device_space_paths_and_text() {
        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };

        // 1. Audit snippet #1: `10 40 moveto 2 2 scale (Hello) show` on 100x100 page.
        //    `moveto` locks origin at page (10, 60); `2 2 scale` scales glyphs to 24pt
        //    without shifting the start origin to (20, 20).
        let s1 = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
/Helvetica 12 selectfont\n\
10 40 moveto\n\
2 2 scale\n\
(Hello) show\n\
showpage\n";
        let doc1 = open(Arc::from(&s1[..]), &opts).expect("snippet 1 opens");
        let list1 = doc1
            .display_list(0, &PageOptions::default())
            .expect("snippet 1 list");
        let (text1, tf1) = list1
            .events()
            .find_map(|e| match e {
                Event::FillText {
                    text, transform, ..
                } => Some((text, *transform)),
                _ => None,
            })
            .expect("snippet 1 FillText");
        assert_eq!(tf1, Matrix::IDENTITY);
        let span1 = &text1.spans[0];
        assert!((span1.matrix.a - 24.0).abs() < 1e-3);
        assert!((span1.matrix.d - (-24.0)).abs() < 1e-3);
        let g0 = &span1.glyphs[0];
        let g1 = &span1.glyphs[1];
        assert!(
            (g0.origin.x - 10.0).abs() < 1e-3 && (g0.origin.y - 60.0).abs() < 1e-3,
            "expected origin (10, 60), got {:?}",
            g0.origin
        );
        let expected_x1 = 10.0 + g0.advance * 24.0;
        assert!(
            (g1.origin.x - expected_x1).abs() < 1e-2 && (g1.origin.y - 60.0).abs() < 1e-3,
            "expected second glyph at ({expected_x1}, 60), got {:?}",
            g1.origin
        );

        // 2. Audit snippet #2: `10 40 moveto 0 20 translate 50 0 rlineto stroke` on 100x100.
        //    Also verifies `currentpoint` reflects the new user space `(10, 20)` right after
        //    `0 20 translate`, while the stroked segment runs from page (10, 60) to (60, 60).
        let s2 = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
newpath\n\
10 40 moveto\n\
0 20 translate\n\
currentpoint 20 sub abs 0.01 lt exch 10 sub abs 0.01 lt and\n\
{ 50 0 rlineto stroke } if\n\
showpage\n";
        let doc2 = open(Arc::from(&s2[..]), &opts).expect("snippet 2 opens");
        let list2 = doc2
            .display_list(0, &PageOptions::default())
            .expect("snippet 2 list");
        let (path2, tf2) = list2
            .events()
            .find_map(|e| match e {
                Event::StrokePath {
                    path, transform, ..
                } => Some((path, *transform)),
                _ => None,
            })
            .expect("snippet 2 StrokePath");
        let dev_path2 = path2.transformed(tf2);
        let b2 = dev_path2.bounds();
        assert!(
            (b2.x0 - 10.0).abs() < 1e-3
                && (b2.x1 - 60.0).abs() < 1e-3
                && (b2.y0 - 60.0).abs() < 1e-3
                && (b2.y1 - 60.0).abs() < 1e-3,
            "expected horizontal segment (10,60)-(60,60), got {b2:?}"
        );

        // 3. Audit snippet #3: `10 40 moveto 1 -1 scale (Label) show` on 100x100.
        //    Origin stays at page (10, 60) instead of flipping off-page to (10, 140).
        let s3 = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
/Helvetica 12 selectfont\n\
10 40 moveto\n\
1 -1 scale\n\
(Label) show\n\
showpage\n";
        let doc3 = open(Arc::from(&s3[..]), &opts).expect("snippet 3 opens");
        let list3 = doc3
            .display_list(0, &PageOptions::default())
            .expect("snippet 3 list");
        let text3 = list3
            .events()
            .find_map(|e| match e {
                Event::FillText { text, .. } => Some(text),
                _ => None,
            })
            .expect("snippet 3 FillText");
        let g3 = &text3.spans[0].glyphs[0];
        assert!(
            (g3.origin.x - 10.0).abs() < 1e-3 && (g3.origin.y - 60.0).abs() < 1e-3,
            "expected origin (10, 60), got {:?}",
            g3.origin
        );
        assert!((text3.spans[0].matrix.d - 12.0).abs() < 1e-3);

        // 4. xfig pattern: y-down global canvas + `1 -1 scale` upright label + temporary
        //    anisotropic `scale` for an ellipse restored before `stroke` + `gsave fill grestore stroke`.
        let xfig = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
0 100 translate 1 -1 scale\n\
/Helvetica 12 selectfont\n\
gsave\n\
  15 35 moveto\n\
  1 -1 scale\n\
  (Xfig OK) show\n\
grestore\n\
/sm matrix currentmatrix def\n\
newpath\n\
50 50 translate 2 0.5 scale\n\
0 0 10 0 360 arc closepath\n\
sm setmatrix\n\
gsave 0.8 setgray fill grestore\n\
0 setgray 1 setlinewidth stroke\n\
showpage\n";
        let doc4 = open(Arc::from(&xfig[..]), &opts).expect("xfig EPS opens");
        let list4 = doc4
            .display_list(0, &PageOptions::default())
            .expect("xfig display list");
        let xfig_text = list4
            .events()
            .find_map(|e| match e {
                Event::FillText { text, .. } => Some(text),
                _ => None,
            })
            .expect("xfig FillText");
        assert!(
            (xfig_text.spans[0].glyphs[0].origin.x - 15.0).abs() < 1e-3
                && (xfig_text.spans[0].glyphs[0].origin.y - 35.0).abs() < 1e-3,
            "expected xfig label at (15, 35), got {:?}",
            xfig_text.spans[0].glyphs[0].origin
        );
        assert!(
            (xfig_text.spans[0].matrix.d - (-12.0)).abs() < 1e-3,
            "expected upright y-down text matrix d=-12, got {:?}",
            xfig_text.spans[0].matrix
        );
        let fill_bounds = list4
            .events()
            .find_map(|e| match e {
                Event::FillPath {
                    path, transform, ..
                } => Some(path.transformed(*transform).bounds()),
                _ => None,
            })
            .expect("xfig saved FillPath");
        assert!(
            (fill_bounds.x0 - 30.0).abs() < 0.2
                && (fill_bounds.x1 - 70.0).abs() < 0.2
                && (fill_bounds.y0 - 45.0).abs() < 0.2
                && (fill_bounds.y1 - 55.0).abs() < 0.2,
            "expected 40x10 ellipse centered at (50,50), got {fill_bounds:?}"
        );
        let (stroke_path, stroke_tf) = list4
            .events()
            .find_map(|e| match e {
                Event::StrokePath {
                    path, transform, ..
                } => Some((path, *transform)),
                _ => None,
            })
            .expect("xfig restored StrokePath");
        assert!(
            (stroke_tf.a.abs() - 1.0).abs() < 1e-3 && (stroke_tf.d.abs() - 1.0).abs() < 1e-3,
            "expected restored isotropic stroke CTM, got {stroke_tf:?}"
        );
        let stroke_bounds = stroke_path.transformed(stroke_tf).bounds();
        assert!(
            (stroke_bounds.x0 - 30.0).abs() < 0.2
                && (stroke_bounds.x1 - 70.0).abs() < 0.2
                && (stroke_bounds.y0 - 45.0).abs() < 0.2
                && (stroke_bounds.y1 - 55.0).abs() < 0.2,
            "expected stroked 40x10 ellipse at (50,50), got {stroke_bounds:?}"
        );
    }

    #[test]
    fn decodes_gimp_style_filtered_streams_and_all_supported_filters() {
        use rupdf_codec::{encode_ascii_hex, encode_ascii85, encode_flate, encode_run_length};

        let decode_first_image = |src: Vec<u8>| -> (u32, u32, u8, Vec<u8>) {
            let doc = open(Arc::from(src), &OpenOptions::default()).expect("EPS opens");
            let list = doc
                .display_list(0, &PageOptions::default())
                .expect("display list");
            let img = list
                .events()
                .find_map(|e| match e {
                    Event::FillImage { image, .. } => Some(image),
                    _ => None,
                })
                .expect("expected FillImage");
            let raster = img
                .decode(
                    ImageRequest {
                        reduce: 0,
                        limit: usize::MAX,
                    },
                    &CancelToken::new(),
                )
                .expect("decode image");
            let RasterSamples::Eight(px) = &raster.samples else {
                panic!("expected 8-bit samples");
            };
            (raster.width, raster.height, raster.components, px.clone())
        };

        // 1. GIMP 3-plane chained `ASCII85Decode` + `RunLengthDecode` `colorimage` (4x2, RGB 250,60,20).
        let mut planar_rows = Vec::new();
        for _row in 0..2 {
            planar_rows.extend_from_slice(&[250_u8; 4]);
            planar_rows.extend_from_slice(&[60_u8; 4]);
            planar_rows.extend_from_slice(&[20_u8; 4]);
        }
        let encoded_gimp = encode_ascii85(&encode_run_length(&planar_rows));
        let mut gimp_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%Creator: GIMP test\n\
%%BoundingBox: 0 0 40 20\n\
/rstr 4 string def /gstr 4 string def /bstr 4 string def\n\
/InputFile currentfile /ASCII85Decode filter def\n\
/RawData InputFile /RunLengthDecode filter def\n\
4 2 8 [4 0 0 -2 0 2]\n\
{ RawData rstr readstring pop }\n\
{ RawData gstr readstring pop }\n\
{ RawData bstr readstring pop }\n\
true 3 colorimage\n"
            .to_vec();
        gimp_eps.extend_from_slice(&encoded_gimp);
        gimp_eps.extend_from_slice(b"\nshowpage\n");
        let (w, h, c, px) = decode_first_image(gimp_eps);
        assert_eq!((w, h, c), (4, 2, 3));
        assert_eq!(px, [250_u8, 60, 20].repeat(8));

        // 2. GIMP per-row `RawData /RunLengthDecode filter` over a shared `ASCII85Decode` stream.
        let mut multi_rle = Vec::new();
        for _row in 0..2 {
            multi_rle.extend_from_slice(&encode_run_length(&[250_u8; 4]));
            multi_rle.extend_from_slice(&encode_run_length(&[60_u8; 4]));
            multi_rle.extend_from_slice(&encode_run_length(&[20_u8; 4]));
        }
        let encoded_per_row = encode_ascii85(&multi_rle);
        let mut gimp_per_row = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 40 20\n\
/rstr 4 string def /gstr 4 string def /bstr 4 string def\n\
/RawData currentfile /ASCII85Decode filter def\n\
4 2 8 [4 0 0 -2 0 2]\n\
{ RawData /RunLengthDecode filter rstr readstring pop }\n\
{ RawData /RunLengthDecode filter gstr readstring pop }\n\
{ RawData /RunLengthDecode filter bstr readstring pop }\n\
true 3 colorimage\n"
            .to_vec();
        gimp_per_row.extend_from_slice(&encoded_per_row);
        gimp_per_row.extend_from_slice(b"\nRawData flushfile RawData closefile showpage\n");
        let (w2, h2, c2, px2) = decode_first_image(gimp_per_row);
        assert_eq!((w2, h2, c2), (4, 2, 3));
        assert_eq!(px2, [250_u8, 60, 20].repeat(8));

        // 3. Single-channel `ASCII85Decode` + `RunLengthDecode` `image` with proc DataSource.
        let gray_raw = [40_u8, 80, 120, 160, 200, 240];
        let gray_encoded = encode_ascii85(&encode_run_length(&gray_raw));
        let mut gray_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 30 20\n\
/rowbuf 3 string def\n\
/RawData currentfile /ASCII85Decode filter /RunLengthDecode filter def\n\
3 2 8 [3 0 0 -2 0 2] { RawData rowbuf readstring pop } image\n"
            .to_vec();
        gray_eps.extend_from_slice(&gray_encoded);
        gray_eps.extend_from_slice(b"\nshowpage\n");
        let (wg, hg, cg, pxg) = decode_first_image(gray_eps);
        assert_eq!((wg, hg, cg), (3, 2, 1));
        assert_eq!(pxg, gray_raw);

        // 4. Shared direct `FilterStream` (`ASCIIHexDecode` + `FlateDecode`) via `f dup dup true 3 colorimage`.
        let flate_planes = [10_u8, 10, 120, 120, 230, 230];
        let hex_flate = encode_ascii_hex(&encode_flate(&flate_planes, 6));
        let mut flate_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 20 10\n\
/f currentfile /ASCIIHexDecode filter /FlateDecode filter def\n\
2 1 8 [2 0 0 -1 0 1] f dup dup true 3 colorimage\n"
            .to_vec();
        flate_eps.extend_from_slice(&hex_flate);
        flate_eps.extend_from_slice(b"\nshowpage\n");
        let (wf, hf, cf, pxf) = decode_first_image(flate_eps);
        assert_eq!((wf, hf, cf), (2, 1, 3));
        assert_eq!(pxf, [10_u8, 120, 230, 10, 120, 230]);

        // 5. `SubFileDecode` (2-arg EODString) + `LZWDecode` (9-bit MSB-first [CLEAR, 0x41, 0x42, EOD]).
        let lzw_ab = [0x80_u8, 0x10, 0x48, 0x50, 0x10];
        let mut subfile_lzw_eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 20 10\n\
/sf currentfile 0 (%%EndData) /SubFileDecode filter /LZWDecode filter def\n\
2 1 8 [2 0 0 -1 0 1] sf image\n"
            .to_vec();
        subfile_lzw_eps.extend_from_slice(&lzw_ab);
        subfile_lzw_eps.extend_from_slice(b"%%EndData\nshowpage\n");
        let (wl, hl, cl, pxl) = decode_first_image(subfile_lzw_eps);
        assert_eq!((wl, hl, cl), (2, 1, 1));
        assert_eq!(pxl, [0x41, 0x42]);

        // 6. Unsupported filter refuses honestly with `ReflowError::Unsupported` (never black square).
        let bad_filter = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
/f currentfile /DCTDecode filter def\n";
        assert!(matches!(
            open(Arc::from(&bad_filter[..]), &OpenOptions::default()),
            Err(ReflowError::Unsupported(_))
        ));
    }

    #[test]
    fn supports_cvrs_systemdict_level_check_and_plrm_readhexstring() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
% systemdict /languagelevel get returns Number(3.0), not Operator\n\
/languagelevel where { /languagelevel get } { 1 } ifelse 2 ge\n\
{ 0 0 10 10 rectfill } if\n\
% systemdict /version get returns String(\"3010\")\n\
systemdict /version get (2015) ge\n\
{ 10 0 10 10 rectfill } if\n\
% Name vs String ordering in values_cmp\n\
/alpha (beta) lt\n\
{ 20 0 10 10 rectfill } if\n\
% cvrs in bases 10, 16, and 2\n\
/buf 32 string def\n\
123 10 buf cvrs (123) eq { 30 0 10 10 rectfill } if\n\
255 16 buf cvrs (FF) eq { 40 0 10 10 rectfill } if\n\
10 2 buf cvrs (1010) eq { 50 0 10 10 rectfill } if\n\
% String-source ASCIIHexDecode filter + `read` byte operator (0x48 = 72 = 'H')\n\
(4865>) /ASCIIHexDecode filter read { 72 eq { 60 0 10 10 rectfill } if } if\n\
% readhexstring ignores non-hex punctuation per PLRM Sec 8.2\n\
1 1 8 [1 0 0 -1 0 1] { currentfile 3 string readhexstring pop } false 3 colorimage\n\
AA-BB!CC\n\
showpage\n";
        let doc = open_eps(eps);
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        let fills = list
            .events()
            .filter(|e| matches!(e, Event::FillPath { .. }))
            .count();
        assert_eq!(
            fills, 7,
            "all 7 languagelevel/version/cmp/cvrs/read checks must pass"
        );
        let img = list
            .events()
            .find_map(|e| match e {
                Event::FillImage { image, .. } => Some(image),
                _ => None,
            })
            .expect("expected hex FillImage");
        let raster = img
            .decode(
                ImageRequest {
                    reduce: 0,
                    limit: usize::MAX,
                },
                &CancelToken::new(),
            )
            .expect("decode hex image");
        let RasterSamples::Eight(px) = &raster.samples else {
            panic!("expected 8-bit samples");
        };
        assert_eq!(px.as_slice(), &[0xAA, 0xBB, 0xCC]);
    }

    #[test]
    fn supports_ghostscript_eps2write_immediate_names_and_opdfread_idioms() {
        let content = b"q 0.1 0 0 0.1 0 0 cm\n\
0.2 0.4 0.8 rg\n\
100 100 500 400 re f\n\
20 w 0 G 100 600 m 800 600 l S\n\
BT /R6 12 Tf 100 700 Td (Hello GS) Tj ET\n\
Q\n";
        let mut eps = format!(
            "%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 100 100\n\
%%Creator: GPL Ghostscript 10080 (eps2write)\n\
%%EndComments\n\
10 dict dup begin\n\
/SetPageSize false def\n\
/RotatePages false def\n\
/FitPages false def\n\
/CenterPages false def\n\
/EPS2Write true def\n\
end\n\
10 dict begin\n\
/this currentdict def\n\
/flag true def\n\
userdict /read_flag {{ //this /flag get }} bind put\n\
end\n\
read_flag not {{ broken_scan_binding }} if\n\
begin\n\
//SetPageSize {{\n\
  should_not_run_true\n\
}} {{\n\
  //FitPages //CenterPages and {{ should_not_run_inner }} if\n\
}} ifelse\n\
/ObjectRegistry 10 dict def\n\
ObjectRegistry begin 0 100 dict def end\n\
/GetRegistered {{ ObjectRegistry 0 get exch get }} bind def\n\
/R {{ [ exch //GetRegistered /exec load ] cvx }} bind def\n\
/IsObjRef {{\n\
  dup type /arraytype eq {{\n\
    dup length 3 eq {{\n\
      dup xcheck exch\n\
      dup 0 get type /integertype eq 3 2 roll and exch\n\
      dup 1 get //GetRegistered eq 3 2 roll and exch\n\
      2 get /exec load eq and\n\
    }} {{ pop false }} ifelse\n\
  }} {{ pop false }} ifelse\n\
}} bind def\n\
/Rec {{ 0 exec }} bind def\n\
/Target {{ 42 }} bind def\n\
//Rec 0 //Target put\n\
//Rec exec 42 ne {{ broken_proc_put }} if\n\
ObjectRegistry 0 get 7 << /FontName /Helvetica >> put\n\
7 R dup IsObjRef not {{ broken_objref }} if\n\
exec /FontName get /Helvetica ne {{ broken_objref_exec }} if\n\
/TestEnc [\n\
  StandardEncoding 0 39 getinterval aload pop\n\
  /quotesingle\n\
  StandardEncoding 40 56 getinterval aload pop\n\
  /grave\n\
  StandardEncoding 97 31 getinterval aload pop\n\
] /Encoding defineresource pop\n\
/TestEnc /Encoding resourcestatus not {{ broken_resstatus }} if pop pop\n\
/TestEnc /Encoding findresource length 128 ne {{ broken_findres }} if\n\
/Helvetica /Font resourcestatus not {{ broken_fontstatus }} if pop pop\n\
/gs0 gstate def\n\
gs0 setgstate\n\
currentdict gcheck not {{ broken_gcheck }} if\n\
currenthalftone /HalftoneType get 1 ne {{ broken_ht }} if\n\
currentpagedevice /PageSize get aload pop 100 sub abs 0.01 gt exch 100 sub abs 0.01 gt or {{ broken_pd }} if\n\
vmstatus pop pop pop\n\
(diag) print flush\n\
/Helvetica findfont dup length dict copy dup /Encoding get length 256 ne {{ broken_font_copy }} if\n\
/MyHelv exch definefont pop\n\
/MyHelv 10 selectfont\n\
/cs_count 0 def\n\
{{ pop pop pop /cs_count cs_count 1 add def }} (ABC) cshow\n\
cs_count 3 ne {{ broken_cshow }} if\n\
/chunks << 0 (0 0 ) 1 (5 5 rectfill) >> def\n\
/idx -1 def\n\
{{ /idx idx 1 add def chunks idx known {{ chunks idx get }} {{ () }} ifelse }}\n\
0 () /SubFileDecode filter cvx exec\n\
/Operators 20 dict begin\n\
/q /gsave load def\n\
/Q /grestore load def\n\
/cm {{ 6 array astore concat }} bind def\n\
/rg /setrgbcolor load def\n\
/G /setgray load def\n\
/w /setlinewidth load def\n\
/m /moveto load def\n\
/l /lineto load def\n\
/S /stroke load def\n\
/f /fill load def\n\
/re {{ 4 2 roll moveto exch dup 0 rlineto 0 3 -1 roll rlineto neg 0 rlineto closepath }} bind def\n\
/BT /gsave load def\n\
/ET /grestore load def\n\
/Tf {{ exch pop /MyHelv exch selectfont }} bind def\n\
/Td {{ moveto }} bind def\n\
/Tj /show load def\n\
currentdict end def\n\
/stream {{\n\
  Operators begin\n\
  /Length get currentfile exch () /SubFileDecode filter cvx mark exch exec\n\
  counttomark 0 ne {{ leftover_ostack }} if\n\
  cleartomark\n\
  end\n\
}} bind def\n\
/endstream {{}} bind def\n\
<< /Length {} >> stream\n",
            content.len()
        )
        .into_bytes();
        eps.extend_from_slice(content);
        eps.extend_from_slice(b"endstream\nend\n%%EOF\n");

        let opts = OpenOptions {
            fonts: Arc::new(FontLibrary::bundled()),
            ..OpenOptions::default()
        };
        let doc = open(Arc::from(eps), &opts).expect("Ghostscript eps2write idioms open cleanly");
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("display list");
        let fills = list
            .events()
            .filter(|e| matches!(e, Event::FillPath { .. }))
            .count();
        let strokes = list
            .events()
            .filter(|e| matches!(e, Event::StrokePath { .. }))
            .count();
        let texts = list
            .events()
            .filter(|e| matches!(e, Event::FillText { .. }))
            .count();
        assert_eq!(fills, 2, "expected proc-stream rectfill + PDF page re f");
        assert_eq!(strokes, 1, "expected PDF page stroke");
        assert_eq!(texts, 1, "expected PDF page text");
    }

    #[test]
    fn ghostscript_eps2write_refuses_undefined_immediate_name_and_unsupported_ops() {
        let undef = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
//undefined_gs_symbol\n";
        let err = open(Arc::from(&undef[..]), &OpenOptions::default())
            .err()
            .expect("undefined //name must fail");
        assert!(matches!(err, ReflowError::Unsupported(_)));
        assert!(err.to_string().contains("undefined_gs_symbol"));

        let shfill = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
/sh { shfill } bind def\n\
<< /ShadingType 2 >> sh\n";
        let sh_err = open(Arc::from(&shfill[..]), &OpenOptions::default())
            .err()
            .expect("shfill must remain explicitly unsupported");
        assert!(matches!(sh_err, ReflowError::Unsupported(_)));
        assert!(sh_err.to_string().contains("shfill"));

        let pattern = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 0 0 10 10\n\
<< /PatternType 1 >> [1 0 0 1 0 0] makepattern\n";
        let pat_err = open(Arc::from(&pattern[..]), &OpenOptions::default())
            .err()
            .expect("makepattern must remain explicitly unsupported");
        assert!(matches!(pat_err, ReflowError::Unsupported(_)));
        assert!(pat_err.to_string().contains("makepattern"));
    }
}
