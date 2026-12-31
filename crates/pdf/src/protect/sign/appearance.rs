//! Visible signature appearance Form `XObject`s (ISO 32000-2, 12.7.5.5).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::LazyLock;

use rupdf_codec::crypto::sha256;
use rupdf_codec::encode_flate;
use rupdf_core::Rect;
use rupdf_core::number::format_real_f32;
use rupdf_font::cmap::write_to_unicode;
use rupdf_font::encoding::{BaseEncoding, Encoding};
use rupdf_font::subset::{
    CffContainer, CffKeying, CmapPolicy, EmbedOptions, FontFileKind, font_file,
};
use rupdf_font::{Font, FontLibrary, GlyphId, WritingMode};

use crate::protect::read;
use crate::syntax::{Dict, Edit, File, ObjRef, Object, PdfDate, Stream};
use crate::writer::XmpPacket;

const FLATE_LEVEL: u8 = 6;

static BUNDLED_FONTS: LazyLock<FontLibrary> = LazyLock::new(FontLibrary::bundled);

/// Device color space to emit in the visible signature appearance stream so it matches any
/// document `GTS_PDFA1` `OutputIntent` without introducing uncalibrated device colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppearanceColorSpace {
    Gray,
    Rgb,
    Cmyk,
}

/// Visual appearance for a visible digital signature widget.
///
/// Coordinates in [`Self::rect`] are in **page space** (origin at the top-left of the visible
/// page, y pointing down, in points), matching `rupdf_core::page_space::PageGeometry`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct VisibleAppearance {
    /// Zero-based page index where the signature box is placed.
    pub page: usize,
    /// Bounding box of the visible signature in page space.
    pub rect: Rect,
    /// Heading line, such as `"Digitally signed by Ada Lovelace"`.
    /// When `None`, one is built from the signer's certificate common name.
    pub title: Option<String>,
    /// Extra detail lines shown under the heading. When empty, lines are built from the signer's
    /// name, reason, location, and signing time.
    pub lines: Vec<String>,
    /// Optional RGB background fill color (each channel in `0.0..=1.0`).
    pub background: Option<[f32; 3]>,
    /// Optional RGB border color (each channel in `0.0..=1.0`).
    pub border_color: Option<[f32; 3]>,
    /// Border thickness in points. Zero omits the border.
    pub border_width: f32,
    /// RGB text color (each channel in `0.0..=1.0`).
    pub text_color: [f32; 3],
    /// Font size in points, or `None` to fit the lines inside the rectangle automatically.
    pub font_size: Option<f32>,
}

impl VisibleAppearance {
    /// Creates a visible appearance at `rect` on `page` with a subtle border and dark text.
    #[must_use]
    pub fn new(page: usize, rect: Rect) -> Self {
        Self {
            page,
            rect,
            title: None,
            lines: Vec::new(),
            background: Some([0.97, 0.98, 0.99]),
            border_color: Some([0.25, 0.30, 0.38]),
            border_width: 0.75,
            text_color: [0.1, 0.1, 0.12],
            font_size: None,
        }
    }
}

/// Information used to populate default text lines when the caller leaves them empty.
pub(super) struct AppearanceInfo<'a> {
    pub(super) signer_name: &'a str,
    pub(super) reason: Option<&'a str>,
    pub(super) location: Option<&'a str>,
    pub(super) signing_time: Option<i64>,
}

/// Builds a concise accessibility description (`/Contents`, `/TU`, and `<Form> /Alt`) for a
/// visible signature widget annotation.
pub(super) fn signature_description(
    appearance: &VisibleAppearance,
    info: &AppearanceInfo<'_>,
) -> String {
    if let Some(title) = appearance
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return title.to_owned();
    }
    let signer = info.signer_name.trim();
    if !signer.is_empty() {
        return format!("Digital signature by {signer}");
    }
    "Digital signature".to_owned()
}

