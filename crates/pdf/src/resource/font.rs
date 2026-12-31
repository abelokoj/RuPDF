//! PDF fonts (ISO 32000-2, clause 9): from character codes to glyphs, widths, and text.

mod composite;
mod program;
mod simple;

use std::collections::HashMap;
use std::fmt;
use std::iter;
use std::sync::Arc;

use rupdf_core::text::{self as core_text, Encoding as TextEncoding};
use rupdf_core::{Matrix, Point, Rect};
use rupdf_font::cmap::CMap;
use rupdf_font::{Font, GlyphId, WritingMode};

use super::ResourceError;
use super::loader::{Cached, Kind, Loaded, Scope, WRONG_KIND};
use crate::syntax::{Dict, Object, Stream};
use composite::CompositeFont;

/// `CMaps` that build on each other through `/UseCMap`; more are left out.
const MAX_CMAP_BASES: usize = 8;

/// The bytes a predefined `CMap` takes, roughly.
const CMAP_COST: usize = 1 << 16;

/// A font of a PDF file.
#[derive(Debug)]
pub struct PdfFont {
    name: String,
    writing_mode: WritingMode,
    kind: FontKind,
}

#[derive(Debug)]
enum FontKind {
    /// A font with one-byte codes, stored in fixed 256-entry tables for O(1) lookup.
    Simple {
        font: Option<Font>,
        codes: Box<[CharCode; 256]>,
        widths: Box<[f32; 256]>,
    },
    /// A non-embedded legacy CJK simple font (`/TrueType` or `/Type1`) whose strings carry
    /// 1-byte ASCII (`< 0x80`) and multi-byte legacy CJK codes (`GB18030`/`GBK`, `Big5`,
    /// `Shift-JIS`, or `EUC-KR`).
    LegacyCjkSimple {
        font: Option<Font>,
        encoding: TextEncoding,
        ascii: Vec<CharCode>,
        cjk_width: f32,
    },
    Composite(CompositeFont),
    Type3 {
        font: Type3Font,
        codes: Box<[CharCode; 256]>,
        widths: Box<[f32; 256]>,
    },
}

impl PdfFont {
    /// Returns the name the document gives the font, with any subset tag.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns whether text runs along the line or down the page.
    #[must_use]
    pub const fn writing_mode(&self) -> WritingMode {
        self.writing_mode
    }

    /// Returns the font program, embedded or a substitute.
    ///
    /// Type 3 fonts have none, and neither has a font for which no substitute was found.
    #[must_use]
    pub fn font(&self) -> Option<&Font> {
        match &self.kind {
            FontKind::Simple { font, .. } | FontKind::LegacyCjkSimple { font, .. } => font.as_ref(),
            FontKind::Composite(font) => font.font(),
            FontKind::Type3 { .. } => None,
        }
    }

    /// Returns whether content streams draw the glyphs.
    #[must_use]
    pub const fn is_type3(&self) -> bool {
        matches!(self.kind, FontKind::Type3 { .. })
    }

    /// Returns the glyph procedures of a Type 3 font.
    #[must_use]
    pub const fn type3(&self) -> Option<&Type3Font> {
        match &self.kind {
            FontKind::Type3 { font, .. } => Some(font),
            _ => None,
        }
    }

    /// Returns the horizontal advance width (in em) for a single-byte code from the 256-entry
    /// direct array cache, or `None` for composite fonts.
    #[must_use]
    pub fn single_byte_width(&self, code: u8) -> Option<f32> {
        match &self.kind {
            FontKind::Simple { widths, .. } | FontKind::Type3 { widths, .. } => {
                Some(widths[usize::from(code)])
            }
            FontKind::LegacyCjkSimple { ascii, .. } => {
                ascii.get(usize::from(code)).map(|c| c.width)
            }
            FontKind::Composite(_) => None,
        }
    }

    /// Splits a string shown with this font into its characters.
    pub fn decode<'a>(&'a self, text: &'a [u8]) -> impl Iterator<Item = CharCode> + 'a {
        let mut rest = text;
        iter::from_fn(move || {
            let first = *rest.first()?;
            let character = match &self.kind {
                FontKind::Simple { codes, .. } | FontKind::Type3 { codes, .. } => {
                    codes[usize::from(first)].clone()
                }
                FontKind::LegacyCjkSimple {
                    font,
                    encoding,
                    ascii,
                    cjk_width,
                } => decode_legacy_cjk_next(rest, font.as_ref(), *encoding, ascii, *cjk_width)?,
                FontKind::Composite(font) => font.next(rest),
            };
            rest = rest.get(character.len.max(1)..).unwrap_or_default();
            Some(character)
        })
    }

