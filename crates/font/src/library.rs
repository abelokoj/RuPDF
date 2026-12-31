//! Finding a font for text that comes without one, or for characters its font lacks.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::shape::script_of;
use crate::system::SystemFonts;
use crate::{BundledAssets, Font};

/// Remembered fallback choices; more than the distinct characters of most documents.
const MAX_CHOICES: usize = 1 << 14;

/// A place that font files come from, such as a package of bundled fonts.
///
/// [`FontLibrary`] asks for fonts by the names their publishers give the files, without the
/// extension: `NimbusSans-Regular` for the URW fonts, `CharisSIL-Regular`,
/// `NotoSansArabic-Regular`, `NotoSansCJKjp-Regular`, `SourceHanSerifSC-Regular`, and so on. A
/// source returns `None` for the many names it does not have.
pub trait AssetSource: Send + Sync {
    /// Returns the bytes of the font file with this name.
    fn load(&self, name: &str) -> Option<Arc<[u8]>>;

    /// Returns a parsed [`Font`] for `name`, allowing sources to share parsed faces.
    fn load_font(&self, name: &str) -> Option<Font> {
        self.load(name)
            .and_then(|bytes| Font::from_bytes(bytes, 0).ok())
    }
}

/// What a fallback font should be like. The default is an upright regular sans serif.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FallbackQuery {
    /// The ISO 15924 script of the text, for characters that many scripts share.
    pub script: Option<[u8; 4]>,
    /// The language as a BCP 47 tag. It decides between Chinese, Japanese, and Korean shapes.
    pub language: Option<String>,
    /// The weight from 1 to 1000.
    pub weight: u16,
    /// Whether to look for an italic.
    pub italic: bool,
    /// Whether to look for a font with serifs.
    pub serif: bool,
    /// Whether to look for a font whose glyphs all have the same width.
    pub monospace: bool,
}

impl Default for FallbackQuery {
    fn default() -> Self {
        Self {
            script: None,
            language: None,
            weight: 400,
            italic: false,
            serif: false,
            monospace: false,
        }
    }
}

impl FallbackQuery {
    /// How far a font is from what is asked for; zero is a match.
    fn distance(&self, font: &Font) -> u32 {
        let weight = (font.weight() - f32::from(self.weight)).abs() as u32;
        weight
            + u32::from(font.is_italic() != self.italic) * 2000
            + u32::from(font.is_monospace() != self.monospace) * 1000
            + u32::from(font.is_serif() != self.serif) * 500
    }
}

/// The fonts a document may use besides those embedded in it.
///
/// Fonts are looked for in three places, in this order: those added by the program, those of an
/// [`AssetSource`], and those installed on the system. Results are remembered, and each font is
/// loaded once. A found font may lack the weight or slant asked for; compare its properties and
/// use [`Font::with_synthetic`] to make up for them.
#[derive(Default)]
pub struct FontLibrary {
    added: RwLock<Vec<Font>>,
    assets: Option<Box<dyn AssetSource>>,
    loaded: Mutex<HashMap<String, Option<Font>>>,
    choices: Mutex<HashMap<Choice, Option<Font>>>,
    system: Option<OnceLock<Mutex<SystemFonts>>>,
}

#[derive(PartialEq, Eq, Hash)]
struct Choice {
    character: char,
    query: FallbackQuery,
    /// How many fonts the program had added, because a new one can change the answer.
    added: usize,
    /// Whether host system fonts were consulted for this lookup.
    allow_system: bool,
}

impl FontLibrary {
    /// Creates a library without any fonts.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a library preconfigured with the 14 bundled URW standard PDF fonts.
    #[must_use]
    pub fn bundled() -> Self {
        Self::new().with_bundled_fonts()
    }

    /// Uses [`BundledAssets`] for the 14 standard PDF fonts.
    #[must_use]
    pub fn with_bundled_fonts(self) -> Self {
        self.with_assets(BundledAssets)
    }

    /// Uses `assets` for the standard and fallback fonts.
    #[must_use]
    pub fn with_assets(mut self, assets: impl AssetSource + 'static) -> Self {
        self.assets = Some(Box::new(assets));
        self
    }

    /// Also searches the fonts installed on this computer.
    ///
    /// System font directories are scanned lazily only if a lookup misses added, asset, and
    /// bundled standard fonts. Pages may then look different on another computer.
    #[must_use]
    pub fn with_system_fonts(mut self) -> Self {
        self.system = Some(OnceLock::new());
        self
    }

    /// Adds a font that is preferred to all others.
    pub fn add(&self, font: Font) {
        self.added.write().expect("lock poisoned").push(font);
    }

    /// Returns one of the 14 fonts every PDF reader provides, by any of its common names.
    ///
    /// See [`standard_font_name`] for the names. Without bundled fonts, a similar system font is
    /// returned.
    #[must_use]
    pub fn standard14(&self, name: &str) -> Option<Font> {
        self.standard14_inner(name, true)
    }

    /// As [`Self::standard14`], but never scans host system fonts.
    #[must_use]
    pub fn standard14_without_system(&self, name: &str) -> Option<Font> {
        self.standard14_inner(name, false)
    }

    fn standard14_inner(&self, name: &str, allow_system: bool) -> Option<Font> {
        self.standard14_styled(name, None, allow_system)
    }

    fn standard14_styled(
        &self,
        name: &str,
        query: Option<&FallbackQuery>,
        allow_system: bool,
    ) -> Option<Font> {
        let mut standard = Standard::from_name(name)?;
        if let Some(query) = query
            && !matches!(
                standard.family,
                StandardFamily::Symbol | StandardFamily::ZapfDingbats
            )
        {
            standard.is_bold |= query.weight >= 600;
            standard.is_italic |= query.italic;
        }
        self.added_font(|font| Standard::from_name(font.name()) == Some(standard))
            .or_else(|| self.asset(standard.asset()))
            .or_else(|| {
                if !allow_system {
                    return None;
                }
                let query = FallbackQuery {
                    weight: if standard.is_bold { 700 } else { 400 },
                    italic: standard.is_italic,
                    ..FallbackQuery::default()
                };
                let families = standard.family.system_names();
                self.system_font(|system| system.by_family(families, &query))
            })
    }