/// Builds a self-contained Form `XObject` stream representing a visible signature appearance.
///
/// Embeds bundled sans-serif font programs (`NimbusSans-Regular` / `NimbusSans-Bold`) as
/// indirect `/Font` objects with `/FontDescriptor`, `/FontFile3` (`/Type1C`), exact `/Widths`,
/// and `/ToUnicode` so visible signatures preserve `PDF/A` and `PDF/UA` conformance.
pub(super) fn build_appearance_stream(
    edit: &mut Edit,
    appearance: &VisibleAppearance,
    pdf_rect: Rect,
    info: &AppearanceInfo<'_>,
) -> ObjRef {
    let width = pdf_rect.width().max(1.0);
    let height = pdf_rect.height().max(1.0);

    let mut all_lines = Vec::new();
    let heading = appearance.title.clone().unwrap_or_else(|| {
        if info.signer_name.is_empty() {
            "Digitally signed".to_owned()
        } else {
            format!("Digitally signed by {}", info.signer_name)
        }
    });
    if !heading.is_empty() {
        all_lines.push(heading);
    }
    if appearance.lines.is_empty() {
        if let Some(reason) = info.reason.filter(|s| !s.is_empty()) {
            all_lines.push(format!("Reason: {reason}"));
        }
        if let Some(location) = info.location.filter(|s| !s.is_empty()) {
            all_lines.push(format!("Location: {location}"));
        }
        if let Some(time) = info.signing_time.and_then(PdfDate::from_unix) {
            all_lines.push(format!(
                "Date: {:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                time.year, time.month, time.day, time.hour, time.minute, time.second
            ));
        }
    } else {
        all_lines.extend(appearance.lines.iter().cloned());
    }

    let pad = (width.min(height) * 0.08).clamp(2.0, 8.0);
    let inner_w = (width - 2.0 * pad).max(1.0);
    let inner_h = (height - 2.0 * pad).max(1.0);
    let line_count = all_lines.len().max(1) as f32;
    let max_chars = all_lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(1)
        .max(1) as f32;

    let size = appearance.font_size.unwrap_or_else(|| {
        // Fit both vertically (1.25x line height) and horizontally (~0.52em average width).
        let by_height = inner_h / (line_count * 1.28);
        let by_width = inner_w / (max_chars * 0.54);
        by_height.min(by_width).clamp(4.0, 12.0)
    });
    let leading = size * 1.25;

    let color_space = detect_appearance_color_space(edit.file());
    let is_pdfa_1 = XmpPacket::from_file(edit.file()).is_some_and(|xmp| xmp.pdfa_part == Some(1));

    let mut content = String::new();
    let num = format_real_f32;

    content.push_str("q\n");
    if let Some(rgb) = appearance.background {
        push_fill_color(&mut content, color_space, rgb);
        let _ = writeln!(content, "0 0 {} {} re f", num(width), num(height));
    }
    if let Some(rgb) = appearance.border_color
        && appearance.border_width > 0.0
    {
        let bw = appearance.border_width;
        let half = bw * 0.5;
        let rw = (width - bw).max(0.0);
        let rh = (height - bw).max(0.0);
        let _ = write!(content, "{} w ", num(bw));
        push_stroke_color(&mut content, color_space, rgb);
        let _ = writeln!(
            content,
            "{} {} {} {} re S",
            num(half),
            num(half),
            num(rw),
            num(rh)
        );
    }

    let mut used_f1: BTreeSet<u8> = BTreeSet::new();
    let mut used_f2: BTreeSet<u8> = BTreeSet::new();

    if !all_lines.is_empty() {
        // Clip text strictly inside the padded area.
        let _ = writeln!(
            content,
            "{} {} {} {} re W n",
            num(pad),
            num(pad),
            num(inner_w),
            num(inner_h)
        );
        push_fill_color(&mut content, color_space, appearance.text_color);
        content.push_str("BT\n");
        let start_y = height - pad - size * 0.9;
        for (index, line) in all_lines.iter().enumerate() {
            let encoded = encode_win_ansi_bytes(line);
            let font = if index == 0 {
                used_f2.extend(encoded.iter().copied());
                "/F2"
            } else {
                used_f1.extend(encoded.iter().copied());
                "/F1"
            };
            let line_size = if index == 0 && all_lines.len() > 1 {
                size * 1.05
            } else {
                size
            };
            let y = start_y - (index as f32) * leading;
            let _ = writeln!(
                content,
                "{font} {} Tf\n1 0 0 1 {} {} Tm\n({}) Tj",
                num(line_size),
                num(pad),
                num(y),
                format_pdf_literal(&encoded)
            );
        }
        content.push_str("ET\n");
    }
    content.push_str("Q\n");

    let mut fonts = Dict::new();
    if !used_f1.is_empty() {
        let f1_ref = embed_appearance_font(edit, "Helvetica", &used_f1, is_pdfa_1);
        fonts.set("F1", f1_ref);
    }
    if !used_f2.is_empty() {
        let f2_ref = embed_appearance_font(edit, "Helvetica-Bold", &used_f2, is_pdfa_1);
        fonts.set("F2", f2_ref);
    }

    let mut resources = Dict::new();
    if !fonts.is_empty() {
        resources.set("Font", fonts);
    }

    let mut form_dict = Dict::new();
    form_dict.set("Type", Object::name("XObject"));
    form_dict.set("Subtype", Object::name("Form"));
    form_dict.set("FormType", 1);
    form_dict.set(
        "BBox",
        read::rect_object(Rect::new(0.0, 0.0, width, height)),
    );
    form_dict.set("Resources", resources);

    edit.add(Stream::new(form_dict, content.into_bytes()))
}

