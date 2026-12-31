//! Whole-document font resubsetting: shrinks embedded `TrueType` and CFF font streams to only
//! the glyphs actually referenced by pages.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use rupdf_codec::encode_flate;
use rupdf_core::CancelToken;
use rupdf_font::cmap::{CMap, NoCMaps, write_to_unicode};
use rupdf_font::encoding::{BaseEncoding, Encoding};
use rupdf_font::subset::{
    CffContainer, CffKeying, CmapPolicy, EmbedOptions, FontFileKind, font_file,
};
use rupdf_font::{Font, GlyphId, WritingMode};

use super::ProtectError;
use super::fields::form;
use super::read;
use crate::content::page_usage;
use crate::resource::Loader;
use crate::syntax::{Dict, Edit, File, ObjRef, Object, Stream};

const FLATE_LEVEL: u8 = 6;

/// Whether [`resubset_fonts`] also subsets fonts listed in `/AcroForm /DR` (default resources).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FormFontPolicy {
    /// Keep fonts referenced by interactive form default resources un-subsetted so users can
    /// continue typing arbitrary characters into form fields.
    #[default]
    KeepWhole,
    /// Subset form fonts as well.
    SubsetAll,
}

/// Options for [`resubset_fonts`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResubsetOptions {
    /// How to handle fonts listed in `/AcroForm /DR`.
    pub form_fonts: FormFontPolicy,
    /// Only replace font streams when the subsetted stream is strictly smaller (default `true`).
    pub keep_smaller_only: bool,
}

impl ResubsetOptions {
    /// Default options: keep form fonts whole and only replace streams that shrink.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            form_fonts: FormFontPolicy::KeepWhole,
            keep_smaller_only: true,
        }
    }
}

impl Default for ResubsetOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// Summary of what [`resubset_fonts`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct ResubsetReport {
    /// Embedded fonts inspected.
    pub fonts_inspected: usize,
    /// Embedded fonts successfully resubsetted.
    pub fonts_resubsetted: usize,
    /// Compressed stream bytes before resubsetting (for changed fonts).
    pub bytes_before: usize,
    /// Compressed stream bytes after resubsetting (for changed fonts).
    pub bytes_after: usize,
}