    /// Returns a font by family or PostScript name, such as `Calibri` or `ABCDEF+Calibri,Bold`.
    ///
    /// Bold and italic in the name count as if `query` asked for them. The names of the standard
    /// fonts work too.
    #[must_use]
    pub fn find(&self, name: &str, query: &FallbackQuery) -> Option<Font> {
        self.find_inner(name, query, true)
    }

    /// As [`Self::find`], but never scans host system fonts (for text-only paths when
    /// `skip_system_fonts` is requested).
    #[must_use]
    pub fn find_without_system(&self, name: &str, query: &FallbackQuery) -> Option<Font> {
        self.find_inner(name, query, false)
    }

    fn find_inner(&self, name: &str, query: &FallbackQuery, allow_system: bool) -> Option<Font> {
        let name = without_subset_tag(name);
        let style = StyleWords::of(name);
        let mut query = query.clone();
        query.italic |= style.italic;
        if style.bold {
            query.weight = query.weight.max(700);
        }
        let family = name.split([',', '-']).next().unwrap_or(name);
        let (full, family_key) = (normalized(name), normalized(family));
        let added = self.added.read().expect("lock poisoned").clone();
        added
            .into_iter()
            .filter(|font| {
                normalized(font.name()) == full || normalized(font.family()) == family_key
            })
            .min_by_key(|font| query.distance(font))
            .or_else(|| self.asset(name))
            .or_else(|| self.standard14_styled(name, Some(&query), allow_system))
            .or_else(|| bundled_tier1_alias_asset(name, &query).and_then(|asset| self.asset(asset)))
            .or_else(|| {
                allow_system
                    .then(|| self.system_font(|system| system.by_family(&[name, family], &query)))
                    .flatten()
            })
            .or_else(|| bundled_tier2_alias_asset(name, &query).and_then(|asset| self.asset(asset)))
    }

    /// Returns a font that has a glyph for `character` and suits the text around it.
    #[must_use]
    pub fn fallback(&self, character: char, query: &FallbackQuery) -> Option<Font> {
        self.fallback_inner(character, query, true)
    }

    /// As [`Self::fallback`], but never scans host system fonts.
    #[must_use]
    pub fn fallback_without_system(&self, character: char, query: &FallbackQuery) -> Option<Font> {
        self.fallback_inner(character, query, false)
    }

    fn fallback_inner(
        &self,
        character: char,
        query: &FallbackQuery,
        allow_system: bool,
    ) -> Option<Font> {
        let added = self.added.read().expect("lock poisoned").clone();
        let choice = Choice {
            character,
            query: query.clone(),
            added: added.len(),
            allow_system,
        };
        if let Some(known) = self.choices.lock().expect("lock poisoned").get(&choice) {
            return known.clone();
        }
        let font = added
            .into_iter()
            .filter(|font| font.glyph_for_char(character).is_some())
            .min_by_key(|font| query.distance(font))
            .or_else(|| {
                let names = asset_names(character, query);
                names
                    .iter()
                    .filter_map(|name| self.asset(name))
                    .find(|font| font.glyph_for_char(character).is_some())
            })
            .or_else(|| {
                if !allow_system {
                    return None;
                }
                let script = script_of(character).or(query.script);
                self.system_font(|system| system.for_char(character, script, query))
            });
        let mut choices = self.choices.lock().expect("lock poisoned");
        // shortcut: a full memory is emptied at once; evict the oldest if profiles show misses.
        if choices.len() >= MAX_CHOICES {
            choices.clear();
        }
        choices.insert(choice, font.clone());
        font
    }

    fn added_font(&self, matches: impl Fn(&Font) -> bool) -> Option<Font> {
        let added = self.added.read().expect("lock poisoned");
        added.iter().find(|font| matches(font)).cloned()
    }

    fn system_font(&self, search: impl FnOnce(&mut SystemFonts) -> Option<Font>) -> Option<Font> {
        let cell = self.system.as_ref()?;
        let system = cell.get_or_init(|| Mutex::new(SystemFonts::new()));
        search(&mut system.lock().expect("lock poisoned"))
    }

    /// Loads a font from the asset source, once.
    fn asset(&self, name: &str) -> Option<Font> {
        let assets = self.assets.as_ref()?;
        if let Some(known) = self.loaded.lock().expect("lock poisoned").get(name) {
            return known.clone();
        }
        // The source is foreign code, so no lock is held while it runs.
        let font = assets.load_font(name);
        let mut loaded = self.loaded.lock().expect("lock poisoned");
        // If another thread was faster, use its font: equal fonts should have equal IDs.
        loaded.entry(name.to_owned()).or_insert(font).clone()
    }
}

impl fmt::Debug for FontLibrary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontLibrary")
            .field("added", &self.added.read().expect("lock poisoned").len())
            .field("has_assets", &self.assets.is_some())
            .field("has_system_fonts", &self.system.is_some())
            .finish_non_exhaustive()
    }
}