    /// Calls `visit` with each decoded character of `text`, borrowing cached [`CharCode`] entries
    /// directly and using lock-free 256-entry tables for single-byte and low-CID codes.
    ///
    /// `visit` must not call back into methods on the same [`PdfFont`] that acquire a write lock.
    pub fn for_each_code(&self, text: &[u8], mut visit: impl FnMut(&CharCode)) {
        match &self.kind {
            FontKind::Simple { codes, .. } | FontKind::Type3 { codes, .. } => {
                for &byte in text {
                    visit(&codes[usize::from(byte)]);
                }
            }
            FontKind::LegacyCjkSimple {
                font,
                encoding,
                ascii,
                cjk_width,
            } => {
                let mut rest = text;
                while let Some(character) =
                    decode_legacy_cjk_next(rest, font.as_ref(), *encoding, ascii, *cjk_width)
                {
                    let step = character.len.max(1);
                    visit(&character);
                    rest = rest.get(step..).unwrap_or_default();
                }
            }
            FontKind::Composite(font) => font.for_each_code(text, visit),
        }
    }
}

/// One character of a string: what to draw, how far to move, and what it says.
#[derive(Debug, Clone, PartialEq)]
pub struct CharCode {
    /// The character code.
    pub code: u32,
    /// The bytes the code takes in the string.
    pub len: usize,
    /// The glyph to draw, or `None` for nothing.
    ///
    /// For a Type 3 font it is the key of [`Type3Font::procedure`].
    pub glyph: Option<GlyphId>,
    /// The horizontal advance in em, that is, in units of the text size.
    pub width: f32,
    /// Where vertical text places the glyph; `None` in a horizontal font.
    pub vertical: Option<VerticalMetrics>,
    /// The horizontal scale for the glyph, which fits a substitute to the declared width.
    ///
    /// It is 1 for embedded fonts.
    pub scale_x: f32,
    /// What the character says, which may be nothing.
    pub text: CharText,
    /// Whether this is the one-byte code 32, to which word spacing applies.
    pub is_space: bool,
}

/// Measures of a glyph for vertical writing, in em.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalMetrics {
    /// How far text moves along the y axis. Negative numbers go down the page.
    pub advance: f32,
    /// Where the vertical origin lies, seen from the horizontal origin. It goes on the text
    /// position, so the glyph is drawn at the text position minus this.
    pub origin: Point,
}

/// The longest text in bytes that [`CharText`] stores in place.
const INLINE_TEXT: usize = 14;

/// The text of one character. Cheap to clone.
#[derive(Clone, Default)]
pub struct CharText(TextStorage);

#[derive(Clone)]
enum TextStorage {
    /// Fonts are shared by threads, which would compete for the count of an [`Arc`].
    Inline {
        len: u8,
        bytes: [u8; INLINE_TEXT],
    },
    Shared(Arc<str>),
}

impl Default for TextStorage {
    fn default() -> Self {
        Self::Inline {
            len: 0,
            bytes: [0; INLINE_TEXT],
        }
    }
}

impl CharText {
    /// Returns the text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            TextStorage::Inline { len, bytes } => bytes
                .get(..usize::from(*len))
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .unwrap_or_default(),
            TextStorage::Shared(text) => text,
        }
    }
}

impl From<&str> for CharText {
    fn from(text: &str) -> Self {
        let mut bytes = [0; INLINE_TEXT];
        Self(
            match (bytes.get_mut(..text.len()), u8::try_from(text.len())) {
                (Some(target), Ok(len)) => {
                    target.copy_from_slice(text.as_bytes());
                    TextStorage::Inline { len, bytes }
                }
                _ => TextStorage::Shared(text.into()),
            },
        )
    }
}

