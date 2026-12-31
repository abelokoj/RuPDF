//! Fonts with one-byte codes: Type 1, multiple master, TrueType, and Type 3
//! (ISO 32000-2, 9.6).

use std::collections::HashMap;
use std::iter;

use rupdf_core::{Matrix, Point, Rect};
use rupdf_font::encoding::{
    BaseEncoding, Encoding, glyph_name_to_unicode, glyph_name_to_unicode_lenient,
    unicode_to_glyph_name, zapf_dingbats_name_to_unicode,
};
use rupdf_font::{CmapTable, Font, GlyphId, WritingMode, standard_font_name};

use super::super::loader::Scope;
use super::program::{Descriptor, Program, bundled_alias_standard14};
use super::{
    CharCode, FontKind, PdfFont, Type3Font, base_font, best_text, detect_legacy_cjk_simple_font,
    fit, is_readable, normalize_readable_text, raw_base_font, to_unicode,
};
use crate::content::{Operation, OperationParser};
use crate::syntax::{Dict, Object, Stream};

/// The width in em of characters for which nothing states one.
const DEFAULT_WIDTH: f32 = 0.5;

/// The matrix of Type 3 fonts whose own one is unusable: 1000 units per em, as in Type 1 fonts.
const DEFAULT_MATRIX: Matrix = Matrix::new(0.001, 0.0, 0.0, 0.001, 0.0, 0.0);

/// Loads a Type 1, multiple master, or TrueType font, and returns what it costs to keep.
pub(super) fn load(scope: &Scope<'_>, dict: &Dict) -> (PdfFont, usize) {
    let name = base_font(scope, dict);
    let descriptor = Descriptor::read(scope, dict);
    let to_unicode = to_unicode(scope, dict);
    let widths = Widths::read(scope, dict);

    // Detect non-embedded legacy CJK `/TrueType` or `/Type1` simple fonts without `/ToUnicode`
    // (absent or `/WinAnsiEncoding`) whose `/BaseFont` uses raw GBK/Big5/Shift-JIS/EUC-KR bytes
    // or a known CJK family name.
    if descriptor.program.is_none() && to_unicode.is_none() {
        let enc_obj = scope.get(dict, "Encoding");
        let is_plain_or_winansi = enc_obj.is_null()
            || enc_obj
                .as_name()
                .is_some_and(|enc_name| enc_name == "WinAnsiEncoding");
        if is_plain_or_winansi
            && let Some(cjk) = detect_legacy_cjk_simple_font(&raw_base_font(scope, dict))
        {
            let font = (!scope.loader().skip_system_fonts())
                .then(|| {
                    descriptor.substitute(scope, &cjk.decoded_name, cjk.sample, Some(cjk.language))
                })
                .flatten();
            let cjk_width = descriptor
                .missing_width
                .filter(|&w| w > 0.0)
                .map_or(1.0, |w| w / 1000.0);
            let ascii: Vec<CharCode> = (0..0x80_u8)
                .map(|code| {
                    let ch = char::from(code);
                    let glyph = font
                        .as_ref()
                        .and_then(|f| f.glyph_for_char(ch).filter(|&g| g != GlyphId::NOTDEF))
                        .or((!ch.is_whitespace() && !ch.is_control() && font.is_some())
                            .then_some(GlyphId::NOTDEF));
                    let own_width = || {
                        let advance =
                            |g| font.as_ref().map(|f| f.advance(g, WritingMode::Horizontal));
                        glyph.and_then(advance)
                    };
                    let width = widths.get(code).or_else(own_width).unwrap_or(DEFAULT_WIDTH);
                    let mut buf = [0_u8; 4];
                    let text = if ch.is_control() {
                        super::CharText::default()
                    } else {
                        super::CharText::from(ch.encode_utf8(&mut buf) as &str)
                    };
                    CharCode {
                        code: code.into(),
                        len: 1,
                        glyph,
                        width,
                        vertical: None,
                        scale_x: match &font {
                            Some(f) => fit(f, glyph, width),
                            None => 1.0,
                        },
                        text,
                        is_space: code == b' ',
                    }
                })
                .collect();
            let cost = descriptor.cost() + ascii.len() * size_of::<CharCode>();
            return (
                PdfFont {
                    name: cjk.decoded_name,
                    writing_mode: WritingMode::Horizontal,
                    kind: FontKind::LegacyCjkSimple {
                        font,
                        encoding: cjk.encoding,
                        ascii,
                        cjk_width,
                    },
                },
                cost,
            );
        }
    }

    let standard = standard_font_name(&name);
    let pictures = match standard {
        Some("Symbol") => Some(BaseEncoding::Symbol),
        Some("ZapfDingbats") => Some(BaseEncoding::ZapfDingbats),
        _ => None,
    };
    let is_embedded = descriptor.program.is_some();
    let base = if is_embedded {
        None
    } else {
        Some(pictures.unwrap_or(BaseEncoding::Standard))
    };
    let (encoding, has_encoding) = read_encoding(scope, dict, base);

    let finder = match &descriptor.program {
        Some(program) if program.has_named_glyphs() => Finder::Named {
            font: &program.font,
            built_in: program.built_in_glyphs(),
        },
        Some(Program { font, .. }) => Finder::TrueType {
            font,
            is_symbolic: descriptor.is_symbolic(),
            has_encoding,
        },
        None => {
            if scope.loader().skip_system_fonts() {
                let alias = standard.or_else(|| bundled_alias_standard14(&name, false, false));
                let metrics_suffice = (widths.is_stated() || alias.is_none())
                    && (to_unicode.is_some() || has_encoding || alias.is_some());
                Finder::Substitute(if metrics_suffice {
                    None
                } else {
                    alias.and_then(|s| scope.loader().fonts().standard14_without_system(s))
                })
            } else {
                Finder::Substitute(descriptor.substitute(scope, &name, 'a', None))
            }
        }
    };
    let font = finder.font();
    // Per ISO 32000-2 Tables 111 & 122, when `/Widths` is stated and a `/FontDescriptor` exists,
    // an omitted `/MissingWidth` defaults to 0 for codes outside `[FirstChar, LastChar]`.
    let missing_width = descriptor
        .missing_width
        .or(descriptor.has_descriptor.then_some(0.0))
        .map(|width| width / 1000.0);
    let codes = (0..=u8::MAX).map(|code| {
        let glyph_name = encoding.name(code);
        let stated = to_unicode
            .as_ref()
            .and_then(|cmap| cmap.unicode(code.into()));
        let found = finder.glyph(code, glyph_name, stated.as_deref());
        let text = match stated {
            Some(text) if is_readable(&text) => normalize_readable_text(&text),
            mut stated => match encoding.unicode(code) {
                Some(enc_text) if is_readable(&enc_text) => enc_text.as_str().into(),
                mut from_encoding => {
                    let font_glyph_name = found.and_then(|glyph| font?.glyph_name(glyph));
                    let agl = font_glyph_name
                        .as_deref()
                        .and_then(glyph_name_to_unicode)
                        .filter(|text| !text.chars().all(|c| matches!(c, '\0' | '\u{fffd}')));
                    match agl {
                        Some(agl_text) if is_readable(&agl_text) => agl_text.as_str().into(),
                        Some(agl_pua) if stated.is_none() => {
                            // ISO 32000-2 9.10.2: preserve explicit Adobe Glyph List 2.0 code
                            // points (including Corporate Use Area symbols such as `braceleftmid`
                            // -> U+F8F2 and `braceleftbt` -> U+F8F3) unless the font's own cmap
                            // gives a readable character, instead of guessing WinAnsi.
                            let cmap_char = found
                                .and_then(|glyph| font?.char_for_glyph(glyph))
                                .map(String::from);
                            match cmap_char.as_deref() {
                                Some(text) if is_readable(text) => text.into(),
                                _ => agl_pua.as_str().into(),
                            }
                        }
                        _ => {
                            let mut step = 0_u8;
                            let candidates = iter::from_fn(|| {
                                let next = match step {
                                    0 => Some(stated.take()),
                                    1 => Some(from_encoding.take()),
                                    2 => Some(
                                        font_glyph_name
                                            .as_deref()
                                            .and_then(glyph_name_to_unicode_lenient)
                                            .map(std::borrow::Cow::into_owned),
                                    ),
                                    3 => Some(
                                        found
                                            .and_then(|glyph| font?.char_for_glyph(glyph))
                                            .map(String::from),
                                    ),
                                    // Subset fonts without names mostly keep the codes of the
                                    // original text.
                                    4 => {
                                        Some(BaseEncoding::WinAnsi.unicode(code).filter(|_| {
                                            is_embedded && (0x20..0x7f).contains(&code)
                                        }))
                                    }
                                    _ => None,
                                };
                                step = step.saturating_add(1);
                                next
                            });
                            best_text(candidates)
                        }
                    }
                }
            },
        };
        let is_blank = glyph_name.is_none() && !is_embedded
            || glyph_name == Some(".notdef")
            || text.as_str().trim().is_empty();
        let glyph = found.or((!is_blank && font.is_some()).then_some(GlyphId::NOTDEF));
        let own_width = || {
            let advance = |glyph| font.map(|font| font.advance(glyph, WritingMode::Horizontal));
            glyph.and_then(advance)
        };
        let width = widths
            .get(code)
            .or(missing_width.filter(|_| widths.is_stated()))
            .or_else(own_width)
            .unwrap_or(DEFAULT_WIDTH);
        CharCode {
            code: code.into(),
            len: 1,
            glyph,
            width,
            vertical: None,
            scale_x: match font {
                Some(font) if !is_embedded => fit(font, glyph, width),
                _ => 1.0,
            },
            text,
            is_space: code == b' ',
        }
    });
    let codes: Box<[CharCode; 256]> = codes
        .collect::<Vec<_>>()
        .try_into()
        .expect("0..=255 yields exactly 256 entries");
    let widths_256: Box<[f32; 256]> = Box::new(std::array::from_fn(|i| codes[i].width));
    let cost = descriptor.cost() + 256 * (size_of::<CharCode>() + size_of::<f32>());
    let kind = FontKind::Simple {
        font: font.cloned(),
        codes,
        widths: widths_256,
    };
    let font = PdfFont {
        name,
        writing_mode: WritingMode::Horizontal,
        kind,
    };
    (font, cost)
}