/// Subsets every embedded `TrueType` and CFF font in `file` to the union of glyphs used across all
/// pages, preserving glyph IDs so content streams do not need rewriting.
///
/// # Errors
///
/// Fails if page usage analysis fails or `cancel` is cancelled. Fonts whose program cannot be
/// subsetted (such as Type 1 or damaged fonts) are skipped with a diagnostic warning.
pub fn resubset_fonts(
    file: &File,
    loader: &Loader,
    options: &ResubsetOptions,
    cancel: &CancelToken,
) -> Result<(File, ResubsetReport), ProtectError> {
    cancel.check()?;
    let loader = loader.with_file(file.clone());

    let protected_fonts = if options.form_fonts == FormFontPolicy::KeepWhole {
        form_font_objects(file)
    } else {
        HashSet::new()
    };
    let all_descriptor_referrers = descriptor_referrers(file);

    // 1. Collect used glyph IDs per embedded font descriptor across every page so multiple font
    // dictionaries sharing one `/FontDescriptor` union their glyph sets safely, and record each
    // referencing font dictionary's decoded Unicode mappings and simple-font encoding details
    // before subsetting can strip `post` or `cmap` tables.
    struct FontPlan {
        font_ref: ObjRef,
        is_composite: bool,
        is_identity_cmap: bool,
        has_to_unicode: bool,
        to_unicode_cmap: Option<CMap>,
        uniform_code_len: Option<u8>,
        simple_encoding: Option<Encoding>,
        used_code_glyphs: BTreeMap<u32, u32>,
        code_to_unicode: BTreeMap<u32, String>,
    }
    struct DescriptorUsage {
        desc_ref: ObjRef,
        font_name: String,
        keep_cmap: bool,
        used_glyphs: BTreeSet<u32>,
        fonts: BTreeMap<u32, FontPlan>,
    }
    let mut by_descriptor: BTreeMap<u32, DescriptorUsage> = BTreeMap::new();
    for page_index in 0..file.page_count() {
        cancel.check()?;
        let usage = page_usage(&loader, page_index, cancel)?;
        for fu in usage.fonts {
            if !fu.is_embedded {
                continue;
            }
            let Some(font_ref) = fu.object.as_reference() else {
                continue;
            };
            if protected_fonts.contains(&font_ref.number) {
                continue;
            }
            let Object::Dict(font_dict) = file.object(font_ref) else {
                continue;
            };
            let Some(desc_ref) = find_descriptor_ref(file, &font_dict) else {
                continue;
            };
            let is_composite = is_composite_font(file, &font_dict);
            let is_identity_cmap = is_identity_composite(file, &font_dict);
            let is_two_byte = is_two_byte_composite(file, &font_dict);
            let has_to_unicode = font_dict.contains_key("ToUnicode");
            let entry = by_descriptor
                .entry(desc_ref.number)
                .or_insert_with(|| DescriptorUsage {
                    desc_ref,
                    font_name: fu.font.name().to_owned(),
                    keep_cmap: false,
                    used_glyphs: BTreeSet::new(),
                    fonts: BTreeMap::new(),
                });
            // Keep the embedded `cmap` table for every simple font AND for any composite font
            // lacking `/ToUnicode`, so symbol/math Unicode lookup is never destroyed.
            if !is_composite || !has_to_unicode {
                entry.keep_cmap = true;
            }
            entry.used_glyphs.insert(0); // Always retain .notdef.
            entry.used_glyphs.extend(&fu.glyphs);

            let plan = entry
                .fonts
                .entry(font_ref.number)
                .or_insert_with(|| FontPlan {
                    font_ref,
                    is_composite,
                    is_identity_cmap,
                    has_to_unicode,
                    to_unicode_cmap: parse_font_to_unicode(file, &font_dict),
                    uniform_code_len: Some(if is_two_byte { 2 } else { 1 }),
                    simple_encoding: (!is_composite)
                        .then(|| read_simple_encoding(file, &font_dict)),
                    used_code_glyphs: BTreeMap::new(),
                    code_to_unicode: BTreeMap::new(),
                });

            let mut record_code = |code: u32, byte_len: u8| {
                let eff_len = if is_two_byte && code <= 0xFFFF {
                    2
                } else if byte_len > 0 {
                    byte_len
                } else if code <= 0xFF {
                    1
                } else if code <= 0xFFFF {
                    2
                } else {
                    4
                };
                if let Some(prev) = plan.uniform_code_len
                    && prev != eff_len
                {
                    plan.uniform_code_len = None;
                }
                let bytes = encode_code_with_len(code, eff_len, is_two_byte);
                let mut combined_text = String::new();
                for ch in fu.font.decode(&bytes) {
                    if let Some(gid) = ch.glyph {
                        entry.used_glyphs.insert(gid.0);
                        plan.used_code_glyphs.entry(code).or_insert(gid.0);
                    }
                    let txt = ch.text.as_str();
                    if !txt.is_empty() {
                        combined_text.push_str(txt);
                    }
                }
                if !combined_text.is_empty()
                    && !combined_text
                        .chars()
                        .any(|c| matches!(c, '\0' | '\u{FEFF}' | '\u{FFFE}'))
                {
                    plan.code_to_unicode.entry(code).or_insert(combined_text);
                }
            };

            if !fu.code_lengths.is_empty() {
                for (code, byte_len) in fu.code_lengths {
                    record_code(code, byte_len);
                }
            } else {
                for code in fu.codes {
                    let guessed_len = if is_two_byte && code <= 0xFFFF {
                        2
                    } else if code <= 0xFF {
                        1
                    } else if code <= 0xFFFF {
                        2
                    } else {
                        4
                    };
                    record_code(code, guessed_len);
                }
            }
        }
    }

    let mut edit = Edit::new(file);
    let mut report = ResubsetReport::default();

    // 2. Subset each font stream referenced by the font descriptor (or descendant font).
    for (_, mut entry) in by_descriptor {
        cancel.check()?;
        let desc_ref = entry.desc_ref;
        let Object::Dict(desc_dict) = file.object(desc_ref) else {
            continue;
        };
        let Some((stream_key, orig_stream)) = find_font_stream(file, &desc_dict) else {
            continue;
        };

        report.fonts_inspected += 1;

        // If another font dictionary in the file (e.g. an AcroForm font, rollover/down
        // appearance, or unvisited stream) shares this `/FontDescriptor`, skip subsetting so
        // its glyphs are never stripped.
        if let Some(referrers) = all_descriptor_referrers.get(&desc_ref.number)
            && referrers.iter().any(|id| !entry.fonts.contains_key(id))
        {
            file.diagnostics().warn(format!(
                "font {} not resubsetted: font descriptor is shared with an unvisited or protected font dictionary",
                entry.font_name
            ));
            continue;
        }

        // Preserve `cmap` whenever any referencing font's `/ToUnicode` is absent, unparseable,
        // or incomplete for the codes actually drawn on pages.
        for plan in entry.fonts.values() {
            let tu_complete = plan.has_to_unicode
                && plan.to_unicode_cmap.as_ref().is_some_and(|cmap| {
                    plan.used_code_glyphs
                        .keys()
                        .all(|&code| cmap.unicode(code).is_some())
                });
            if !tu_complete {
                entry.keep_cmap = true;
            }
        }

        // Symbolic simple fonts without a complete `/ToUnicode` rely on raw `post`, `OS/2`, and
        // symbolic `cmap` subtables for PDFium text copying; skip subsetting them safely.
        let desc_flags = file.get(&desc_dict, "Flags").as_int().unwrap_or(0);
        let is_symbolic = desc_flags & 4 != 0 && desc_flags & 32 == 0;
        if is_symbolic
            && entry.fonts.values().any(|plan| {
                !plan.is_composite
                    && !(plan.has_to_unicode
                        && plan.to_unicode_cmap.as_ref().is_some_and(|cmap| {
                            plan.used_code_glyphs
                                .keys()
                                .all(|&code| cmap.unicode(code).is_some())
                        }))
            })
        {
            file.diagnostics().warn(format!(
                "font {} not resubsetted: symbolic simple font without complete /ToUnicode",
                entry.font_name
            ));
            continue;
        }

        let raw_program = file.stream_bytes(&orig_stream).data;
        if raw_program.is_empty() {
            continue;
        }
        let orig_font = Font::from_bytes(Arc::from(raw_program.clone()), 0).ok();
        let orig_subtype = read::name(file, &orig_stream.dict, "Subtype");
        let embed_opts = EmbedOptions {
            cmap: if entry.keep_cmap {
                CmapPolicy::Keep
            } else {
                CmapPolicy::Drop
            },
            keying: CffKeying::Preserve,
            container: if orig_subtype.as_deref() == Some("OpenType") {
                CffContainer::OpenType
            } else {
                CffContainer::Bare
            },
        };

        let subsetted = match font_file(&raw_program, 0, &entry.used_glyphs, &embed_opts) {
            Ok(built) => built,
            Err(error) => {
                file.diagnostics()
                    .warn(format!("font {} not resubsetted: {error}", entry.font_name));
                continue;
            }
        };

        if subsetted.kind == FontFileKind::Type1 {
            continue;
        }
        if subsetted.kind.descriptor_key() != stream_key
            || (subsetted.kind != FontFileKind::TrueType
                && subsetted.kind.stream_subtype() != orig_subtype.as_deref())
        {
            file.diagnostics().warn(format!(
                "font {} not resubsetted: subset container kind changed",
                entry.font_name
            ));
            continue;
        }

        // Verify the subsetted font program retains every used outline, advance width,
        // simple-font glyph-name resolution, and Unicode/glyph-name mapping relied upon when
        // `/ToUnicode` is absent or incomplete (skipping fonts whose copied text would change
        // after `post` or `cmap` stripping).
        if let Some(orig) = orig_font.as_ref() {
            let Ok(sub) = Font::from_bytes(Arc::from(subsetted.data.clone()), 0) else {
                file.diagnostics().warn(format!(
                    "font {} not resubsetted: subsetted program could not be reparsed",
                    entry.font_name
                ));
                continue;
            };
            if !verify_subset_outlines_and_widths(orig, &sub, &entry.used_glyphs) {
                file.diagnostics().warn(format!(
                    "font {} not resubsetted: subset altered a used glyph outline or width",
                    entry.font_name
                ));
                continue;
            }
            let simple_lookup_ok = entry.fonts.values().all(|plan| {
                plan.is_composite
                    || verify_simple_font_lookup(
                        orig,
                        &sub,
                        plan.simple_encoding.as_ref(),
                        &plan.used_code_glyphs,
                        &plan.code_to_unicode,
                    )
            });
            if !simple_lookup_ok {
                file.diagnostics().warn(format!(
                    "font {} not resubsetted: simple font relies on glyph names removed during subsetting",
                    entry.font_name
                ));
                continue;
            }

            // Fill in any remaining Unicode mappings from the original font's `cmap` ONLY for
            // Identity-H/V composite fonts lacking `/ToUnicode` so symbols like Greek letters and
            // primes survive without altering simple or predefined-CMap fonts.
            for plan in entry.fonts.values_mut() {
                if plan.is_composite && plan.is_identity_cmap && !plan.has_to_unicode {
                    for (&code, &gid) in &plan.used_code_glyphs {
                        if plan.code_to_unicode.contains_key(&code) {
                            continue;
                        }
                        if let Some(ch) = orig
                            .char_for_glyph(GlyphId(gid))
                            .filter(|&c| !matches!(c, '\0' | '\u{FEFF}' | '\u{FFFE}'))
                        {
                            plan.code_to_unicode.insert(code, ch.to_string());
                        }
                    }
                }
            }

            // Verify every code not already covered by an existing `/ToUnicode` stream retains
            // identical glyph-name and `cmap` mappings in the subsetted font (otherwise PDFium
            // text extraction could change when `post` is stripped by TrueType subsetting).
            let text_fidelity_ok = entry.fonts.values().all(|plan| {
                let will_synthesize_tu = plan.is_composite
                    && plan.is_identity_cmap
                    && !plan.has_to_unicode
                    && !plan.used_code_glyphs.is_empty()
                    && plan
                        .used_code_glyphs
                        .keys()
                        .all(|code| plan.code_to_unicode.contains_key(code));
                for (&code, &gid) in &plan.used_code_glyphs {
                    if gid == 0 {
                        continue;
                    }
                    if plan
                        .to_unicode_cmap
                        .as_ref()
                        .is_some_and(|cmap| cmap.unicode(code).is_some())
                    {
                        continue;
                    }
                    let glyph = GlyphId(gid);
                    let orig_name = orig.glyph_name(glyph);
                    let sub_name = sub.glyph_name(glyph);
                    let orig_char = orig.char_for_glyph(glyph);
                    let sub_char = sub.char_for_glyph(glyph);
                    if will_synthesize_tu {
                        // Only rely on synthesized `/ToUnicode` when `orig` had a direct `cmap`
                        // mapping (not solely a stripped `post` glyph name).
                        if orig_name.is_some() && sub_name != orig_name && orig_char.is_none() {
                            return false;
                        }
                    } else {
                        if orig_name.is_some() && sub_name != orig_name {
                            return false;
                        }
                        if orig_char.is_some() && sub_char != orig_char {
                            return false;
                        }
                    }
                }
                true
            });
            if !text_fidelity_ok {
                file.diagnostics().warn(format!(
                    "font {} not resubsetted: subset stripped glyph-name or cmap metadata needed for text copy",
                    entry.font_name
                ));
                continue;
            }
        }

        // Synthesize `/ToUnicode` ONLY for Identity-H/V composite fonts that lacked `/ToUnicode`
        // and have 100% verified mappings for every used code. Never attach a synthetic
        // `/ToUnicode` onto simple fonts or predefined-CMap CJK fonts, where doing so would
        // override PDFium's native `/Encoding` or Adobe character-collection text extraction.
        let mut new_to_unicode_streams: Vec<(ObjRef, Vec<u8>)> = Vec::new();
        for plan in entry.fonts.values() {
            if plan.is_composite
                && plan.is_identity_cmap
                && !plan.has_to_unicode
                && !plan.used_code_glyphs.is_empty()
                && plan
                    .used_code_glyphs
                    .keys()
                    .all(|code| plan.code_to_unicode.contains_key(code))
                && let Some(code_len) = plan.uniform_code_len
                && matches!(code_len, 1 | 2)
            {
                let tu_raw = write_to_unicode(&plan.code_to_unicode, usize::from(code_len));
                let tu_compressed = encode_flate(&tu_raw, FLATE_LEVEL);
                new_to_unicode_streams.push((plan.font_ref, tu_compressed));
            }
        }

        let compressed = encode_flate(&subsetted.data, FLATE_LEVEL);
        let tu_overhead: usize = new_to_unicode_streams.iter().map(|(_, b)| b.len()).sum();
        let orig_stored = orig_stream.data.len();
        if options.keep_smaller_only && compressed.len().saturating_add(tu_overhead) >= orig_stored
        {
            continue;
        }

        let mut new_stream_dict = Dict::new();
        new_stream_dict.set("Filter", Object::name("FlateDecode"));
        if let Some(&len1) = subsetted.lengths.first() {
            new_stream_dict.set("Length1", read::count(len1));
        }
        if let Some(sub) = subsetted.kind.stream_subtype() {
            new_stream_dict.set("Subtype", Object::name(sub));
        }
        let new_stream_ref = edit.add(Stream::new(new_stream_dict, compressed.clone()));

        let new_key = subsetted.kind.descriptor_key();
        let mut new_desc = Dict::clone(&desc_dict);
        new_desc.remove(stream_key);
        new_desc.set(new_key, new_stream_ref);
        // Keep `/CIDSet` synchronized with the kept glyphs if the original descriptor carried one.
        if new_desc.contains_key("CIDSet") {
            let max_cid = entry.used_glyphs.iter().copied().max().unwrap_or(0);
            let mut bits = vec![0_u8; (max_cid as usize / 8) + 1];
            for &cid in &entry.used_glyphs {
                if let Some(slot) = bits.get_mut(cid as usize / 8) {
                    *slot |= 0x80_u8 >> (cid as usize % 8);
                }
            }
            let mut cidset_dict = Dict::new();
            cidset_dict.set("Filter", Object::name("FlateDecode"));
            let cidset_ref = edit.add(Stream::new(cidset_dict, encode_flate(&bits, FLATE_LEVEL)));
            new_desc.set("CIDSet", cidset_ref);
        }
        edit.set(desc_ref, new_desc);

        for (font_ref, tu_compressed) in new_to_unicode_streams {
            if let Object::Dict(font_dict) = edit.file().object(font_ref)
                && !font_dict.contains_key("ToUnicode")
            {
                let mut tu_dict = Dict::new();
                tu_dict.set("Filter", Object::name("FlateDecode"));
                let tu_ref = edit.add(Stream::new(tu_dict, tu_compressed));
                let mut updated_font = Dict::clone(&font_dict);
                updated_font.set("ToUnicode", tu_ref);
                edit.set(font_ref, updated_font);
            }
        }

        report.fonts_resubsetted += 1;
        report.bytes_before += orig_stored;
        report.bytes_after += compressed.len() + tu_overhead;
    }

    Ok((edit.commit(), report))
}