impl AsRef<str> for CharText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for CharText {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for CharText {}

impl fmt::Debug for CharText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// The glyphs of a Type 3 font, which are content streams.
#[derive(Debug)]
pub struct Type3Font {
    /// Maps glyph space to text space, where the text size is 1.
    pub matrix: Matrix,
    /// The resources of the glyph procedures; without them, those of the page apply.
    pub resources: Option<Dict>,
    /// The area of all glyphs in text space, if the font states a usable one.
    pub bounds: Option<Rect>,
    procedures: HashMap<GlyphId, Arc<Stream>>,
}

impl Type3Font {
    /// Returns the content stream that draws a glyph of [`CharCode::glyph`].
    #[must_use]
    pub fn procedure(&self, glyph: GlyphId) -> Option<Arc<Stream>> {
        self.procedures.get(&glyph).cloned()
    }
}

/// Loads a font, or takes it from the cache.
pub(super) fn load(scope: &Scope<'_>, object: &Object) -> Result<Arc<PdfFont>, ResourceError> {
    if scope.loader().skip_system_fonts() {
        if let Some(Cached::Font(font)) = scope.get_cached(Kind::Font, object) {
            return Ok(font);
        }
        return match scope.cached(Kind::FontNoSystem, object, build)? {
            Cached::Font(font) => Ok(font),
            _ => Err(WRONG_KIND),
        };
    }
    match scope.cached(Kind::Font, object, build)? {
        Cached::Font(font) => Ok(font),
        _ => Err(WRONG_KIND),
    }
}

fn build(scope: &Scope<'_>, object: &Object) -> Result<Loaded, ResourceError> {
    let dict = object.as_dict().ok_or(ResourceError::Missing("font"))?;
    let subtype = scope.get(dict, "Subtype");
    let (font, cost) = match subtype.as_name().map(|name| name.as_bytes()) {
        Some(b"Type3") => simple::load_type3(scope, dict),
        Some(b"Type0" | b"CIDFontType0" | b"CIDFontType2") => composite::load(scope, dict)?,
        // Damaged fonts may have a wrong or no subtype.
        _ if dict.contains_key("DescendantFonts") => composite::load(scope, dict)?,
        _ if dict.contains_key("CharProcs") => simple::load_type3(scope, dict),
        _ => simple::load(scope, dict),
    };
    Ok((Cached::Font(Arc::new(font)), cost))
}

fn base_font(scope: &Scope<'_>, dict: &Dict) -> String {
    let name = scope.get(dict, "BaseFont");
    name.as_name()
        .map(|name| name.to_text().into_owned())
        .unwrap_or_default()
}

/// Returns the raw (un-lossy) bytes of `/BaseFont`, falling back to `/FontDescriptor /FontName`.
fn raw_base_font(scope: &Scope<'_>, dict: &Dict) -> Vec<u8> {
    if let Some(name) = scope.get(dict, "BaseFont").as_name() {
        return name.as_bytes().to_vec();
    }
    if let Some(desc) = scope.get(dict, "FontDescriptor").as_dict()
        && let Some(name) = scope.get(desc, "FontName").as_name()
    {
        return name.as_bytes().to_vec();
    }
    Vec::new()
}

/// Classification of a non-embedded legacy CJK simple font.
struct LegacyCjkInfo {
    encoding: TextEncoding,
    language: &'static str,
    sample: char,
    decoded_name: String,
}

/// Detects non-embedded legacy CJK `/TrueType` or `/Type1` simple fonts whose `/BaseFont` uses
/// raw GBK/Big5/Shift-JIS/EUC-KR bytes or known CJK family names.
fn detect_legacy_cjk_simple_font(raw_base_font: &[u8]) -> Option<LegacyCjkInfo> {
    if raw_base_font.is_empty() {
        return None;
    }
    let stripped = strip_subset_tag(raw_base_font);
    if stripped.is_empty() {
        return None;
    }

    if let Ok(utf8) = std::str::from_utf8(stripped) {
        return detect_cjk_from_utf8_name(utf8);
    }

    // Raw non-UTF-8 bytes in `/BaseFont` (e.g. `/#CB#CE#CC#E5` = GBK "宋体" or
    // `/#B7#C2#CB#CE_GB2312` = GBK "仿宋_GB2312").
    let ascii_lower: String = stripped
        .iter()
        .filter(|b| b.is_ascii())
        .map(|&b| (b as char).to_ascii_lowercase())
        .collect();

    if ascii_lower.contains("gb2312")
        || ascii_lower.contains("gbk")
        || ascii_lower.contains("gb18030")
    {
        let decoded = try_decode_cjk_name(stripped, TextEncoding::Gb18030)?;
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Gb18030,
            language: "zh-CN",
            sample: '\u{7684}',
            decoded_name: decoded,
        });
    }
    if ascii_lower.contains("big5") || ascii_lower.contains("cns") {
        let decoded = try_decode_cjk_name(stripped, TextEncoding::Big5)?;
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Big5,
            language: "zh-TW",
            sample: '\u{7684}',
            decoded_name: decoded,
        });
    }
    if ascii_lower.contains("sjis")
        || ascii_lower.contains("jis")
        || ascii_lower.contains("gothic")
        || ascii_lower.contains("mincho")
    {
        let decoded = try_decode_cjk_name(stripped, TextEncoding::ShiftJis)?;
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::ShiftJis,
            language: "ja",
            sample: '\u{3042}',
            decoded_name: decoded,
        });
    }
    if ascii_lower.contains("batang")
        || ascii_lower.contains("gulim")
        || ascii_lower.contains("dotum")
        || ascii_lower.contains("euckr")
    {
        let decoded = try_decode_cjk_name(stripped, TextEncoding::EucKr)?;
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::EucKr,
            language: "ko",
            sample: '\u{ac00}',
            decoded_name: decoded,
        });
    }

    let sjis = try_decode_cjk_name(stripped, TextEncoding::ShiftJis);
    if let Some(decoded) = &sjis
        && (decoded
            .chars()
            .any(|c| matches!(c, '\u{3040}'..='\u{30FF}'))
            || decoded.contains("明朝")
            || decoded.contains("ゴシック"))
    {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::ShiftJis,
            language: "ja",
            sample: '\u{3042}',
            decoded_name: decoded.clone(),
        });
    }

    let euckr = try_decode_cjk_name(stripped, TextEncoding::EucKr);
    if let Some(decoded) = &euckr
        && decoded
            .chars()
            .any(|c| matches!(c, '\u{AC00}'..='\u{D7AF}'))
    {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::EucKr,
            language: "ko",
            sample: '\u{ac00}',
            decoded_name: decoded.clone(),
        });
    }

    let big5 = try_decode_cjk_name(stripped, TextEncoding::Big5);
    if let Some(decoded) = &big5
        && (decoded.contains("細明") || decoded.contains("標楷") || decoded.contains("正黑"))
    {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Big5,
            language: "zh-TW",
            sample: '\u{7684}',
            decoded_name: decoded.clone(),
        });
    }

    if let Some(decoded) = try_decode_cjk_name(stripped, TextEncoding::Gb18030) {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Gb18030,
            language: "zh-CN",
            sample: '\u{7684}',
            decoded_name: decoded,
        });
    }
    if let Some(decoded) = big5 {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Big5,
            language: "zh-TW",
            sample: '\u{7684}',
            decoded_name: decoded,
        });
    }
    if let Some(decoded) = sjis {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::ShiftJis,
            language: "ja",
            sample: '\u{3042}',
            decoded_name: decoded,
        });
    }
    if let Some(decoded) = euckr {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::EucKr,
            language: "ko",
            sample: '\u{ac00}',
            decoded_name: decoded,
        });
    }
    None
}

