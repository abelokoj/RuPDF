//! Font programs: those embedded in the file, and substitutes for those that are not.

use rupdf_font::type1::Type1Font;
use rupdf_font::{FallbackQuery, Font, FontFormat, GlyphId, SyntheticStyle};

use super::super::loader::Scope;
use crate::syntax::Dict;

/// Flags of a font descriptor (ISO 32000-2, table 121).
mod flags {
    pub(super) const FIXED_PITCH: i64 = 1;
    pub(super) const SERIF: i64 = 1 << 1;
    pub(super) const SYMBOLIC: i64 = 1 << 2;
    pub(super) const NONSYMBOLIC: i64 = 1 << 5;
    pub(super) const ITALIC: i64 = 1 << 6;
    pub(super) const FORCE_BOLD: i64 = 1 << 18;
}

/// Vertical stems from this many thousandths of an em on look bold.
const BOLD_STEMS: f32 = 120.0;

/// A font descriptor with the program it embeds.
#[derive(Default)]
pub(super) struct Descriptor {
    pub(super) program: Option<Program>,
    /// Whether the font dictionary carried a `FontDescriptor` dictionary.
    pub(super) has_descriptor: bool,
    /// The width of characters without one, in thousandths of an em.
    pub(super) missing_width: Option<f32>,
    flags: i64,
    weight: Option<f32>,
    stem: Option<f32>,
    angle: f32,
}

/// An embedded font program.
pub(super) struct Program {
    pub(super) font: Font,
    /// The bytes of the font file.
    size: usize,
    /// A Type 1 font once more, for the encoding it has built in.
    type1: Option<Type1Font>,
}

impl Descriptor {
    /// Reads the descriptor of a font dictionary. A missing one says nothing.
    pub(super) fn read(scope: &Scope<'_>, font: &Dict) -> Self {
        let descriptor = scope.get(font, "FontDescriptor");
        let Some(dict) = descriptor.as_dict() else {
            return Self::default();
        };
        Self {
            program: read_program(scope, dict),
            has_descriptor: true,
            missing_width: scope.number(dict, "MissingWidth"),
            flags: scope.int(dict, "Flags").unwrap_or(0),
            weight: scope.number(dict, "FontWeight"),
            stem: scope.number(dict, "StemV"),
            angle: scope.number(dict, "ItalicAngle").unwrap_or(0.0),
        }
    }

    /// Whether the font has characters outside the standard Latin set.
    pub(super) const fn is_symbolic(&self) -> bool {
        self.flags & flags::SYMBOLIC != 0 && self.flags & flags::NONSYMBOLIC == 0
    }

    /// The memory the program takes.
    pub(super) fn cost(&self) -> usize {
        self.program.as_ref().map_or(0, |program| program.size)
    }