/// Returns the official name of a standard PDF font, such as `Helvetica-BoldOblique`.
///
/// Accepts the official names and the common ones for the same designs: Arial, Times New Roman,
/// and Courier New with their suffixes (`MT`, `PS`, `PSMT`), and styles written as `,Bold`,
/// `-BoldItalic`, `Bold Oblique`, and similar. A subset prefix such as `ABCDEF+` is ignored.
/// Relatives with other shapes, such as Arial Narrow, are not standard fonts.
#[must_use]
pub fn standard_font_name(name: &str) -> Option<&'static str> {
    Standard::from_name(name).map(Standard::name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StandardFamily {
    Courier,
    Helvetica,
    Times,
    Symbol,
    ZapfDingbats,
}

impl StandardFamily {
    const fn system_names(self) -> &'static [&'static str] {
        match self {
            Self::Courier => &[
                "Courier New",
                "Liberation Mono",
                "Nimbus Mono PS",
                "Courier",
            ],
            Self::Helvetica => &["Arial", "Liberation Sans", "Nimbus Sans", "Helvetica"],
            Self::Times => &[
                "Times New Roman",
                "Liberation Serif",
                "Nimbus Roman",
                "Times",
            ],
            Self::Symbol => &["Symbol", "Standard Symbols PS"],
            Self::ZapfDingbats => &["Zapf Dingbats", "ITC Zapf Dingbats", "D050000L"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Standard {
    family: StandardFamily,
    is_bold: bool,
    is_italic: bool,
}

impl Standard {
    fn from_name(name: &str) -> Option<Self> {
        /// Longer names first, because the rest of a name may only describe its style.
        const FAMILIES: [(&str, StandardFamily); 12] = [
            ("timesnewroman", StandardFamily::Times),
            ("timesroman", StandardFamily::Times),
            ("times", StandardFamily::Times),
            ("couriernew", StandardFamily::Courier),
            ("courierstd", StandardFamily::Courier),
            ("courier", StandardFamily::Courier),
            ("arialunicode", StandardFamily::Helvetica),
            ("arial", StandardFamily::Helvetica),
            ("helvetica", StandardFamily::Helvetica),
            ("symbol", StandardFamily::Symbol),
            ("itczapfdingbats", StandardFamily::ZapfDingbats),
            ("zapfdingbats", StandardFamily::ZapfDingbats),
        ];
        const STYLES: [&str; 9] = [
            "psmt", "ps", "mt", "ms", "bold", "italic", "oblique", "regular", "normal",
        ];
        let key = normalized(without_subset_tag(name));
        let (mut rest, family) = FAMILIES
            .iter()
            .find_map(|(prefix, family)| Some((key.strip_prefix(prefix)?, *family)))?;
        while !rest.is_empty() {
            rest = STYLES.iter().find_map(|style| rest.strip_prefix(style))?;
        }
        let has_styles = !matches!(
            family,
            StandardFamily::Symbol | StandardFamily::ZapfDingbats
        );
        let style = StyleWords::of(name);
        Some(Self {
            family,
            is_bold: has_styles && style.bold,
            is_italic: has_styles && style.italic,
        })
    }

    /// Picks the entry for regular, bold, italic, or bold italic.
    const fn pick(self, names: [&'static str; 4]) -> &'static str {
        names[self.is_bold as usize + 2 * self.is_italic as usize]
    }

    const fn name(self) -> &'static str {
        match self.family {
            StandardFamily::Courier => self.pick([
                "Courier",
                "Courier-Bold",
                "Courier-Oblique",
                "Courier-BoldOblique",
            ]),
            StandardFamily::Helvetica => self.pick([
                "Helvetica",
                "Helvetica-Bold",
                "Helvetica-Oblique",
                "Helvetica-BoldOblique",
            ]),
            StandardFamily::Times => self.pick([
                "Times-Roman",
                "Times-Bold",
                "Times-Italic",
                "Times-BoldItalic",
            ]),
            StandardFamily::Symbol => "Symbol",
            StandardFamily::ZapfDingbats => "ZapfDingbats",
        }
    }

    /// The URW font with the same widths.
    const fn asset(self) -> &'static str {
        match self.family {
            StandardFamily::Courier => self.pick([
                "NimbusMonoPS-Regular",
                "NimbusMonoPS-Bold",
                "NimbusMonoPS-Italic",
                "NimbusMonoPS-BoldItalic",
            ]),
            StandardFamily::Helvetica => self.pick([
                "NimbusSans-Regular",
                "NimbusSans-Bold",
                "NimbusSans-Italic",
                "NimbusSans-BoldItalic",
            ]),
            StandardFamily::Times => self.pick([
                "NimbusRoman-Regular",
                "NimbusRoman-Bold",
                "NimbusRoman-Italic",
                "NimbusRoman-BoldItalic",
            ]),
            StandardFamily::Symbol => "StandardSymbolsPS",
            StandardFamily::ZapfDingbats => "D050000L",
        }
    }
}

/// Tier 1: true PDF/PostScript Base-14 aliases and exact metric-compatible URW/Liberation
/// equivalents that always resolve instantly to bundled Base-35 assets without scanning host
/// system fonts.
fn bundled_tier1_alias_asset(name: &str, query: &FallbackQuery) -> Option<&'static str> {
    /// Longer prefixes first so narrow/mono variants match before shorter family prefixes.
    const TIER1_ALIASES: [(&str, StandardFamily, bool); 23] = [
        ("liberationsansnarrow", StandardFamily::Helvetica, false),
        ("liberationsans", StandardFamily::Helvetica, false),
        ("liberationserif", StandardFamily::Times, false),
        ("liberationmono", StandardFamily::Courier, false),
        ("nimbussansnarrow", StandardFamily::Helvetica, false),
        ("nimbussansl", StandardFamily::Helvetica, false),
        ("nimbussans", StandardFamily::Helvetica, false),
        ("nimbusromno9l", StandardFamily::Times, false),
        ("nimbusroman", StandardFamily::Times, false),
        ("nimbusmonops", StandardFamily::Courier, false),
        ("nimbusmonol", StandardFamily::Courier, false),
        ("nimbusmono", StandardFamily::Courier, false),
        ("standardsymbolsps", StandardFamily::Symbol, false),
        ("standardsymbolsl", StandardFamily::Symbol, false),
        ("d050000l", StandardFamily::ZapfDingbats, false),
        ("arialblack", StandardFamily::Helvetica, true),
        ("timesnewroman", StandardFamily::Times, false),
        ("timesroman", StandardFamily::Times, false),
        ("couriernew", StandardFamily::Courier, false),
        ("arial", StandardFamily::Helvetica, false),
        ("helvetica", StandardFamily::Helvetica, false),
        ("courier", StandardFamily::Courier, false),
        ("symbol", StandardFamily::Symbol, false),
    ];
    match_alias_table(&TIER1_ALIASES, name, query)
}

/// Tier 2: distinct Office and desktop font families (such as `Calibri`, `Cambria`, `Verdana`,
/// `Georgia`, and `Segoe UI`) that consult installed host system fonts first when system lookup
/// is allowed, and fall back to bundled Base-35 look-alikes when the host lacks them or when
/// `skip_system_fonts` is enabled for fast text extraction.
fn bundled_tier2_alias_asset(name: &str, query: &FallbackQuery) -> Option<&'static str> {
    const TIER2_ALIASES: [(&str, StandardFamily, bool); 34] = [
        ("dejavusansmono", StandardFamily::Courier, false),
        ("dejavusanscondensed", StandardFamily::Helvetica, false),
        ("dejavusans", StandardFamily::Helvetica, false),
        ("dejavuserifcondensed", StandardFamily::Times, false),
        ("dejavuserif", StandardFamily::Times, false),
        ("arialnarrow", StandardFamily::Helvetica, false),
        ("arialroundedmt", StandardFamily::Helvetica, false),
        ("arialrounded", StandardFamily::Helvetica, false),
        ("calibri", StandardFamily::Helvetica, false),
        ("carlito", StandardFamily::Helvetica, false),
        ("cambria", StandardFamily::Times, false),
        ("caladea", StandardFamily::Times, false),
        ("verdana", StandardFamily::Helvetica, false),
        ("georgia", StandardFamily::Times, false),
        ("tahoma", StandardFamily::Helvetica, false),
        ("trebuchetms", StandardFamily::Helvetica, false),
        ("trebuchet", StandardFamily::Helvetica, false),
        ("consolas", StandardFamily::Courier, false),
        ("segoeui", StandardFamily::Helvetica, false),
        ("candara", StandardFamily::Helvetica, false),
        ("corbel", StandardFamily::Helvetica, false),
        ("constantia", StandardFamily::Times, false),
        ("centurygothic", StandardFamily::Helvetica, false),
        ("century", StandardFamily::Times, false),
        ("helveticaneue", StandardFamily::Helvetica, false),
        ("palatinolinotype", StandardFamily::Times, false),
        ("palatino", StandardFamily::Times, false),
        ("bookantiqua", StandardFamily::Times, false),
        ("garamond", StandardFamily::Times, false),
        ("notosansmono", StandardFamily::Courier, false),
        ("notosans", StandardFamily::Helvetica, false),
        ("notoserif", StandardFamily::Times, false),
        ("opensans", StandardFamily::Helvetica, false),
        ("roboto", StandardFamily::Helvetica, false),
    ];
    match_alias_table(&TIER2_ALIASES, name, query)
}

fn match_alias_table(
    aliases: &[(&str, StandardFamily, bool)],
    name: &str,
    query: &FallbackQuery,
) -> Option<&'static str> {
    /// Longest suffixes first so compound modifiers strip cleanly.
    const MODIFIERS: [(&str, bool, bool); 37] = [
        ("bolditalic", true, true),
        ("boldoblique", true, true),
        ("semibold", true, false),
        ("demibold", true, false),
        ("extrabold", true, false),
        ("ultrabold", true, false),
        ("extralight", false, false),
        ("condensed", false, false),
        ("compressed", false, false),
        ("extended", false, false),
        ("expanded", false, false),
        ("unicode", false, false),
        ("regular", false, false),
        ("oblique", false, true),
        ("slanted", false, true),
        ("display", false, false),
        ("narrow", false, false),
        ("normal", false, false),
        ("medium", false, false),
        ("italic", false, true),
        ("roman", false, false),
        ("light", false, false),
        ("heavy", true, false),
        ("black", true, false),
        ("psmt", false, false),
        ("bold", true, false),
        ("book", false, false),
        ("thin", false, false),
        ("text", false, false),
        ("std", false, false),
        ("pro", false, false),
        ("ps", false, false),
        ("mt", false, false),
        ("ms", false, false),
        ("lt", false, false),
        ("bi", true, true),
        ("bd", true, false),
    ];
    let key = normalized(without_subset_tag(name));
    let (mut rest, family, implied_bold) = aliases
        .iter()
        .find_map(|&(prefix, family, bold)| Some((key.strip_prefix(prefix)?, family, bold)))?;
    let mut name_bold = implied_bold;
    let mut name_italic = false;
    while !rest.is_empty() {
        let (next, bold, italic) = MODIFIERS
            .iter()
            .find_map(|&(token, bold, italic)| Some((rest.strip_prefix(token)?, bold, italic)))
            .or_else(|| rest.strip_prefix("it").map(|next| (next, false, true)))
            .or_else(|| rest.strip_prefix("rg").map(|next| (next, false, false)))?;
        rest = next;
        name_bold |= bold;
        name_italic |= italic;
    }
    let has_styles = !matches!(
        family,
        StandardFamily::Symbol | StandardFamily::ZapfDingbats
    );
    let standard = Standard {
        family,
        is_bold: has_styles && (name_bold || query.weight >= 600),
        is_italic: has_styles && (name_italic || query.italic),
    };
    Some(standard.asset())
}

/// The styles a font name mentions.
struct StyleWords {
    bold: bool,
    italic: bool,
}

impl StyleWords {
    fn of(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        Self {
            bold: name.contains("bold"),
            italic: name.contains("italic") || name.contains("oblique"),
        }
    }
}

/// Removes the six letters and the plus sign that mark a subset, as in `ABCDEF+Arial`.
fn without_subset_tag(name: &str) -> &str {
    match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => name,
    }
}