fn strip_subset_tag(bytes: &[u8]) -> &[u8] {
    if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(u8::is_ascii_uppercase) {
        &bytes[7..]
    } else {
        bytes
    }
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c,
        '\u{3000}'..='\u{30FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF00}'..='\u{FFEF}'
    )
}

fn try_decode_cjk_name(raw: &[u8], encoding: TextEncoding) -> Option<String> {
    let decoded = core_text::decode(raw, encoding);
    if decoded.contains('\u{FFFD}') {
        return None;
    }
    let mut has_cjk = false;
    for ch in decoded.chars() {
        if !ch.is_ascii() {
            if !is_cjk_char(ch) {
                return None;
            }
            has_cjk = true;
        }
    }
    has_cjk.then_some(decoded)
}

fn detect_cjk_from_utf8_name(name: &str) -> Option<LegacyCjkInfo> {
    let lower = name.to_ascii_lowercase();
    let gb_markers = [
        "_gb2312",
        "gb2312",
        "simsun",
        "nsimsun",
        "simhei",
        "fangsong",
        "kaiti",
        "stsong",
        "stfangsong",
        "stkaiti",
        "stheiti",
        "stzhongsong",
        "fzxbs",
        "fzss",
        "fzht",
        "fzkt",
        "fzfs",
        "fzxiao",
        "microsoftyahei",
        "msyh",
        "youyuan",
        "lishu",
        "dengxian",
    ];
    let gb_han = [
        "宋体",
        "新宋体",
        "黑体",
        "仿宋",
        "楷体",
        "微软雅黑",
        "隶书",
        "幼圆",
        "华文",
        "方正",
        "小标宋",
    ];
    if gb_markers.iter().any(|m| lower.contains(m)) || gb_han.iter().any(|m| name.contains(m)) {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Gb18030,
            language: "zh-CN",
            sample: '\u{7684}',
            decoded_name: name.to_owned(),
        });
    }

    let big5_markers = [
        "mingliu",
        "pmingliu",
        "dfkai",
        "biaukai",
        "microsoftjhenghei",
        "msjh",
        "big5",
    ];
    let big5_han = ["細明體", "新細明體", "標楷體", "微軟正黑體"];
    if big5_markers.iter().any(|m| lower.contains(m)) || big5_han.iter().any(|m| name.contains(m)) {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::Big5,
            language: "zh-TW",
            sample: '\u{7684}',
            decoded_name: name.to_owned(),
        });
    }

    let jp_markers = [
        "ms-gothic",
        "ms-mincho",
        "ms-pgothic",
        "ms-pmincho",
        "msgothic",
        "msmincho",
        "mspgothic",
        "mspmincho",
        "yugothic",
        "yumincho",
        "meiryo",
        "hiragino",
        "kozgopro",
        "kozminpro",
        "ryumin",
        "gothicbbb",
    ];
    let jp_han = ["明朝", "ゴシック", "メイリオ"];
    if jp_markers.iter().any(|m| lower.contains(m)) || jp_han.iter().any(|m| name.contains(m)) {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::ShiftJis,
            language: "ja",
            sample: '\u{3042}',
            decoded_name: name.to_owned(),
        });
    }

    let kr_markers = [
        "batang",
        "dotum",
        "gulim",
        "gungsuh",
        "malgun",
        "hymyeongjo",
        "hygothic",
    ];
    let kr_hangul = ["바탕", "돋움", "굴림", "궁서", "맑은"];
    if kr_markers.iter().any(|m| lower.contains(m)) || kr_hangul.iter().any(|m| name.contains(m)) {
        return Some(LegacyCjkInfo {
            encoding: TextEncoding::EucKr,
            language: "ko",
            sample: '\u{ac00}',
            decoded_name: name.to_owned(),
        });
    }

    None
}