fn verify_subset_outlines_and_widths(orig: &Font, sub: &Font, used_glyphs: &BTreeSet<u32>) -> bool {
    for &gid in used_glyphs {
        if gid == 0 {
            continue;
        }
        let glyph = GlyphId(gid);
        let orig_has_outline = orig.outline(glyph).is_some_and(|p| !p.is_empty());
        let sub_has_outline = sub.outline(glyph).is_some_and(|p| !p.is_empty());
        if orig_has_outline && !sub_has_outline {
            return false;
        }
        let orig_adv = orig.advance(glyph, WritingMode::Horizontal);
        let sub_adv = sub.advance(glyph, WritingMode::Horizontal);
        if orig_adv.is_finite() && sub_adv.is_finite() && (orig_adv - sub_adv).abs() > 1e-3 {
            return false;
        }
    }
    true
}

fn verify_simple_font_lookup(
    orig: &Font,
    sub: &Font,
    encoding: Option<&Encoding>,
    used_code_glyphs: &BTreeMap<u32, u32>,
    code_to_unicode: &BTreeMap<u32, String>,
) -> bool {
    let Some(enc) = encoding else {
        return true;
    };
    for (&code, &orig_gid) in used_code_glyphs {
        if orig_gid == 0 {
            continue;
        }
        let Ok(byte) = u8::try_from(code) else {
            continue;
        };
        let Some(gname) = enc.name(byte) else {
            continue;
        };
        let target = GlyphId(orig_gid);
        if orig.glyph_for_name(gname) == Some(target) && sub.glyph_for_name(gname) != Some(target) {
            // The subsetted font lost the `post`/CFF glyph name for this used code. Allow it
            // only if the subset's Unicode `cmap` still maps the exact same character to the exact
            // same GID (otherwise PDFium and RuPDF would render `.notdef` or a wrong glyph).
            let resolved_via_cmap = code_to_unicode
                .get(&code)
                .and_then(|s| s.chars().next())
                .or_else(|| enc.unicode(byte).and_then(|s| s.chars().next()))
                .is_some_and(|ch| sub.glyph_for_char(ch) == Some(target));
            if !resolved_via_cmap {
                return false;
            }
        }
    }
    true
}