/// Loads a font whose glyphs are content streams, and returns what it costs to keep.
pub(super) fn load_type3(scope: &Scope<'_>, dict: &Dict) -> (PdfFont, usize) {
    let matrix = scope
        .matrix(dict, "FontMatrix")
        .filter(|matrix| matrix.invert().is_some())
        .unwrap_or_else(|| {
            scope.warn("a Type 3 font has no usable matrix");
            DEFAULT_MATRIX
        });
    let descriptor = Descriptor::read(scope, dict);
    let (encoding, _) = read_encoding(scope, dict, None);
    let to_unicode = to_unicode(scope, dict);
    let widths = Widths::read(scope, dict);
    let streams = scope.get(dict, "CharProcs");
    let mut procedures = HashMap::new();
    let mut codes = Vec::with_capacity(256);
    for code in 0..=u8::MAX {
        let name = encoding.name(code);
        let stream = name.and_then(|name| match scope.get(streams.as_dict()?, name) {
            Object::Stream(stream) => Some(stream),
            _ => None,
        });
        let key = GlyphId(code.into());
        let glyph = stream.as_ref().map(|stream| {
            procedures.insert(key, std::sync::Arc::clone(stream));
            key
        });
        // Widths are in glyph space here, unlike in other fonts; fall back to `d0`/`d1` or
        // `MissingWidth` when `code` lies outside `Widths`.
        let glyph_advance = widths
            .raw(code)
            .map(|wx| Point::new(wx, 0.0))
            .or_else(|| {
                stream
                    .as_deref()
                    .and_then(|proc_stream| type3_stream_width(scope, proc_stream))
            })
            .or_else(|| descriptor.missing_width.map(|wx| Point::new(wx, 0.0)))
            .unwrap_or_default();
        let stated = to_unicode
            .as_ref()
            .and_then(|cmap| cmap.unicode(code.into()));
        let text = match stated {
            Some(text) if is_readable(&text) => normalize_readable_text(&text),
            stated => {
                let resolved = best_text([
                    stated,
                    encoding.unicode(code),
                    name.and_then(glyph_name_to_unicode_lenient)
                        .map(std::borrow::Cow::into_owned),
                    name.and_then(|name| type3_code_glyph_text(name, code)),
                    BaseEncoding::WinAnsi
                        .unicode(code)
                        .filter(|_| name.is_none() && (0x20..0x7f).contains(&code)),
                ]);
                if resolved.as_str().is_empty()
                    && name.is_some_and(|n| n != ".notdef")
                    && stream.is_some()
                {
                    "\u{FFFD}".into()
                } else {
                    resolved
                }
            }
        };
        codes.push(CharCode {
            code: code.into(),
            len: 1,
            glyph,
            width: matrix.transform_vector(glyph_advance).x,
            vertical: None,
            scale_x: 1.0,
            text,
            is_space: code == b' ',
        });
    }
    let bounds = scope
        .array(dict, "FontBBox")
        .map(|[x0, y0, x1, y1]| Rect::new(x0, y0, x1, y1))
        .map(|bounds| matrix.transform_rect(bounds))
        .filter(|bounds| !bounds.is_empty());
    let codes: Box<[CharCode; 256]> = codes
        .try_into()
        .expect("0..=255 yields exactly 256 entries");
    let widths_256: Box<[f32; 256]> = Box::new(std::array::from_fn(|i| codes[i].width));
    let cost = descriptor.cost() + 256 * (size_of::<CharCode>() + size_of::<f32>());
    let font = Type3Font {
        matrix,
        resources: scope.get(dict, "Resources").as_dict().cloned(),
        bounds,
        procedures,
    };
    let name = base_font(scope, dict);
    let font = PdfFont {
        name,
        writing_mode: WritingMode::Horizontal,
        kind: FontKind::Type3 {
            font,
            codes,
            widths: widths_256,
        },
    };
    (font, cost)
}