fn legacy_cjk_char_len(bytes: &[u8], encoding: TextEncoding) -> usize {
    let first = bytes.first().copied().unwrap_or(0);
    let second = bytes.get(1).copied().unwrap_or(0);
    let len = match encoding {
        TextEncoding::ShiftJis if matches!(first, 0x81..=0x9f | 0xe0..=0xfc) => 2,
        TextEncoding::Gb18030 if first >= 0x81 && second.is_ascii_digit() => 4,
        TextEncoding::Gb18030 | TextEncoding::Big5 | TextEncoding::EucKr if first >= 0x81 => 2,
        _ => 1,
    };
    len.min(bytes.len())
}

fn decode_legacy_cjk_next(
    rest: &[u8],
    font: Option<&Font>,
    encoding: TextEncoding,
    ascii: &[CharCode],
    cjk_width: f32,
) -> Option<CharCode> {
    let first = *rest.first()?;
    if first < 0x80 {
        return ascii.get(usize::from(first)).cloned();
    }
    let len = legacy_cjk_char_len(rest, encoding);
    let slice = rest.get(..len)?;
    let code = slice
        .iter()
        .fold(0_u32, |acc, &byte| (acc << 8) | u32::from(byte));
    let decoded = core_text::decode(slice, encoding);
    let ch = decoded.chars().next().filter(|&c| c != '\u{fffd}');
    let text = ch
        .map(|c| {
            let mut buf = [0_u8; 4];
            CharText::from(c.encode_utf8(&mut buf) as &str)
        })
        .unwrap_or_default();
    let is_blank = text.as_str().trim().is_empty();
    let glyph = ch
        .and_then(|c| font?.glyph_for_char(c).filter(|&g| g != GlyphId::NOTDEF))
        .or((!is_blank && font.is_some()).then_some(GlyphId::NOTDEF));
    let width = if len == 1 && encoding == TextEncoding::ShiftJis && (0xA1..=0xDF).contains(&first)
    {
        0.5
    } else {
        cjk_width
    };
    let scale_x = match font {
        Some(font) => fit(font, glyph, width),
        None => 1.0,
    };
    Some(CharCode {
        code,
        len,
        glyph,
        width,
        vertical: None,
        scale_x,
        text,
        is_space: false,
    })
}

/// Loads the `ToUnicode` `CMap` of a font.
fn to_unicode(scope: &Scope<'_>, dict: &Dict) -> Option<Arc<CMap>> {
    let object = dict.get("ToUnicode")?;
    match scope.resolve(object) {
        Object::Stream(_) => match load_cmap(scope, object) {
            Ok(cmap) => Some(cmap),
            Err(error) => {
                scope.warn(format!("ToUnicode of a font: {error}"));
                None
            }
        },
        Object::Name(name) => match name.to_text().as_ref() {
            "Identity-H" | "Identity" => {
                Some(Arc::new(CMap::identity_unicode(WritingMode::Horizontal)))
            }
            "Identity-V" => Some(Arc::new(CMap::identity_unicode(WritingMode::Vertical))),
            _ => None,
        },
        _ => None,
    }
}