fn read_simple_encoding(file: &File, font_dict: &Dict) -> Encoding {
    let is_truetype = read::name(file, font_dict, "Subtype").as_deref() == Some("TrueType");
    let default_base = if is_truetype {
        BaseEncoding::WinAnsi
    } else {
        BaseEncoding::Standard
    };
    match file.get(font_dict, "Encoding") {
        Object::Name(name) => {
            let base = BaseEncoding::from_pdf_name(&name.to_text()).unwrap_or(default_base);
            Encoding::new(Some(base))
        }
        Object::Dict(dict) => {
            let base = read::name(file, &dict, "BaseEncoding")
                .and_then(|n| BaseEncoding::from_pdf_name(&n))
                .or(Some(default_base));
            let mut enc = Encoding::new(base);
            let mut code = 0_u16;
            for item in read::array(file, &dict, "Differences") {
                match file.resolve(&item) {
                    Object::Int(n) if (0..=255).contains(&n) => code = n as u16,
                    Object::Name(gname) => {
                        if let Ok(byte) = u8::try_from(code) {
                            enc.set_difference(byte, &gname.to_text());
                        }
                        code = code.saturating_add(1);
                    }
                    _ => {}
                }
            }
            enc
        }
        _ => Encoding::new(Some(default_base)),
    }
}

fn is_composite_font(file: &File, font_dict: &Dict) -> bool {
    read::name(file, font_dict, "Subtype").as_deref() == Some("Type0")
        || font_dict.contains_key("DescendantFonts")
}

fn is_identity_composite(file: &File, font_dict: &Dict) -> bool {
    if !is_composite_font(file, font_dict) {
        return false;
    }
    matches!(
        read::name(file, font_dict, "Encoding").as_deref(),
        Some("Identity-H" | "Identity-V")
    )
}

fn parse_font_to_unicode(file: &File, font_dict: &Dict) -> Option<CMap> {
    match file.get(font_dict, "ToUnicode") {
        Object::Stream(stream) => {
            let data = file.stream_bytes(&stream).data;
            CMap::parse(&data, &NoCMaps).ok()
        }
        Object::Name(name) => match name.to_text().as_ref() {
            "Identity-H" | "Identity" => Some(CMap::identity_unicode(WritingMode::Horizontal)),
            "Identity-V" => Some(CMap::identity_unicode(WritingMode::Vertical)),
            _ => None,
        },
        _ => None,
    }
}