    /// Finds a font to use in place of one that is not embedded.
    ///
    /// `sample` is a character that the text is likely to have, and `language` tells apart the
    /// regional forms of Chinese characters.
    pub(super) fn substitute(
        &self,
        scope: &Scope<'_>,
        name: &str,
        sample: char,
        language: Option<&str>,
    ) -> Option<Font> {
        let fonts = scope.loader().fonts();
        // Multiple master instances have their design coordinates in the name: Myriad_400_600.
        let name = match name.split_once('_') {
            Some((family, rest)) if rest.starts_with(|c: char| c.is_ascii_digit()) => family,
            _ => name,
        };
        let words = name.to_ascii_lowercase();
        let is_bold = self.flags & flags::FORCE_BOLD != 0
            || words.contains("bold")
            || words.contains("black")
            || words.contains("heavy")
            || self.stem.is_some_and(|stem| stem >= BOLD_STEMS);
        let is_italic = self.flags & flags::ITALIC != 0
            || self.angle != 0.0
            || words.contains("italic")
            || words.contains("oblique");
        let query = FallbackQuery {
            script: None,
            language: language.map(str::to_owned),
            weight: match self.weight {
                Some(weight) if (1.0..=1000.0).contains(&weight) => weight as u16,
                _ if is_bold => 700,
                _ => 400,
            },
            italic: is_italic,
            serif: self.flags & flags::SERIF != 0 || words.contains("times"),
            monospace: self.flags & flags::FIXED_PITCH != 0 || words.contains("courier"),
        };
        let family = match (query.monospace, query.serif) {
            (true, _) => "Courier",
            (false, true) => "Times",
            (false, false) => "Helvetica",
        };
        let style = match (query.weight >= 600, is_italic) {
            (true, true) => ",BoldItalic",
            (true, false) => ",Bold",
            (false, true) => ",Italic",
            (false, false) => "",
        };
        let has_sample = |font: &Font| language.is_none() || font.glyph_for_char(sample).is_some();
        let allow_system = !scope.loader().skip_system_fonts();
        let alias_tier = bundled_alias_tier(name, query.weight >= 600, is_italic);

        // 1. Honor caller-added fonts, custom AssetSource fonts, and exact standard-14 bundled
        //    names FIRST without touching host system fonts.
        // 2. Tier 1 (true Base14 PDF/PS/URW/Liberation equivalents: Arial, TimesNewRoman,
        //    CourierNew, Symbol, ZapfDingbats, Nimbus*, Liberation*) resolve directly to bundled
        //    Base35 fonts without OS font discovery.
        // 3. When `allow_system` is true (drawing & PDF output), consult installed host fonts
        //    BEFORE Tier 2 Office look-alikes so installed Calibri, Cambria, Verdana, Georgia,
        //    Segoe UI, Tahoma, Consolas, etc. keep their authentic shapes and metrics (V-09).
        // 4. Tier 2 Office/system look-alikes resolve from bundled Base35 when `allow_system` is
        //    false (fast text extraction) or the host lacks that family.
        let font = (!name.is_empty())
            .then(|| fonts.find_without_system(name, &query))
            .flatten()
            .filter(has_sample)
            .or_else(|| {
                matches!(alias_tier, Some(AliasTier::Base14Exact(_)))
                    .then(|| alias_tier.map(AliasTier::std_name))
                    .flatten()
                    .and_then(|std_name| fonts.standard14_without_system(std_name))
                    .filter(has_sample)
            })
            .or_else(|| {
                (allow_system && !name.is_empty())
                    .then(|| fonts.find(name, &query))
                    .flatten()
                    .filter(has_sample)
            })
            .or_else(|| {
                alias_tier
                    .map(AliasTier::std_name)
                    .and_then(|std_name| fonts.standard14_without_system(std_name))
                    .filter(has_sample)
            })
            .or_else(|| {
                fonts
                    .standard14_without_system(&format!("{family}{style}"))
                    .filter(has_sample)
            })
            .or_else(|| {
                if allow_system {
                    fonts.fallback(sample, &query)
                } else {
                    fonts.fallback_without_system(sample, &query)
                }
            })?;
        let style = SyntheticStyle {
            embolden: if query.weight >= 600 && !font.is_bold() {
                SyntheticStyle::BOLD_STRENGTH
            } else {
                0.0
            },
            slant: if is_italic && !font.is_italic() {
                SyntheticStyle::ITALIC_SLANT
            } else {
                0.0
            },
        };
        Some(if style == SyntheticStyle::default() {
            font
        } else {
            font.with_synthetic(style)
        })
    }
}

/// Priority tier for bundled Base35 standard-14 aliases (V-09).
#[derive(Clone, Copy)]
enum AliasTier {
    /// True Base14 PDF/`PostScript`/URW/Liberation equivalents: always resolve from bundled Base35
    /// with zero OS font discovery.
    Base14Exact(&'static str),
    /// Distinct Office/system families (Calibri, Cambria, Verdana, Georgia, Segoe UI, etc.):
    /// prefer an installed exact host match when drawing, and use the bundled look-alike when
    /// `skip_system_fonts` is enabled or the host lacks that family.
    OfficeFallback(&'static str),
}

impl AliasTier {
    const fn std_name(self) -> &'static str {
        match self {
            Self::Base14Exact(name) | Self::OfficeFallback(name) => name,
        }
    }
}

/// Maps common Windows, Office, Linux, and PDF font family names (including bold/italic/PS/MT
/// variants and subset prefixes) to their bundled Base35 standard-14 equivalent so non-embedded
/// Western fonts resolve immediately when `skip_system_fonts` is set.
pub(super) fn bundled_alias_standard14(
    name: &str,
    is_bold: bool,
    is_italic: bool,
) -> Option<&'static str> {
    bundled_alias_tier(name, is_bold, is_italic).map(AliasTier::std_name)
}