/// Loads a `CMap` from a stream, or by the name of a predefined one.
fn load_cmap(scope: &Scope<'_>, object: &Object) -> Result<Arc<CMap>, ResourceError> {
    let resolved = scope.resolve(object);
    // The cache knows predefined CMaps by their names, wherever the names come from.
    let object = if resolved.as_name().is_some() {
        &resolved
    } else {
        object
    };
    match scope.cached(Kind::CMap, object, build_cmap)? {
        Cached::CMap(cmap) => Ok(cmap),
        _ => Err(WRONG_KIND),
    }
}

fn build_cmap(scope: &Scope<'_>, object: &Object) -> Result<Loaded, ResourceError> {
    let source = scope.loader().cmaps();
    let (cmap, cost) = match object {
        Object::Name(name) => {
            let cmap = CMap::predefined(&name.to_text(), source)
                .map_err(|_| ResourceError::Missing("predefined CMap"))?;
            (cmap, CMAP_COST)
        }
        Object::Stream(stream) => {
            let data = scope.stream_bytes(stream);
            let cmap = CMap::parse(&data, source).map_err(|_| ResourceError::Invalid("CMap"))?;
            let cmap = match read_base(scope, &stream.dict) {
                Some(base) => cmap.with_base(CMap::clone(&base)),
                None => cmap,
            };
            (cmap, data.len().saturating_mul(2))
        }
        _ => return Err(ResourceError::Missing("CMap")),
    };
    for warning in cmap.warnings() {
        scope.warn(format!("CMap: {warning}"));
    }
    Ok((Cached::CMap(Arc::new(cmap)), cost))
}

/// Loads the `CMap` that another one builds on.
fn read_base(scope: &Scope<'_>, dict: &Dict) -> Option<Arc<CMap>> {
    let base = dict.get("UseCMap")?;
    if scope.depth() > MAX_CMAP_BASES {
        return None;
    }
    match load_cmap(scope, base) {
        Ok(base) => Some(base),
        Err(error) => {
            scope.warn(format!("base of a CMap: {error}"));
            None
        }
    }
}

/// Picks the first text that says something to a reader, or else the first at all.
fn best_text(candidates: impl IntoIterator<Item = Option<String>>) -> CharText {
    let mut second_best = None;
    let mut has_replacement = false;
    for text in candidates.into_iter().flatten() {
        if is_readable(&text) {
            return normalize_readable_text(&text);
        }
        if second_best.is_none() && !text.chars().all(|c| matches!(c, '\0' | '\u{fffd}')) {
            second_best = Some(text);
        } else if text.contains('\u{fffd}') {
            has_replacement = true;
        }
    }
    if let Some(text) = second_best {
        text.as_str().into()
    } else if has_replacement {
        "\u{fffd}".into()
    } else {
        CharText::default()
    }
}

/// Whether a character is readable whitespace that `/ToUnicode` tables sometimes emit for spaces
/// (notably Apple Quartz `PDFContext` mapping space glyphs to U+0009 TAB).
const fn is_readable_whitespace(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r' | '\u{00a0}')
}

/// Normalizes readable whitespace characters (`\t`, `\n`, `\r`, `\u{00a0}`) to ASCII spaces.
fn normalize_readable_text(text: &str) -> CharText {
    if text == "\r\n" {
        return " ".into();
    }
    if text.chars().any(is_readable_whitespace) {
        let normalized: String = text
            .chars()
            .map(|ch| if is_readable_whitespace(ch) { ' ' } else { ch })
            .collect();
        normalized.as_str().into()
    } else {
        text.into()
    }
}

/// Whether text has readable characters (including tab, line feed, carriage return, and no-break
/// space) rather than only control characters, private-use code points, or signs of a failed
/// conversion.
fn is_readable(text: &str) -> bool {
    text.chars().any(|character| {
        (is_readable_whitespace(character) || !character.is_control())
            && !matches!(
                character,
                '\u{fffd}'
                    | '\u{e000}'..='\u{f8ff}'
                    | '\u{f0000}'..='\u{ffffd}'
                    | '\u{100000}'..='\u{10fffd}'
            )
    })
}