/// Maps pdfTeX/dvips code-indexed Type 3 glyph names such as `a224` or `c65` whose decimal
/// number matches `code` to their Windows-1252 / Latin-1 character.
fn type3_code_glyph_text(name: &str, code: u8) -> Option<String> {
    let digits = name
        .strip_prefix('a')
        .or_else(|| name.strip_prefix('c'))
        .or_else(|| name.strip_prefix('C'))?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parsed: u8 = digits.parse().ok()?;
    (parsed == code && code >= 0x20)
        .then(|| BaseEncoding::Windows1252.unicode(code))
        .flatten()
}

/// Reads the glyph-space advance declared by `d0` or `d1` at the start of a Type 3 glyph stream.
fn type3_stream_width(scope: &Scope<'_>, stream: &Stream) -> Option<Point> {
    let bytes = scope.stream_bytes(stream);
    for operation in OperationParser::new(&bytes, 8).take(8) {
        match operation {
            Operation::GlyphWidth(advance) | Operation::GlyphShape { advance, .. } => {
                return Some(advance);
            }
            _ => {}
        }
    }
    None
}

/// The `Widths` array, in em (or glyph space for Type 3).
struct Widths {
    first: i64,
    values: Option<Vec<f32>>,
}

impl Widths {
    fn read(scope: &Scope<'_>, dict: &Dict) -> Self {
        Self {
            first: scope.int(dict, "FirstChar").unwrap_or(0),
            values: scope.numbers(dict, "Widths"),
        }
    }

    const fn is_stated(&self) -> bool {
        self.values.is_some()
    }

    fn raw(&self, code: u8) -> Option<f32> {
        let index = i64::from(code).checked_sub(self.first)?;
        self.values
            .as_ref()?
            .get(usize::try_from(index).ok()?)
            .copied()
    }

    fn get(&self, code: u8) -> Option<f32> {
        self.raw(code).map(|width| width / 1000.0)
    }
}

/// Reads the encoding of a font, and whether the font has one of its own.
///
/// `base` is what applies where the font names no base encoding.
fn read_encoding(scope: &Scope<'_>, dict: &Dict, base: Option<BaseEncoding>) -> (Encoding, bool) {
    let named = |object: &Object| {
        let name = object.as_name()?;
        BaseEncoding::from_pdf_name(&name.to_text())
    };
    // The names in pictorial fonts belong to their own encodings only.
    let is_pictorial = matches!(
        base,
        Some(BaseEncoding::Symbol | BaseEncoding::ZapfDingbats)
    );
    let pick = |named: Option<BaseEncoding>| if is_pictorial { base } else { named.or(base) };
    let value = scope.get(dict, "Encoding");
    let Some(details) = value.as_dict() else {
        let named = named(&value);
        return (Encoding::new(pick(named)), named.is_some());
    };
    let named = named(&scope.get(details, "BaseEncoding"));
    let mut encoding = Encoding::new(pick(named));
    let differences = scope.get(details, "Differences");
    let mut code = 0_i64;
    for item in differences.as_array().unwrap_or_default() {
        match scope.resolve(item) {
            Object::Name(name) => {
                if let Ok(code) = u8::try_from(code) {
                    encoding.set_difference(code, &name.to_text());
                }
                code = code.saturating_add(1);
            }
            other => code = other.as_int().unwrap_or(code),
        }
    }
    (encoding, true)
}

/// Finds the glyph for a character code.
enum Finder<'a> {
    /// In fonts whose glyphs have names.
    Named {
        font: &'a Font,
        built_in: Vec<Option<GlyphId>>,
    },
    /// In an embedded TrueType font, by its character maps.
    TrueType {
        font: &'a Font,
        is_symbolic: bool,
        has_encoding: bool,
    },
    /// In a font that is not the real one, so that only the meaning of a character counts.
    Substitute(Option<Font>),
}