/// Reduces a name to its letters and digits, in lower case.
pub(crate) fn normalized(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The regional forms of Chinese characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HanForm {
    Simplified,
    Taiwan,
    HongKong,
    Japanese,
    Korean,
}

impl HanForm {
    /// Goes by the language, or by the script if the language does not use Chinese characters.
    pub(crate) fn new(script: Option<[u8; 4]>, language: Option<&str>) -> Self {
        let language = language.unwrap_or_default().to_ascii_lowercase();
        let mut parts = language.split(['-', '_']);
        let primary = parts.next().unwrap_or_default();
        let parts: Vec<&str> = parts.collect();
        match primary {
            "ja" => Self::Japanese,
            "ko" => Self::Korean,
            "yue" => Self::HongKong,
            "zh" | "cmn" if parts.iter().any(|part| matches!(*part, "hk" | "mo")) => Self::HongKong,
            "zh" | "cmn" if parts.iter().any(|part| matches!(*part, "hant" | "tw")) => Self::Taiwan,
            "zh" | "cmn" => Self::Simplified,
            _ => match script.as_ref() {
                Some(b"Hira" | b"Kana" | b"Jpan" | b"Hrkt") => Self::Japanese,
                Some(b"Hang" | b"Kore") => Self::Korean,
                Some(b"Bopo" | b"Hant") => Self::Taiwan,
                _ => Self::Simplified,
            },
        }
    }

    /// The language tag that stands for this form.
    pub(crate) const fn language(self) -> &'static str {
        match self {
            Self::Simplified => "zh-CN",
            Self::Taiwan => "zh-TW",
            Self::HongKong => "zh-HK",
            Self::Japanese => "ja",
            Self::Korean => "ko",
        }
    }
}