/// Returns how much to stretch the glyph of a substitute, so that it fills the declared width.
fn fit(font: &Font, glyph: Option<GlyphId>, width: f32) -> f32 {
    /// Beyond this factor, the declared width is more likely to be wrong than the glyph.
    const MAX_SCALE: f32 = 4.0;
    let own = glyph.map_or(0.0, |glyph| font.advance(glyph, WritingMode::Horizontal));
    if own > 0.0 && width > 0.0 {
        (width / own).clamp(1.0 / MAX_SCALE, MAX_SCALE)
    } else {
        1.0
    }
}

#[cfg(test)]
mod testing {
    //! A small TrueType font for the tests of this module.

    /// Platform ID, encoding ID, and `(code, glyph_id)` pairs for a test cmap subtable.
    pub(crate) type CmapSubtable<'a> = (u16, u16, &'a [(u16, u16)]);

    /// Builds a font whose glyphs are squares. Glyph `n` is `n * 100` units of 1000 wide.
    ///
    /// `cmaps` lists the subtables as platform, encoding, and pairs of code and glyph.
    pub(crate) fn truetype(glyphs: u16, cmaps: &[CmapSubtable<'_>]) -> Vec<u8> {
        let words = |values: &[i32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|value| (*value as u16).to_be_bytes())
                .collect()
        };
        let mut glyph = words(&[1, 0, 0, 500, 500, 3, 0]);
        glyph.extend([1; 4]);
        glyph.extend(words(&[0, 500, 0, -500, 0, 0, 500, 0]));
        let mut head = words(&[1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000]);
        head.extend([0; 16]);
        head.extend(words(&[0, 0, 500, 500, 0, 8, 2, 0, 0]));
        let count = i32::from(glyphs);
        let mut hhea = words(&[1, 0, 800, -200, 0, 1000, 0, 0, 500, 1, 0, 0, 0, 0, 0, 0, 0]);
        hhea.extend(words(&[count]));
        let maxp = words(&[1, 0, count, 4, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        let hmtx = (0..count).flat_map(|n| words(&[n * 100, 0])).collect();
        let glyf = glyph.repeat(usize::from(glyphs));
        let half = glyph.len() as i32 / 2;
        let loca = (0..=count).flat_map(|n| words(&[n * half])).collect();

        let mut directory = words(&[0, cmaps.len() as i32]);
        let mut tables = Vec::new();
        for (platform, encoding, pairs) in cmaps {
            let offset = (4 + cmaps.len() * 8 + tables.len()) as i32;
            directory.extend(words(&[
                i32::from(*platform),
                i32::from(*encoding),
                0,
                offset,
            ]));
            // Format 6 covers one range of codes, so the gaps lead to glyph 0.
            let first = pairs.iter().map(|(code, _)| *code).min().unwrap_or(0);
            let last = pairs.iter().map(|(code, _)| *code).max().unwrap_or(0);
            let entries = (first..=last).map(|code| {
                let pair = pairs.iter().find(|(other, _)| *other == code);
                i32::from(pair.map_or(0, |(_, glyph)| *glyph))
            });
            let entries: Vec<i32> = entries.collect();
            let len = entries.len() as i32;
            tables.extend(words(&[6, 10 + len * 2, 0, i32::from(first), len]));
            tables.extend(words(&entries));
        }
        directory.extend(tables);

        let parts: [(&[u8; 4], Vec<u8>); 7] = [
            (b"cmap", directory),
            (b"glyf", glyf),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
        ];
        let mut file = words(&[1, 0, 7, 64, 2, 48]);
        let mut offset = 12 + parts.len() * 16;
        for (tag, data) in &parts {
            file.extend(*tag);
            file.extend([0; 4]);
            file.extend((offset as u32).to_be_bytes());
            file.extend((data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in parts {
            file.extend(&data);
            file.resize(file.len().next_multiple_of(4), 0);
        }
        file
    }
}

#[cfg(test)]
mod tests {
    use super::super::loader::testing::{loader, object};
    use super::*;

    #[test]
    fn texts_of_any_length() {
        for text in ["", "a", "ffi", "exactly 14 byt", "more than fourteen bytes"] {
            let stored = CharText::from(text);
            assert_eq!(stored.as_ref(), text);
            assert_eq!(stored.clone(), stored);
        }
        assert_eq!(CharText::default().as_str(), "");
    }

    #[test]
    fn unreadable_text_is_the_second_choice() {
        let best = |texts: &[&str]| {
            let texts = texts.iter().map(|text| Some((*text).to_owned()));
            best_text(texts.chain([None])).as_str().to_owned()
        };
        assert_eq!(best(&["\u{f041}", "A"]), "A");
        assert_eq!(best(&["\0", "\u{f041}"]), "\u{f041}");
        assert_eq!(best(&["\u{fffd}", "A"]), "A");
        assert_eq!(best(&["\u{fffd}", ""]), "\u{fffd}");
        assert_eq!(best(&["\0", ""]), "");
        assert_eq!(best(&["B", "A"]), "B");
        assert_eq!(best(&["\x07", "A"]), "A");
    }

    #[test]
    fn readable_whitespace_from_to_unicode_maps_to_space() {
        let best = |texts: &[&str]| {
            let texts = texts.iter().map(|text| Some((*text).to_owned()));
            best_text(texts.chain([None])).as_str().to_owned()
        };
        // Apple Quartz PDFContext emits U+0009 (TAB) in /ToUnicode for spaces whose raw code is
        // '%', '$', or '&'; it must normalize to ' ' instead of falling back to the raw byte.
        assert_eq!(best(&["\t", "%"]), " ");
        assert_eq!(best(&["\n", "$"]), " ");
        assert_eq!(best(&["\r", "&"]), " ");
        assert_eq!(best(&["\r\n", "&"]), " ");
        assert_eq!(best(&["\u{00a0}", "%"]), " ");
        assert_eq!(best(&["a\tb", "%"]), "a b");
        assert!(is_readable("\t"));
        assert!(is_readable("\n"));
        assert!(is_readable("\r"));
        assert!(is_readable("\u{00a0}"));
        assert!(!is_readable("\x07"));
        assert!(!is_readable("\0"));
    }

    #[test]
    fn things_that_are_no_fonts() {
        let loader = loader();
        assert!(loader.font(&Object::Null).is_err());
        assert!(loader.font(&object("<< /Subtype /Type0 >>")).is_err());
        // Without any font to draw with, widths and text still work.
        let font = loader.font(&object("<< >>")).expect("a font");
        assert!(font.font().is_none());
        assert_eq!(font.decode(b"A").count(), 1);
    }

    #[test]
    fn windows_office_and_linux_aliases_resolve_from_bundled_without_system_fonts() {
        use crate::resource::{Loader, LoaderOptions};
        use crate::syntax::File;

        // Bundled-only FontLibrary (no `.with_system_fonts()`): EVERY standard/Office/Linux alias
        // must still resolve to a bundled Base35 font with zero OS font discovery.
        let bundled_loader = Loader::new(File::empty(), LoaderOptions::default());
        let aliases = [
            "Arial",
            "ArialMT",
            "Arial-BoldMT",
            "Arial-ItalicMT",
            "Arial-BoldItalicMT",
            "ABCDEF+Arial,Bold",
            "TimesNewRoman",
            "TimesNewRomanPSMT",
            "TimesNewRomanPS-BoldMT",
            "CourierNew",
            "CourierNewPSMT",
            "Calibri",
            "Calibri-Bold",
            "Cambria",
            "Cambria-Italic",
            "Verdana",
            "Georgia",
            "Tahoma",
            "TrebuchetMS",
            "Helvetica",
            "Symbol",
            "ZapfDingbats",
            "LiberationSans",
            "LiberationSerif-Bold",
            "LiberationMono",
            "DejaVuSans",
            "DejaVuSerif",
            "DejaVuSansMono",
            "NimbusSans-Regular",
            "NimbusRoman-Bold",
            "NimbusMonoPS-Regular",
        ];
        for name in aliases {
            let dict = object(&format!(
                "<< /Type /Font /Subtype /TrueType /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
            ));
            let font = bundled_loader
                .font(&dict)
                .unwrap_or_else(|err| panic!("failed to load alias {name}: {err}"));
            assert!(
                font.font().is_some(),
                "alias {name} must resolve to a bundled Base35 font without OS font lookup"
            );
            let ch = font.decode(b"A").next().expect("decoded A");
            assert_eq!(
                font.single_byte_width(b'A'),
                Some(ch.width),
                "256-entry width cache must match decoded width for {name}"
            );
        }

        // `skip_system_fonts(true)` decodes text and widths without requiring any font program
        // when `/Widths` and `/Encoding` are stated.
        let skip_loader = bundled_loader.with_skip_system_fonts(true);
        let custom_dict = object(
            "<< /Type /Font /Subtype /TrueType /BaseFont /ExoticUninstalledCorpFont \
                /Encoding /WinAnsiEncoding /FirstChar 65 /LastChar 66 /Widths [720 680] >>",
        );
        let custom = skip_loader
            .font(&custom_dict)
            .expect("loads without system fonts");
        assert!(custom.font().is_none());
        assert_eq!(custom.single_byte_width(b'A'), Some(0.72));
        assert_eq!(custom.single_byte_width(b'B'), Some(0.68));
    }
}