fn detect_appearance_color_space(file: &File) -> AppearanceColorSpace {
    let root = file.root();
    if let Object::Array(intents) = file.get(&root, "OutputIntents") {
        for item in intents.iter() {
            let resolved = file.resolve(item);
            let Some(dict) = resolved.as_dict() else {
                continue;
            };
            if !file
                .get(dict, "S")
                .as_name()
                .is_some_and(|n| *n == "GTS_PDFA1")
            {
                continue;
            }
            if let Object::Stream(icc) = file.get(dict, "DestOutputProfile") {
                return match file.get(&icc.dict, "N").as_int() {
                    Some(1) => AppearanceColorSpace::Gray,
                    Some(4) => AppearanceColorSpace::Cmyk,
                    _ => AppearanceColorSpace::Rgb,
                };
            }
        }
    }
    AppearanceColorSpace::Rgb
}

fn push_fill_color(content: &mut String, space: AppearanceColorSpace, rgb: [f32; 3]) {
    let [r, g, b] = rgb.map(|c| c.clamp(0.0, 1.0));
    let num = format_real_f32;
    match space {
        AppearanceColorSpace::Rgb => {
            let _ = writeln!(content, "{} {} {} rg", num(r), num(g), num(b));
        }
        AppearanceColorSpace::Gray => {
            let gray = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
            let _ = writeln!(content, "{} g", num(gray));
        }
        AppearanceColorSpace::Cmyk => {
            let [c, m, y, k] = rgb_to_cmyk(r, g, b);
            let _ = writeln!(content, "{} {} {} {} k", num(c), num(m), num(y), num(k));
        }
    }
}

fn push_stroke_color(content: &mut String, space: AppearanceColorSpace, rgb: [f32; 3]) {
    let [r, g, b] = rgb.map(|c| c.clamp(0.0, 1.0));
    let num = format_real_f32;
    match space {
        AppearanceColorSpace::Rgb => {
            let _ = writeln!(content, "{} {} {} RG", num(r), num(g), num(b));
        }
        AppearanceColorSpace::Gray => {
            let gray = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
            let _ = writeln!(content, "{} G", num(gray));
        }
        AppearanceColorSpace::Cmyk => {
            let [c, m, y, k] = rgb_to_cmyk(r, g, b);
            let _ = writeln!(content, "{} {} {} {} K", num(c), num(m), num(y), num(k));
        }
    }
}

fn rgb_to_cmyk(r: f32, g: f32, b: f32) -> [f32; 4] {
    let max = r.max(g).max(b);
    let k = (1.0 - max).clamp(0.0, 1.0);
    if max <= 1e-6 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / max;
    [
        ((max - r) * inv).clamp(0.0, 1.0),
        ((max - g) * inv).clamp(0.0, 1.0),
        ((max - b) * inv).clamp(0.0, 1.0),
        k,
    ]
}