fn bundled_alias_tier(name: &str, is_bold: bool, is_italic: bool) -> Option<AliasTier> {
    let bare = match name.split_once('+') {
        Some((tag, rest))
            if tag.len() == 6
                && tag.bytes().all(|b| b.is_ascii_uppercase())
                && !rest.is_empty() =>
        {
            rest
        }
        _ => name,
    };
    let lower = bare.to_ascii_lowercase();
    let bold = is_bold
        || lower.contains("bold")
        || lower.contains("black")
        || lower.contains("heavy")
        || lower.contains("demi")
        || lower.contains("semi");
    let italic = is_italic
        || lower.contains("italic")
        || lower.contains("oblique")
        || lower.contains("slant");
    let normalized: String = lower
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(char::from)
        .collect();
    if normalized.is_empty() {
        return None;
    }

    const SUFFIXES: [&str; 22] = [
        "bolditalic",
        "boldoblique",
        "semibold",
        "demibold",
        "condensed",
        "narrow",
        "regular",
        "normal",
        "oblique",
        "italic",
        "slanted",
        "medium",
        "roman",
        "heavy",
        "black",
        "light",
        "book",
        "bold",
        "psmt",
        "std",
        "pro",
        "ps",
    ];
    let mut stem = normalized.as_str();
    loop {
        let next = SUFFIXES
            .iter()
            .find_map(|s| stem.strip_suffix(s))
            .or_else(|| stem.strip_suffix("mt"))
            .or_else(|| stem.strip_suffix("ms"));
        match next {
            Some(trimmed) if !trimmed.is_empty() => stem = trimmed,
            _ => break,
        }
    }

    let pick = |names: [&'static str; 4]| names[usize::from(bold) + 2 * usize::from(italic)];
    let helv = [
        "Helvetica",
        "Helvetica-Bold",
        "Helvetica-Oblique",
        "Helvetica-BoldOblique",
    ];
    let times = [
        "Times-Roman",
        "Times-Bold",
        "Times-Italic",
        "Times-BoldItalic",
    ];
    let courier = [
        "Courier",
        "Courier-Bold",
        "Courier-Oblique",
        "Courier-BoldOblique",
    ];
    match stem {
        // Tier 1: True Base14 PDF/PS/URW/Liberation equivalents (zero OS scan always).
        "helvetica" | "arial" | "liberationsans" | "nimbussans" | "nimbussansl" | "freesans"
        | "arimo" | "helveticaneue" | "swiss" => Some(AliasTier::Base14Exact(pick(helv))),
        "times" | "timesroman" | "timesnewroman" | "liberationserif" | "nimbusroman"
        | "nimbusromanno9l" | "freeserif" | "tinos" => Some(AliasTier::Base14Exact(pick(times))),
        "courier" | "couriernew" | "liberationmono" | "nimbusmono" | "nimbusmonol" | "freemono"
        | "cousine" => Some(AliasTier::Base14Exact(pick(courier))),
        "symbol" | "standardsymbols" | "standardsymbolsl" => Some(AliasTier::Base14Exact("Symbol")),
        "zapfdingbats" | "itczapfdingbats" | "d050000l" => {
            Some(AliasTier::Base14Exact("ZapfDingbats"))
        }
        // Tier 2: Distinct Office/system families (use installed host font first when drawing).
        "arialunicode" | "calibri" | "verdana" | "tahoma" | "trebuchet" | "segoeui" | "aptos"
        | "candara" | "corbel" | "dejavusans" | "carlito" | "opensans" | "roboto" | "cantarell" => {
            Some(AliasTier::OfficeFallback(pick(helv)))
        }
        "cambria" | "georgia" | "constantia" | "palatino" | "palatinolinotype" | "bookantiqua"
        | "garamond" | "century" | "dejavuserif" | "caladea" => {
            Some(AliasTier::OfficeFallback(pick(times)))
        }
        "consolas" | "lucidaconsole" | "menlo" | "monaco" | "dejavusansmono" | "dejavumono" => {
            Some(AliasTier::OfficeFallback(pick(courier)))
        }
        _ => None,
    }
}

/// Reads an embedded font. Its format is found from the data, because the key and the subtype
/// are often wrong.
fn read_program(scope: &Scope<'_>, descriptor: &Dict) -> Option<Program> {
    for key in ["FontFile", "FontFile2", "FontFile3"] {
        let object = scope.get(descriptor, key);
        let Some(stream) = object.as_stream() else {
            continue;
        };
        let data = scope.stream_bytes(stream);
        match Font::from_bytes(data.as_slice().into(), 0) {
            Ok(font) => {
                let type1 = (font.format() == FontFormat::Type1)
                    .then(|| Type1Font::parse(&data).ok())
                    .flatten();
                return Some(Program {
                    font,
                    size: data.len(),
                    type1,
                });
            }
            Err(error) => scope.warn(format!("embedded font: {error}")),
        }
    }
    None
}

impl Program {
    /// Whether glyphs are found by name, as in Type 1 fonts and their compact form.
    pub(super) fn has_named_glyphs(&self) -> bool {
        matches!(
            self.font.format(),
            FontFormat::Type1 | FontFormat::Cff | FontFormat::OpenTypeCff
        )
    }

    /// Returns the glyph of every code in the encoding that is built into the font.
    pub(super) fn built_in_glyphs(&self) -> Vec<Option<GlyphId>> {
        let codes = 0..=u8::MAX;
        match self.font.format() {
            FontFormat::Type1 => {
                let Some(program) = &self.type1 else {
                    return Vec::new();
                };
                codes
                    .map(|code| self.font.glyph_for_name(program.encoding(code)?))
                    .collect()
            }
            FontFormat::Cff | FontFormat::OpenTypeCff => {
                let table = match self.font.table(b"CFF ") {
                    Some(table) => Some(table.to_vec()),
                    None => self.font.to_bytes(),
                };
                let table = table.unwrap_or_default();
                let encoding = read_fonts::ps::cff::CffFontRef::new_cff(&table, 0, None)
                    .ok()
                    .and_then(|font| font.encoding());
                let Some(encoding) = encoding else {
                    return Vec::new();
                };
                codes
                    .map(|code| encoding.map(code).map(|glyph| GlyphId(glyph.to_u32())))
                    .map(|glyph| glyph.filter(|glyph| *glyph != GlyphId::NOTDEF))
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}