/// Maps each `/FontDescriptor` indirect object number to the set of top-level `/Font` indirect
/// object numbers (simple fonts and `Type0` parent fonts) that refer to it anywhere in `file`.
fn descriptor_referrers(file: &File) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut map: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for id in file.object_ids() {
        let Object::Dict(dict) = file.object(id) else {
            continue;
        };
        let subtype = read::name(file, &dict, "Subtype");
        if matches!(subtype.as_deref(), Some("CIDFontType0" | "CIDFontType2")) {
            continue;
        }
        if let Some(desc_ref) = find_descriptor_ref(file, &dict) {
            map.entry(desc_ref.number).or_default().insert(id.number);
        }
    }
    map
}

fn is_two_byte_composite(file: &File, font_dict: &Dict) -> bool {
    if !is_composite_font(file, font_dict) {
        return false;
    }
    match read::name(file, font_dict, "Encoding").as_deref() {
        Some("Identity-H" | "Identity-V") => true,
        Some(name) if name.contains("UCS2") || name.contains("UTF16") => true,
        None => true,
        _ => false,
    }
}

fn encode_code_with_len(code: u32, byte_len: u8, is_two_byte_composite: bool) -> Vec<u8> {
    if is_two_byte_composite && code <= 0xFFFF {
        return (code as u16).to_be_bytes().to_vec();
    }
    match byte_len {
        1 => vec![code as u8],
        2 => (code as u16).to_be_bytes().to_vec(),
        3 => {
            let b = code.to_be_bytes();
            vec![b[1], b[2], b[3]]
        }
        4 => code.to_be_bytes().to_vec(),
        _ => encode_code_bytes(code, is_two_byte_composite),
    }
}

fn encode_code_bytes(code: u32, is_two_byte_composite: bool) -> Vec<u8> {
    if is_two_byte_composite && code <= 0xFFFF {
        (code as u16).to_be_bytes().to_vec()
    } else if code <= 0xFF {
        vec![code as u8]
    } else if code <= 0xFFFF {
        (code as u16).to_be_bytes().to_vec()
    } else {
        code.to_be_bytes().to_vec()
    }
}

fn form_font_objects(file: &File) -> HashSet<u32> {
    let mut set = HashSet::new();
    let acro = form(file);
    let dr = read::dict(file, &acro, "DR");
    let fonts = read::dict(file, &dr, "Font");
    for (_, val) in fonts.iter() {
        if let Some(id) = val.as_reference() {
            set.insert(id.number);
        }
    }
    set
}

fn find_descriptor_ref(file: &File, font_dict: &Dict) -> Option<ObjRef> {
    if let Some(desc) = font_dict
        .get("FontDescriptor")
        .and_then(Object::as_reference)
    {
        return Some(desc);
    }
    let descendants = read::array(file, font_dict, "DescendantFonts");
    let first = descendants.first()?;
    let resolved = file.resolve(first);
    resolved
        .as_dict()?
        .get("FontDescriptor")
        .and_then(Object::as_reference)
}