fn embed_appearance_font(
    edit: &mut Edit,
    std_name: &str,
    used_codes: &BTreeSet<u8>,
    full_embed: bool,
) -> ObjRef {
    let Some(font) = BUNDLED_FONTS.standard14_without_system(std_name) else {
        return fallback_unembedded_font(edit, std_name);
    };
    let Some(raw_bytes) = font.to_bytes() else {
        return fallback_unembedded_font(edit, std_name);
    };

    let enc = Encoding::new(Some(BaseEncoding::WinAnsi));
    let mut used_glyphs: BTreeSet<u32> = BTreeSet::new();
    used_glyphs.insert(0);
    for &code in used_codes {
        if let Some(gid) = winansi_glyph(&font, &enc, code) {
            used_glyphs.insert(gid.0);
        }
    }

    let embed_opts = EmbedOptions {
        cmap: CmapPolicy::Drop,
        keying: CffKeying::Preserve,
        container: CffContainer::Bare,
    };
    let glyphs_to_keep: BTreeSet<u32> = if full_embed {
        (0..font.glyph_count()).collect()
    } else {
        used_glyphs.clone()
    };
    let built = font_file(&raw_bytes, 0, &glyphs_to_keep, &embed_opts).or_else(|_| {
        let all: BTreeSet<u32> = (0..font.glyph_count()).collect();
        font_file(&raw_bytes, 0, &all, &embed_opts)
    });
    let Ok(built) = built else {
        return fallback_unembedded_font(edit, std_name);
    };

    let clean_name = sanitize_ps_name(font.name());
    let base_font = if full_embed {
        clean_name
    } else {
        let tag = subset_tag(&clean_name, &used_glyphs);
        format!("{tag}+{clean_name}")
    };

    let mut fstream_dict = Dict::new();
    if built.kind == FontFileKind::TrueType {
        fstream_dict.set("Length1", read::count(built.data.len()));
    }
    if let Some(sub) = built.kind.stream_subtype() {
        fstream_dict.set("Subtype", Object::name(sub));
    }
    fstream_dict.set("Filter", Object::name("FlateDecode"));
    let fstream_ref = edit.add(Stream::new(
        fstream_dict,
        encode_flate(&built.data, FLATE_LEVEL),
    ));

    let metrics = font.metrics();
    let bbox = font.bbox();
    let notdef_w = font.advance(GlyphId::NOTDEF, WritingMode::Horizontal) * 1000.0;
    let missing_width = if notdef_w > 0.0 && notdef_w.is_finite() {
        notdef_w
    } else {
        500.0
    };
    let stem_v = if font.is_bold() { 120 } else { 80 };
    let cap_height = metrics.cap_height.unwrap_or(metrics.ascent * 0.72) * 1000.0;

    let mut fd = Dict::new();
    fd.set("Type", Object::name("FontDescriptor"));
    fd.set("FontName", Object::name(&base_font));
    fd.set("Flags", 32); // Nonsymbolic (WinAnsiEncoding).
    fd.set(
        "FontBBox",
        read::rect_object(Rect::new(
            (bbox.x0 * 1000.0).round(),
            (bbox.y0 * 1000.0).round(),
            (bbox.x1 * 1000.0).round(),
            (bbox.y1 * 1000.0).round(),
        )),
    );
    fd.set("ItalicAngle", read::number(metrics.italic_angle));
    fd.set("Ascent", read::number((metrics.ascent * 1000.0).round()));
    fd.set("Descent", read::number((metrics.descent * 1000.0).round()));
    fd.set("CapHeight", read::number(cap_height.round()));
    fd.set("StemV", stem_v);
    fd.set("MissingWidth", read::number(missing_width.round()));
    fd.set(built.kind.descriptor_key(), fstream_ref);
    let fd_ref = edit.add(fd);

    let first_char = used_codes.first().copied().unwrap_or(32);
    let last_char = used_codes.last().copied().unwrap_or(first_char);
    let mut widths: Vec<Object> = Vec::with_capacity(usize::from(last_char - first_char) + 1);
    for code in first_char..=last_char {
        let w = winansi_glyph(&font, &enc, code)
            .map(|gid| font.advance(gid, WritingMode::Horizontal) * 1000.0)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(missing_width);
        widths.push(read::number(w.round()));
    }

    let mut to_unicode: BTreeMap<u32, String> = BTreeMap::new();
    for &code in used_codes {
        if let Some(ch) = enc
            .unicode(code)
            .and_then(|s| s.chars().next())
            .filter(|&c| c != '\0' && c != '\u{FEFF}' && c != '\u{FFFE}')
        {
            to_unicode.insert(u32::from(code), ch.to_string());
        }
    }
    let tu_bytes = write_to_unicode(&to_unicode, 1);
    let mut tu_dict = Dict::new();
    tu_dict.set("Filter", Object::name("FlateDecode"));
    let tu_ref = edit.add(Stream::new(tu_dict, encode_flate(&tu_bytes, FLATE_LEVEL)));

    let font_subtype = match built.kind {
        FontFileKind::TrueType => "TrueType",
        _ => "Type1",
    };
    let mut font_dict = Dict::new();
    font_dict.set("Type", Object::name("Font"));
    font_dict.set("Subtype", Object::name(font_subtype));
    font_dict.set("BaseFont", Object::name(&base_font));
    font_dict.set("FirstChar", i64::from(first_char));
    font_dict.set("LastChar", i64::from(last_char));
    font_dict.set("Widths", widths);
    font_dict.set("Encoding", Object::name("WinAnsiEncoding"));
    font_dict.set("FontDescriptor", fd_ref);
    font_dict.set("ToUnicode", tu_ref);
    edit.add(font_dict)
}