impl Finder<'_> {
    fn font(&self) -> Option<&Font> {
        match self {
            Self::Named { font, .. } | Self::TrueType { font, .. } => Some(font),
            Self::Substitute(font) => font.as_ref(),
        }
    }

    fn glyph(&self, code: u8, name: Option<&str>, stated_unicode: Option<&str>) -> Option<GlyphId> {
        if name == Some(".notdef") {
            return None;
        }
        match self {
            Self::Named { font, built_in } => name
                .and_then(|name| {
                    font.glyph_for_name(name)
                        .or_else(|| glyph_by_other_name(font, name))
                        .or_else(|| glyph_by_meaning(font, name))
                })
                .or_else(|| *built_in.get(usize::from(code))?),
            Self::TrueType {
                font,
                is_symbolic,
                has_encoding,
            } => truetype_glyph(
                font,
                code,
                name,
                stated_unicode,
                *is_symbolic,
                *has_encoding,
            ),
            Self::Substitute(font) => {
                let font = font.as_ref()?;
                name.and_then(|name| {
                    glyph_by_meaning(font, name).or_else(|| font.glyph_for_name(name))
                })
                .or_else(|| {
                    stated_unicode
                        .and_then(single_char)
                        .and_then(|c| font.glyph_for_char(c))
                })
            }
        }
    }
}

/// Finds a glyph by the usual name of its character, such as `space` for `uni0020`.
fn glyph_by_other_name(font: &Font, name: &str) -> Option<GlyphId> {
    let character = single_char(&glyph_name_to_unicode_lenient(name)?)?;
    let usual = unicode_to_glyph_name(character).filter(|usual| *usual != name);
    usual
        .and_then(|usual| font.glyph_for_name(usual))
        .or_else(|| font.glyph_for_name(&format!("uni{:04X}", u32::from(character))))
}

fn glyph_by_meaning(font: &Font, name: &str) -> Option<GlyphId> {
    let glyph = |text: &str| font.glyph_for_char(single_char(text)?);
    glyph_name_to_unicode_lenient(name)
        .as_deref()
        .and_then(glyph)
        .or_else(|| {
            zapf_dingbats_name_to_unicode(name)
                .as_deref()
                .and_then(glyph)
        })
}

/// Returns the only character of a text.
fn single_char(text: &str) -> Option<char> {
    let mut characters = text.chars();
    characters.next().filter(|_| characters.next().is_none())
}