/// Returns whether fonts for Chinese, Japanese, and Korean are the ones to have a character.
pub(crate) fn is_cjk(character: char) -> bool {
    let script = script_of(character);
    matches!(
        script.as_ref(),
        Some(b"Hani" | b"Hira" | b"Kana" | b"Hang" | b"Bopo")
    ) || matches!(character,
        '\u{3000}'..='\u{33ff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ffef}')
}

/// Lists the bundled fonts that may have a character, the most suitable first.
fn asset_names(character: char, query: &FallbackQuery) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    let by_style = |sans: String, serif: String| {
        if query.serif {
            [serif, sans]
        } else {
            [sans, serif]
        }
    };
    if is_cjk(character) {
        let script = query.script.or_else(|| script_of(character));
        let (noto, source) = match HanForm::new(script, query.language.as_deref()) {
            HanForm::Simplified => ("sc", "SC"),
            HanForm::Taiwan => ("tc", "TC"),
            HanForm::HongKong => ("hk", "HC"),
            HanForm::Japanese => ("jp", ""),
            HanForm::Korean => ("kr", "K"),
        };
        families.extend(by_style(
            format!("NotoSansCJK{noto}"),
            format!("SourceHanSerif{source}"),
        ));
        families.push(format!("NotoSerifCJK{noto}"));
    }
    if let Some(name) = script_of(character).and_then(noto_script_name) {
        if name == "Arabic" && query.serif {
            families.push("NotoNaskhArabic".to_owned());
        }
        families.extend(by_style(
            format!("NotoSans{name}"),
            format!("NotoSerif{name}"),
        ));
    }
    let general: &[&str] = if query.monospace {
        &[
            "NotoSansMono",
            "NotoSans",
            "NotoSerif",
            "CharisSIL",
            "NimbusMonoPS",
            "NimbusSans",
            "NimbusRoman",
        ]
    } else if query.serif {
        &[
            "CharisSIL",
            "NotoSerif",
            "NotoSans",
            "NimbusRoman",
            "NimbusSans",
            "NimbusMonoPS",
        ]
    } else {
        &[
            "NotoSans",
            "NotoSerif",
            "CharisSIL",
            "NimbusSans",
            "NimbusRoman",
            "NimbusMonoPS",
        ]
    };
    let symbols: &[&str] = &[
        "NotoSansSymbols",
        "NotoSansSymbols2",
        "NotoSansMath",
        "NotoMusic",
        "NotoColorEmoji",
        "NotoEmoji",
        "DroidSansFallback",
        "StandardSymbolsPS",
        "D050000L",
    ];
    // Text fonts have a few emoji and arrows too, but the special fonts draw them better.
    let is_pictograph = matches!(character, '\u{1f000}'..='\u{1faff}');
    let last = if is_pictograph {
        ["NotoColorEmoji"].iter().chain(symbols).chain(general)
    } else {
        [].iter().chain(general).chain(symbols)
    };
    families.extend(last.map(|&name| name.to_owned()));
    let styles: &[&str] = match (query.weight >= 600, query.italic) {
        (true, true) => &["-BoldItalic", "-Bold", "-Italic", "-Regular", ""],
        (true, false) => &["-Bold", "-Regular", ""],
        (false, true) => &["-Italic", "-Regular", ""],
        (false, false) => &["-Regular", ""],
    };
    families
        .iter()
        .flat_map(|family| styles.iter().map(move |style| format!("{family}{style}")))
        .collect()
}