fn fallback_unembedded_font(edit: &mut Edit, std_name: &str) -> ObjRef {
    let mut dict = Dict::new();
    dict.set("Type", Object::name("Font"));
    dict.set("Subtype", Object::name("Type1"));
    dict.set("BaseFont", Object::name(std_name));
    dict.set("Encoding", Object::name("WinAnsiEncoding"));
    edit.add(dict)
}

fn winansi_glyph(font: &Font, enc: &Encoding, code: u8) -> Option<GlyphId> {
    enc.name(code)
        .and_then(|gname| font.glyph_for_name(gname))
        .or_else(|| {
            enc.unicode(code)
                .and_then(|s| s.chars().next())
                .and_then(|ch| font.glyph_for_char(ch))
        })
        .or_else(|| {
            (0x20..=0x7E)
                .contains(&code)
                .then(|| font.glyph_for_char(char::from(code)))
                .flatten()
        })
}

fn sanitize_ps_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| {
            c.is_ascii_graphic()
                && !matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}' | '/' | '%')
        })
        .collect();
    if cleaned.is_empty() {
        "NimbusSans".to_owned()
    } else {
        cleaned
    }
}

fn subset_tag(font_name: &str, glyphs: &BTreeSet<u32>) -> String {
    let mut input = Vec::with_capacity(font_name.len() + glyphs.len() * 4);
    input.extend_from_slice(font_name.as_bytes());
    for &gid in glyphs {
        input.extend_from_slice(&gid.to_le_bytes());
    }
    let hash = sha256(&input);
    let mut tag = String::with_capacity(6);
    for &byte in &hash[..6] {
        tag.push(char::from(b'A' + (byte % 26)));
    }
    tag
}

/// Encodes text into `WinAnsi`-compatible single-byte codes.
fn encode_win_ansi_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let byte = match ch {
            ' '..='~' => ch as u8,
            '\u{00A0}'..='\u{00FF}' => ch as u8,
            '\u{20AC}' => 0x80,
            '\u{2013}' => 0x96,
            '\u{2014}' => 0x97,
            '\u{2018}' => 0x91,
            '\u{2019}' => 0x92,
            '\u{201C}' => 0x93,
            '\u{201D}' => 0x94,
            '\u{2022}' => 0x95,
            _ => b'?',
        };
        out.push(byte);
    }
    out
}