/// Applies the rules for TrueType fonts (ISO 32000-2, 9.6.5.4), extended for fonts whose flags,
/// encoding, and character maps do not fit together.
fn truetype_glyph(
    font: &Font,
    code: u8,
    name: Option<&str>,
    stated_unicode: Option<&str>,
    is_symbolic: bool,
    has_encoding: bool,
) -> Option<GlyphId> {
    const UNICODE: [CmapTable; 3] = [
        CmapTable::WindowsUnicodeFull,
        CmapTable::WindowsUnicode,
        CmapTable::Unicode,
    ];
    let non_notdef = |glyph: Option<GlyphId>| glyph.filter(|&g| g != GlyphId::NOTDEF);
    let in_unicode = |character: char| {
        let code_point = u32::from(character);
        UNICODE
            .into_iter()
            .find_map(|table| non_notdef(font.cmap_glyph(table, code_point)))
    };
    let by_stated = || {
        let character = stated_unicode
            .and_then(single_char)
            .filter(|&c| !c.is_control() && c != char::REPLACEMENT_CHARACTER)?;
        in_unicode(character)
    };
    let raw = u32::from(code);
    if is_symbolic && let Some(glyph) = non_notdef(font.cmap_glyph(CmapTable::WindowsSymbol, raw)) {
        return Some(glyph);
    }

    if has_encoding {
        let effective_name =
            name.or_else(|| BaseEncoding::Standard.name(code).filter(|_| !is_symbolic));
        let by_name = effective_name.and_then(|name| {
            let character = glyph_name_to_unicode_lenient(name).and_then(|text| single_char(&text));
            character
                .and_then(in_unicode)
                .or_else(|| non_notdef(font.glyph_for_name(name)))
                .or_else(|| non_notdef(glyph_by_other_name(font, name)))
                .or_else(|| {
                    let mac_code = BaseEncoding::MacOsRoman.code_for_name(name)?;
                    non_notdef(font.cmap_glyph(CmapTable::MacRoman, mac_code.into()))
                })
        });
        if let Some(glyph) = by_name.or_else(by_stated) {
            return Some(glyph);
        }
    } else {
        // Without `/Encoding`, symbolic and subset TrueType fonts (including Arabic/RTL subsets)
        // select glyphs via `(3,0)`/`(1,0)`, `/ToUnicode` Unicode codepoints, or direct subset GIDs
        // before falling back to synthesized `StandardEncoding` Latin names.
        if let Some(glyph) = non_notdef(font.cmap_glyph(CmapTable::WindowsSymbol, raw))
            .or_else(by_stated)
            .or_else(|| non_notdef(font.cmap_glyph(CmapTable::MacRoman, raw)))
            .or_else(|| {
                UNICODE
                    .into_iter()
                    .find_map(|table| non_notdef(font.cmap_glyph(table, raw)))
            })
        {
            return Some(glyph);
        }
        if !is_symbolic
            && stated_unicode.is_none()
            && let Some(std_name) = BaseEncoding::Standard.name(code)
            && let Some(glyph) = glyph_name_to_unicode_lenient(std_name)
                .and_then(|text| single_char(&text))
                .and_then(in_unicode)
                .or_else(|| non_notdef(font.glyph_for_name(std_name)))
        {
            return Some(glyph);
        }
        if raw > 0 && raw < font.glyph_count() {
            return Some(GlyphId(raw));
        }
    }

    let by_code = || {
        [CmapTable::WindowsSymbol, CmapTable::MacRoman]
            .into_iter()
            .chain(UNICODE)
            .find_map(|table| non_notdef(font.cmap_glyph(table, raw)))
    };
    let has_no_map = || {
        let mut tables = [CmapTable::WindowsSymbol, CmapTable::MacRoman]
            .into_iter()
            .chain(UNICODE);
        !tables.any(|table| font.has_cmap(table))
    };
    by_code().or_else(|| (raw < font.glyph_count() && has_no_map()).then_some(GlyphId(raw)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rupdf_font::FontLibrary;
    use rupdf_font::cmap::NoCMaps;

    use super::super::super::loader::testing::{loader, loader_with, object, stream};
    use super::super::super::{Loader, LoaderOptions};
    use super::super::testing::truetype;
    use super::*;
    use crate::syntax::File;

    /// Loads a font with this TrueType program and these further entries.
    fn embedded(program: &[u8], flags: u32, entries: &str) -> Arc<PdfFont> {
        let file = Object::Stream(stream("<< >>", program));
        let (loader, [file]) = loader_with([file]);
        let font = object(&format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /ABCDEF+Test {entries} \
             /FontDescriptor << /Flags {flags} /FontFile2 {file} /MissingWidth 250 >> >>"
        ));
        loader.font(&font).expect("a font")
    }

    fn glyphs(font: &PdfFont, text: &[u8]) -> Vec<Option<u32>> {
        let glyph = |character: CharCode| character.glyph.map(|glyph| glyph.0);
        font.decode(text).map(glyph).collect()
    }

    fn text(font: &PdfFont, codes: &[u8]) -> String {
        font.decode(codes)
            .map(|character| character.text.as_str().to_owned())
            .collect()
    }

    #[test]
    fn unicode_maps_go_by_glyph_names() {
        let program = truetype(4, &[(3, 1, &[(0x41, 1), (0x42, 2), (0x20ac, 3)])]);
        let entries = "/Encoding << /BaseEncoding /WinAnsiEncoding /Differences [1 /B] >> \
                       /FirstChar 65 /Widths [600]";
        let font = embedded(&program, 32, entries);
        assert_eq!(glyphs(&font, b"A\x01\x80"), [Some(1), Some(2), Some(3)]);
        assert_eq!(text(&font, b"A\x01\x80"), "AB\u{20ac}");
        let widths: Vec<f32> = font
            .decode(b"AB")
            .map(|character| character.width)
            .collect();
        assert_eq!(widths, [0.6, 0.25]);
        assert!(font.decode(b" ").all(|character| character.is_space));
        assert!(font.decode(b"A").all(|character| character.scale_x == 1.0));
    }

    #[test]
    fn symbolic_fonts_go_by_code() {
        let program = truetype(3, &[(3, 0, &[(0xf041, 2)])]);
        let font = embedded(&program, 4, "/Encoding /WinAnsiEncoding");
        assert_eq!(glyphs(&font, b"A"), [Some(2)]);
        let program = truetype(3, &[(1, 0, &[(1, 1), (2, 2)])]);
        let font = embedded(&program, 4, "");
        assert_eq!(glyphs(&font, &[1, 2]), [Some(1), Some(2)]);
    }

    #[test]
    fn mac_maps_go_by_name_too() {
        // The right single quote is 0x92 in Windows and 0xD5 on the Mac.
        let program = truetype(2, &[(1, 0, &[(0xd5, 1)])]);
        let font = embedded(&program, 32, "/Encoding /WinAnsiEncoding");
        assert_eq!(glyphs(&font, &[0x92]), [Some(1)]);
    }

    #[test]
    fn to_unicode_comes_first_unless_it_is_useless() {
        let program = truetype(3, &[(3, 1, &[(0x41, 1), (0x42, 2)])]);
        let cmap = b"1 begincodespacerange <00> <ff> endcodespacerange \
                     2 beginbfchar <41> <00660069> <42> <fffd> endbfchar";
        let file = Object::Stream(stream("<< >>", &program));
        let cmap = Object::Stream(stream("<< >>", cmap));
        let (loader, [file, cmap]) = loader_with([file, cmap]);
        let font = object(&format!(
            "<< /Subtype /TrueType /Encoding /WinAnsiEncoding /ToUnicode {cmap} \
             /FontDescriptor << /Flags 32 /FontFile2 {file} >> >>"
        ));
        let font = loader.font(&font).expect("a font");
        assert_eq!(text(&font, b"AB"), "fiB");
    }

    #[test]
    fn substitutes_are_fitted_to_the_declared_widths() {
        let program = truetype(4, &[(3, 1, &[(0x61, 2), (0x62, 3)])]);
        let fonts = FontLibrary::new();
        fonts.add(Font::from_bytes(program.into(), 0).expect("a font"));
        let options = LoaderOptions {
            fonts: Arc::new(fonts),
            cmaps: Arc::new(NoCMaps),
        };
        let loader = Loader::new(File::empty(), options);
        let font =
            object("<< /Subtype /Type1 /BaseFont /Unheard /FirstChar 97 /Widths [400 300] >>");
        let font = loader.font(&font).expect("a font");
        let fitted: Vec<_> = font
            .decode(b"ab")
            .map(|character| (character.glyph, character.scale_x))
            .collect();
        assert_eq!(fitted, [(Some(GlyphId(2)), 2.0), (Some(GlyphId(3)), 1.0)]);
    }

    #[test]
    fn standard_fonts_have_their_own_encodings() {
        let font = object("<< /Subtype /Type1 /BaseFont /Symbol /Encoding /WinAnsiEncoding >>");
        let font = loader().font(&font).expect("a font");
        assert_eq!(text(&font, b"a"), "\u{3b1}");
    }

    #[test]
    fn type3_fonts() {
        let glyph = Object::Stream(stream("<< >>", b"0 0 1 1 re f"));
        let (loader, [glyph]) = loader_with([glyph]);
        let font = object(&format!(
            "<< /Subtype /Type3 /FontMatrix [0.01 0 0 0.01 0 0] /FontBBox [0 0 50 100] \
             /CharProcs << /square {glyph} /A {glyph} >> /Resources << /Font << >> >> \
             /Encoding << /Differences [65 /A 97 /square /absent] >> \
             /FirstChar 97 /Widths [75] >>"
        ));
        let font = loader.font(&font).expect("a font");
        assert!(font.is_type3() && font.font().is_none());
        let characters: Vec<CharCode> = font.decode(b"abA").collect();
        assert!((characters[0].width - 0.75).abs() < 1e-6);
        assert_eq!(characters[1].glyph, None);
        assert_eq!(characters[2].text.as_str(), "A");
        let type3 = font.type3().expect("a Type 3 font");
        assert!(type3.resources.is_some());
        let bounds = type3.bounds.expect("bounds");
        assert!((bounds.x1 - 0.5).abs() < 1e-6 && (bounds.y1 - 1.0).abs() < 1e-6);
        let glyph = characters[0].glyph.expect("a glyph");
        assert!(type3.procedure(glyph).is_some());
        assert!(type3.procedure(GlyphId(98)).is_none());
    }

    #[test]
    fn type3_space_and_d0_d1_widths_follow_iso_word_spacing_rules() {
        let space_proc = Object::Stream(stream("<< >>", b"40 0 d0"));
        let letter_proc = Object::Stream(stream("<< >>", b"60 0 0 0 50 80 d1 0 0 50 80 re f"));
        let (loader, [space_proc, letter_proc]) = loader_with([space_proc, letter_proc]);
        let font = object(&format!(
            "<< /Subtype /Type3 /FontMatrix [0.01 0 0 0.01 0 0] \
             /CharProcs << /sp {space_proc} /A {letter_proc} /nbsp {space_proc} >> \
             /Encoding << /Differences [33 /nbsp 65 /A] >> \
             /FirstChar 65 /Widths [60] >>"
        ));
        let font = loader.font(&font).expect("Type 3 font");
        // Byte 0x20 is outside `/Differences` and `/Widths`, yet resolves to `" "` with `is_space`.
        // Byte 33 (`/nbsp`) maps to U+00A0, gets `d0` width `40 * 0.01 = 0.4`, and `is_space == false`.
        let chars: Vec<CharCode> = font.decode(b" !A").collect();
        assert_eq!(chars[0].text.as_str(), " ");
        assert!(chars[0].is_space);
        assert!((chars[0].width - 0.0).abs() < 1e-6);

        assert!(!chars[1].is_space);
        assert!((chars[1].width - 0.4).abs() < 1e-6);

        assert_eq!(chars[2].text.as_str(), "A");
        assert!(!chars[2].is_space);
        assert!((chars[2].width - 0.6).abs() < 1e-6);
    }

    #[test]
    fn arabic_truetype_without_encoding_uses_to_unicode_and_subset_gid() {
        // Glyph 1 = U+0627 (Arabic Alef), Glyph 2 = U+0644 (Arabic Lam), Glyph 3 = Lam-Alef ligature (no single-char cmap entry).
        let program = truetype(4, &[(3, 1, &[(0x0627, 1), (0x0644, 2)])]);
        let cmap = b"1 begincodespacerange <00> <ff> endcodespacerange \
                     3 beginbfchar <c7> <0627> <e1> <0644> <03> <06440627> endbfchar";
        let file = Object::Stream(stream("<< >>", &program));
        let cmap = Object::Stream(stream("<< >>", cmap));
        let (loader, [file, cmap]) = loader_with([file, cmap]);
        let font = object(&format!(
            "<< /Subtype /TrueType /ToUnicode {cmap} \
             /FontDescriptor << /Flags 32 /FontFile2 {file} >> >>"
        ));
        let font = loader.font(&font).expect("Arabic TrueType font");
        assert_eq!(
            glyphs(&font, &[0xc7, 0xe1, 0x03]),
            [Some(1), Some(2), Some(3)]
        );
        assert_eq!(
            text(&font, &[0xc7, 0xe1, 0x03]),
            "\u{0627}\u{0644}\u{0644}\u{0627}"
        );
    }

    #[test]
    fn type3_custom_non_agl_glyph_names_emit_replacement_char_instead_of_winansi() {
        let sq = Object::Stream(stream("<< >>", b"60 0 0 0 50 50 d1 0 0 50 50 re S"));
        let tri = Object::Stream(stream(
            "<< >>",
            b"60 0 0 0 50 50 d1 0 0 m 50 0 l 25 50 l b*",
        ));
        let (loader, [sq, tri]) = loader_with([sq, tri]);
        let font = object(&format!(
            "<< /Subtype /Type3 /FontMatrix [0.01 0 0 0.01 0 0] \
             /CharProcs << /square {sq} /triangle {tri} >> \
             /Encoding << /Differences [97 /square /triangle] >> \
             /FirstChar 97 /Widths [60 60] >>"
        ));
        let font = loader.font(&font).expect("Type 3 font");
        // Bytes 97 ('a' -> /square) and 98 ('b' -> /triangle) must emit U+FFFD, while byte 32
        // (unmapped space) still emits " ".
        let decoded: Vec<CharCode> = font.decode(b"ab a").collect();
        assert_eq!(decoded[0].text.as_str(), "\u{FFFD}");
        assert_eq!(decoded[1].text.as_str(), "\u{FFFD}");
        assert_eq!(decoded[2].text.as_str(), " ");
        assert!(decoded[2].is_space);
        assert_eq!(decoded[3].text.as_str(), "\u{FFFD}");
    }

    #[test]
    fn legacy_cjk_simple_truetype_font_decodes_raw_gbk_basefont_and_multibyte_text() {
        // Synthetic TrueType fallback font containing U+7684 ('的'), U+76EE ('目'), U+5F55 ('录'),
        // and ASCII space (0x20).
        let program = truetype(
            5,
            &[(3, 1, &[(0x0020, 1), (0x7684, 2), (0x76ee, 3), (0x5f55, 4)])],
        );
        let fonts = FontLibrary::new();
        fonts.add(Font::from_bytes(program.into(), 0).expect("a font"));
        let loader = Loader::new(
            File::empty(),
            LoaderOptions {
                fonts: Arc::new(fonts),
                cmaps: Arc::new(NoCMaps),
            },
        );

        // Modeled directly on XiaoBiaoSong.pdf: non-embedded /Subtype /TrueType with raw GBK
        // /BaseFont `/#CB#CE#CC#E5` ("宋体"), /Encoding /WinAnsiEncoding, /Widths [500] for
        // space, /MissingWidth 1000, no /ToUnicode, and 2-byte GBK content `<C4BF20>` ("目 ").
        let songti = object(
            "<< /Type /Font /Subtype /TrueType /BaseFont /#CB#CE#CC#E5 \
             /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 32 /Widths [500] \
             /FontDescriptor << /Type /FontDescriptor /FontName /#CB#CE#CC#E5 /MissingWidth 1000 >> >>",
        );
        let font = loader.font(&songti).expect("legacy GBK font");
        assert_eq!(font.name(), "宋体");

        let chars: Vec<CharCode> = font.decode(&[0xC4, 0xBF, 0x20]).collect();
        assert_eq!(chars.len(), 2);
        assert_eq!(chars[0].text.as_str(), "目");
        assert_eq!(chars[0].len, 2);
        assert_eq!(chars[0].glyph, Some(GlyphId(3)));
        assert!((chars[0].width - 1.0).abs() < 1e-6);
        assert_eq!(chars[1].text.as_str(), " ");
        assert_eq!(chars[1].len, 1);
        assert!(chars[1].is_space);
        assert!((chars[1].width - 0.5).abs() < 1e-6);

        // Also verify raw GBK with _GB2312 suffix (`/#B7#C2#CB#CE_GB2312` = "仿宋_GB2312") and
        // ASCII CJK font name (`SimSun`).
        let fangsong = object(
            "<< /Type /Font /Subtype /TrueType /BaseFont /#B7#C2#CB#CE_GB2312 \
             /Encoding /WinAnsiEncoding >>",
        );
        let fs_font = loader.font(&fangsong).expect("fangsong font");
        assert_eq!(fs_font.name(), "仿宋_GB2312");
        assert_eq!(text(&fs_font, &[0xC2, 0xBC, 0x20]), "录 ");

        let simsun = object("<< /Type /Font /Subtype /TrueType /BaseFont /SimSun >>");
        let ss_font = loader.font(&simsun).expect("SimSun font");
        assert_eq!(text(&ss_font, &[0xC4, 0xBF]), "目");
    }

    #[test]
    fn lazy_text_fallback_preserves_precedence_across_all_sources() {
        // Glyph 1 -> 'Z' (0x5A) in font cmap; glyph 2 has no cmap entry.
        let program = truetype(3, &[(3, 1, &[(0x005A, 1)])]);
        let cmap = b"1 begincodespacerange <00> <ff> endcodespacerange \
                     3 beginbfchar <41> <0007> <42> <0007> <43> <0058> endbfchar";
        let file = Object::Stream(stream("<< >>", &program));
        let cmap = Object::Stream(stream("<< >>", cmap));
        let (loader, [file, cmap]) = loader_with([file, cmap]);
        // Code 0x41 ('A'): unreadable ToUnicode (U+0007), WinAnsi encoding gives "A" (readable).
        // Code 0x42 ('B'): unreadable ToUnicode (U+0007), Differences maps to /.notdef so
        // encoding.unicode is None and found is None, embedded WinAnsi fallback gives "B".
        // Code 0x43 ('C'): readable ToUnicode gives "X".
        // Code 0x01: no ToUnicode, no encoding name, direct glyph 1 in cmap gives 'Z' via
        // font.char_for_glyph.
        let font = object(&format!(
            "<< /Subtype /TrueType /ToUnicode {cmap} \
             /Encoding << /BaseEncoding /WinAnsiEncoding /Differences [66 /.notdef] >> \
             /FontDescriptor << /Flags 32 /FontFile2 {file} >> >>"
        ));
        let font = loader.font(&font).expect("font");
        assert_eq!(text(&font, &[0x41, 0x42, 0x43]), "ABX");

        // Embedded symbolic font without /Encoding: code 1 resolves via (3,0) 0xF001 to glyph 1
        // and maps to 'Z' via the lazy font.char_for_glyph fallback when encoding.unicode is None.
        let sym_program = truetype(3, &[(3, 0, &[(0xf001, 1)]), (3, 1, &[(0x005A, 1)])]);
        let sym = embedded(&sym_program, 4, "");
        assert_eq!(text(&sym, &[0x01]), "Z");
    }

    #[test]
    fn omitted_missing_width_in_font_descriptor_defaults_to_zero_outside_widths() {
        let program = truetype(4, &[(3, 1, &[(0x0020, 1), (0x0041, 2)])]);
        let file = Object::Stream(stream("<< >>", &program));
        let (loader, [file]) = loader_with([file]);
        // Code 2 is `< FirstChar` (3) while `/FontDescriptor` omits `/MissingWidth`.
        let font = object(&format!(
            "<< /Type /Font /Subtype /TrueType /BaseFont /Test \
             /FirstChar 3 /LastChar 65 /Widths [{} 600] \
             /Encoding << /BaseEncoding /WinAnsiEncoding /Differences [2 /uni0020] >> \
             /FontDescriptor << /Flags 32 /FontFile2 {file} >> >>",
            "500 ".repeat(62),
        ));
        let font = loader.font(&font).expect("font");
        let widths: Vec<f32> = font.decode(&[2, 65]).map(|c| c.width).collect();
        assert!((widths[0] - 0.0).abs() < 1e-6, "got {widths:?}");
        assert!((widths[1] - 0.6).abs() < 1e-6, "got {widths:?}");
    }

    #[test]
    fn embedded_type1_agl_pua_glyph_names_preserve_agl_code_points() {
        let mut type1 = Vec::new();
        type1.extend_from_slice(
            b"%!PS-AdobeFont-1.0: MathTest\n\
              /FontName /MathTest def\n\
              /FontMatrix [0.001 0 0 0.001 0 0] readonly def\n\
              /FontBBox {0 0 500 500} readonly def\n\
              /Encoding 256 array\n0 1 255 {1 index exch /.notdef put} for\n\
              dup 58 /braceleftbt put\ndup 60 /braceleftmid put\n\
              dup 65 /uni20ac put\nreadonly def\n\
              currentfile eexec\n\
              dup /Private 4 dict dup begin\n/lenIV -1 def\n\
              2 index /CharStrings 4 dict dup begin\n",
        );
        // Unencrypted charstring: `0 50 hsbw endchar` -> `[139, 189, 13, 14]`.
        let cs = [139_u8, 189, 13, 14];
        for name in [".notdef", "braceleftbt", "braceleftmid", "uni20ac"] {
            type1.extend_from_slice(format!("/{name} {} -| ", cs.len()).as_bytes());
            type1.extend_from_slice(&cs);
            type1.extend_from_slice(b" |-\n");
        }
        type1.extend_from_slice(b"end\nend\nreadonly put\nmark currentfile closefile\n");

        let file = Object::Stream(stream("<< >>", &type1));
        let (loader, [file]) = loader_with([file]);
        let font = object(&format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /MathTest \
             /FontDescriptor << /Flags 4 /FontFile {file} >> >>"
        ));
        let font = loader.font(&font).expect("Type1 font");
        assert_eq!(text(&font, b"<:A"), "\u{F8F2}\u{F8F3}\u{20AC}");
    }

    #[test]
    fn type3_code_indexed_names_and_unmapped_ascii_codes_decode_cleanly() {
        let proc_stream = Object::Stream(stream("<< >>", b"60 0 0 0 50 50 d1 0 0 50 50 re f"));
        let (loader, [proc_stream]) = loader_with([proc_stream]);

        // pdfTeX-style `/a<N>` Type 3 bitmap font (French diacritics & Latin-1).
        let pdftex = object(&format!(
            "<< /Subtype /Type3 /FontMatrix [0.01 0 0 0.01 0 0] \
             /CharProcs << /a16 {proc_stream} /a49 {proc_stream} /a65 {proc_stream} \
             /a224 {proc_stream} /a225 {proc_stream} >> \
             /Encoding << /Differences [16 /a16 49 /a49 65 /a65 224 /a224 225 /a225] >> \
             /FirstChar 16 /Widths [60] >>"
        ));
        let pdftex = loader.font(&pdftex).expect("pdfTeX Type 3 font");
        assert_eq!(
            text(&pdftex, &[16, 49, 65, 224, 225]),
            "\u{FFFD}1A\u{00E0}\u{00E1}"
        );

        // Cairo-style Type 3 font where ASCII `'9'` (57) is absent from `/Differences` and `/CharProcs`.
        let cairo = object(&format!(
            "<< /Subtype /Type3 /FontMatrix [0.01 0 0 0.01 0 0] \
             /CharProcs << /uni0035 {proc_stream} /uni0030 {proc_stream} /uni0033 {proc_stream} >> \
             /Encoding << /Differences [48 /uni0030 51 /uni0033 53 /uni0035] >> \
             /FirstChar 48 /Widths [60 0 0 60 0 60 0 0 0 0] >>"
        ));
        let cairo = loader.font(&cairo).expect("Cairo Type 3 font");
        assert_eq!(text(&cairo, b"5039"), "5039");
    }

    #[test]
    fn standalone_feff_to_unicode_mapping_is_preserved() {
        let program = truetype(2, &[(1, 0, &[(1, 1)])]);
        let cmap = b"1 begincodespacerange <00> <ff> endcodespacerange \
                     1 beginbfchar <01> <feff> endbfchar";
        let file = Object::Stream(stream("<< >>", &program));
        let cmap = Object::Stream(stream("<< >>", cmap));
        let (loader, [file, cmap]) = loader_with([file, cmap]);
        let font = object(&format!(
            "<< /Subtype /TrueType /ToUnicode {cmap} \
             /FontDescriptor << /Flags 6 /FontFile2 {file} >> >>"
        ));
        let font = loader.font(&font).expect("TrueType font");
        assert_eq!(text(&font, &[0x01]), "\u{FEFF}");
    }

    #[test]
    fn apple_to_unicode_whitespace_codes_decode_as_spaces_instead_of_raw_symbols() {
        // Reproduces Apple Quartz PDFContext subset fonts whose /ToUnicode maps raw symbol codes
        // ('%', '$', '&', '*') to TAB (0009), LF (000A), CR (000D), and NBSP (00A0).
        let program = truetype(8, &[(3, 1, &[(0x0020, 1), (0x0057, 2), (0x0042, 3)])]);
        let cmap = b"1 begincodespacerange <00> <ff> endcodespacerange \
                     6 beginbfchar \
                     <25> <0009> \
                     <24> <000A> \
                     <26> <000D> \
                     <2A> <00A0> \
                     <57> <0057> \
                     <42> <0042> \
                     endbfchar";
        let file = Object::Stream(stream("<< >>", &program));
        let cmap = Object::Stream(stream("<< >>", cmap));
        let (loader, [file, cmap]) = loader_with([file, cmap]);
        let font = object(&format!(
            "<< /Subtype /TrueType /ToUnicode {cmap} \
             /FontDescriptor << /Flags 32 /FontFile2 {file} >> >>"
        ));
        let font = loader.font(&font).expect("TrueType font");
        assert_eq!(text(&font, b"W%B$W&B*W"), "W B W B W");
    }
}