fn find_font_stream(file: &File, desc: &Dict) -> Option<(&'static str, Arc<Stream>)> {
    for key in ["FontFile2", "FontFile3", "FontFile"] {
        if let Some(obj) = desc.get(key)
            && let Some(id) = obj.as_reference()
            && let Object::Stream(stream) = file.object(id)
        {
            return Some((key, stream));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use rupdf_font::FontLibrary;

    use super::*;
    use crate::protect::testing::page_file;
    use crate::resource::LoaderOptions;

    #[test]
    fn resubsets_embedded_truetype_font_with_unused_glyphs() {
        // Build a synthetic TrueType font with 120 glyphs (100+ unused) so subsetting shrinks it.
        let ttf = synthetic_ttf(120);
        let mut edit = Edit::new(&page_file("", "", ""));
        let mut ff_dict = Dict::new();
        ff_dict.set("Length1", read::count(ttf.len()));
        let ff_ref = edit.add(Stream::new(ff_dict, ttf));

        let mut desc = Dict::new();
        desc.set("Type", Object::name("FontDescriptor"));
        desc.set("FontName", Object::name("TestFont"));
        desc.set("FontFile2", ff_ref);
        let desc_ref = edit.add(desc);

        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("TrueType"));
        font.set("BaseFont", Object::name("TestFont"));
        font.set("Encoding", Object::name("WinAnsiEncoding"));
        font.set("FontDescriptor", desc_ref);
        let font_ref = edit.add(font);

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content_ref = edit.add(Stream::new(Dict::new(), b"BT /F1 12 Tf (A) Tj ET".to_vec()));
        let page_id = edit.file().page(0).expect("page").id().expect("id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
        })
        .expect("updates");
        let file = edit.commit();

        let loader = Loader::new(
            file.clone(),
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let (out, report) = resubset_fonts(
            &file,
            &loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("resubsets");
        assert_eq!(report.fonts_inspected, 1);
        assert_eq!(report.fonts_resubsetted, 1);
        assert!(report.bytes_after < report.bytes_before);
        assert_eq!(out.page_count(), 1);
    }

    #[test]
    fn resubsets_identity_h_composite_font_preserving_low_cids() {
        // Verify encode_code_bytes encodes CIDs < 0x100 as 2 big-endian bytes for Identity-H.
        assert_eq!(encode_code_bytes(0x0041, true), vec![0x00, 0x41]);
        assert_eq!(encode_code_bytes(0x0001, true), vec![0x00, 0x01]);
        assert_eq!(encode_code_bytes(0x0041, false), vec![0x41]);

        // Build an embedded Type0 / Identity-H CIDFontType2 with 120 glyphs where the page uses
        // 2-byte codes <0001> and <0002> (both < 0x100!).
        let ttf = synthetic_ttf(120);
        let mut edit = Edit::new(&page_file("", "", ""));
        let mut ff_dict = Dict::new();
        ff_dict.set("Length1", read::count(ttf.len()));
        let ff_ref = edit.add(Stream::new(ff_dict, ttf));

        let mut desc = Dict::new();
        desc.set("Type", Object::name("FontDescriptor"));
        desc.set("FontName", Object::name("TestCID"));
        desc.set("Flags", 4);
        desc.set("FontFile2", ff_ref);
        let desc_ref = edit.add(desc);

        let mut cid_font = Dict::new();
        cid_font.set("Type", Object::name("Font"));
        cid_font.set("Subtype", Object::name("CIDFontType2"));
        cid_font.set("BaseFont", Object::name("TestCID"));
        cid_font.set("CIDToGIDMap", Object::name("Identity"));
        cid_font.set("FontDescriptor", desc_ref);
        cid_font.set("DW", 500);
        let cid_ref = edit.add(cid_font);

        let mut type0 = Dict::new();
        type0.set("Type", Object::name("Font"));
        type0.set("Subtype", Object::name("Type0"));
        type0.set("BaseFont", Object::name("TestCID"));
        type0.set("Encoding", Object::name("Identity-H"));
        type0.set("DescendantFonts", vec![Object::from(cid_ref)]);
        let font_ref = edit.add(type0);

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf <00010002> Tj ET".to_vec(),
        ));
        let page_id = edit.file().page(0).expect("page").id().expect("id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
        })
        .expect("updates");
        let file = edit.commit();

        let loader = Loader::new(
            file.clone(),
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let (out, report) = resubset_fonts(
            &file,
            &loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("resubsets Identity-H");
        assert_eq!(report.fonts_resubsetted, 1);

        // Reload the subsetted embedded font program and verify glyphs 1 and 2 still have outlines!
        let Object::Dict(out_desc) = out.object(desc_ref) else {
            panic!("descriptor");
        };
        let (_, stream) = find_font_stream(&out, &out_desc).expect("font stream");
        let program_bytes = out.stream_bytes(&stream).data;
        let parsed = Font::from_bytes(Arc::from(program_bytes), 0).expect("parses ttf");
        let g1 = parsed.outline(GlyphId(1)).expect("glyph 1 outline");
        let g2 = parsed.outline(GlyphId(2)).expect("glyph 2 outline");
        assert!(!g1.is_empty(), "glyph 1 (<0001>) must be retained");
        assert!(!g2.is_empty(), "glyph 2 (<0002>) must be retained");
    }

    #[test]
    fn resubset_synthesizes_tounicode_preserving_greek_and_math_symbols() {
        let ttf = synthetic_ttf_with_symbol_cmap(120);
        let mut edit = Edit::new(&page_file("", "", ""));
        let mut ff_dict = Dict::new();
        ff_dict.set("Length1", read::count(ttf.len()));
        let ff_ref = edit.add(Stream::new(ff_dict, ttf));

        let mut desc = Dict::new();
        desc.set("Type", Object::name("FontDescriptor"));
        desc.set("FontName", Object::name("MathSymCID"));
        desc.set("Flags", 4);
        desc.set("FontFile2", ff_ref);
        let desc_ref = edit.add(desc);

        let mut cid_font = Dict::new();
        cid_font.set("Type", Object::name("Font"));
        cid_font.set("Subtype", Object::name("CIDFontType2"));
        cid_font.set("BaseFont", Object::name("MathSymCID"));
        cid_font.set("CIDToGIDMap", Object::name("Identity"));
        cid_font.set("FontDescriptor", desc_ref);
        cid_font.set("DW", 500);
        let cid_ref = edit.add(cid_font);

        // Deliberately omit /ToUnicode so text extraction relies on the embedded cmap before
        // resubsetting.
        let mut type0 = Dict::new();
        type0.set("Type", Object::name("Font"));
        type0.set("Subtype", Object::name("Type0"));
        type0.set("BaseFont", Object::name("MathSymCID"));
        type0.set("Encoding", Object::name("Identity-H"));
        type0.set("DescendantFonts", vec![Object::from(cid_ref)]);
        let font_ref = edit.add(type0);

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf <00010002> Tj ET".to_vec(),
        ));
        let page_id = edit.file().page(0).expect("page").id().expect("id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
        })
        .expect("updates");
        let file = edit.commit();

        let loader = Loader::new(
            file.clone(),
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let (out, report) = resubset_fonts(
            &file,
            &loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("resubsets symbol CID font");
        assert_eq!(report.fonts_resubsetted, 1);

        let Object::Dict(out_font) = out.object(font_ref) else {
            panic!("font dict");
        };
        assert!(
            out_font.contains_key("ToUnicode"),
            "resubset_fonts must synthesize /ToUnicode when the source font lacked one"
        );

        let out_loader = Loader::new(
            out.clone(),
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let usage = page_usage(&out_loader, 0, &CancelToken::default()).expect("page usage");
        let decoded: String = usage.fonts[0]
            .font
            .decode(&[0x00, 0x01, 0x00, 0x02])
            .map(|ch| ch.text.as_str().to_owned())
            .collect();
        assert_eq!(
            decoded, "\u{03C9}\u{2032}",
            "Greek omega and prime symbols must survive clean -S resubsetting"
        );
    }

    #[test]
    fn resubset_skips_post_dependent_simple_truetype_font_to_avoid_visual_diff() {
        let ttf = synthetic_ttf_with_post_only_names(120);
        let parsed_orig = Font::from_bytes(Arc::from(ttf.clone()), 0).expect("parses post ttf");
        assert_eq!(parsed_orig.glyph_for_name("omega"), Some(GlyphId(1)));
        assert_eq!(parsed_orig.glyph_for_name("minute"), Some(GlyphId(2)));

        let mut edit = Edit::new(&page_file("", "", ""));
        let mut ff_dict = Dict::new();
        ff_dict.set("Length1", read::count(ttf.len()));
        let ff_ref = edit.add(Stream::new(ff_dict, ttf));

        let mut desc = Dict::new();
        desc.set("Type", Object::name("FontDescriptor"));
        desc.set("FontName", Object::name("PostOnlySym"));
        desc.set("Flags", 32);
        desc.set("FontFile2", ff_ref);
        let desc_ref = edit.add(desc);

        let mut enc = Dict::new();
        enc.set("Type", Object::name("Encoding"));
        enc.set("BaseEncoding", Object::name("WinAnsiEncoding"));
        enc.set(
            "Differences",
            vec![
                Object::Int(1),
                Object::name("omega"),
                Object::name("minute"),
            ],
        );

        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("TrueType"));
        font.set("BaseFont", Object::name("PostOnlySym"));
        font.set("Encoding", enc);
        font.set("FontDescriptor", desc_ref);
        let font_ref = edit.add(font);

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf <0102> Tj ET".to_vec(),
        ));
        let page_id = edit.file().page(0).expect("page").id().expect("id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
        })
        .expect("updates");
        let file = edit.commit();

        let loader = Loader::new(
            file.clone(),
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let (_, report) = resubset_fonts(
            &file,
            &loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("resubset completes safely");
        assert_eq!(report.fonts_inspected, 1);
        assert_eq!(
            report.fonts_resubsetted, 0,
            "simple TrueType font whose /Differences names rely on the `post` table must not be broken by subsetting"
        );
    }

    #[test]
    fn resubset_never_injects_tounicode_on_simple_fonts_and_skips_symbolic_or_shared() {
        // 1. Simple non-symbolic WinAnsi font without `post` or `/ToUnicode`: subsetting succeeds
        //    and MUST NOT inject a synthetic `/ToUnicode` (leaving PDFium's WinAnsi copy intact).
        let ttf = synthetic_ttf(120);
        let mut edit = Edit::new(&page_file("", "", ""));
        let mut ff_dict = Dict::new();
        ff_dict.set("Length1", read::count(ttf.len()));
        let ff_ref = edit.add(Stream::new(ff_dict, ttf));

        let mut desc = Dict::new();
        desc.set("Type", Object::name("FontDescriptor"));
        desc.set("FontName", Object::name("PlainSimple"));
        desc.set("Flags", 32);
        desc.set("FontFile2", ff_ref);
        let desc_ref = edit.add(desc);

        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("TrueType"));
        font.set("BaseFont", Object::name("PlainSimple"));
        font.set("Encoding", Object::name("WinAnsiEncoding"));
        font.set("FontDescriptor", desc_ref);
        let font_ref = edit.add(font);

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        let content_ref = edit.add(Stream::new(Dict::new(), b"BT /F1 12 Tf (A) Tj ET".to_vec()));
        let page_id = edit.file().page(0).expect("page").id().expect("id");
        edit.update_dict(page_id, |d| {
            d.set("Resources", res);
            d.set("Contents", content_ref);
        })
        .expect("updates");
        let file = edit.commit();

        let loader = Loader::new(
            file.clone(),
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let (out, report) = resubset_fonts(
            &file,
            &loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("resubsets simple font");
        assert_eq!(report.fonts_resubsetted, 1);
        let Object::Dict(out_font) = out.object(font_ref) else {
            panic!("font dict");
        };
        assert!(
            !out_font.contains_key("ToUnicode"),
            "simple font without /ToUnicode must NOT receive a synthetic /ToUnicode stream"
        );

        // 2. Symbolic simple TrueType font without /ToUnicode MUST be skipped safely.
        let mut edit_sym = Edit::new(&file);
        edit_sym
            .update_dict(desc_ref, |d| {
                d.set("Flags", 4);
            })
            .expect("updates descriptor flags");
        let sym_file = edit_sym.commit();
        let sym_loader = loader.with_file(sym_file.clone());
        let (_, sym_report) = resubset_fonts(
            &sym_file,
            &sym_loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("symbolic simple font skipped cleanly");
        assert_eq!(
            sym_report.fonts_resubsetted, 0,
            "symbolic simple font without /ToUnicode must be skipped to preserve text copy"
        );

        // 3. Shared `/FontDescriptor` with an unvisited second font dictionary MUST be skipped.
        let mut edit_shared = Edit::new(&file);
        let mut extra_font = Dict::new();
        extra_font.set("Type", Object::name("Font"));
        extra_font.set("Subtype", Object::name("TrueType"));
        extra_font.set("BaseFont", Object::name("PlainSimple"));
        extra_font.set("Encoding", Object::name("WinAnsiEncoding"));
        extra_font.set("FontDescriptor", desc_ref);
        let _extra_ref = edit_shared.add(extra_font);
        let shared_file = edit_shared.commit();
        let shared_loader = loader.with_file(shared_file.clone());
        let (_, shared_report) = resubset_fonts(
            &shared_file,
            &shared_loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("shared descriptor skipped cleanly");
        assert_eq!(
            shared_report.fonts_resubsetted, 0,
            "descriptor shared with an unvisited font dictionary must be skipped safely"
        );

        // 4. Composite font with a PARTIAL `/ToUnicode` (maps only <0001>, omits <0002>) MUST keep
        //    its `cmap` table so <0002> preserves its Unicode mapping after subsetting.
        let sym_ttf = synthetic_ttf_with_symbol_cmap(120);
        let mut edit_partial = Edit::new(&page_file("", "", ""));
        let mut ff2_dict = Dict::new();
        ff2_dict.set("Length1", read::count(sym_ttf.len()));
        let ff2_ref = edit_partial.add(Stream::new(ff2_dict, sym_ttf));
        let mut desc2 = Dict::new();
        desc2.set("Type", Object::name("FontDescriptor"));
        desc2.set("FontName", Object::name("PartialTU"));
        desc2.set("Flags", 4);
        desc2.set("FontFile2", ff2_ref);
        let desc2_ref = edit_partial.add(desc2);
        let mut cid2 = Dict::new();
        cid2.set("Type", Object::name("Font"));
        cid2.set("Subtype", Object::name("CIDFontType2"));
        cid2.set("BaseFont", Object::name("PartialTU"));
        cid2.set("CIDToGIDMap", Object::name("Identity"));
        cid2.set("FontDescriptor", desc2_ref);
        cid2.set("DW", 500);
        let cid2_ref = edit_partial.add(cid2);

        let mut partial_map = BTreeMap::new();
        partial_map.insert(1_u32, "\u{03C9}".to_owned());
        let partial_tu = write_to_unicode(&partial_map, 2);
        let partial_tu_ref = edit_partial.add(Stream::new(Dict::new(), partial_tu));

        let mut t0 = Dict::new();
        t0.set("Type", Object::name("Font"));
        t0.set("Subtype", Object::name("Type0"));
        t0.set("BaseFont", Object::name("PartialTU"));
        t0.set("Encoding", Object::name("Identity-H"));
        t0.set("DescendantFonts", vec![Object::from(cid2_ref)]);
        t0.set("ToUnicode", partial_tu_ref);
        let t0_ref = edit_partial.add(t0);

        let mut fonts2 = Dict::new();
        fonts2.set("F1", t0_ref);
        let mut res2 = Dict::new();
        res2.set("Font", fonts2);
        let content2 = edit_partial.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf <00010002> Tj ET".to_vec(),
        ));
        let p2_id = edit_partial.file().page(0).expect("page").id().expect("id");
        edit_partial
            .update_dict(p2_id, |d| {
                d.set("Resources", res2);
                d.set("Contents", content2);
            })
            .expect("updates");
        let partial_file = edit_partial.commit();
        let partial_loader = loader.with_file(partial_file.clone());
        let (partial_out, partial_rep) = resubset_fonts(
            &partial_file,
            &partial_loader,
            &ResubsetOptions::new(),
            &CancelToken::default(),
        )
        .expect("resubsets partial-TU composite font");
        assert_eq!(partial_rep.fonts_resubsetted, 1);
        let out_partial_loader = loader.with_file(partial_out);
        let usage = page_usage(&out_partial_loader, 0, &CancelToken::default()).expect("usage");
        let decoded: String = usage.fonts[0]
            .font
            .decode(&[0x00, 0x01, 0x00, 0x02])
            .map(|ch| ch.text.as_str().to_owned())
            .collect();
        assert_eq!(
            decoded, "\u{03C9}\u{2032}",
            "partial /ToUnicode must keep cmap intact so unmapped code <0002> preserves prime"
        );
    }

    fn synthetic_ttf_with_symbol_cmap(glyphs: u16) -> Vec<u8> {
        let mut cmap = Vec::new();
        // Header: version 0, 1 subtable: platform 3 (Windows), encoding 10 (Unicode full), offset 12.
        cmap.extend(0_u16.to_be_bytes());
        cmap.extend(1_u16.to_be_bytes());
        cmap.extend(3_u16.to_be_bytes());
        cmap.extend(10_u16.to_be_bytes());
        cmap.extend(12_u32.to_be_bytes());
        // Format 12 subtable: U+03C9 (omega) -> GID 1, U+2032 (prime) -> GID 2.
        cmap.extend(12_u16.to_be_bytes());
        cmap.extend(0_u16.to_be_bytes());
        cmap.extend(40_u32.to_be_bytes());
        cmap.extend(0_u32.to_be_bytes());
        cmap.extend(2_u32.to_be_bytes());
        for (cp, gid) in [(0x03C9_u32, 1_u32), (0x2032_u32, 2_u32)] {
            cmap.extend(cp.to_be_bytes());
            cmap.extend(cp.to_be_bytes());
            cmap.extend(gid.to_be_bytes());
        }
        build_synthetic_ttf(glyphs, cmap, None)
    }

    fn synthetic_ttf_with_post_only_names(glyphs: u16) -> Vec<u8> {
        let words = |values: &[i32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|v| (*v as u16).to_be_bytes())
                .collect()
        };
        // Format 6 cmap mapping only 'A' (65) -> glyph 3 (not omega/minute!).
        let mut cmap = words(&[0, 1, 3, 1, 0, 12]);
        cmap.extend(words(&[6, 12, 0, 65, 1, 3]));

        // Format 2.0 `post` table naming GID 1 = "omega" and GID 2 = "minute".
        let mut post = Vec::new();
        post.extend(0x0002_0000_u32.to_be_bytes()); // version 2.0
        post.extend([0_u8; 28]); // italicAngle..maxMemType1
        post.extend(glyphs.to_be_bytes());
        for gid in 0..glyphs {
            let name_idx: u16 = match gid {
                1 => 258,
                2 => 259,
                _ => 0,
            };
            post.extend(name_idx.to_be_bytes());
        }
        post.push(5);
        post.extend_from_slice(b"omega");
        post.push(6);
        post.extend_from_slice(b"minute");

        build_synthetic_ttf(glyphs, cmap, Some(post))
    }

    fn synthetic_ttf(glyphs: u16) -> Vec<u8> {
        let words = |values: &[i32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|v| (*v as u16).to_be_bytes())
                .collect()
        };
        // Format 6 cmap mapping 'A' (65) -> glyph 1.
        let mut cmap = words(&[0, 1, 3, 1, 0, 12]);
        cmap.extend(words(&[6, 12, 0, 65, 1, 1]));
        build_synthetic_ttf(glyphs, cmap, None)
    }

    fn build_synthetic_ttf(glyphs: u16, cmap: Vec<u8>, post: Option<Vec<u8>>) -> Vec<u8> {
        let words = |values: &[i32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|v| (*v as u16).to_be_bytes())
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
        let hmtx = (0..count).flat_map(|n| words(&[n * 10 + 400, 0])).collect();
        let glyf = glyph.repeat(usize::from(glyphs));
        let half = glyph.len() as i32 / 2;
        let loca = (0..=count).flat_map(|n| words(&[n * half])).collect();

        let mut parts: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"cmap", cmap),
            (b"glyf", glyf),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
        ];
        if let Some(post_table) = post {
            parts.push((b"post", post_table));
        }
        let num_tables = parts.len() as i32;
        let mut out = words(&[1, 0, num_tables, 64, 2, 48]);
        let mut offset = 12 + parts.len() * 16;
        for (tag, data) in &parts {
            out.extend(*tag);
            out.extend([0; 4]);
            out.extend((offset as u32).to_be_bytes());
            out.extend((data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in parts {
            out.extend(&data);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    }
}