/// Formats `WinAnsi` bytes into a PDF literal string body.
fn format_pdf_literal(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(char::from(byte));
            }
            0x20..=0x7E => out.push(char::from(byte)),
            other => {
                let _ = write!(out, "\\{other:03o}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protect::pdfa_convert::{ExtendedPdfAProfile, PdfAConvertOptions, convert_to_pdfa};
    use crate::protect::sign::{SignOptions, sign_document};
    use crate::protect::testing::page_file;
    use crate::writer::{Conformance, PdfALevel, check_conformance};

    #[test]
    fn builds_visible_signature_form_xobject() {
        let file = page_file("", "", "");
        let mut edit = Edit::new(&file);
        let appearance = VisibleAppearance::new(0, Rect::new(10.0, 10.0, 190.0, 60.0));
        let info = AppearanceInfo {
            signer_name: "Ada Lovelace",
            reason: Some("Approved (final)"),
            location: Some("London"),
            signing_time: Some(super::super::testing::NOW),
        };
        let form_ref = build_appearance_stream(
            &mut edit,
            &appearance,
            Rect::new(10.0, 40.0, 190.0, 90.0),
            &info,
        );
        let committed = edit.commit();
        let obj = committed.object(form_ref);
        let stream = obj.as_stream().expect("form stream");
        let text = String::from_utf8_lossy(&committed.stream_bytes(stream).data).into_owned();
        assert!(text.contains("Digitally signed by Ada Lovelace"));
        assert!(text.contains("Reason: Approved \\(final\\)"));
        assert!(text.contains("Location: London"));
        assert!(text.contains("Date: 2026-01-02 03:04:05 UTC"));

        // Verify both /F1 and /F2 are indirect embedded fonts with /FontDescriptor, /FontFile3,
        // and /ToUnicode.
        let res = committed
            .get(&stream.dict, "Resources")
            .as_dict()
            .cloned()
            .expect("form resources");
        let fonts = committed
            .get(&res, "Font")
            .as_dict()
            .cloned()
            .expect("font resources");
        for key in ["F1", "F2"] {
            let fref = fonts
                .get(key)
                .and_then(Object::as_reference)
                .unwrap_or_else(|| panic!("{key} must be an indirect reference"));
            let fdict = committed
                .object(fref)
                .as_dict()
                .cloned()
                .expect("font dict");
            let fd = committed
                .get(&fdict, "FontDescriptor")
                .as_dict()
                .cloned()
                .expect("font descriptor");
            assert!(
                fd.contains_key("FontFile3") || fd.contains_key("FontFile2"),
                "{key} must embed a font program"
            );
            assert!(
                fdict.contains_key("ToUnicode"),
                "{key} must include a /ToUnicode CMap"
            );
        }
    }

    #[test]
    fn visible_signature_preserves_pdfa_2b_conformance() {
        let base = page_file("", "", "");
        let (pdfa, convert_report) =
            convert_to_pdfa(&base, &PdfAConvertOptions::new(ExtendedPdfAProfile::A2b))
                .expect("convert to PDF/A-2b");
        assert!(
            convert_report.converted,
            "base conversion should pass PDF/A-2b: {:?}",
            convert_report.remaining_violations
        );

        let signer = super::super::testing::signer();
        let options = SignOptions {
            appearance: Some(VisibleAppearance::new(
                0,
                Rect::new(10.0, 10.0, 190.0, 80.0),
            )),
            reason: Some("Archival approval".to_owned()),
            location: Some("London".to_owned()),
            signing_time: Some(super::super::testing::NOW),
            ..SignOptions::default()
        };
        let signed = sign_document(&pdfa, &signer, &options).expect("visible sign");
        let report = check_conformance(&signed, Conformance::pdf_a(PdfALevel::A2b));
        assert!(
            report.violations.is_empty(),
            "visibly signed PDF/A-2b must have 0 violations, got: {:?}",
            report.violations
        );
    }
}