/// Returns what the Noto project calls a script in its font names.
fn noto_script_name(script: [u8; 4]) -> Option<&'static str> {
    const NAMES: &str = "\
        Adlm Adlam Aghb CaucasianAlbanian Ahom Ahom Arab Arabic Armi ImperialAramaic \
        Armn Armenian Avst Avestan Bali Balinese Bamu Bamum Bass BassaVah Batk Batak \
        Beng Bengali Bhks Bhaiksuki Brah Brahmi Bugi Buginese Buhd Buhid Cakm Chakma \
        Cans CanadianAboriginal Cari Carian Cham Cham Cher Cherokee Chrs Chorasmian Copt Coptic \
        Cpmn CyproMinoan Cprt Cypriot Deva Devanagari Diak DivesAkuru Dogr Dogra Dsrt Deseret \
        Dupl Duployan Egyp EgyptianHieroglyphs Elba Elbasan Elym Elymaic Ethi Ethiopic \
        Geor Georgian Glag Glagolitic Gong GunjalaGondi Gonm MasaramGondi Goth Gothic \
        Gran Grantha Gujr Gujarati Guru Gurmukhi Hano Hanunoo Hatr Hatran Hebr Hebrew \
        Hluw AnatolianHieroglyphs Hmng PahawhHmong Hmnp NyiakengPuachueHmong \
        Hung OldHungarian Ital OldItalic Java Javanese Kali KayahLi Kawi Kawi Khar Kharoshthi \
        Khmr Khmer Khoj Khojki Kits KhitanSmallScript Knda Kannada Kthi Kaithi Lana TaiTham \
        Laoo Lao Lepc Lepcha Limb Limbu Lina LinearA Linb LinearB Lisu Lisu Lyci Lycian \
        Lydi Lydian Mahj Mahajani Maka Makasar Mand Mandaic Mani Manichaean Marc Marchen \
        Medf Medefaidrin Mend MendeKikakui Merc Meroitic Mero Meroitic Mlym Malayalam Modi Modi \
        Mong Mongolian Mroo Mro Mtei MeeteiMayek Mult Multani Mymr Myanmar Nagm NagMundari \
        Nand Nandinagari Narb OldNorthArabian Nbat Nabataean Newa Newa Nkoo NKo Nshu Nushu \
        Ogam Ogham Olck OlChiki Orkh OldTurkic Orya Oriya Osge Osage Osma Osmanya \
        Ougr OldUyghur Palm Palmyrene Pauc PauCinHau Perm OldPermic Phag PhagsPa \
        Phli InscriptionalPahlavi Phlp PsalterPahlavi Phnx Phoenician Plrd Miao \
        Prti InscriptionalParthian Rjng Rejang Rohg HanifiRohingya Runr Runic Samr Samaritan \
        Sarb OldSouthArabian Saur Saurashtra Sgnw SignWriting Shaw Shavian Shrd Sharada \
        Sidd Siddham Sind Khudawadi Sinh Sinhala Sogd Sogdian Sogo OldSogdian Sora SoraSompeng \
        Soyo Soyombo Sund Sundanese Sylo SylotiNagri Syrc Syriac Tagb Tagbanwa Takr Takri \
        Tale TaiLe Talu NewTaiLue Taml Tamil Tang Tangut Tavt TaiViet Telu Telugu Tfng Tifinagh \
        Tglg Tagalog Thaa Thaana Thai Thai Tibt Tibetan Tirh Tirhuta Tnsa Tangsa Toto Toto \
        Ugar Ugaritic Vaii Vai Vith Vithkuqi Wara WarangCiti Wcho Wancho Xpeo OldPersian \
        Xsux Cuneiform Yezi Yezidi Yiii Yi Zanb ZanabazarSquare";
    let mut words = NAMES.split_ascii_whitespace();
    // Tags and names alternate, so every other word is a tag even where both are equal.
    while let (Some(tag), Some(name)) = (words.next(), words.next()) {
        if tag.as_bytes() == script {
            return Some(name);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestFont;

    /// Has one font, which covers "a", under the given name.
    struct OneFont(&'static str);

    impl AssetSource for OneFont {
        fn load(&self, name: &str) -> Option<Arc<[u8]>> {
            (name == self.0).then(|| TestFont::squares("Asset", "a").build().into())
        }
    }

    #[test]
    fn standard_names_and_aliases() {
        for (alias, want) in [
            ("Helvetica", "Helvetica"),
            ("Arial", "Helvetica"),
            ("ArialMT", "Helvetica"),
            ("Arial,Bold", "Helvetica-Bold"),
            ("Arial-BoldItalicMT", "Helvetica-BoldOblique"),
            ("ABCDEF+Arial-ItalicMT", "Helvetica-Oblique"),
            ("ArialUnicodeMS", "Helvetica"),
            ("TimesNewRoman", "Times-Roman"),
            ("Times New Roman", "Times-Roman"),
            ("TimesNewRomanPSMT", "Times-Roman"),
            ("TimesNewRomanPS-BoldItalicMT", "Times-BoldItalic"),
            ("Times-Roman", "Times-Roman"),
            ("CourierNew,BoldItalic", "Courier-BoldOblique"),
            ("CourierNewPS-BoldMT", "Courier-Bold"),
            ("CourierStd-Oblique", "Courier-Oblique"),
            ("Symbol,Bold", "Symbol"),
            ("SymbolMT", "Symbol"),
            ("ZapfDingbats", "ZapfDingbats"),
        ] {
            assert_eq!(standard_font_name(alias), Some(want), "{alias}");
        }
        for other in ["ArialNarrow", "Arial-Black", "TimesTen", "Calibri", ""] {
            assert_eq!(standard_font_name(other), None, "{other}");
        }
    }

    #[test]
    fn han_forms_follow_language_then_script() {
        let form = |script: Option<[u8; 4]>, language| HanForm::new(script, language);
        assert_eq!(form(None, Some("zh-Hans")), HanForm::Simplified);
        assert_eq!(form(None, Some("zh_TW")), HanForm::Taiwan);
        assert_eq!(form(None, Some("zh-Hant-HK")), HanForm::HongKong);
        assert_eq!(form(None, Some("ja-JP")), HanForm::Japanese);
        assert_eq!(form(None, Some("ko")), HanForm::Korean);
        assert_eq!(form(Some(*b"Kana"), Some("en")), HanForm::Japanese);
        assert_eq!(form(None, None), HanForm::Simplified);
    }

    #[test]
    fn cjk_assets_differ_by_language() {
        let first = |language: &str| {
            let query = FallbackQuery {
                language: Some(language.to_owned()),
                ..FallbackQuery::default()
            };
            asset_names('\u{76f4}', &query).swap_remove(0)
        };
        assert_eq!(first("zh"), "NotoSansCJKsc-Regular");
        assert_eq!(first("zh-TW"), "NotoSansCJKtc-Regular");
        assert_eq!(first("ja"), "NotoSansCJKjp-Regular");
        assert_eq!(first("ko"), "NotoSansCJKkr-Regular");
    }

    #[test]
    fn asset_names_follow_script_and_style() {
        let query = FallbackQuery {
            weight: 700,
            ..FallbackQuery::default()
        };
        let names = asset_names('\u{0915}', &query);
        assert_eq!(names[0], "NotoSansDevanagari-Bold");
        assert_eq!(names[1], "NotoSansDevanagari-Regular");
        assert_eq!(asset_names('\u{1f600}', &query)[0], "NotoColorEmoji-Bold");
    }

    #[test]
    fn assets_load_once_and_must_cover_the_character() {
        let library = FontLibrary::new().with_assets(OneFont("NotoSans-Regular"));
        let query = FallbackQuery::default();
        let font = library.fallback('a', &query).expect("covered character");
        let again = library.fallback('a', &query).expect("covered character");
        assert_eq!(font.id(), again.id());
        assert!(library.fallback('b', &query).is_none());
    }

    #[test]
    fn added_fonts_come_first() {
        let library = FontLibrary::new().with_assets(OneFont("NimbusSans-Regular"));
        assert_eq!(library.standard14("Arial").expect("asset").name(), "Asset");
        let mine = TestFont::squares("Mine", "ab").font();
        assert!(library.fallback('b', &FallbackQuery::default()).is_none());
        library.add(mine.clone());
        let found = library.fallback('b', &FallbackQuery::default());
        assert_eq!(found.expect("added font").id(), mine.id());
        let found = library.find("mine", &FallbackQuery::default());
        assert_eq!(found.expect("added font").id(), mine.id());
        assert!(library.find("Other", &FallbackQuery::default()).is_none());
    }

    #[test]
    fn bundled_standard14_fonts_load_without_system_fonts_and_have_outlines() {
        let library = FontLibrary::bundled();
        let latin = [
            "Courier",
            "Courier-Bold",
            "Courier-Oblique",
            "Courier-BoldOblique",
            "Helvetica",
            "Helvetica-Bold",
            "Helvetica-Oblique",
            "Helvetica-BoldOblique",
            "Times-Roman",
            "Times-Bold",
            "Times-Italic",
            "Times-BoldItalic",
        ];
        for name in latin {
            let font = library.standard14(name).expect(name);
            let again = library.standard14(name).expect(name);
            assert_eq!(font.id(), again.id(), "{name} should cache one face");
            let glyph = font.glyph_for_char('A').expect("Latin A");
            let outline = font.outline(glyph).expect("outline for A");
            assert!(!outline.is_empty(), "{name} A outline must not be empty");
        }

        let symbol = library.standard14("Symbol").expect("Symbol");
        for ch in ['\u{03B1}', '\u{03C0}', '\u{2211}'] {
            let glyph = symbol
                .glyph_for_char(ch)
                .unwrap_or_else(|| panic!("Symbol missing {ch:?}"));
            let outline = symbol.outline(glyph).expect("Symbol outline");
            assert!(
                !outline.is_empty(),
                "Symbol {ch:?} outline must not be empty"
            );
        }

        let dingbats = library.standard14("ZapfDingbats").expect("ZapfDingbats");
        for ch in ['\u{2713}', '\u{2714}', '4'] {
            let glyph = dingbats
                .glyph_for_char(ch)
                .unwrap_or_else(|| panic!("ZapfDingbats missing {ch:?}"));
            let outline = dingbats.outline(glyph).expect("ZapfDingbats outline");
            assert!(
                !outline.is_empty(),
                "ZapfDingbats {ch:?} outline must not be empty"
            );
        }
    }

    #[test]
    fn find_standard14_prefers_bundled_without_initializing_system_fonts() {
        let library = FontLibrary::bundled().with_system_fonts();
        assert!(
            library
                .system
                .as_ref()
                .expect("system fonts configured")
                .get()
                .is_none(),
            "with_system_fonts must defer scanning OS font directories"
        );
        for name in [
            "Helvetica",
            "Times-Roman",
            "Courier",
            "Symbol",
            "ZapfDingbats",
        ] {
            let found = library
                .find(name, &FallbackQuery::default())
                .unwrap_or_else(|| panic!("expected bundled {name}"));
            let bundled = library
                .standard14(name)
                .unwrap_or_else(|| panic!("expected standard14 {name}"));
            assert_eq!(
                found.id(),
                bundled.id(),
                "{name} should resolve to bundled face"
            );
        }
        assert!(
            library
                .system
                .as_ref()
                .expect("system fonts configured")
                .get()
                .is_none(),
            "Standard-14 lookup must not initialize system fonts"
        );
    }

    #[test]
    fn without_system_lookups_never_scan_host_fonts() {
        let library = FontLibrary::bundled().with_system_fonts();
        assert!(
            library
                .find_without_system("NonExistentFontFamilyXYZ", &FallbackQuery::default())
                .is_none()
        );
        assert!(
            library
                .fallback_without_system('\u{1F600}', &FallbackQuery::default())
                .is_none()
        );
        assert!(library.standard14_without_system("Helvetica").is_some());
        assert!(
            library
                .system
                .as_ref()
                .expect("system fonts configured")
                .get()
                .is_none(),
            "*_without_system lookups must never initialize system fonts"
        );
    }

    #[test]
    fn common_office_and_pdf_aliases_resolve_to_bundled_without_system_scan() {
        let library = FontLibrary::bundled().with_system_fonts();
        // Tier 1: Base-14 PDF/PS aliases and exact URW/Liberation equivalents always resolve
        // instantly from bundled Base-35 without initializing host system fonts.
        let tier1_cases = [
            ("Arial", "Helvetica"),
            ("Arial-BoldMT", "Helvetica-Bold"),
            ("TimesNewRomanPSMT", "Times-Roman"),
            ("CourierNewPSMT", "Courier"),
            ("Arial-Black", "Helvetica-Bold"),
            ("LiberationSans", "Helvetica"),
            ("LiberationSerif-Bold", "Times-Bold"),
            ("LiberationMono", "Courier"),
            ("NimbusSans-Regular", "Helvetica"),
            ("NimbusRoman-Bold", "Times-Bold"),
            ("NimbusMonoPS-Italic", "Courier-Oblique"),
            ("Symbol", "Symbol"),
            ("ZapfDingbats", "ZapfDingbats"),
        ];
        for (alias, expected_standard) in tier1_cases {
            let found = library
                .find(alias, &FallbackQuery::default())
                .unwrap_or_else(|| panic!("expected bundled Tier 1 alias for {alias}"));
            let expected = library
                .standard14(expected_standard)
                .unwrap_or_else(|| panic!("expected standard14 {expected_standard}"));
            assert_eq!(
                found.id(),
                expected.id(),
                "{alias} should map to bundled {expected_standard}"
            );
        }

        // Tier 2: Distinct Office/system families resolve instantly to bundled look-alikes on
        // `find_without_system` (text extraction) without initializing host system fonts.
        let tier2_cases = [
            ("Calibri", "Helvetica"),
            ("Calibri-Bold", "Helvetica-Bold"),
            ("Calibri-Italic", "Helvetica-Oblique"),
            ("Calibri-BoldItalic", "Helvetica-BoldOblique"),
            ("ABCDEF+Calibri,Bold", "Helvetica-Bold"),
            ("Cambria", "Times-Roman"),
            ("Cambria-Bold", "Times-Bold"),
            ("Verdana", "Helvetica"),
            ("Georgia", "Times-Roman"),
            ("Georgia-Italic", "Times-Italic"),
            ("Tahoma", "Helvetica"),
            ("TrebuchetMS", "Helvetica"),
            ("Segoe UI", "Helvetica"),
            ("ArialNarrow", "Helvetica"),
            ("ArialNarrow-Bold", "Helvetica-Bold"),
            ("DejaVuSans", "Helvetica"),
            ("DejaVuSansMono-Bold", "Courier-Bold"),
            ("DejaVuSerif-Italic", "Times-Italic"),
            ("Consolas", "Courier"),
        ];
        for (alias, expected_standard) in tier2_cases {
            let found = library
                .find_without_system(alias, &FallbackQuery::default())
                .unwrap_or_else(|| panic!("expected bundled Tier 2 alias for {alias}"));
            let expected = library
                .standard14(expected_standard)
                .unwrap_or_else(|| panic!("expected standard14 {expected_standard}"));
            assert_eq!(
                found.id(),
                expected.id(),
                "{alias} should map to bundled {expected_standard} under find_without_system"
            );
        }

        // Fallback for common Latin and symbol glyphs should also resolve via bundled URW fonts
        // without initializing `fontique`.
        assert!(library.fallback('A', &FallbackQuery::default()).is_some());
        assert!(
            library
                .fallback('\u{03B1}', &FallbackQuery::default())
                .is_some()
        );
        assert!(
            library
                .system
                .as_ref()
                .expect("system fonts configured")
                .get()
                .is_none(),
            "Tier 1 aliases, Tier 2 find_without_system, and bundled fallbacks must not scan OS fonts"
        );
    }

    #[test]
    fn bold_and_italic_standard14_queries_resolve_to_real_styled_faces() {
        let library = FontLibrary::bundled().with_system_fonts();
        let families = [
            (
                "Arial",
                [
                    "Helvetica",
                    "Helvetica-Bold",
                    "Helvetica-Oblique",
                    "Helvetica-BoldOblique",
                ],
            ),
            (
                "Helvetica",
                [
                    "Helvetica",
                    "Helvetica-Bold",
                    "Helvetica-Oblique",
                    "Helvetica-BoldOblique",
                ],
            ),
            (
                "Times New Roman",
                [
                    "Times-Roman",
                    "Times-Bold",
                    "Times-Italic",
                    "Times-BoldItalic",
                ],
            ),
            (
                "Courier New",
                [
                    "Courier",
                    "Courier-Bold",
                    "Courier-Oblique",
                    "Courier-BoldOblique",
                ],
            ),
        ];
        let styles = [
            (400_u16, false, 0_usize),
            (700, false, 1),
            (400, true, 2),
            (700, true, 3),
        ];
        for (family, expected_names) in families {
            for (weight, italic, idx) in styles {
                let query = FallbackQuery {
                    weight,
                    italic,
                    ..FallbackQuery::default()
                };
                let found = library
                    .find(family, &query)
                    .unwrap_or_else(|| panic!("expected {family} weight={weight} italic={italic}"));
                let expected = library
                    .standard14(expected_names[idx])
                    .expect("bundled standard14");
                assert_eq!(
                    found.id(),
                    expected.id(),
                    "{family} (weight={weight}, italic={italic}) must resolve to real {}",
                    expected_names[idx]
                );
                assert_eq!(
                    found.synthetic(),
                    crate::SyntheticStyle::default(),
                    "{family} (weight={weight}, italic={italic}) must not require synthetic style"
                );
            }
        }
        assert!(
            library
                .system
                .as_ref()
                .expect("system fonts configured")
                .get()
                .is_none(),
            "styled Standard-14 lookups must stay bundled without scanning host system fonts"
        );
    }

    #[test]
    fn tier2_office_fonts_check_system_fonts_before_bundled_fallback() {
        // Without system fonts configured, Tier 2 Office families still fall back cleanly to
        // bundled Base-35 look-alikes with weight/italic respected.
        let bundled_only = FontLibrary::bundled();
        let calibri_bold = bundled_only
            .find(
                "Calibri",
                &FallbackQuery {
                    weight: 700,
                    ..FallbackQuery::default()
                },
            )
            .expect("bundled fallback for Calibri bold");
        assert_eq!(
            calibri_bold.id(),
            bundled_only
                .standard14("Helvetica-Bold")
                .expect("Helvetica-Bold")
                .id()
        );

        // With system fonts enabled, `find` for a Tier 2 family (such as `Calibri` or `Georgia`)
        // must consult host system fonts BEFORE falling back to bundled look-alikes.
        let with_sys = FontLibrary::bundled().with_system_fonts();
        assert!(with_sys.system.as_ref().expect("system").get().is_none());
        let resolved = with_sys
            .find("Calibri", &FallbackQuery::default())
            .expect("Calibri resolves via installed system font or bundled fallback");
        assert!(
            with_sys.system.as_ref().expect("system").get().is_some(),
            "Tier 2 family lookup with allow_system=true must consult installed system fonts first"
        );
        assert!(resolved.glyph_for_char('A').is_some());
    }
}
