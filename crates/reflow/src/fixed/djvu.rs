//! Pure-Rust `DjVu` (`AT&TFORM` EA IFF 85) document reader.
//!
//! Supports single-page `FORM:DJVU`, bundled multi-page `FORM:DJVM` (with `DIRM` component
//! directory, `NAVM` outline bookmarks, shared `FORM:DJVI` chunks, and safe skipping of
//! `FORM:THUM`), and standalone `FORM:PM44`/`FORM:BM44` wavelets.
//!
//! Includes pure-Rust implementations of:
//! - **`BZZ` decoder:** Adaptive binary `ZP`-coder + Move-To-Front (`MTF`) inverse +
//!   Burrows-Wheeler (`BWT`) inverse for `DIRM`, `NAVM`, and `TXTz`.
//! - **`TXTa` / `TXTz` text layer:** Binary hierarchical text zone tree (and S-expression
//!   fallback) mapped from bottom-up `DjVu` pixels to top-down 72-DPI page points.
//! - **`IW44` (`BG44` / `FG44`) & `JPEG` (`BGjp` / `FGjp`) image layers:** 5-level
//!   Deslauriers-Dubuc `(4, 4)` lifting inverse wavelet transform with `YCbCr` to `RGB`
//!   conversion, embedded `JPEG` decoding, and explicit `ReflowError::Unsupported` reporting for
//!   bitonal `JB2` (`Sjbz`) mask pages so supported pages render cleanly to a [`DisplayList`] with
//!   selectable text.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use rupdf_codec::CodecError;
use rupdf_codec::image::{self, AlphaMode, DecodeOptions, ImageData, SampleModel};
use rupdf_color::{ColorParams, ColorSpace};
use rupdf_core::{CancelToken, Diagnostics, DocumentFormat, Matrix, Point, Rect};
use rupdf_display::{
    Destination, DisplayList, Event, FillRule, GlyphDrawing, GlyphProgram, Image, ImageKind,
    ImageRequest, ImageSource, ImageSourceError, Link, LinkTarget, MetadataKey, OutlineItem,
    PageError, PageOptions, PagedDocument, Paint, Raster, RasterSamples, Text, TextFont, TextSpan,
};
use rupdf_font::{FallbackQuery, FontLibrary, GlyphId, WritingMode};

use crate::{OpenOptions, ReflowError};

/// Maximum EA IFF 85 `FORM` nesting depth.
const MAX_IFF_DEPTH: usize = 16;
/// Maximum chunks visited in one `DjVu` file.
const MAX_CHUNKS: usize = 100_000;
/// Maximum `BZZ` block size in bytes (16 MiB).
const MAX_BZZ_BLOCK: usize = 16 << 20;
/// Maximum `BZZ` blocks decoded in a single stream.
const MAX_BZZ_BLOCKS: usize = 4_096;
/// Maximum `NAVM` outline nesting depth.
const MAX_NAVM_DEPTH: usize = 32;
/// Maximum text zone recursion depth.
const MAX_ZONE_DEPTH: usize = 32;
/// Default `DjVu` page size when `INFO` is missing (Letter at 72 DPI).
const DEFAULT_PAGE_SIZE: (f32, f32) = (612.0, 792.0);
/// Default `DjVu` scan resolution when `INFO` reports 0.
const DEFAULT_DPI: f32 = 300.0;

/// Opens a `DjVu` file as a boxed [`PagedDocument`].
///
/// # Errors
///
/// Fails if `bytes` is not a valid `AT&TFORM` `DjVu` container or holds no readable pages.
pub fn open(
    bytes: Arc<[u8]>,
    options: &OpenOptions,
) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    Ok(Arc::new(DjVuDocument::open(bytes, options)?))
}

/// Decoded `DjVu` `INFO` chunk describing page pixel geometry and scan resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DjVuPageInfo {
    /// Stored width in pixels before orientation rotation.
    pub width: u16,
    /// Stored height in pixels before orientation rotation.
    pub height: u16,
    /// Format minor version byte.
    pub minor_version: u8,
    /// Format major version byte.
    pub major_version: u8,
    /// Scan resolution in dots per inch (stored little-endian in `INFO`).
    pub dpi: u16,
    /// Display gamma multiplied by 10 (typically `22` for gamma `2.2`).
    pub gamma_x10: u8,
    /// Orientation flag (`1` = 0°, `6` = 90° CCW, `2` = 180°, `5` = 270° CCW).
    pub orientation: u8,
}

impl DjVuPageInfo {
    /// Returns upright page dimensions in 72-DPI points.
    #[must_use]
    pub fn page_size_pt(self) -> (f32, f32) {
        let dpi = if (25..=2400).contains(&self.dpi) {
            f32::from(self.dpi)
        } else {
            DEFAULT_DPI
        };
        let (w_px, h_px) = if matches!(self.orientation, 5 | 6) {
            (f32::from(self.height), f32::from(self.width))
        } else {
            (f32::from(self.width), f32::from(self.height))
        };
        let w = (w_px * 72.0 / dpi).max(1.0);
        let h = (h_px * 72.0 / dpi).max(1.0);
        (w, h)
    }
}

/// Kind of node inside a `DjVu` `TXTa` / `TXTz` text zone tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DjVuZoneKind {
    /// Whole page (`1`).
    Page,
    /// Column (`2`).
    Column,
    /// Region (`3`).
    Region,
    /// Paragraph (`4`).
    Paragraph,
    /// Line (`5`).
    Line,
    /// Word (`6`).
    Word,
    /// Character (`7`).
    Char,
}

/// One positioned text zone from a `DjVu` `TXTa` / `TXTz` chunk.
#[derive(Debug, Clone, PartialEq)]
pub struct DjVuTextZone {
    /// Hierarchical level of this zone.
    pub kind: DjVuZoneKind,
    /// Zone bounds in top-down 72-DPI page points.
    pub bbox: Rect,
    /// UTF-8 text covered by this zone.
    pub text: String,
    /// Child zones in reading order.
    pub children: Vec<Self>,
}

/// A parsed `DjVu` document (`FORM:DJVU`, `FORM:DJVM`, `FORM:PM44`, `FORM:BM44`) implementing
/// [`PagedDocument`].
#[derive(Debug)]
pub struct DjVuDocument {
    bytes: Arc<[u8]>,
    fonts: Arc<FontLibrary>,
    diagnostics: Diagnostics,
    limit: usize,
    pages: Vec<DjVuPageRecord>,
    shared: HashMap<String, (usize, usize)>,
    outline: Vec<OutlineItem>,
    format_label: &'static str,
}

#[derive(Debug)]
struct DjVuPageRecord {
    /// Byte slice `(start, end)` of the page `FORM` payload inside `bytes`.
    range: (usize, usize),
    /// Parsed `INFO` header (synthesized from `BG44`/`BGjp` if `INFO` is absent).
    info: DjVuPageInfo,
    /// Lazily decoded plain text layer for this page.
    text_cache: OnceLock<Option<DecodedTextLayer>>,
}

#[derive(Debug, Clone)]
struct DecodedTextLayer {
    full_text: String,
    zones: Vec<DjVuTextZone>,
}

/// Built-in glyph program used for invisible/fallback `DjVu` text spans when no font is available.
#[derive(Debug)]
struct DjVuGlyphProgram;

impl GlyphProgram for DjVuGlyphProgram {
    fn name(&self) -> &str {
        "DjVuTextLayer"
    }

    fn glyph_bounds(&self, _glyph: GlyphId) -> Rect {
        Rect::new(0.0, -0.2, 0.5, 0.8)
    }

    fn glyph(&self, _glyph: GlyphId) -> Option<GlyphDrawing> {
        None
    }
}

/// In-memory raster image source for decoded `DjVu` page layers (`IW44` / `JPEG` / `JB2`).
#[derive(Debug)]
struct DjVuRasterSource {
    raster: Arc<Raster>,
}

impl ImageSource for DjVuRasterSource {
    fn decode(
        &self,
        request: ImageRequest,
        cancel: &CancelToken,
    ) -> Result<Arc<Raster>, ImageSourceError> {
        cancel.check()?;
        let byte_len = match &self.raster.samples {
            RasterSamples::Eight(v) => v.len(),
            RasterSamples::Sixteen(v) => v.len() * 2,
        };
        if byte_len > request.limit {
            return Err(CodecError::LimitExceeded.into());
        }
        Ok(Arc::clone(&self.raster))
    }
}

impl DjVuDocument {
    /// Opens a `DjVu` document from raw `AT&TFORM` bytes.
    ///
    /// # Errors
    ///
    /// - Returns [`ReflowError::Corrupt`] if the `AT&TFORM` header, `DIRM` directory, or page
    ///   chunks are invalid or yield zero pages.
    /// - Returns [`ReflowError::LimitExceeded`] if `DIRM`/`NAVM` decompression exceeds limits.
    pub fn open(bytes: Arc<[u8]>, options: &OpenOptions) -> Result<Self, ReflowError> {
        let limit = options.limits.max_decoded_stream;
        let diagnostics = options.diagnostics.clone();

        let body_start = if bytes.starts_with(b"AT&T") { 4 } else { 0 };
        let (root_chunk, _) = next_iff_chunk(&bytes, body_start)
            .ok_or(ReflowError::Corrupt("missing DjVu AT&TFORM container"))?;
        if &root_chunk.id != b"FORM" || root_chunk.payload_end - root_chunk.payload_start < 4 {
            return Err(ReflowError::Corrupt("DjVu root chunk is not FORM"));
        }
        let form_kind: [u8; 4] = bytes[root_chunk.payload_start..root_chunk.payload_start + 4]
            .try_into()
            .map_err(|_| ReflowError::Corrupt("DjVu FORM type truncated"))?;
        let inner_start = root_chunk.payload_start + 4;
        let inner_end = root_chunk.payload_end;

        let mut pages = Vec::new();
        let mut shared = HashMap::new();
        let mut outline = Vec::new();

        match &form_kind {
            b"DJVU" | b"PM44" | b"BM44" => {
                let info = probe_page_info(&bytes, inner_start, inner_end, form_kind)?;
                pages.push(DjVuPageRecord {
                    range: (inner_start, inner_end),
                    info,
                    text_cache: OnceLock::new(),
                });
            }
            b"DJVM" => {
                parse_djvm(
                    &bytes,
                    inner_start,
                    inner_end,
                    limit,
                    &diagnostics,
                    &mut pages,
                    &mut shared,
                    &mut outline,
                )?;
            }
            _ => {
                return Err(ReflowError::unsupported("unsupported DjVu FORM type"));
            }
        }

        if pages.is_empty() {
            return Err(ReflowError::Corrupt("DjVu document holds no pages"));
        }

        let format_label = if &form_kind == b"DJVM" {
            "DjVu Multi-Page"
        } else {
            "DjVu"
        };

        Ok(Self {
            bytes,
            fonts: Arc::clone(&options.fonts),
            diagnostics,
            limit,
            pages,
            shared,
            outline,
            format_label,
        })
    }

    /// Returns the parsed [`DjVuPageInfo`] for 0-based `page`, if valid.
    #[must_use]
    pub fn page_info(&self, page: usize) -> Option<DjVuPageInfo> {
        self.pages.get(page).map(|p| p.info)
    }

    /// Returns the extracted text layer string for 0-based `page`, if the page has `TXTa`/`TXTz`.
    #[must_use]
    pub fn page_text(&self, page: usize) -> Option<&str> {
        let rec = self.pages.get(page)?;
        self.ensure_text_layer(rec)
            .map(|layer| layer.full_text.as_str())
    }

    /// Returns the parsed top-down text zones for 0-based `page`.
    #[must_use]
    pub fn page_zones(&self, page: usize) -> &[DjVuTextZone] {
        self.pages
            .get(page)
            .and_then(|rec| self.ensure_text_layer(rec))
            .map_or(&[], |layer| layer.zones.as_slice())
    }

    fn ensure_text_layer<'a>(&self, rec: &'a DjVuPageRecord) -> Option<&'a DecodedTextLayer> {
        rec.text_cache
            .get_or_init(|| self.decode_page_text(rec))
            .as_ref()
    }

    fn decode_page_text(&self, rec: &DjVuPageRecord) -> Option<DecodedTextLayer> {
        let chunks = list_iff_chunks(&self.bytes, rec.range.0, rec.range.1, 0);
        for chunk in chunks {
            let slice = &self.bytes[chunk.payload_start..chunk.payload_end];
            if &chunk.id == b"TXTa" {
                return parse_djvu_text_chunk(slice, rec.info);
            }
            if &chunk.id == b"TXTz"
                && let Ok(raw) = bzz_decode(slice, self.limit)
            {
                return parse_djvu_text_chunk(&raw, rec.info);
            }
        }
        None
    }

    fn build_page_display_list(
        &self,
        rec: &DjVuPageRecord,
        cancel: &CancelToken,
    ) -> Result<DisplayList, PageError> {
        cancel.check()?;
        let (page_w, page_h) = rec.info.page_size_pt();
        let page_rect = Rect::new(0.0, 0.0, page_w, page_h);
        let mut builder = DisplayList::builder(page_rect);

        // Paint crisp white paper backdrop first.
        let mut bg_path = rupdf_core::Path::new();
        bg_path.rect(page_rect);
        builder.push(Event::FillPath {
            path: Arc::new(bg_path),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::gray(1.0),
        });

        let mut chunks = list_iff_chunks(&self.bytes, rec.range.0, rec.range.1, 0);
        // Expand `INCL` references to shared `FORM:DJVI` chunks, deduplicating IDs per page and
        // enforcing `MAX_CHUNKS` across `chunks.len() + included.len()`.
        let mut seen_incl: HashSet<String> = HashSet::new();
        let mut included = Vec::new();
        for ch in &chunks {
            if chunks.len().saturating_add(included.len()) >= MAX_CHUNKS {
                break;
            }
            if &ch.id == b"INCL" {
                let id = String::from_utf8_lossy(&self.bytes[ch.payload_start..ch.payload_end])
                    .trim_matches('\0')
                    .trim()
                    .to_owned();
                if !id.is_empty()
                    && seen_incl.insert(id.clone())
                    && let Some(&(s, e)) = self.shared.get(&id)
                {
                    let remaining = MAX_CHUNKS.saturating_sub(chunks.len() + included.len());
                    included.extend(
                        list_iff_chunks(&self.bytes, s, e, 1)
                            .into_iter()
                            .take(remaining),
                    );
                }
            }
        }
        chunks.extend(included);

        // Collect background/foreground image layers.
        let mut bg_iw44: Vec<&[u8]> = Vec::new();
        let mut fg_iw44: Vec<&[u8]> = Vec::new();
        let mut bg_jpeg: Option<&[u8]> = None;
        let mut fg_jpeg: Option<&[u8]> = None;
        let mut has_sjbz = false;

        for ch in &chunks {
            let slice = &self.bytes[ch.payload_start..ch.payload_end];
            match &ch.id {
                b"BG44" | b"PM44" | b"BM44" => bg_iw44.push(slice),
                b"FG44" => fg_iw44.push(slice),
                b"BGjp" => bg_jpeg = Some(slice),
                b"FGjp" => fg_jpeg = Some(slice),
                b"Sjbz" => has_sjbz = true,
                _ => {}
            }
        }

        if has_sjbz {
            return Err(ReflowError::unsupported(
                "DjVu JB2 (Sjbz) bitonal mask compression is not supported",
            )
            .into());
        }
        if fg_jpeg.is_some() || !fg_iw44.is_empty() {
            return Err(ReflowError::unsupported(
                "DjVu foreground layer (FG44/FGjp) requires JB2 (Sjbz) mask support",
            )
            .into());
        }

        let mut has_raster = false;
        if let Some(jpeg_bytes) = bg_jpeg {
            if let Ok(raster) = decode_jpeg_to_raster(jpeg_bytes, self.limit) {
                emit_raster(&mut builder, raster, page_rect, rec.info.orientation);
                has_raster = true;
            } else {
                self.diagnostics.warn("djvu: failed to decode BGjp chunk");
            }
        } else if !bg_iw44.is_empty() {
            match decode_iw44_chunks(&bg_iw44, self.limit) {
                Ok(raster) => {
                    emit_raster(&mut builder, raster, page_rect, rec.info.orientation);
                    has_raster = true;
                }
                Err(err) => {
                    self.diagnostics
                        .warn(format!("djvu: failed to decode IW44 background: {err}"));
                }
            }
        }

        // Emit selectable text layer (`IgnoreText` when raster is drawn, `FillText` otherwise).
        if let Some(text_layer) = self.ensure_text_layer(rec) {
            emit_djvu_text(&mut builder, text_layer, &self.fonts, has_raster, page_rect);
        }

        Ok(builder.finish())
    }
}

impl PagedDocument for DjVuDocument {
    fn format(&self) -> DocumentFormat {
        DocumentFormat::DjVu
    }

    fn page_count(&self, _cancel: &CancelToken) -> Result<usize, PageError> {
        Ok(self.pages.len())
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32), PageError> {
        let rec = self.pages.get(page).ok_or(PageError::NoSuchPage(page))?;
        Ok(rec.info.page_size_pt())
    }

    fn display_list(
        &self,
        page: usize,
        options: &PageOptions,
    ) -> Result<Arc<DisplayList>, PageError> {
        let rec = self.pages.get(page).ok_or(PageError::NoSuchPage(page))?;
        Ok(Arc::new(
            self.build_page_display_list(rec, &options.cancel)?,
        ))
    }

    fn links(&self, page: usize) -> Result<Vec<Link>, PageError> {
        if page >= self.pages.len() {
            return Err(PageError::NoSuchPage(page));
        }
        Ok(Vec::new())
    }

    fn outline(&self) -> Vec<OutlineItem> {
        self.outline.clone()
    }

    fn metadata(&self, key: MetadataKey) -> Option<String> {
        (key == MetadataKey::Format).then(|| self.format_label.to_owned())
    }

    fn take_warnings(&self) -> Vec<String> {
        self.diagnostics.take()
    }
}

// ===========================================================================
// EA IFF 85 Container, DIRM & NAVM
// ===========================================================================

#[derive(Debug, Clone, Copy)]
struct IffChunk {
    id: [u8; 4],
    payload_start: usize,
    payload_end: usize,
}

fn next_iff_chunk(data: &[u8], offset: usize) -> Option<(IffChunk, usize)> {
    let hdr = data.get(offset..offset.checked_add(8)?)?;
    let id = [hdr[0], hdr[1], hdr[2], hdr[3]];
    let len = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    let payload_start = offset + 8;
    let payload_end = payload_start.checked_add(len)?.min(data.len());
    let next = payload_end + usize::from(!len.is_multiple_of(2));
    Some((
        IffChunk {
            id,
            payload_start,
            payload_end,
        },
        next.min(data.len()),
    ))
}

fn list_iff_chunks(data: &[u8], start: usize, end: usize, depth: usize) -> Vec<IffChunk> {
    if depth >= MAX_IFF_DEPTH || start >= end {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut at = start;
    let limit_end = end.min(data.len());
    while at + 8 <= limit_end && out.len() < MAX_CHUNKS {
        let Some((chunk, next)) = next_iff_chunk(&data[..limit_end], at) else {
            break;
        };
        out.push(chunk);
        if next <= at {
            break;
        }
        at = next;
    }
    out
}

#[derive(Debug, Clone)]
struct DirmComponent {
    offset: usize,
    kind: u8,
    id: String,
}

#[expect(
    clippy::too_many_arguments,
    reason = "Populates parsed multi-page DjVu tables from a DJVM container"
)]
fn parse_djvm(
    bytes: &[u8],
    start: usize,
    end: usize,
    limit: usize,
    diagnostics: &Diagnostics,
    pages: &mut Vec<DjVuPageRecord>,
    shared: &mut HashMap<String, (usize, usize)>,
    outline: &mut Vec<OutlineItem>,
) -> Result<(), ReflowError> {
    let top_chunks = list_iff_chunks(bytes, start, end, 0);
    let mut dirm_components: Vec<DirmComponent> = Vec::new();
    let mut navm_raw: Option<&[u8]> = None;

    for ch in &top_chunks {
        let payload = &bytes[ch.payload_start..ch.payload_end];
        match &ch.id {
            b"DIRM" => match parse_dirm(payload, limit) {
                Ok(list) => dirm_components = list,
                Err(err) => diagnostics.warn(format!("djvu DIRM: {err}")),
            },
            b"NAVM" => navm_raw = Some(payload),
            _ => {}
        }
    }

    let mut id_to_page: HashMap<String, usize> = HashMap::new();

    if !dirm_components.is_empty() {
        for comp in &dirm_components {
            // Skip thumbnails (`kind == 2`).
            if comp.kind == 2 {
                continue;
            }
            let Some((form_chunk, _)) = next_iff_chunk(bytes, comp.offset) else {
                continue;
            };
            if &form_chunk.id != b"FORM" || form_chunk.payload_end - form_chunk.payload_start < 4 {
                continue;
            }
            let form_kind: [u8; 4] =
                match bytes[form_chunk.payload_start..form_chunk.payload_start + 4].try_into() {
                    Ok(k) => k,
                    Err(_) => continue,
                };
            if &form_kind == b"THUM" {
                continue;
            }
            let inner_s = form_chunk.payload_start + 4;
            let inner_e = form_chunk.payload_end;
            if &form_kind == b"DJVI" || comp.kind == 0 {
                shared.insert(comp.id.clone(), (inner_s, inner_e));
                continue;
            }
            if matches!(&form_kind, b"DJVU" | b"PM44" | b"BM44") {
                let info = probe_page_info(bytes, inner_s, inner_e, form_kind)
                    .unwrap_or(default_page_info());
                let page_idx = pages.len();
                id_to_page.insert(comp.id.clone(), page_idx);
                pages.push(DjVuPageRecord {
                    range: (inner_s, inner_e),
                    info,
                    text_cache: OnceLock::new(),
                });
            }
        }
    } else {
        // Fallback when `DIRM` is absent: scan top-level child `FORM:DJVU` chunks directly.
        for ch in &top_chunks {
            if &ch.id != b"FORM" || ch.payload_end - ch.payload_start < 4 {
                continue;
            }
            let form_kind: [u8; 4] = match bytes[ch.payload_start..ch.payload_start + 4].try_into()
            {
                Ok(k) => k,
                Err(_) => continue,
            };
            if &form_kind == b"THUM" {
                continue;
            }
            let inner_s = ch.payload_start + 4;
            let inner_e = ch.payload_end;
            if matches!(&form_kind, b"DJVU" | b"PM44" | b"BM44") {
                let info = probe_page_info(bytes, inner_s, inner_e, form_kind)
                    .unwrap_or(default_page_info());
                pages.push(DjVuPageRecord {
                    range: (inner_s, inner_e),
                    info,
                    text_cache: OnceLock::new(),
                });
            }
        }
    }

    if let Some(navm_bytes) = navm_raw {
        match parse_navm(navm_bytes, &id_to_page, pages.len(), limit) {
            Ok(items) => *outline = items,
            Err(err) => diagnostics.warn(format!("djvu NAVM: {err}")),
        }
    }
    Ok(())
}

fn parse_dirm(payload: &[u8], limit: usize) -> Result<Vec<DirmComponent>, ReflowError> {
    if payload.len() < 3 {
        return Err(ReflowError::Corrupt("DIRM chunk too short"));
    }
    let flags = payload[0];
    let is_bundled = (flags & 0x80) != 0;
    let nfiles = usize::from(u16::from_be_bytes([payload[1], payload[2]]));
    if nfiles == 0 {
        return Ok(Vec::new());
    }
    let mut at = 3_usize;
    let mut offsets = Vec::with_capacity(nfiles);
    if is_bundled {
        for _ in 0..nfiles {
            let slice = payload
                .get(at..at + 4)
                .ok_or(ReflowError::Corrupt("DIRM offset table truncated"))?;
            offsets.push(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize);
            at += 4;
        }
    } else {
        offsets.resize(nfiles, 0);
    }

    let decoded = bzz_decode(&payload[at..], limit)?;
    // Layout of BZZ-decoded DIRM body:
    // - nfiles * 3 bytes: 24-bit BE sizes
    // - nfiles * 1 byte: component flags (`bits 0..6`: type, `bit 7`: has_name, `bit 6`: has_title)
    // - null-terminated strings: id, optional name, optional title
    let header_len = nfiles.saturating_mul(4);
    if decoded.len() < header_len {
        return Err(ReflowError::Corrupt("decoded DIRM body truncated"));
    }
    let comp_flags = &decoded[nfiles * 3..header_len];
    let mut str_pos = header_len;
    let mut out = Vec::with_capacity(nfiles);

    for (idx, &flag) in comp_flags.iter().enumerate() {
        let kind = flag & 0x3F;
        let has_name = (flag & 0x80) != 0;
        let has_title = (flag & 0x40) != 0;
        let id = read_cstr(&decoded, &mut str_pos);
        if has_name {
            let _ = read_cstr(&decoded, &mut str_pos);
        }
        if has_title {
            let _ = read_cstr(&decoded, &mut str_pos);
        }
        out.push(DirmComponent {
            offset: offsets[idx],
            kind,
            id,
        });
    }
    Ok(out)
}

fn parse_navm(
    payload: &[u8],
    id_to_page: &HashMap<String, usize>,
    page_count: usize,
    limit: usize,
) -> Result<Vec<OutlineItem>, ReflowError> {
    let raw = bzz_decode(payload, limit)?;
    if raw.len() < 2 {
        return Ok(Vec::new());
    }
    let total = usize::from(u16::from_be_bytes([raw[0], raw[1]]));
    let mut at = 2_usize;
    let mut consumed = 0_usize;
    let mut items = Vec::new();
    while consumed < total && at < raw.len() {
        let Some(item) = parse_navm_entry(
            &raw,
            &mut at,
            &mut consumed,
            total,
            id_to_page,
            page_count,
            0,
        ) else {
            break;
        };
        items.push(item);
    }
    Ok(items)
}

fn parse_navm_entry(
    raw: &[u8],
    at: &mut usize,
    consumed: &mut usize,
    total: usize,
    id_to_page: &HashMap<String, usize>,
    page_count: usize,
    depth: usize,
) -> Option<OutlineItem> {
    if *consumed >= total || depth >= MAX_NAVM_DEPTH {
        return None;
    }
    let n_children = usize::from(*raw.get(*at)?);
    *at += 1;
    let desc_len = read_u24_be(raw, at)?;
    let desc_bytes = raw.get(*at..at.checked_add(desc_len)?)?;
    *at += desc_len;
    let title = String::from_utf8_lossy(desc_bytes).into_owned();

    let url_len = read_u24_be(raw, at)?;
    let url_bytes = raw.get(*at..at.checked_add(url_len)?)?;
    *at += url_len;
    let url = String::from_utf8_lossy(url_bytes).into_owned();
    *consumed += 1;

    let target = resolve_navm_url(&url, id_to_page, page_count);
    let mut children = Vec::with_capacity(n_children.min(64));
    for _ in 0..n_children {
        if let Some(child) =
            parse_navm_entry(raw, at, consumed, total, id_to_page, page_count, depth + 1)
        {
            children.push(child);
        }
    }
    Some(OutlineItem {
        title,
        target,
        open: false,
        bold: false,
        italic: false,
        color: None,
        children,
    })
}

fn resolve_navm_url(
    url: &str,
    id_to_page: &HashMap<String, usize>,
    page_count: usize,
) -> Option<LinkTarget> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(frag) = trimmed.strip_prefix('#') {
        if let Ok(one_based) = frag.parse::<usize>()
            && let Some(idx) = one_based.checked_sub(1)
            && idx < page_count
        {
            return Some(LinkTarget::Internal(Destination::page_top(idx)));
        }
        if let Some(&idx) = id_to_page.get(frag) {
            return Some(LinkTarget::Internal(Destination::page_top(idx)));
        }
    }
    Some(LinkTarget::Uri(trimmed.to_owned()))
}

fn probe_page_info(
    bytes: &[u8],
    start: usize,
    end: usize,
    form_kind: [u8; 4],
) -> Result<DjVuPageInfo, ReflowError> {
    let chunks = list_iff_chunks(bytes, start, end, 0);
    for ch in &chunks {
        let slice = &bytes[ch.payload_start..ch.payload_end];
        if &ch.id == b"INFO" && slice.len() >= 5 {
            let width = u16::from_be_bytes([slice[0], slice[1]]);
            let height = u16::from_be_bytes([slice[2], slice[3]]);
            let minor_version = slice[4];
            let major_version = slice.get(5).copied().unwrap_or(0);
            let dpi = slice
                .get(6..8)
                .map_or(300, |b| u16::from_le_bytes([b[0], b[1]]));
            let gamma_x10 = slice.get(8).copied().unwrap_or(22);
            let orientation = slice.get(9).copied().unwrap_or(1) & 0x07;
            return Ok(DjVuPageInfo {
                width: width.max(1),
                height: height.max(1),
                minor_version,
                major_version,
                dpi,
                gamma_x10,
                orientation: if orientation == 0 { 1 } else { orientation },
            });
        }
    }
    // Standalone `PM44`/`BM44` files store dimensions in their first wavelet header.
    if matches!(&form_kind, b"PM44" | b"BM44") {
        for ch in &chunks {
            if matches!(&ch.id, b"PM44" | b"BM44" | b"BG44") {
                let slice = &bytes[ch.payload_start..ch.payload_end];
                if slice.len() >= 8 && slice[0] == 0 {
                    let width = u16::from_be_bytes([slice[4], slice[5]]).max(1);
                    let height = u16::from_be_bytes([slice[6], slice[7]]).max(1);
                    return Ok(DjVuPageInfo {
                        width,
                        height,
                        minor_version: 2,
                        major_version: 1,
                        dpi: 100,
                        gamma_x10: 22,
                        orientation: 1,
                    });
                }
            }
        }
    }
    Ok(default_page_info())
}

const fn default_page_info() -> DjVuPageInfo {
    DjVuPageInfo {
        width: (DEFAULT_PAGE_SIZE.0 * DEFAULT_DPI / 72.0) as u16,
        height: (DEFAULT_PAGE_SIZE.1 * DEFAULT_DPI / 72.0) as u16,
        minor_version: 24,
        major_version: 0,
        dpi: 300,
        gamma_x10: 22,
        orientation: 1,
    }
}

// ===========================================================================
// Pure-Rust `ZP`-Coder & `BZZ` Decoder (with `BZZ` Encoder for tests)
// ===========================================================================

/// Authentic `DjVu` v3 `ZP`-coder 251-state probability adaptation table (`default_ztable` in
/// `DjVu` compatibility mode, covering states `0..=250`).
///
/// Each tuple is `(p, m, up, dn)`:
/// - `p`: sub-interval step size (`0x0001..=0x8000`).
/// - `m`: pre-renormalization MPS adaptation threshold (`a >= m` advances the context to `up`).
/// - `up`: next context state on MPS renormalization when `a >= m`.
/// - `dn`: next context state on LPS.
/// - The least-significant bit of the state index (`ctx & 1`) is the MPS bit value.
const ZP_TABLE: [(u16, u16, u8, u8); 251] = [
    (0x8000, 0x0000, 84, 145),  // 0
    (0x8000, 0x0000, 3, 4),     // 1
    (0x8000, 0x0000, 4, 3),     // 2
    (0x6bbd, 0x10a5, 5, 1),     // 3
    (0x6bbd, 0x10a5, 6, 2),     // 4
    (0x5d45, 0x1f28, 7, 3),     // 5
    (0x5d45, 0x1f28, 8, 4),     // 6
    (0x51b9, 0x2bd3, 9, 5),     // 7
    (0x51b9, 0x2bd3, 10, 6),    // 8
    (0x4813, 0x36e3, 11, 7),    // 9
    (0x4813, 0x36e3, 12, 8),    // 10
    (0x3fd5, 0x408c, 13, 9),    // 11
    (0x3fd5, 0x408c, 14, 10),   // 12
    (0x38b1, 0x48fd, 15, 11),   // 13
    (0x38b1, 0x48fd, 16, 12),   // 14
    (0x3275, 0x505d, 17, 13),   // 15
    (0x3275, 0x505d, 18, 14),   // 16
    (0x2cfd, 0x56d0, 19, 15),   // 17
    (0x2cfd, 0x56d0, 20, 16),   // 18
    (0x2825, 0x5c71, 21, 17),   // 19
    (0x2825, 0x5c71, 22, 18),   // 20
    (0x23ab, 0x615b, 23, 19),   // 21
    (0x23ab, 0x615b, 24, 20),   // 22
    (0x1f87, 0x65a5, 25, 21),   // 23
    (0x1f87, 0x65a5, 26, 22),   // 24
    (0x1bbb, 0x6962, 27, 23),   // 25
    (0x1bbb, 0x6962, 28, 24),   // 26
    (0x1845, 0x6ca2, 29, 25),   // 27
    (0x1845, 0x6ca2, 30, 26),   // 28
    (0x1523, 0x6f74, 31, 27),   // 29
    (0x1523, 0x6f74, 32, 28),   // 30
    (0x1253, 0x71e6, 33, 29),   // 31
    (0x1253, 0x71e6, 34, 30),   // 32
    (0x0fcf, 0x7404, 35, 31),   // 33
    (0x0fcf, 0x7404, 36, 32),   // 34
    (0x0d95, 0x75d6, 37, 33),   // 35
    (0x0d95, 0x75d6, 38, 34),   // 36
    (0x0b9d, 0x7768, 39, 35),   // 37
    (0x0b9d, 0x7768, 40, 36),   // 38
    (0x09e3, 0x78c2, 41, 37),   // 39
    (0x09e3, 0x78c2, 42, 38),   // 40
    (0x0861, 0x79ea, 43, 39),   // 41
    (0x0861, 0x79ea, 44, 40),   // 42
    (0x0711, 0x7ae7, 45, 41),   // 43
    (0x0711, 0x7ae7, 46, 42),   // 44
    (0x05f1, 0x7bbe, 47, 43),   // 45
    (0x05f1, 0x7bbe, 48, 44),   // 46
    (0x04f9, 0x7c75, 49, 45),   // 47
    (0x04f9, 0x7c75, 50, 46),   // 48
    (0x0425, 0x7d0f, 51, 47),   // 49
    (0x0425, 0x7d0f, 52, 48),   // 50
    (0x0371, 0x7d91, 53, 49),   // 51
    (0x0371, 0x7d91, 54, 50),   // 52
    (0x02d9, 0x7dfe, 55, 51),   // 53
    (0x02d9, 0x7dfe, 56, 52),   // 54
    (0x0259, 0x7e5a, 57, 53),   // 55
    (0x0259, 0x7e5a, 58, 54),   // 56
    (0x01ed, 0x7ea6, 59, 55),   // 57
    (0x01ed, 0x7ea6, 60, 56),   // 58
    (0x0193, 0x7ee6, 61, 57),   // 59
    (0x0193, 0x7ee6, 62, 58),   // 60
    (0x0149, 0x7f1a, 63, 59),   // 61
    (0x0149, 0x7f1a, 64, 60),   // 62
    (0x010b, 0x7f45, 65, 61),   // 63
    (0x010b, 0x7f45, 66, 62),   // 64
    (0x00d5, 0x7f6b, 67, 63),   // 65
    (0x00d5, 0x7f6b, 68, 64),   // 66
    (0x00a5, 0x7f8d, 69, 65),   // 67
    (0x00a5, 0x7f8d, 70, 66),   // 68
    (0x007b, 0x7faa, 71, 67),   // 69
    (0x007b, 0x7faa, 72, 68),   // 70
    (0x0057, 0x7fc3, 73, 69),   // 71
    (0x0057, 0x7fc3, 74, 70),   // 72
    (0x003b, 0x7fd7, 75, 71),   // 73
    (0x003b, 0x7fd7, 76, 72),   // 74
    (0x0023, 0x7fe7, 77, 73),   // 75
    (0x0023, 0x7fe7, 78, 74),   // 76
    (0x0013, 0x7ff2, 79, 75),   // 77
    (0x0013, 0x7ff2, 80, 76),   // 78
    (0x0007, 0x7ffa, 81, 77),   // 79
    (0x0007, 0x7ffa, 82, 78),   // 80
    (0x0001, 0x7fff, 81, 79),   // 81
    (0x0001, 0x7fff, 82, 80),   // 82
    (0x5695, 0x0000, 9, 85),    // 83
    (0x24ee, 0x0000, 86, 226),  // 84
    (0x8000, 0x0000, 5, 6),     // 85
    (0x0d30, 0x0000, 88, 176),  // 86
    (0x481a, 0x0000, 89, 143),  // 87
    (0x0481, 0x0000, 90, 138),  // 88
    (0x3579, 0x0000, 91, 141),  // 89
    (0x017a, 0x0000, 92, 112),  // 90
    (0x24ef, 0x0000, 93, 135),  // 91
    (0x007b, 0x0000, 94, 104),  // 92
    (0x1978, 0x0000, 95, 133),  // 93
    (0x0028, 0x0000, 96, 100),  // 94
    (0x10ca, 0x0000, 97, 129),  // 95
    (0x000d, 0x0000, 82, 98),   // 96
    (0x0b5d, 0x0000, 99, 127),  // 97
    (0x0034, 0x0000, 76, 72),   // 98
    (0x078a, 0x0000, 101, 125), // 99
    (0x00a0, 0x0000, 70, 102),  // 100
    (0x050f, 0x0000, 103, 123), // 101
    (0x0117, 0x0000, 66, 60),   // 102
    (0x0358, 0x0000, 105, 121), // 103
    (0x01ea, 0x0000, 106, 110), // 104
    (0x0234, 0x0000, 107, 119), // 105
    (0x0144, 0x0000, 66, 108),  // 106
    (0x0173, 0x0000, 109, 117), // 107
    (0x0234, 0x0000, 60, 54),   // 108
    (0x00f5, 0x0000, 111, 115), // 109
    (0x0353, 0x0000, 56, 48),   // 110
    (0x00a1, 0x0000, 69, 113),  // 111
    (0x05c5, 0x0000, 114, 134), // 112
    (0x011a, 0x0000, 65, 59),   // 113
    (0x03cf, 0x0000, 116, 132), // 114
    (0x01aa, 0x0000, 61, 55),   // 115
    (0x0285, 0x0000, 118, 130), // 116
    (0x0286, 0x0000, 57, 51),   // 117
    (0x01ab, 0x0000, 120, 128), // 118
    (0x03d3, 0x0000, 53, 47),   // 119
    (0x011a, 0x0000, 122, 126), // 120
    (0x05c5, 0x0000, 49, 41),   // 121
    (0x00ba, 0x0000, 124, 62),  // 122
    (0x08ad, 0x0000, 43, 37),   // 123
    (0x007a, 0x0000, 72, 66),   // 124
    (0x0ccc, 0x0000, 39, 31),   // 125
    (0x01eb, 0x0000, 60, 54),   // 126
    (0x1302, 0x0000, 33, 25),   // 127
    (0x02e6, 0x0000, 56, 50),   // 128
    (0x1b81, 0x0000, 29, 131),  // 129
    (0x045e, 0x0000, 52, 46),   // 130
    (0x24ef, 0x0000, 23, 17),   // 131
    (0x0690, 0x0000, 48, 40),   // 132
    (0x2865, 0x0000, 23, 15),   // 133
    (0x09de, 0x0000, 42, 136),  // 134
    (0x3987, 0x0000, 137, 7),   // 135
    (0x0dc8, 0x0000, 38, 32),   // 136
    (0x2c99, 0x0000, 21, 139),  // 137
    (0x10ca, 0x0000, 140, 172), // 138
    (0x3b5f, 0x0000, 15, 9),    // 139
    (0x0b5d, 0x0000, 142, 170), // 140
    (0x5695, 0x0000, 9, 85),    // 141
    (0x078a, 0x0000, 144, 168), // 142
    (0x8000, 0x0000, 141, 248), // 143
    (0x050f, 0x0000, 146, 166), // 144
    (0x24ee, 0x0000, 147, 247), // 145
    (0x0358, 0x0000, 148, 164), // 146
    (0x0d30, 0x0000, 149, 197), // 147
    (0x0234, 0x0000, 150, 162), // 148
    (0x0481, 0x0000, 151, 95),  // 149
    (0x0173, 0x0000, 152, 160), // 150
    (0x017a, 0x0000, 153, 173), // 151
    (0x00f5, 0x0000, 154, 158), // 152
    (0x007b, 0x0000, 155, 165), // 153
    (0x00a1, 0x0000, 70, 156),  // 154
    (0x0028, 0x0000, 157, 161), // 155
    (0x011a, 0x0000, 66, 60),   // 156
    (0x000d, 0x0000, 81, 159),  // 157
    (0x01aa, 0x0000, 62, 56),   // 158
    (0x0034, 0x0000, 75, 71),   // 159
    (0x0286, 0x0000, 58, 52),   // 160
    (0x00a0, 0x0000, 69, 163),  // 161
    (0x03d3, 0x0000, 54, 48),   // 162
    (0x0117, 0x0000, 65, 59),   // 163
    (0x05c5, 0x0000, 50, 42),   // 164
    (0x01ea, 0x0000, 167, 171), // 165
    (0x08ad, 0x0000, 44, 38),   // 166
    (0x0144, 0x0000, 65, 169),  // 167
    (0x0ccc, 0x0000, 40, 32),   // 168
    (0x0234, 0x0000, 59, 53),   // 169
    (0x1302, 0x0000, 34, 26),   // 170
    (0x0353, 0x0000, 55, 47),   // 171
    (0x1b81, 0x0000, 30, 174),  // 172
    (0x05c5, 0x0000, 175, 193), // 173
    (0x24ef, 0x0000, 24, 18),   // 174
    (0x03cf, 0x0000, 177, 191), // 175
    (0x2b74, 0x0000, 178, 222), // 176
    (0x0285, 0x0000, 179, 189), // 177
    (0x201d, 0x0000, 180, 218), // 178
    (0x01ab, 0x0000, 181, 187), // 179
    (0x1715, 0x0000, 182, 216), // 180
    (0x011a, 0x0000, 183, 185), // 181
    (0x0fb7, 0x0000, 184, 214), // 182
    (0x00ba, 0x0000, 69, 61),   // 183
    (0x0a67, 0x0000, 186, 212), // 184
    (0x01eb, 0x0000, 59, 53),   // 185
    (0x06e7, 0x0000, 188, 210), // 186
    (0x02e6, 0x0000, 55, 49),   // 187
    (0x0496, 0x0000, 190, 208), // 188
    (0x045e, 0x0000, 51, 45),   // 189
    (0x030d, 0x0000, 192, 206), // 190
    (0x0690, 0x0000, 47, 39),   // 191
    (0x0206, 0x0000, 194, 204), // 192
    (0x09de, 0x0000, 41, 195),  // 193
    (0x0155, 0x0000, 196, 202), // 194
    (0x0dc8, 0x0000, 37, 31),   // 195
    (0x00e1, 0x0000, 198, 200), // 196
    (0x2b74, 0x0000, 199, 243), // 197
    (0x0094, 0x0000, 72, 64),   // 198
    (0x201d, 0x0000, 201, 239), // 199
    (0x0188, 0x0000, 62, 56),   // 200
    (0x1715, 0x0000, 203, 237), // 201
    (0x0252, 0x0000, 58, 52),   // 202
    (0x0fb7, 0x0000, 205, 235), // 203
    (0x0383, 0x0000, 54, 48),   // 204
    (0x0a67, 0x0000, 207, 233), // 205
    (0x0547, 0x0000, 50, 44),   // 206
    (0x06e7, 0x0000, 209, 231), // 207
    (0x07e2, 0x0000, 46, 38),   // 208
    (0x0496, 0x0000, 211, 229), // 209
    (0x0bc0, 0x0000, 40, 34),   // 210
    (0x030d, 0x0000, 213, 227), // 211
    (0x1178, 0x0000, 36, 28),   // 212
    (0x0206, 0x0000, 215, 225), // 213
    (0x19da, 0x0000, 30, 22),   // 214
    (0x0155, 0x0000, 217, 223), // 215
    (0x24ef, 0x0000, 26, 16),   // 216
    (0x00e1, 0x0000, 219, 221), // 217
    (0x320e, 0x0000, 20, 220),  // 218
    (0x0094, 0x0000, 71, 63),   // 219
    (0x432a, 0x0000, 14, 8),    // 220
    (0x0188, 0x0000, 61, 55),   // 221
    (0x447d, 0x0000, 14, 224),  // 222
    (0x0252, 0x0000, 57, 51),   // 223
    (0x5ece, 0x0000, 8, 2),     // 224
    (0x0383, 0x0000, 53, 47),   // 225
    (0x8000, 0x0000, 228, 87),  // 226
    (0x0547, 0x0000, 49, 43),   // 227
    (0x481a, 0x0000, 230, 246), // 228
    (0x07e2, 0x0000, 45, 37),   // 229
    (0x3579, 0x0000, 232, 244), // 230
    (0x0bc0, 0x0000, 39, 33),   // 231
    (0x24ef, 0x0000, 234, 238), // 232
    (0x1178, 0x0000, 35, 27),   // 233
    (0x1978, 0x0000, 138, 236), // 234
    (0x19da, 0x0000, 29, 21),   // 235
    (0x2865, 0x0000, 24, 16),   // 236
    (0x24ef, 0x0000, 25, 15),   // 237
    (0x3987, 0x0000, 240, 8),   // 238
    (0x320e, 0x0000, 19, 241),  // 239
    (0x2c99, 0x0000, 22, 242),  // 240
    (0x432a, 0x0000, 13, 7),    // 241
    (0x3b5f, 0x0000, 16, 10),   // 242
    (0x447d, 0x0000, 13, 245),  // 243
    (0x5695, 0x0000, 10, 2),    // 244
    (0x5ece, 0x0000, 7, 1),     // 245
    (0x8000, 0x0000, 244, 83),  // 246
    (0x8000, 0x0000, 249, 250), // 247
    (0x5695, 0x0000, 10, 2),    // 248
    (0x481a, 0x0000, 89, 143),  // 249
    (0x481a, 0x0000, 230, 246), // 250
];

#[inline]
fn zp_params(ctx: u8) -> (u32, u32, u8, u8) {
    let (p, m, up, dn) = ZP_TABLE
        .get(usize::from(ctx))
        .copied()
        .unwrap_or((0, 0, 0, 0));
    (u32::from(p), u32::from(m), up, dn)
}

/// Maximum arithmetic-coder flush-tail bits permitted past `data.len() * 8` (25 `0xFF` fill bytes).
const ZP_EOF_FLUSH_BITS: usize = 200;

/// Pure-Rust adaptive binary `ZP` arithmetic decoder with EOF overrun tracking.
struct ZpDecoder<'a> {
    data: &'a [u8],
    bit_pos: usize,
    eof_bits: usize,
    a: u32,
    code: u32,
    fence: u32,
}

impl<'a> ZpDecoder<'a> {
    fn new(data: &'a [u8]) -> Self {
        let b0 = u32::from(data.first().copied().unwrap_or(0xFF));
        let b1 = u32::from(data.get(1).copied().unwrap_or(0xFF));
        let eof_bits = 16_usize.saturating_sub(data.len().saturating_mul(8));
        let code = (b0 << 8) | b1;
        Self {
            data,
            bit_pos: 16,
            eof_bits,
            a: 0,
            code,
            fence: code.min(0x7FFF),
        }
    }

    #[inline]
    const fn is_past_eof(&self) -> bool {
        self.eof_bits > ZP_EOF_FLUSH_BITS
    }

    #[inline]
    fn next_bit(&mut self) -> u32 {
        let byte_idx = self.bit_pos / 8;
        let bit_idx = 7 - (self.bit_pos % 8);
        self.bit_pos = self.bit_pos.saturating_add(1);
        if let Some(&byte) = self.data.get(byte_idx) {
            u32::from((byte >> bit_idx) & 1)
        } else {
            self.eof_bits = self.eof_bits.saturating_add(1);
            1
        }
    }

    #[inline]
    fn renorm(&mut self) {
        while self.a >= 0x8000 {
            self.a = (self.a << 1) & 0xFFFF;
            self.code = ((self.code << 1) & 0xFFFF) | self.next_bit();
        }
        self.fence = self.code.min(0x7FFF);
    }

    fn decode(&mut self, ctx: &mut u8) -> u8 {
        let (p, m, up, dn) = zp_params(*ctx);
        let mut z = self.a + p;
        let bit = (*ctx) & 1;
        if z <= self.fence {
            self.a = z;
            return bit;
        }
        let d = 0x6000 + ((z + self.a) >> 2);
        if z > d {
            z = d;
        }
        if z > self.code {
            let shift = 0x10000 - z;
            self.a += shift;
            self.code += shift;
            *ctx = dn;
            self.renorm();
            bit ^ 1
        } else {
            if self.a >= m {
                *ctx = up;
            }
            self.a = (z << 1) & 0xFFFF;
            self.code = ((self.code << 1) & 0xFFFF) | self.next_bit();
            self.fence = self.code.min(0x7FFF);
            bit
        }
    }

    #[inline]
    fn decode_simple(&mut self, z: u32) -> u8 {
        if z > self.code {
            let shift = 0x10000 - z;
            self.a += shift;
            self.code += shift;
            self.renorm();
            1
        } else {
            self.a = (z << 1) & 0xFFFF;
            self.code = ((self.code << 1) & 0xFFFF) | self.next_bit();
            self.fence = self.code.min(0x7FFF);
            0
        }
    }

    fn decode_raw(&mut self) -> u8 {
        self.decode_simple(0x8000 + (self.a >> 1))
    }

    fn decode_iw(&mut self) -> u8 {
        self.decode_simple(0x8000 + ((self.a * 3) >> 3))
    }

    fn decode_raw_bits(&mut self, count: u32) -> u32 {
        let mut acc = 0_u32;
        for _ in 0..count {
            acc = (acc << 1) | u32::from(self.decode_raw());
        }
        acc
    }

    fn decode_binary(&mut self, ctx: &mut [u8], bits: u32) -> usize {
        let mut n = 1_usize;
        let m = 1_usize << bits;
        while n < m {
            let b = usize::from(self.decode(&mut ctx[n - 1]));
            n = (n << 1) | b;
        }
        n - m
    }
}

/// Decodes a `DjVu` `BZZ`-compressed byte stream (`ZP` + `MTF` + `BWT` inverse).
///
/// # Errors
///
/// Returns [`ReflowError::LimitExceeded`] if the decoded output or working buffers exceed `limit`,
/// or [`ReflowError::Corrupt`] if a block header, EOF boundary, or sentinel position is invalid.
pub fn bzz_decode(data: &[u8], limit: usize) -> Result<Vec<u8>, ReflowError> {
    const CTXIDS: usize = 3;
    const FREQMAX: usize = 4;

    if data.is_empty() {
        return Ok(Vec::new());
    }
    let mut zp = ZpDecoder::new(data);
    let mut out = Vec::new();
    // Context array persists across blocks within a single BZZ stream.
    let mut ctx = [0_u8; 300];
    let mut block_count = 0_usize;

    loop {
        let size = zp.decode_raw_bits(24) as usize;
        if size == 0 {
            if zp.is_past_eof() {
                return Err(ReflowError::Corrupt("DjVu BZZ truncated block header"));
            }
            break;
        }
        if zp.eof_bits > 24 {
            return Err(ReflowError::Corrupt("DjVu BZZ truncated stream"));
        }
        if size <= 1 {
            return Err(ReflowError::Corrupt("DjVu BZZ block size too small"));
        }
        block_count += 1;
        if block_count > MAX_BZZ_BLOCKS {
            return Err(ReflowError::LimitExceeded("DjVu BZZ block count"));
        }
        // Bound combined `block` (`size`), `lf` (`Vec<u32>` = `4 * size`), and `out` (`out.len() + size`)
        // against `limit` before allocating.
        let combined_mem = out.len().saturating_add(size.saturating_mul(6));
        if size > MAX_BZZ_BLOCK || combined_mem > limit {
            return Err(ReflowError::LimitExceeded("DjVu BZZ decoded stream"));
        }

        // Decode unary learning speed `fshift` (`0` = `0`, `1` = `10`, `2` = `11`).
        let mut fshift = 0_u32;
        if zp.decode_raw() != 0 {
            fshift += 1;
            if zp.decode_raw() != 0 {
                fshift += 1;
            }
        }

        let mut fadd = 4_u32;
        let mut freq = [0_u32; FREQMAX];
        let mut mtf: [u8; 256] = core::array::from_fn(|i| i as u8);
        let mut mtfno = 3_usize;
        let mut markerpos: Option<usize> = None;
        let mut block = vec![0_u8; size];

        for (i, slot) in block.iter_mut().enumerate() {
            if zp.is_past_eof() {
                return Err(ReflowError::Corrupt("DjVu BZZ stream truncated mid-block"));
            }
            let ctxid = mtfno.min(CTXIDS - 1);
            // Decode MTF rank using DjVu BZZ cascading binary tree (`1` = found, `0` = continue).
            mtfno = if zp.decode(&mut ctx[ctxid]) != 0 {
                0
            } else if zp.decode(&mut ctx[CTXIDS + ctxid]) != 0 {
                1
            } else if zp.decode(&mut ctx[2 * CTXIDS]) != 0 {
                2 + zp.decode_binary(&mut ctx[2 * CTXIDS + 1..], 1)
            } else if zp.decode(&mut ctx[2 * CTXIDS + 2]) != 0 {
                4 + zp.decode_binary(&mut ctx[2 * CTXIDS + 3..], 2)
            } else if zp.decode(&mut ctx[2 * CTXIDS + 6]) != 0 {
                8 + zp.decode_binary(&mut ctx[2 * CTXIDS + 7..], 3)
            } else if zp.decode(&mut ctx[2 * CTXIDS + 14]) != 0 {
                16 + zp.decode_binary(&mut ctx[2 * CTXIDS + 15..], 4)
            } else if zp.decode(&mut ctx[2 * CTXIDS + 30]) != 0 {
                32 + zp.decode_binary(&mut ctx[2 * CTXIDS + 31..], 5)
            } else if zp.decode(&mut ctx[2 * CTXIDS + 62]) != 0 {
                64 + zp.decode_binary(&mut ctx[2 * CTXIDS + 63..], 6)
            } else if zp.decode(&mut ctx[2 * CTXIDS + 126]) != 0 {
                128 + zp.decode_binary(&mut ctx[2 * CTXIDS + 127..], 7)
            } else {
                256
            };

            if mtfno == 256 {
                markerpos = Some(i);
                *slot = 0;
                continue;
            }

            fadd = fadd.saturating_add(fadd >> fshift);
            if fadd > 0x1000_0000 {
                fadd >>= 24;
                for f in &mut freq {
                    *f >>= 24;
                }
            }
            let new_freq = if mtfno < FREQMAX {
                freq[mtfno].saturating_add(fadd)
            } else {
                fadd
            };
            let sym = mtf[mtfno];
            let mut k = mtfno;
            while k >= FREQMAX {
                mtf[k] = mtf[k - 1];
                k -= 1;
            }
            while k > 0 && new_freq >= freq[k - 1] {
                mtf[k] = mtf[k - 1];
                freq[k] = freq[k - 1];
                k -= 1;
            }
            mtf[k] = sym;
            freq[k] = new_freq;
            *slot = sym;
        }

        let marker = markerpos
            .filter(|m| (1..size).contains(m))
            .ok_or(ReflowError::Corrupt("BZZ block missing BWT marker"))?;
        // Inverse Burrows-Wheeler Transform (`marker` is the unique smallest sentinel).
        let mut counts = [0_u32; 256];
        for (i, &b) in block.iter().enumerate() {
            if i != marker {
                counts[usize::from(b)] += 1;
            }
        }
        let mut starts = [0_u32; 256];
        let mut sum = 1_u32; // Row 0 belongs to sentinel.
        for (start, &count) in starts.iter_mut().zip(&counts) {
            *start = sum;
            sum = sum.saturating_add(count);
        }
        let mut lf = vec![0_u32; size];
        for (i, &b) in block.iter().enumerate() {
            if i == marker {
                lf[i] = 0;
            } else {
                let s = &mut starts[usize::from(b)];
                lf[i] = *s;
                *s += 1;
            }
        }

        let decoded_len = size - 1;
        let start_out = out.len();
        out.resize(start_out + decoded_len, 0);
        let mut row = 0_usize;
        for rev_idx in (0..decoded_len).rev() {
            if row == marker {
                return Err(ReflowError::Corrupt("BZZ BWT cycle hit marker early"));
            }
            out[start_out + rev_idx] = block[row];
            row = lf[row] as usize;
        }
        if row != marker {
            return Err(ReflowError::Corrupt(
                "BZZ BWT cycle did not terminate at marker",
            ));
        }
    }

    Ok(out)
}

// ===========================================================================
// `TXTa` / `TXTz` Text Zone Tree Parser
// ===========================================================================

fn parse_djvu_text_chunk(raw: &[u8], info: DjVuPageInfo) -> Option<DecodedTextLayer> {
    if raw.trim_ascii_start().starts_with(b"(") {
        return parse_sexpr_text_chunk(raw, info);
    }
    if raw.len() < 3 {
        return None;
    }
    let mut at = 0_usize;
    let text_len = read_u24_be(raw, &mut at)?;
    let text_bytes = raw.get(at..at.checked_add(text_len)?)?;
    at += text_len;
    let full_text = String::from_utf8_lossy(text_bytes).into_owned();

    let mut zones = Vec::new();
    if at < raw.len() {
        let _version = raw[at];
        at += 1;
        if let Some(root_zone) = parse_binary_zone(raw, &mut at, &full_text, None, None, info, 0) {
            zones.push(root_zone);
        }
    }
    Some(DecodedTextLayer { full_text, zones })
}

#[derive(Clone, Copy)]
struct RawZoneBox {
    xmin: i32,
    ymin: i32,
    xmax: i32,
    ymax: i32,
    text_start: usize,
    text_len: usize,
}

fn parse_binary_zone(
    raw: &[u8],
    at: &mut usize,
    full_text: &str,
    parent: Option<RawZoneBox>,
    prev: Option<RawZoneBox>,
    info: DjVuPageInfo,
    depth: usize,
) -> Option<DjVuTextZone> {
    if depth >= MAX_ZONE_DEPTH || *at + 17 > raw.len() {
        return None;
    }
    let ztype = raw[*at];
    *at += 1;
    let kind = match ztype {
        1 => DjVuZoneKind::Page,
        2 => DjVuZoneKind::Column,
        3 => DjVuZoneKind::Region,
        4 => DjVuZoneKind::Paragraph,
        5 => DjVuZoneKind::Line,
        6 => DjVuZoneKind::Word,
        7 => DjVuZoneKind::Char,
        _ => DjVuZoneKind::Word,
    };

    let rx = read_i16_shifted(raw, at)?;
    let ry = read_i16_shifted(raw, at)?;
    let rw = read_i16_shifted(raw, at)?;
    let rh = read_i16_shifted(raw, at)?;
    let rel_text_start = read_i16_shifted(raw, at)?;
    let text_len = read_u24_be(raw, at)?;
    let n_children = read_u24_be(raw, at)?;

    let (xmin, ymin, xmax, ymax) = match (parent, prev) {
        (None, _) => (rx, ry, rx + rw, ry + rh),
        (Some(p), None) => {
            let x0 = p.xmin + rx;
            let y1 = p.ymax - ry;
            (x0, y1 - rh, x0 + rw, y1)
        }
        (Some(_), Some(s)) => {
            if matches!(ztype, 1 | 4 | 5) {
                let x0 = s.xmin + rx;
                let y1 = s.ymin - ry;
                (x0, y1 - rh, x0 + rw, y1)
            } else {
                let x0 = s.xmax + rx;
                let y0 = s.ymin + ry;
                (x0, y0, x0 + rw, y0 + rh)
            }
        }
    };

    let base_start = match (parent, prev) {
        (_, Some(s)) => s.text_start.saturating_add(s.text_len),
        (Some(p), None) => p.text_start,
        (None, None) => 0,
    };
    let text_start = (base_start as isize + rel_text_start as isize).max(0) as usize;
    let my_raw = RawZoneBox {
        xmin,
        ymin,
        xmax,
        ymax,
        text_start,
        text_len,
    };

    let slice = safe_utf8_slice(full_text, text_start, text_len);
    let bbox = djvu_box_to_page_rect(xmin, ymin, xmax, ymax, info);

    let mut children = Vec::with_capacity(n_children.min(256));
    let mut prev_child: Option<RawZoneBox> = None;
    for _ in 0..n_children.min(100_000) {
        let Some((child, child_raw)) = parse_binary_zone_with_raw(
            raw,
            at,
            full_text,
            Some(my_raw),
            prev_child,
            info,
            depth + 1,
        ) else {
            break;
        };
        prev_child = Some(child_raw);
        children.push(child);
    }

    Some(DjVuTextZone {
        kind,
        bbox,
        text: slice.to_owned(),
        children,
    })
}

fn parse_binary_zone_with_raw(
    raw: &[u8],
    at: &mut usize,
    full_text: &str,
    parent: Option<RawZoneBox>,
    prev: Option<RawZoneBox>,
    info: DjVuPageInfo,
    depth: usize,
) -> Option<(DjVuTextZone, RawZoneBox)> {
    let saved = *at;
    let ztype = *raw.get(saved)?;
    let mut cursor = saved + 1;
    let rx = read_i16_shifted(raw, &mut cursor)?;
    let ry = read_i16_shifted(raw, &mut cursor)?;
    let rw = read_i16_shifted(raw, &mut cursor)?;
    let rh = read_i16_shifted(raw, &mut cursor)?;
    let rel_text_start = read_i16_shifted(raw, &mut cursor)?;
    let text_len = read_u24_be(raw, &mut cursor)?;

    let (xmin, ymin, xmax, ymax) = match (parent, prev) {
        (None, _) => (rx, ry, rx + rw, ry + rh),
        (Some(p), None) => {
            let x0 = p.xmin + rx;
            let y1 = p.ymax - ry;
            (x0, y1 - rh, x0 + rw, y1)
        }
        (Some(_), Some(s)) => {
            if matches!(ztype, 1 | 4 | 5) {
                let x0 = s.xmin + rx;
                let y1 = s.ymin - ry;
                (x0, y1 - rh, x0 + rw, y1)
            } else {
                let x0 = s.xmax + rx;
                let y0 = s.ymin + ry;
                (x0, y0, x0 + rw, y0 + rh)
            }
        }
    };
    let base_start = match (parent, prev) {
        (_, Some(s)) => s.text_start.saturating_add(s.text_len),
        (Some(p), None) => p.text_start,
        (None, None) => 0,
    };
    let text_start = (base_start as isize + rel_text_start as isize).max(0) as usize;
    let my_raw = RawZoneBox {
        xmin,
        ymin,
        xmax,
        ymax,
        text_start,
        text_len,
    };
    let zone = parse_binary_zone(raw, at, full_text, parent, prev, info, depth)?;
    Some((zone, my_raw))
}

/// Maps normalized bottom-up `DjVu` image unit-square coordinates `(u, v)` (`u` in `0..=1`
/// left-to-right, `v` in `0..=1` bottom-to-top) into top-down 72-DPI page-space `area`,
/// applying `DjVu` CCW page orientation (`1` = 0°, `6` = 90° CCW, `2` = 180°, `5` = 270° CCW).
fn djvu_orientation_matrix(area: Rect, orientation: u8) -> Matrix {
    let w = area.width();
    let h = area.height();
    match orientation {
        // 180° rotation: (1, 0) -> top-left, (0, 1) -> bottom-right.
        2 => Matrix::new(-w, 0.0, 0.0, h, area.x1, area.y0),
        // 270° CCW (90° CW): (0, 0) -> top-left, (1, 1) -> bottom-right.
        5 => Matrix::new(0.0, h, w, 0.0, area.x0, area.y0),
        // 90° CCW: (1, 1) -> top-left, (0, 0) -> bottom-right.
        6 => Matrix::new(0.0, -h, -w, 0.0, area.x1, area.y1),
        // 0° upright: (0, 1) -> top-left, (1, 0) -> bottom-right.
        _ => Matrix::new(w, 0.0, 0.0, -h, area.x0, area.y1),
    }
}

/// Converts a bottom-up `DjVu` pixel rectangle `(xmin, ymin, xmax, ymax)` into a top-down
/// 72-DPI page-space [`Rect`], applying `info.orientation`.
fn djvu_box_to_page_rect(xmin: i32, ymin: i32, xmax: i32, ymax: i32, info: DjVuPageInfo) -> Rect {
    let (page_w_pt, page_h_pt) = info.page_size_pt();
    let area = Rect::new(0.0, 0.0, page_w_pt, page_h_pt);
    let m = djvu_orientation_matrix(area, info.orientation);
    let pw = f32::from(info.width.max(1));
    let ph = f32::from(info.height.max(1));
    let p0 = m.transform_point(Point::new(xmin as f32 / pw, ymin as f32 / ph));
    let p1 = m.transform_point(Point::new(xmax as f32 / pw, ymax as f32 / ph));
    Rect::new(
        p0.x.min(p1.x),
        p0.y.min(p1.y),
        p0.x.max(p1.x),
        p0.y.max(p1.y),
    )
}

/// Fallback S-expression text parser for `(page x0 y0 x1 y1 (word x0 y0 x1 y1 "text"))` streams.
fn parse_sexpr_text_chunk(raw: &[u8], info: DjVuPageInfo) -> Option<DecodedTextLayer> {
    let text = String::from_utf8_lossy(raw);
    let mut pos = 0_usize;
    let mut full = String::new();
    let zone = parse_sexpr_zone(&text, &mut pos, info, &mut full, 0)?;
    Some(DecodedTextLayer {
        full_text: full,
        zones: vec![zone],
    })
}

fn parse_sexpr_zone(
    src: &str,
    pos: &mut usize,
    info: DjVuPageInfo,
    full: &mut String,
    depth: usize,
) -> Option<DjVuTextZone> {
    if depth >= MAX_ZONE_DEPTH {
        return None;
    }
    skip_sexpr_ws(src, pos);
    if !src[*pos..].starts_with('(') {
        return None;
    }
    *pos += 1;
    let tag = read_sexpr_atom(src, pos)?;
    let kind = match tag {
        "page" => DjVuZoneKind::Page,
        "column" => DjVuZoneKind::Column,
        "region" => DjVuZoneKind::Region,
        "para" => DjVuZoneKind::Paragraph,
        "line" => DjVuZoneKind::Line,
        "word" => DjVuZoneKind::Word,
        "char" => DjVuZoneKind::Char,
        _ => DjVuZoneKind::Word,
    };
    let xmin: i32 = read_sexpr_atom(src, pos)?.parse().ok()?;
    let ymin: i32 = read_sexpr_atom(src, pos)?.parse().ok()?;
    let xmax: i32 = read_sexpr_atom(src, pos)?.parse().ok()?;
    let ymax: i32 = read_sexpr_atom(src, pos)?.parse().ok()?;

    let mut zone_text = String::new();
    let mut children = Vec::new();
    loop {
        skip_sexpr_ws(src, pos);
        let rest = src.get(*pos..)?;
        if rest.starts_with(')') {
            *pos += 1;
            break;
        }
        if rest.starts_with('"') {
            let s = read_sexpr_string(src, pos)?;
            if !full.is_empty() {
                full.push(' ');
            }
            full.push_str(&s);
            zone_text.push_str(&s);
        } else if rest.starts_with('(') {
            if let Some(child) = parse_sexpr_zone(src, pos, info, full, depth + 1) {
                children.push(child);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    Some(DjVuTextZone {
        kind,
        bbox: djvu_box_to_page_rect(xmin, ymin, xmax, ymax, info),
        text: zone_text,
        children,
    })
}

fn skip_sexpr_ws(src: &str, pos: &mut usize) {
    while let Some(b) = src.as_bytes().get(*pos) {
        if b.is_ascii_whitespace() {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn read_sexpr_atom<'a>(src: &'a str, pos: &mut usize) -> Option<&'a str> {
    skip_sexpr_ws(src, pos);
    let start = *pos;
    while let Some(b) = src.as_bytes().get(*pos) {
        if b.is_ascii_whitespace() || matches!(b, b'(' | b')' | b'"') {
            break;
        }
        *pos += 1;
    }
    (*pos > start).then(|| &src[start..*pos])
}

fn read_sexpr_string(src: &str, pos: &mut usize) -> Option<String> {
    if !src[*pos..].starts_with('"') {
        return None;
    }
    *pos += 1;
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    while *pos < bytes.len() {
        let b = bytes[*pos];
        *pos += 1;
        if b == b'"' {
            return Some(String::from_utf8_lossy(&out).into_owned());
        }
        if b == b'\\' && *pos < bytes.len() {
            let esc = bytes[*pos];
            *pos += 1;
            match esc {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(0x08),
                b'f' => out.push(0x0C),
                b'0'..=b'7' => {
                    let mut val = u32::from(esc - b'0');
                    for _ in 0..2 {
                        if let Some(&next) = bytes.get(*pos)
                            && (b'0'..=b'7').contains(&next)
                        {
                            val = (val << 3) | u32::from(next - b'0');
                            *pos += 1;
                        } else {
                            break;
                        }
                    }
                    out.push((val & 0xFF) as u8);
                }
                other => out.push(other),
            }
        } else {
            out.push(b);
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

fn emit_djvu_text(
    builder: &mut rupdf_display::DisplayListBuilder,
    layer: &DecodedTextLayer,
    fonts: &FontLibrary,
    invisible: bool,
    page_rect: Rect,
) {
    let text_font = fonts
        .find("Helvetica", &FallbackQuery::default())
        .map_or_else(
            || TextFont::Program(Arc::new(DjVuGlyphProgram)),
            TextFont::Font,
        );
    let resolve_gid = |font: &TextFont, ch: char| -> Option<GlyphId> {
        match font {
            TextFont::Font(f) => f.glyph_for_char(ch),
            TextFont::Program(_) => Some(GlyphId(u32::from(ch))),
        }
    };
    let mut leaves: Vec<(&Rect, &str)> = Vec::new();
    for z in &layer.zones {
        collect_leaf_zones(z, &mut leaves);
    }
    let mut text = Text::default();
    if leaves.is_empty() && !layer.full_text.trim().is_empty() {
        let size = 10.0_f32;
        let matrix = Matrix::new(size, 0.0, 0.0, -size, 0.0, 0.0);
        let mut span = TextSpan::new(text_font.clone(), matrix, WritingMode::Horizontal);
        let mut x = page_rect.x0 + 12.0;
        let y = page_rect.y0 + 24.0;
        let mut buf = [0_u8; 4];
        for ch in layer.full_text.chars().take(4096) {
            if ch.is_control() {
                continue;
            }
            let s = ch.encode_utf8(&mut buf);
            span.push(
                resolve_gid(&text_font, ch),
                Point::new(x, y),
                0.5,
                u32::from(ch),
                s,
            );
            x += 0.5 * size;
        }
        if !span.glyphs.is_empty() {
            text.spans.push(span);
        }
    } else {
        for (bbox, word_str) in leaves {
            let trimmed = word_str.trim();
            if trimmed.is_empty() {
                continue;
            }
            let font_size = bbox.height().clamp(4.0, 144.0);
            let char_count = trimmed.chars().count().max(1) as f32;
            let natural_w = char_count * 0.5 * font_size;
            let sx = (bbox.width() / natural_w.max(0.1)).clamp(0.1, 10.0);
            let matrix = Matrix::new(font_size * sx, 0.0, 0.0, -font_size, 0.0, 0.0);
            let mut span = TextSpan::new(text_font.clone(), matrix, WritingMode::Horizontal);
            let mut x = bbox.x0;
            let baseline = bbox.y1 - 0.15 * font_size;
            let step = 0.5 * font_size * sx;
            let mut buf = [0_u8; 4];
            for ch in trimmed.chars() {
                let s = ch.encode_utf8(&mut buf);
                span.push(
                    resolve_gid(&text_font, ch),
                    Point::new(x, baseline),
                    0.5,
                    u32::from(ch),
                    s,
                );
                x += step;
            }
            if !span.glyphs.is_empty() {
                text.spans.push(span);
            }
        }
    }

    if text.is_empty() {
        return;
    }
    let text = Arc::new(text);
    if invisible {
        builder.push(Event::IgnoreText {
            text,
            transform: Matrix::IDENTITY,
        });
    } else {
        builder.push(Event::FillText {
            text,
            transform: Matrix::IDENTITY,
            paint: Paint::gray(0.0),
        });
    }
}

fn collect_leaf_zones<'a>(zone: &'a DjVuTextZone, out: &mut Vec<(&'a Rect, &'a str)>) {
    if zone.children.is_empty() {
        if !zone.text.trim().is_empty() {
            out.push((&zone.bbox, zone.text.as_str()));
        }
    } else {
        for child in &zone.children {
            collect_leaf_zones(child, out);
        }
    }
}

// ===========================================================================
// Pure-Rust `IW44` (`BG44`/`FG44`) Wavelet & `JPEG` (`BGjp`/`FGjp`) Layers
// ===========================================================================

/// Bucket-to-band map for one 32x32 `IW44` wavelet block (`10` bands, `64` buckets).
const IW44_BAND_BUCKETS: [(usize, usize); 10] = [
    (0, 1),   // Band 0: DC (1 bucket = 16 coeffs)
    (1, 2),   // Band 1: 1 bucket
    (2, 3),   // Band 2: 1 bucket
    (3, 4),   // Band 3: 1 bucket
    (4, 8),   // Band 4: 4 buckets
    (8, 12),  // Band 5: 4 buckets
    (12, 16), // Band 6: 4 buckets
    (16, 32), // Band 7: 16 buckets
    (32, 48), // Band 8: 16 buckets
    (48, 64), // Band 9: 16 buckets
];

/// Initial `DjVu` v3 `IW44` per-coefficient quantization steps for band 0 (`quant_lo`, 16 entries:
/// LL5, HL5, LH5, HH5, HL4 x 4, LH4 x 4, HH4 x 4).
const IW44_QUANT_LO_INIT: [i32; 16] = [
    0x004000, 0x008000, 0x008000, 0x010000, 0x010000, 0x010000, 0x010000, 0x010000, 0x010000,
    0x010000, 0x010000, 0x010000, 0x020000, 0x020000, 0x020000, 0x020000,
];

/// Initial `DjVu` v3 `IW44` per-band quantization steps for bands 1..9 (`quant_hi`, 10 entries;
/// index 0 is unused because band 0 uses `quant_lo`).
const IW44_QUANT_HI_INIT: [i32; 10] = [
    0x000000, 0x020000, 0x020000, 0x040000, 0x040000, 0x040000, 0x080000, 0x040000, 0x040000,
    0x080000,
];

/// `IW44` coefficient/bucket significance bitflags (`DjVu` v3).
const IW44_ZERO: u8 = 1;
const IW44_ACTIVE: u8 = 2;
const IW44_NEW: u8 = 4;
const IW44_UNK: u8 = 8;

/// One 32x32 `IW44` wavelet block split into 64 lazily allocated 16-coefficient buckets.
#[derive(Clone, Copy)]
struct Iw44Block {
    buckets: [Option<[i32; 16]>; 64],
}

impl Default for Iw44Block {
    fn default() -> Self {
        Self {
            buckets: [None; 64],
        }
    }
}

/// Decodes one or more progressive `IW44` (`BG44`/`FG44`/`PM44`/`BM44`) chunks into a [`Raster`].
fn decode_iw44_chunks(chunks: &[&[u8]], limit: usize) -> Result<Raster, ReflowError> {
    let first = chunks
        .first()
        .copied()
        .ok_or(ReflowError::Corrupt("empty IW44 chunk list"))?;
    if first.len() < 8 || first[0] != 0 {
        return Err(ReflowError::Corrupt("invalid initial IW44 chunk header"));
    }
    let major = first[2];
    let minor = first[3];
    if (major & 0x7F) != 1 || minor > 2 {
        return Err(ReflowError::unsupported("unsupported IW44 codec version"));
    }
    let is_gray = (major & 0x80) != 0;
    let width = usize::from(u16::from_be_bytes([first[4], first[5]]));
    let height = usize::from(u16::from_be_bytes([first[6], first[7]]));
    let (hdr0_len, crcb_delay, crcb_half) = if minor >= 2 {
        if first.len() < 9 {
            return Err(ReflowError::Corrupt("truncated IW44 v1.2 header"));
        }
        (
            9_usize,
            usize::from(first[8] & 0x7F),
            (first[8] & 0x80) == 0,
        )
    } else {
        (8_usize, 0_usize, false)
    };
    if width == 0 || height == 0 {
        return Err(ReflowError::Corrupt("IW44 zero dimensions"));
    }
    let bw = width.div_ceil(32) * 32;
    let bh = height.div_ceil(32) * 32;
    let total_coeffs = bw
        .checked_mul(bh)
        .ok_or(ReflowError::LimitExceeded("IW44 size"))?;
    let channels = if is_gray { 1 } else { 3 };
    if total_coeffs.saturating_mul(channels * 4) > limit {
        return Err(ReflowError::LimitExceeded("IW44 wavelet buffer"));
    }

    let n_blocks = (bw / 32) * (bh / 32);
    let mut y_blocks = vec![Iw44Block::default(); n_blocks];
    let mut cb_blocks = if is_gray {
        Vec::new()
    } else {
        vec![Iw44Block::default(); n_blocks]
    };
    let mut cr_blocks = if is_gray {
        Vec::new()
    } else {
        vec![Iw44Block::default(); n_blocks]
    };

    let mut state_y = Iw44ChannelState::new();
    let mut state_cb = Iw44ChannelState::new();
    let mut state_cr = Iw44ChannelState::new();
    let mut cur_slice = 0_usize;

    for (chunk_idx, &chunk) in chunks.iter().enumerate() {
        let hdr_len = if chunk_idx == 0 { hdr0_len } else { 2 };
        if chunk.len() < hdr_len {
            break;
        }
        if usize::from(chunk[0]) != chunk_idx {
            return Err(ReflowError::Corrupt("IW44 chunk serial mismatch"));
        }
        let nslices = cur_slice.saturating_add(usize::from(chunk[1]));
        let mut zp = ZpDecoder::new(&chunk[hdr_len..]);
        let mut active = true;
        while active && cur_slice < nslices {
            active = state_y.decode_slice(&mut zp, &mut y_blocks);
            if !is_gray && cur_slice >= crcb_delay {
                active |= state_cb.decode_slice(&mut zp, &mut cb_blocks);
                active |= state_cr.decode_slice(&mut zp, &mut cr_blocks);
            }
            cur_slice += 1;
        }
    }

    let y_plane = reconstruct_iw44_plane(&y_blocks, width, height, bw, bh, false);

    if is_gray {
        let mut samples = vec![0_u8; width * height];
        for row in 0..height {
            // `IW44` stores rows bottom-up; grayscale ink polarity maps signed `y` via `127 - y`.
            let src_row = (height - 1 - row) * width;
            for col in 0..width {
                let v = (127 - i32::from(y_plane[src_row + col])).clamp(0, 255) as u8;
                samples[row * width + col] = v;
            }
        }
        return Ok(Raster {
            width: width as u32,
            height: height as u32,
            components: 1,
            has_alpha: false,
            samples: RasterSamples::Eight(samples),
        });
    }

    let cb_plane = reconstruct_iw44_plane(&cb_blocks, width, height, bw, bh, crcb_half);
    let cr_plane = reconstruct_iw44_plane(&cr_blocks, width, height, bw, bh, crcb_half);

    let mut samples = vec![0_u8; width * height * 3];
    for row in 0..height {
        // `IW44` stores rows bottom-up and converts `YCbCr` via the exact `DjVu` Pigeon transform.
        let src_row = (height - 1 - row) * width;
        for col in 0..width {
            let y = i32::from(y_plane[src_row + col]);
            let b = i32::from(cb_plane[src_row + col]);
            let r = i32::from(cr_plane[src_row + col]);
            let t1 = b >> 2;
            let t2 = r + (r >> 1);
            let t3 = y + 128 - t1;
            let tr = y + 128 + t2;
            let tg = t3 - (t2 >> 1);
            let tb = t3 + (b << 1);
            let dst = (row * width + col) * 3;
            samples[dst] = tr.clamp(0, 255) as u8;
            samples[dst + 1] = tg.clamp(0, 255) as u8;
            samples[dst + 2] = tb.clamp(0, 255) as u8;
        }
    }

    Ok(Raster {
        width: width as u32,
        height: height as u32,
        components: 3,
        has_alpha: false,
        samples: RasterSamples::Eight(samples),
    })
}

struct Iw44ChannelState {
    band: usize,
    curbit: i32,
    quant_lo: [i32; 16],
    quant_hi: [i32; 10],
    ctx_root: u8,
    ctx_bucket: [[u8; 8]; 10],
    ctx_start: [u8; 16],
    ctx_mant: u8,
    bucket_state: [u8; 16],
    coeff_state: [u8; 256],
}

impl Iw44ChannelState {
    fn new() -> Self {
        Self {
            band: 0,
            curbit: 1,
            quant_lo: IW44_QUANT_LO_INIT,
            quant_hi: IW44_QUANT_HI_INIT,
            ctx_root: 0,
            ctx_bucket: [[0; 8]; 10],
            ctx_start: [0; 16],
            ctx_mant: 0,
            bucket_state: [0; 16],
            coeff_state: [0; 256],
        }
    }

    fn is_null_slice(&mut self) -> bool {
        if self.band == 0 {
            let mut is_null = true;
            for (cs, &threshold) in self.coeff_state[..16].iter_mut().zip(self.quant_lo.iter()) {
                *cs = IW44_ZERO;
                if (1..0x8000).contains(&threshold) {
                    *cs = IW44_UNK;
                    is_null = false;
                }
            }
            is_null
        } else {
            let threshold = self.quant_hi[self.band];
            !(1..0x8000).contains(&threshold)
        }
    }

    fn finish_slice(&mut self) -> bool {
        self.quant_hi[self.band] >>= 1;
        if self.band == 0 {
            for q in &mut self.quant_lo {
                *q >>= 1;
            }
        }
        self.band += 1;
        if self.band >= IW44_BAND_BUCKETS.len() {
            self.band = 0;
            self.curbit += 1;
            if self.quant_hi[IW44_BAND_BUCKETS.len() - 1] == 0 {
                self.curbit = -1;
                return false;
            }
        }
        true
    }

    fn decode_slice(&mut self, zp: &mut ZpDecoder<'_>, blocks: &mut [Iw44Block]) -> bool {
        if self.curbit < 0 {
            return false;
        }
        if !self.is_null_slice() {
            let band = self.band;
            let (fbucket, b_end) = IW44_BAND_BUCKETS[band];
            let nbucket = b_end - fbucket;
            for blk in blocks.iter_mut() {
                self.decode_buckets(zp, band, blk, fbucket, nbucket);
            }
        }
        self.finish_slice()
    }

    fn decode_buckets(
        &mut self,
        zp: &mut ZpDecoder<'_>,
        band: usize,
        blk: &mut Iw44Block,
        fbucket: usize,
        nbucket: usize,
    ) {
        // 1. Prepare bucket and coefficient states (`UNK` / `ACTIVE` / `ZERO`).
        let mut bbstate = 0_u8;
        if fbucket != 0 {
            for buckno in 0..nbucket {
                let bstatetmp = if let Some(pcoeff) = blk.buckets[fbucket + buckno] {
                    let mut st = 0_u8;
                    let base = buckno * 16;
                    for (cs_slot, &val) in self.coeff_state[base..base + 16]
                        .iter_mut()
                        .zip(pcoeff.iter())
                    {
                        let cs = if val != 0 { IW44_ACTIVE } else { IW44_UNK };
                        *cs_slot = cs;
                        st |= cs;
                    }
                    st
                } else {
                    IW44_UNK
                };
                self.bucket_state[buckno] = bstatetmp;
                bbstate |= bstatetmp;
            }
        } else {
            if let Some(pcoeff) = blk.buckets[0] {
                for (cs_slot, &val) in self.coeff_state[..16].iter_mut().zip(pcoeff.iter()) {
                    let mut cs = *cs_slot;
                    if cs != IW44_ZERO {
                        cs = if val != 0 { IW44_ACTIVE } else { IW44_UNK };
                    }
                    *cs_slot = cs;
                    bbstate |= cs;
                }
            } else {
                bbstate = IW44_UNK;
            }
            self.bucket_state[0] = bbstate;
        }

        // 2. Decode root bit (only for 16-bucket high bands with no active coefficients yet).
        if nbucket < 16
            || (bbstate & IW44_ACTIVE) != 0
            || ((bbstate & IW44_UNK) != 0 && zp.decode(&mut self.ctx_root) != 0)
        {
            bbstate |= IW44_NEW;
        }

        // 3. Decode per-bucket significance bits (`ctxBucket[band][ctx]`).
        if (bbstate & IW44_NEW) != 0 {
            for buckno in 0..nbucket {
                if (self.bucket_state[buckno] & IW44_UNK) == 0 {
                    continue;
                }
                let mut ctx = 0_usize;
                if band > 0 {
                    let k = (fbucket + buckno) << 2;
                    if let Some(pb) = blk.buckets[k >> 4] {
                        let off = k & 0xF;
                        if pb[off] != 0 {
                            ctx += 1;
                        }
                        if pb[off + 1] != 0 {
                            ctx += 1;
                        }
                        if pb[off + 2] != 0 {
                            ctx += 1;
                        }
                        if ctx < 3 && pb[off + 3] != 0 {
                            ctx += 1;
                        }
                    }
                }
                if (bbstate & IW44_ACTIVE) != 0 {
                    ctx |= 4;
                }
                if zp.decode(&mut self.ctx_bucket[band][ctx]) != 0 {
                    self.bucket_state[buckno] |= IW44_NEW;
                }
            }
        }

        // 4. Decode newly significant coefficients and their signs (`ctxStart` + `IWdecoder`).
        if (bbstate & IW44_NEW) != 0 {
            let mut thres = self.quant_hi[band];
            for buckno in 0..nbucket {
                if (self.bucket_state[buckno] & IW44_NEW) == 0 {
                    continue;
                }
                let base = buckno * 16;
                if blk.buckets[fbucket + buckno].is_none() {
                    blk.buckets[fbucket + buckno] = Some([0; 16]);
                    if fbucket == 0 {
                        for cs in &mut self.coeff_state[..16] {
                            if *cs != IW44_ZERO {
                                *cs = IW44_UNK;
                            }
                        }
                    } else {
                        self.coeff_state[base..base + 16].fill(IW44_UNK);
                    }
                }
                let mut gotcha = self.coeff_state[base..base + 16]
                    .iter()
                    .filter(|&&c| (c & IW44_UNK) != 0)
                    .count();
                let active_flag = if (self.bucket_state[buckno] & IW44_ACTIVE) != 0 {
                    8
                } else {
                    0
                };
                if let Some(pcoeff) = blk.buckets[fbucket + buckno].as_mut() {
                    for (i, slot) in pcoeff.iter_mut().enumerate() {
                        if (self.coeff_state[base + i] & IW44_UNK) == 0 {
                            continue;
                        }
                        if band == 0 {
                            thres = self.quant_lo[i];
                        }
                        let ctx = gotcha.min(7) | active_flag;
                        if zp.decode(&mut self.ctx_start[ctx]) != 0 {
                            self.coeff_state[base + i] |= IW44_NEW;
                            let half = thres >> 1;
                            let coeff = thres + half - (half >> 2);
                            *slot = if zp.decode_iw() != 0 { -coeff } else { coeff };
                        }
                        if (self.coeff_state[base + i] & IW44_NEW) != 0 {
                            gotcha = 0;
                        } else {
                            gotcha = gotcha.saturating_sub(1);
                        }
                    }
                }
            }
        }

        // 5. Refine mantissa bits for previously active coefficients (`ctxMant` / `IWdecoder`).
        if (bbstate & IW44_ACTIVE) != 0 {
            let mut thres = self.quant_hi[band];
            for buckno in 0..nbucket {
                if (self.bucket_state[buckno] & IW44_ACTIVE) == 0 {
                    continue;
                }
                let base = buckno * 16;
                if let Some(pcoeff) = blk.buckets[fbucket + buckno].as_mut() {
                    for (i, slot) in pcoeff.iter_mut().enumerate() {
                        if (self.coeff_state[base + i] & IW44_ACTIVE) == 0 {
                            continue;
                        }
                        if band == 0 {
                            thres = self.quant_lo[i];
                        }
                        let orig = *slot;
                        let mut coeff = orig.abs();
                        let bit = if coeff <= 3 * thres {
                            coeff = coeff.saturating_add(thres >> 2);
                            zp.decode(&mut self.ctx_mant)
                        } else {
                            zp.decode_iw()
                        };
                        if bit != 0 {
                            coeff = coeff.saturating_add(thres >> 1);
                        } else {
                            coeff = coeff.saturating_sub(thres).saturating_add(thres >> 1);
                        }
                        *slot = if orig > 0 { coeff } else { -coeff };
                    }
                }
            }
        }
    }
}

/// `DjVu` v3 exact 32x32 bit-reversed Morton zigzag mapping (`zigzagloc` in `IW44`).
///
/// Maps each linear coefficient index `n` in `0..1024` (64 buckets x 16) to its `(x, y)`
/// coordinate inside the 32x32 lifting block by de-interleaving even/odd bits of `n` in reverse.
const IW44_ZIGZAG_XY: [(u8, u8); 1024] = build_iw44_zigzag_xy();

const fn build_iw44_zigzag_xy() -> [(u8, u8); 1024] {
    let mut table = [(0_u8, 0_u8); 1024];
    let mut n = 0_usize;
    while n < 1024 {
        let mut x = 0_u8;
        let mut y = 0_u8;
        let mut t = n;
        let mut bit = 0_usize;
        while bit < 5 {
            x = (x << 1) | ((t & 1) as u8);
            t >>= 1;
            y = (y << 1) | ((t & 1) as u8);
            t >>= 1;
            bit += 1;
        }
        table[n] = (x, y);
        n += 1;
    }
    table
}

fn unpack_iw44_blocks(blocks: &[Iw44Block], bw: usize, bh: usize) -> Vec<i32> {
    let mut plane = vec![0_i32; bw * bh];
    let blocks_x = bw / 32;
    for (blk_idx, blk) in blocks.iter().enumerate() {
        let bx = (blk_idx % blocks_x) * 32;
        let by = (blk_idx / blocks_x) * 32;
        for (buckno, bucket) in blk.buckets.iter().enumerate() {
            let Some(coeffs) = bucket else {
                continue;
            };
            let base_n = buckno * 16;
            for (k, &val) in coeffs.iter().enumerate() {
                let (lx, ly) = IW44_ZIGZAG_XY[base_n + k];
                plane[(by + usize::from(ly)) * bw + (bx + usize::from(lx))] = val;
            }
        }
    }
    plane
}

/// Reconstructs one signed 8-bit `IW44` channel (`-128..=127`) at exact `width x height`.
fn reconstruct_iw44_plane(
    blocks: &[Iw44Block],
    width: usize,
    height: usize,
    bw: usize,
    bh: usize,
    fast_half: bool,
) -> Vec<i8> {
    let mut plane = unpack_iw44_blocks(blocks, bw, bh);
    let end_scale = if fast_half { 2 } else { 1 };
    let mut scale = 16_usize;
    while scale >= end_scale {
        iw44_filter_bv(&mut plane, width, height, bw, scale);
        iw44_filter_bh(&mut plane, width, height, bw, scale);
        scale >>= 1;
    }
    if fast_half {
        for y in (0..bh).step_by(2) {
            let row0 = y * bw;
            let row1 = (y + 1) * bw;
            for x in (0..bw).step_by(2) {
                let v = plane[row0 + x];
                plane[row0 + x + 1] = v;
                plane[row1 + x] = v;
                plane[row1 + x + 1] = v;
            }
        }
    }
    let mut out = vec![0_i8; width * height];
    for row in 0..height {
        let src = row * bw;
        let dst = row * width;
        for col in 0..width {
            let v = ((plane[src + col] + 32) >> 6).clamp(-128, 127) as i8;
            out[dst + col] = v;
        }
    }
    out
}

/// Vertical `IW44` Deslauriers-Dubuc `(4, 4)` inverse lifting pass (`filter_bv`).
fn iw44_filter_bv(plane: &mut [i32], width: usize, height: usize, rowsize: usize, scale: usize) {
    let s = scale * rowsize;
    let s3 = s * 3;
    let nh = (height - 1) / scale + 1;
    let mut y = 0_usize;
    let mut row_base = 0_usize;
    while y < nh + 3 {
        // 1. Update even rows.
        if y < nh {
            for x in (0..width).step_by(scale) {
                let idx = row_base + x;
                let q_m1 = if y >= 1 { plane[idx - s] } else { 0 };
                let q_p1 = if y + 1 < nh { plane[idx + s] } else { 0 };
                let q_m3 = if y >= 3 { plane[idx - s3] } else { 0 };
                let q_p3 = if y + 3 < nh { plane[idx + s3] } else { 0 };
                let a = q_m1 + q_p1;
                let b = q_m3 + q_p3;
                plane[idx] -= (a * 9 - b + 16) >> 5;
            }
        }
        // 2. Interpolate odd rows (`iy = y - 3`).
        if y >= 3 {
            let ibase = row_base - s3;
            if (6..nh).contains(&y) {
                for x in (0..width).step_by(scale) {
                    let idx = ibase + x;
                    let a = plane[idx - s] + plane[idx + s];
                    let b = plane[idx - s3] + plane[idx + s3];
                    plane[idx] += (a * 9 - b + 8) >> 4;
                }
            } else {
                for x in (0..width).step_by(scale) {
                    let idx = ibase + x;
                    let q1 = if y - 2 < nh {
                        plane[idx + s]
                    } else {
                        plane[idx - s]
                    };
                    plane[idx] += (plane[idx - s] + q1 + 1) >> 1;
                }
            }
        }
        y += 2;
        row_base += s + s;
    }
}

/// Horizontal `IW44` Deslauriers-Dubuc `(4, 4)` inverse lifting pass (`filter_bh`).
fn iw44_filter_bh(plane: &mut [i32], width: usize, height: usize, rowsize: usize, scale: usize) {
    let s = scale;
    let s3 = s * 3;
    for y in (0..height).step_by(scale) {
        let base = y * rowsize;
        let end = base + width;
        let mut q = base;
        let mut a0 = 0_i32;
        let mut a1 = 0_i32;
        let mut a2 = 0_i32;
        let mut a3 = 0_i32;
        let mut b0;
        let mut b1 = 0_i32;
        let mut b2 = 0_i32;
        let mut b3 = 0_i32;
        if q < end {
            if q + s < end {
                a2 = plane[q + s];
            }
            if q + s3 < end {
                a3 = plane[q + s3];
            }
            b3 = plane[q] - (((a1 + a2) * 9 - a0 - a3 + 16) >> 5);
            b2 = b3;
            plane[q] = b3;
            q += s + s;
        }
        if q < end {
            a0 = a1;
            a1 = a2;
            a2 = a3;
            if q + s3 < end {
                a3 = plane[q + s3];
            }
            b3 = plane[q] - (((a1 + a2) * 9 - a0 - a3 + 16) >> 5);
            plane[q] = b3;
            q += s + s;
        }
        if q < end {
            b1 = b2;
            b2 = b3;
            a0 = a1;
            a1 = a2;
            a2 = a3;
            if q + s3 < end {
                a3 = plane[q + s3];
            }
            b3 = plane[q] - (((a1 + a2) * 9 - a0 - a3 + 16) >> 5);
            plane[q] = b3;
            plane[q - s3] += (b1 + b2 + 1) >> 1;
            q += s + s;
        }
        while q + s3 < end {
            a0 = a1;
            a1 = a2;
            a2 = a3;
            a3 = plane[q + s3];
            b0 = b1;
            b1 = b2;
            b2 = b3;
            b3 = plane[q] - (((a1 + a2) * 9 - a0 - a3 + 16) >> 5);
            plane[q] = b3;
            plane[q - s3] += ((b1 + b2) * 9 - b0 - b3 + 8) >> 4;
            q += s + s;
        }
        while q < end {
            a0 = a1;
            a1 = a2;
            a2 = a3;
            a3 = 0;
            b0 = b1;
            b1 = b2;
            b2 = b3;
            b3 = plane[q] - (((a1 + a2) * 9 - a0 - a3 + 16) >> 5);
            plane[q] = b3;
            plane[q - s3] += ((b1 + b2) * 9 - b0 - b3 + 8) >> 4;
            q += s + s;
        }
        while q < end + s3 {
            b1 = b2;
            b2 = b3;
            if q >= base + s3 {
                plane[q - s3] += (b1 + b2 + 1) >> 1;
            }
            q += s + s;
        }
    }
}

fn decode_jpeg_to_raster(jpeg_bytes: &[u8], limit: usize) -> Result<Raster, CodecError> {
    let options = DecodeOptions {
        limit,
        ..DecodeOptions::default()
    };
    let image: ImageData = image::decode_image(jpeg_bytes, &options)?;
    let components = match image.model {
        SampleModel::Gray => 1_u8,
        SampleModel::Rgb => 3_u8,
        SampleModel::Cmyk => 4_u8,
        _ => return Err(CodecError::Unsupported("DjVu JPEG color model")),
    };
    let has_alpha = image.alpha != AlphaMode::None;
    let row_bytes = image.row_bytes();
    let mut samples = Vec::with_capacity(row_bytes.saturating_mul(image.height as usize));
    for y in 0..image.height {
        if let Some(row) = image.row(y) {
            samples.extend_from_slice(row);
        }
    }
    Ok(Raster {
        width: image.width,
        height: image.height,
        components,
        has_alpha,
        samples: RasterSamples::Eight(samples),
    })
}

fn emit_raster(
    builder: &mut rupdf_display::DisplayListBuilder,
    raster: Raster,
    area: Rect,
    orientation: u8,
) {
    let space = match raster.components {
        1 => ColorSpace::device_gray(),
        4 => ColorSpace::device_cmyk(),
        _ => ColorSpace::device_rgb(),
    };
    let img = Image::new(
        (raster.width, raster.height),
        8,
        ImageKind::Color(space),
        Arc::new(DjVuRasterSource {
            raster: Arc::new(raster),
        }),
    );
    let transform = djvu_orientation_matrix(area, orientation);
    builder.push(Event::FillImage {
        image: img,
        transform,
        alpha: 1.0,
        params: ColorParams::default(),
    });
}

// ===========================================================================
// Low-Level Readers
// ===========================================================================

fn read_u24_be(data: &[u8], at: &mut usize) -> Option<usize> {
    let s = data.get(*at..at.checked_add(3)?)?;
    *at += 3;
    Some(((usize::from(s[0])) << 16) | ((usize::from(s[1])) << 8) | usize::from(s[2]))
}

fn read_i16_shifted(data: &[u8], at: &mut usize) -> Option<i32> {
    let s = data.get(*at..at.checked_add(2)?)?;
    *at += 2;
    Some(i32::from(u16::from_be_bytes([s[0], s[1]])) - 0x8000)
}

fn read_cstr(data: &[u8], at: &mut usize) -> String {
    let rest = data.get(*at..).unwrap_or_default();
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    let s = String::from_utf8_lossy(&rest[..end]).into_owned();
    *at = (*at + end + 1).min(data.len());
    s
}

fn safe_utf8_slice(text: &str, start: usize, len: usize) -> &str {
    let s = start.min(text.len());
    let e = s.saturating_add(len).min(text.len());
    let mut s_adj = s;
    while s_adj < text.len() && !text.is_char_boundary(s_adj) {
        s_adj += 1;
    }
    let mut e_adj = e.max(s_adj);
    while e_adj > s_adj && !text.is_char_boundary(e_adj) {
        e_adj -= 1;
    }
    &text[s_adj..e_adj]
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<DjVuDocument>();
    assert_shared::<DjVuPageInfo>();
    assert_shared::<DjVuZoneKind>();
    assert_shared::<DjVuTextZone>();
};

#[cfg(test)]
mod tests {
    use rupdf_codec::image::encode;

    use super::*;

    /// Exact pure-Rust `DjVu` v3 `ZP` encoder matching `ZPCodec` and [`ZpDecoder`] bit-for-bit.
    struct ZpEncoder {
        a: u32,
        subend: u32,
        buffer: u32,
        nrun: u32,
        delay: u8,
        byte: u8,
        scount: u8,
        out: Vec<u8>,
    }

    impl ZpEncoder {
        fn new() -> Self {
            Self {
                a: 0,
                subend: 0,
                buffer: 0x00FF_FFFF,
                nrun: 0,
                delay: 25,
                byte: 0,
                scount: 0,
                out: Vec::new(),
            }
        }

        fn outbit(&mut self, bit: u8) {
            if self.delay > 0 {
                self.delay -= 1;
            } else {
                self.byte = (self.byte << 1) | (bit & 1);
                self.scount += 1;
                if self.scount == 8 {
                    self.out.push(self.byte);
                    self.scount = 0;
                    self.byte = 0;
                }
            }
        }

        fn zemit(&mut self, b: i32) {
            self.buffer = (self.buffer << 1).wrapping_add(b as u32);
            let hi = (self.buffer >> 24) & 0xFF;
            self.buffer &= 0x00FF_FFFF;
            match hi {
                1 => {
                    self.outbit(1);
                    for _ in 0..self.nrun {
                        self.outbit(0);
                    }
                    self.nrun = 0;
                }
                0xFF => {
                    self.outbit(0);
                    for _ in 0..self.nrun {
                        self.outbit(1);
                    }
                    self.nrun = 0;
                }
                0 => {
                    self.nrun += 1;
                }
                other => panic!("unexpected ZP carry byte: 0x{other:02X}"),
            }
        }

        fn export_bits(&mut self) {
            while self.a >= 0x8000 {
                let b = 1_i32 - (self.subend >> 15) as i32;
                self.zemit(b);
                self.subend = (self.subend << 1) & 0xFFFF;
                self.a = (self.a << 1) & 0xFFFF;
            }
        }

        fn encode(&mut self, bit: u8, ctx: &mut u8) {
            let (p, m, up, dn) = zp_params(*ctx);
            let mut z = self.a + p;
            let mps = (*ctx) & 1;
            if bit != mps {
                let d = 0x6000 + ((z + self.a) >> 2);
                if z > d {
                    z = d;
                }
                *ctx = dn;
                let shift = 0x10000 - z;
                self.subend += shift;
                self.a += shift;
                self.export_bits();
            } else if z >= 0x8000 {
                let d = 0x6000 + ((z + self.a) >> 2);
                if z > d {
                    z = d;
                }
                if self.a >= m {
                    *ctx = up;
                }
                self.a = z;
                self.export_bits();
            } else {
                self.a = z;
            }
        }

        fn encode_simple(&mut self, bit: u8, z: u32) {
            if bit != 0 {
                let shift = 0x10000 - z;
                self.subend += shift;
                self.a += shift;
            } else {
                self.a = z;
            }
            self.export_bits();
        }

        fn encode_raw(&mut self, bit: u8) {
            self.encode_simple(bit, 0x8000 + (self.a >> 1));
        }

        fn encode_iw(&mut self, bit: u8) {
            self.encode_simple(bit, 0x8000 + ((self.a * 3) >> 3));
        }

        fn encode_raw_bits(&mut self, value: u32, count: u32) {
            for shift in (0..count).rev() {
                self.encode_raw(((value >> shift) & 1) as u8);
            }
        }

        fn encode_binary(&mut self, value: usize, ctx: &mut [u8], bits: u32) {
            let mut n = 1_usize;
            for shift in (0..bits).rev() {
                let b = ((value >> shift) & 1) as u8;
                self.encode(b, &mut ctx[n - 1]);
                n = (n << 1) | usize::from(b);
            }
        }

        fn finish(mut self) -> Vec<u8> {
            if self.subend > 0x8000 {
                self.subend = 0x10000;
            } else if self.subend > 0 {
                self.subend = 0x8000;
            }
            while self.buffer != 0x00FF_FFFF || self.subend != 0 {
                let b = 1_i32 - (self.subend >> 15) as i32;
                self.zemit(b);
                self.subend = (self.subend << 1) & 0xFFFF;
            }
            self.outbit(1);
            for _ in 0..self.nrun {
                self.outbit(0);
            }
            self.nrun = 0;
            while self.scount > 0 {
                self.outbit(1);
            }
            self.out
        }
    }

    /// Pure-Rust `DjVu` v3 `BZZ` encoder (`BWT` + `MTF` + `ZpEncoder`) for round-trip unit tests.
    fn bzz_encode(input: &[u8]) -> Vec<u8> {
        const CTXIDS: usize = 3;
        const FREQMAX: usize = 4;

        let mut zp = ZpEncoder::new();
        if !input.is_empty() {
            let n = input.len() + 1;
            // Forward BWT with sentinel at index `input.len()` sorting strictly before all bytes.
            let mut indices: Vec<usize> = (0..n).collect();
            let sym_at = |pos: usize| -> i16 {
                if pos == input.len() {
                    -1
                } else {
                    i16::from(input[pos])
                }
            };
            indices.sort_by(|&a, &b| {
                for k in 0..n {
                    let ca = sym_at((a + k) % n);
                    let cb = sym_at((b + k) % n);
                    if ca != cb {
                        return ca.cmp(&cb);
                    }
                }
                std::cmp::Ordering::Equal
            });

            let mut bwt = vec![0_u8; n];
            let mut markerpos = 0_usize;
            for (row, &start) in indices.iter().enumerate() {
                let prev = (start + n - 1) % n;
                if prev == input.len() {
                    markerpos = row;
                    bwt[row] = 0;
                } else {
                    bwt[row] = input[prev];
                }
            }

            zp.encode_raw_bits(n as u32, 24);
            // Encode unary learning speed `fshift = 0` (`0` bit).
            let fshift = 0_u32;
            zp.encode_raw(0);

            let mut ctx = [0_u8; 300];
            let mut fadd = 4_u32;
            let mut freq = [0_u32; FREQMAX];
            let mut mtf: [u8; 256] = core::array::from_fn(|i| i as u8);
            let mut prev_mtfno = 3_usize;

            for (i, &byte) in bwt.iter().enumerate() {
                let ctxid = prev_mtfno.min(CTXIDS - 1);
                let mtfno = if i == markerpos {
                    256
                } else {
                    mtf.iter()
                        .position(|&v| v == byte)
                        .expect("byte in 0..=255")
                };
                // Encode MTF rank via authentic DjVu BZZ tree (`1` = found, `0` = continue).
                if mtfno == 0 {
                    zp.encode(1, &mut ctx[ctxid]);
                } else {
                    zp.encode(0, &mut ctx[ctxid]);
                    if mtfno == 1 {
                        zp.encode(1, &mut ctx[CTXIDS + ctxid]);
                    } else {
                        zp.encode(0, &mut ctx[CTXIDS + ctxid]);
                        let mut threshold = 4_usize;
                        let mut base = 2_usize;
                        let mut bits = 1_u32;
                        let mut idx = 2 * CTXIDS;
                        while bits <= 7 {
                            if mtfno < threshold {
                                zp.encode(1, &mut ctx[idx]);
                                zp.encode_binary(mtfno - base, &mut ctx[idx + 1..], bits);
                                break;
                            }
                            zp.encode(0, &mut ctx[idx]);
                            idx += 1 << bits;
                            base = threshold;
                            threshold <<= 1;
                            bits += 1;
                        }
                    }
                }

                prev_mtfno = mtfno;
                if mtfno == 256 {
                    continue;
                }
                fadd = fadd.saturating_add(fadd >> fshift);
                if fadd > 0x1000_0000 {
                    fadd >>= 24;
                    for f in &mut freq {
                        *f >>= 24;
                    }
                }
                let new_freq = if mtfno < FREQMAX {
                    freq[mtfno].saturating_add(fadd)
                } else {
                    fadd
                };
                let mut k = mtfno;
                while k >= FREQMAX {
                    mtf[k] = mtf[k - 1];
                    k -= 1;
                }
                while k > 0 && new_freq >= freq[k - 1] {
                    mtf[k] = mtf[k - 1];
                    freq[k] = freq[k - 1];
                    k -= 1;
                }
                mtf[k] = byte;
                freq[k] = new_freq;
            }
        }
        zp.encode_raw_bits(0, 24);
        zp.finish()
    }

    /// 64-bit FNV-1a checksum helper for bit-for-bit pixel regression checks against `ddjvu`.
    fn fnv1a_64(bytes: &[u8]) -> u64 {
        let mut h = 0xCBF2_9CE4_8422_2325_u64;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    }

    // Independent `DjVuLibre` `c44` / `djvused` / `djvm` ground-truth fixtures verified
    // pixel-for-pixel against `ddjvu` (0-byte diff across every sample).
    const REF_COLOR_DJVU: &[u8] = &[
        0x41, 0x54, 0x26, 0x54, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00, 0x01, 0x07, 0x44, 0x4A, 0x56,
        0x55, 0x49, 0x4E, 0x46, 0x4F, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x20, 0x00, 0x20, 0x18, 0x00,
        0x64, 0x00, 0x16, 0x01, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x4B, 0x00, 0x4A, 0x01,
        0x02, 0x00, 0x20, 0x00, 0x20, 0x8A, 0xE7, 0x76, 0xA9, 0x14, 0xB2, 0x3D, 0x35, 0xC8, 0xDD,
        0xBD, 0x4E, 0x82, 0x63, 0x71, 0x80, 0x7A, 0x79, 0xE7, 0xFD, 0x2F, 0xF5, 0x0D, 0x2A, 0xF4,
        0x00, 0x68, 0x80, 0xA3, 0xBD, 0xDF, 0xBD, 0xBE, 0x64, 0xBE, 0xB3, 0x52, 0x74, 0xF4, 0x19,
        0x0B, 0xE5, 0xA9, 0x4D, 0x29, 0xA6, 0x81, 0xF2, 0xDE, 0x98, 0x9B, 0x7D, 0xEC, 0xE3, 0xEC,
        0x4E, 0xDD, 0xD7, 0x7B, 0x4C, 0xC2, 0xC8, 0xF2, 0x44, 0x14, 0x1E, 0x2F, 0x00, 0x42, 0x47,
        0x34, 0x34, 0x00, 0x00, 0x00, 0x43, 0x01, 0x0D, 0x91, 0xA9, 0xB6, 0xCD, 0x89, 0x09, 0xCD,
        0xE3, 0x31, 0x9D, 0x8A, 0xCC, 0xBF, 0xB7, 0x63, 0x40, 0x63, 0x86, 0x90, 0xC6, 0xA1, 0x41,
        0x81, 0x25, 0x45, 0x44, 0xC7, 0xD6, 0xDF, 0x57, 0x20, 0xE7, 0x78, 0x99, 0x04, 0xAF, 0x8E,
        0x80, 0x63, 0x7F, 0xCE, 0xDC, 0x41, 0x80, 0xA3, 0xDB, 0x8E, 0x0D, 0x66, 0xC1, 0x1A, 0x0A,
        0xBB, 0xB7, 0xE0, 0xC1, 0x82, 0xE3, 0x31, 0xBE, 0xE2, 0xE1, 0x3D, 0x7A, 0xD7, 0x00, 0x42,
        0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x49, 0x02, 0x0A, 0x26, 0x19, 0x9A, 0x98, 0xD3, 0x1A,
        0x39, 0x34, 0x6D, 0x0E, 0x95, 0x7C, 0xAF, 0x96, 0x4A, 0x6E, 0xDD, 0x38, 0x60, 0x4B, 0x2F,
        0xC0, 0x46, 0x88, 0x8E, 0xF1, 0x97, 0xE7, 0x69, 0x55, 0xA3, 0xC0, 0x7D, 0x92, 0xC2, 0x19,
        0xC4, 0x94, 0x9F, 0xE4, 0x83, 0x32, 0x69, 0x5C, 0x8C, 0xA8, 0xAD, 0xBE, 0xED, 0x3F, 0xE0,
        0xF4, 0x30, 0x51, 0x3C, 0x69, 0xD8, 0x52, 0xC6, 0x87, 0xB7, 0x34, 0x7D, 0x61, 0x95, 0x33,
        0x51, 0x56, 0x46, 0xE4, 0x25,
    ];

    const REF_COLOR_HALF_DJVU: &[u8] = &[
        0x41, 0x54, 0x26, 0x54, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00, 0x00, 0xE8, 0x44, 0x4A, 0x56,
        0x55, 0x49, 0x4E, 0x46, 0x4F, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x20, 0x00, 0x20, 0x18, 0x00,
        0x64, 0x00, 0x16, 0x01, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x4B, 0x00, 0x4A, 0x01,
        0x02, 0x00, 0x20, 0x00, 0x20, 0x0A, 0xE7, 0x76, 0xA9, 0x14, 0xB2, 0x3D, 0x35, 0xC8, 0xDD,
        0xBD, 0x4E, 0x82, 0x63, 0x71, 0x80, 0x7A, 0x79, 0xE7, 0xFD, 0x2F, 0xF5, 0x0D, 0x2A, 0xF4,
        0x00, 0x68, 0x80, 0xA3, 0xBD, 0xDF, 0xBD, 0xBE, 0x64, 0xBE, 0xB3, 0x52, 0x74, 0xF4, 0x19,
        0x0B, 0xE5, 0xA9, 0x4D, 0x29, 0xA6, 0x81, 0xF2, 0xDE, 0x98, 0x9B, 0x7D, 0xEC, 0xE3, 0xEC,
        0x4E, 0xDD, 0xD7, 0x7B, 0x4C, 0xC2, 0xC8, 0xF2, 0x44, 0x14, 0x1E, 0x2F, 0x00, 0x42, 0x47,
        0x34, 0x34, 0x00, 0x00, 0x00, 0x3D, 0x01, 0x0D, 0x91, 0xA9, 0xB6, 0xCD, 0x89, 0x09, 0xCD,
        0xE3, 0x31, 0x9D, 0x8A, 0xCC, 0xC0, 0x1E, 0xBA, 0x83, 0x02, 0x4A, 0x8A, 0x82, 0x48, 0x76,
        0x56, 0xAE, 0x41, 0xCE, 0xF1, 0x32, 0x09, 0x5F, 0x1D, 0x00, 0xC6, 0xFF, 0x9D, 0xB8, 0x83,
        0x01, 0x47, 0xB9, 0x2C, 0x8D, 0x66, 0xC1, 0x1A, 0x0A, 0xBB, 0xB7, 0xE0, 0xC1, 0x82, 0xE3,
        0x31, 0xBE, 0xE2, 0xE1, 0x3D, 0x7A, 0xD7, 0x00, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00,
        0x30, 0x02, 0x0A, 0x26, 0x19, 0x9A, 0x98, 0xD3, 0x1A, 0x39, 0x58, 0xC2, 0x83, 0x9F, 0x19,
        0x4F, 0x17, 0x32, 0x0C, 0xBF, 0x87, 0x32, 0x92, 0xFF, 0xF9, 0x4E, 0x9B, 0x85, 0x67, 0xB6,
        0x31, 0x91, 0x2F, 0xD5, 0xB7, 0xAA, 0xDD, 0x0F, 0x71, 0x2A, 0x29, 0xBE, 0x5E, 0x06, 0xFE,
        0x32, 0x37, 0x5F, 0x9F,
    ];

    const REF_GRAY_DJVU: &[u8] = &[
        0x41, 0x54, 0x26, 0x54, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00, 0x00, 0x67, 0x44, 0x4A, 0x56,
        0x55, 0x49, 0x4E, 0x46, 0x4F, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x20, 0x00, 0x20, 0x18, 0x00,
        0x64, 0x00, 0x16, 0x01, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x27, 0x00, 0x4A, 0x81,
        0x02, 0x00, 0x20, 0x00, 0x20, 0x00, 0x94, 0xA3, 0x59, 0x73, 0x4A, 0xBA, 0x5B, 0xC1, 0x5E,
        0x9D, 0xB5, 0x93, 0x13, 0x79, 0x34, 0x51, 0x12, 0x19, 0x3E, 0xD1, 0x6B, 0x0A, 0xC7, 0x45,
        0xA3, 0xDE, 0x15, 0x2C, 0x26, 0x91, 0x00, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x0A,
        0x01, 0x0D, 0xD1, 0xC5, 0x01, 0xE9, 0xE7, 0xAD, 0x33, 0x73, 0x42, 0x47, 0x34, 0x34, 0x00,
        0x00, 0x00, 0x07, 0x02, 0x0A, 0xFF, 0xFF, 0xCC, 0x1B, 0x5E,
    ];

    const REF_ODD_DJVU: &[u8] = &[
        0x41, 0x54, 0x26, 0x54, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00, 0x00, 0xB9, 0x44, 0x4A, 0x56,
        0x55, 0x49, 0x4E, 0x46, 0x4F, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x14, 0x00, 0x12, 0x18, 0x00,
        0x64, 0x00, 0x16, 0x01, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x2A, 0x00, 0x4A, 0x01,
        0x02, 0x00, 0x14, 0x00, 0x12, 0x8A, 0xF3, 0x4E, 0x8D, 0x63, 0xC7, 0xE7, 0x18, 0x40, 0xA5,
        0xF1, 0x3E, 0xD6, 0xFF, 0xFC, 0x3D, 0xD9, 0xFC, 0xD9, 0x39, 0x1C, 0x32, 0x2C, 0x83, 0x78,
        0xB4, 0x08, 0xC0, 0xBA, 0xD6, 0x90, 0xE6, 0x9C, 0x32, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00,
        0x00, 0x2E, 0x01, 0x0D, 0xF6, 0x0B, 0x1C, 0x2B, 0xE2, 0xA4, 0x1A, 0xF4, 0xA9, 0x2A, 0xB6,
        0xD6, 0x3E, 0x63, 0x3D, 0x1A, 0x8B, 0x40, 0xA0, 0xB6, 0x33, 0xAB, 0x06, 0xA0, 0x5E, 0x42,
        0x6D, 0x6B, 0x43, 0x56, 0x33, 0x7B, 0xFC, 0x89, 0x11, 0xD5, 0x20, 0x04, 0x67, 0x40, 0x7E,
        0x5B, 0x27, 0x3F, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x33, 0x02, 0x0A, 0x06, 0xE0,
        0x3F, 0xDB, 0x81, 0x00, 0x50, 0xEA, 0x1B, 0xB8, 0xE2, 0x08, 0x73, 0x6C, 0xD1, 0x61, 0x21,
        0xF8, 0xF0, 0xE6, 0x40, 0x81, 0xB5, 0x4E, 0x27, 0x80, 0x3B, 0xCF, 0xC5, 0xB7, 0x3A, 0x2F,
        0x84, 0xFF, 0x8E, 0xDC, 0x4D, 0x9A, 0x5D, 0xD9, 0x1C, 0x43, 0x6A, 0xF8, 0x01, 0x71, 0x8E,
        0xA9, 0xC1,
    ];

    const REF_MULTI_DJVU: &[u8] = &[
        0x41, 0x54, 0x26, 0x54, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00, 0x02, 0x4F, 0x44, 0x4A, 0x56,
        0x4D, 0x44, 0x49, 0x52, 0x4D, 0x00, 0x00, 0x00, 0x25, 0x81, 0x00, 0x02, 0x00, 0x00, 0x00,
        0x6C, 0x00, 0x00, 0x01, 0xBC, 0xFF, 0xFF, 0xE6, 0xBF, 0x8A, 0x20, 0xD4, 0xB8, 0x64, 0xF1,
        0xAC, 0x4D, 0x66, 0x44, 0x1A, 0x80, 0x92, 0xB7, 0x9E, 0x8E, 0x3D, 0x97, 0x56, 0x88, 0x8E,
        0x7F, 0x00, 0x4E, 0x41, 0x56, 0x4D, 0x00, 0x00, 0x00, 0x25, 0xFF, 0xFF, 0xD5, 0xFE, 0x6A,
        0xE1, 0x15, 0x0F, 0x93, 0x98, 0xE2, 0xBF, 0x72, 0xF2, 0x3C, 0xDD, 0xFB, 0x1C, 0x45, 0xAE,
        0xE0, 0xAA, 0x1D, 0xF8, 0x53, 0x44, 0x11, 0x78, 0x03, 0xBB, 0x7E, 0x15, 0x65, 0xAF, 0xE8,
        0xCA, 0xDF, 0x00, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00, 0x01, 0x48, 0x44, 0x4A, 0x56, 0x55,
        0x49, 0x4E, 0x46, 0x4F, 0x00, 0x00, 0x00, 0x0A, 0x00, 0x20, 0x00, 0x20, 0x18, 0x00, 0x64,
        0x00, 0x16, 0x01, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x4B, 0x00, 0x4A, 0x01, 0x02,
        0x00, 0x20, 0x00, 0x20, 0x8A, 0xE7, 0x76, 0xA9, 0x14, 0xB2, 0x3D, 0x35, 0xC8, 0xDD, 0xBD,
        0x4E, 0x82, 0x63, 0x71, 0x80, 0x7A, 0x79, 0xE7, 0xFD, 0x2F, 0xF5, 0x0D, 0x2A, 0xF4, 0x00,
        0x68, 0x80, 0xA3, 0xBD, 0xDF, 0xBD, 0xBE, 0x64, 0xBE, 0xB3, 0x52, 0x74, 0xF4, 0x19, 0x0B,
        0xE5, 0xA9, 0x4D, 0x29, 0xA6, 0x81, 0xF2, 0xDE, 0x98, 0x9B, 0x7D, 0xEC, 0xE3, 0xEC, 0x4E,
        0xDD, 0xD7, 0x7B, 0x4C, 0xC2, 0xC8, 0xF2, 0x44, 0x14, 0x1E, 0x2F, 0x00, 0x42, 0x47, 0x34,
        0x34, 0x00, 0x00, 0x00, 0x43, 0x01, 0x0D, 0x91, 0xA9, 0xB6, 0xCD, 0x89, 0x09, 0xCD, 0xE3,
        0x31, 0x9D, 0x8A, 0xCC, 0xBF, 0xB7, 0x63, 0x40, 0x63, 0x86, 0x90, 0xC6, 0xA1, 0x41, 0x81,
        0x25, 0x45, 0x44, 0xC7, 0xD6, 0xDF, 0x57, 0x20, 0xE7, 0x78, 0x99, 0x04, 0xAF, 0x8E, 0x80,
        0x63, 0x7F, 0xCE, 0xDC, 0x41, 0x80, 0xA3, 0xDB, 0x8E, 0x0D, 0x66, 0xC1, 0x1A, 0x0A, 0xBB,
        0xB7, 0xE0, 0xC1, 0x82, 0xE3, 0x31, 0xBE, 0xE2, 0xE1, 0x3D, 0x7A, 0xD7, 0x00, 0x42, 0x47,
        0x34, 0x34, 0x00, 0x00, 0x00, 0x49, 0x02, 0x0A, 0x26, 0x19, 0x9A, 0x98, 0xD3, 0x1A, 0x39,
        0x34, 0x6D, 0x0E, 0x95, 0x7C, 0xAF, 0x96, 0x4A, 0x6E, 0xDD, 0x38, 0x60, 0x4B, 0x2F, 0xC0,
        0x46, 0x88, 0x8E, 0xF1, 0x97, 0xE7, 0x69, 0x55, 0xA3, 0xC0, 0x7D, 0x92, 0xC2, 0x19, 0xC4,
        0x94, 0x9F, 0xE4, 0x83, 0x32, 0x69, 0x5C, 0x8C, 0xA8, 0xAD, 0xBE, 0xED, 0x3F, 0xE0, 0xF4,
        0x30, 0x51, 0x3C, 0x69, 0xD8, 0x52, 0xC6, 0x87, 0xB7, 0x34, 0x7D, 0x61, 0x95, 0x33, 0x51,
        0x56, 0x46, 0xE4, 0x25, 0x00, 0x54, 0x58, 0x54, 0x7A, 0x00, 0x00, 0x00, 0x38, 0xFF, 0xFF,
        0xA9, 0x88, 0x64, 0x40, 0x42, 0xA5, 0x2E, 0x1F, 0x88, 0x22, 0x58, 0x09, 0x49, 0xCF, 0x9F,
        0x2A, 0xC2, 0xD0, 0xC3, 0xEB, 0xAF, 0xBE, 0xDA, 0xED, 0x45, 0x1A, 0x5E, 0x1C, 0x5C, 0x35,
        0x84, 0x26, 0xB4, 0xBE, 0x5B, 0x2D, 0x97, 0x51, 0xF4, 0x10, 0x77, 0x41, 0x7F, 0xBA, 0xAC,
        0x24, 0x9B, 0xA3, 0x8C, 0x22, 0x79, 0xF0, 0x6F, 0x3F, 0x46, 0x4F, 0x52, 0x4D, 0x00, 0x00,
        0x00, 0x97, 0x44, 0x4A, 0x56, 0x55, 0x49, 0x4E, 0x46, 0x4F, 0x00, 0x00, 0x00, 0x0A, 0x00,
        0x20, 0x00, 0x20, 0x18, 0x00, 0x64, 0x00, 0x16, 0x01, 0x42, 0x47, 0x34, 0x34, 0x00, 0x00,
        0x00, 0x27, 0x00, 0x4A, 0x81, 0x02, 0x00, 0x20, 0x00, 0x20, 0x00, 0x94, 0xA3, 0x59, 0x73,
        0x4A, 0xBA, 0x5B, 0xC1, 0x5E, 0x9D, 0xB5, 0x93, 0x13, 0x79, 0x34, 0x51, 0x12, 0x19, 0x3E,
        0xD1, 0x6B, 0x0A, 0xC7, 0x45, 0xA3, 0xDE, 0x15, 0x2C, 0x26, 0x91, 0x00, 0x42, 0x47, 0x34,
        0x34, 0x00, 0x00, 0x00, 0x0A, 0x01, 0x0D, 0xD1, 0xC5, 0x01, 0xE9, 0xE7, 0xAD, 0x33, 0x73,
        0x42, 0x47, 0x34, 0x34, 0x00, 0x00, 0x00, 0x07, 0x02, 0x0A, 0xFF, 0xFF, 0xCC, 0x1B, 0x5E,
        0x00, 0x54, 0x58, 0x54, 0x7A, 0x00, 0x00, 0x00, 0x27, 0xFF, 0xFF, 0xD0, 0x88, 0xEA, 0x21,
        0x57, 0x0A, 0x18, 0x2B, 0x1A, 0xD3, 0xA5, 0x9A, 0xBC, 0x3F, 0xB4, 0x4D, 0x4F, 0xA8, 0x1E,
        0xAF, 0xB8, 0x91, 0xFA, 0xF8, 0xFE, 0xA8, 0xEA, 0x87, 0x1A, 0x4A, 0x2B, 0x3A, 0xFD, 0xA5,
        0x67, 0x9D, 0x2F,
    ];

    fn decode_first_page_raster(doc: &DjVuDocument, page: usize) -> Arc<Raster> {
        let list = doc
            .display_list(page, &PageOptions::default())
            .expect("page display list");
        let img = list
            .events()
            .find_map(|e| match e {
                Event::FillImage { image, .. } => Some(image),
                _ => None,
            })
            .expect("expected FillImage event");
        img.decode(
            ImageRequest {
                reduce: 0,
                limit: 1 << 20,
            },
            &CancelToken::new(),
        )
        .expect("decodes raster")
    }

    #[test]
    fn bzz_decodes_independent_djvulibre_bitstreams() {
        let cases: &[(&[u8], &[u8])] = &[
            (
                &[
                    0xFF, 0xFF, 0xE7, 0xFF, 0x19, 0xDF, 0xFE, 0x53, 0x08, 0x72, 0x97, 0xC3, 0xDA,
                    0x4C, 0x5F, 0x38, 0x3E, 0xE8, 0x30, 0xB1, 0x45, 0x86, 0x94, 0x9E, 0x1E, 0xC3,
                ],
                b"Hidden text layer words",
            ),
            (
                &[
                    0xFF, 0xFF, 0xF8, 0xFF, 0x3D, 0xCF, 0x0E, 0x8F, 0x7E, 0xDB, 0xE3,
                ],
                b"banana",
            ),
            (
                &[
                    0xFF, 0xFF, 0xF1, 0xFF, 0x79, 0x96, 0x55, 0x7F, 0xBC, 0xE3, 0x90, 0xF1, 0xA5,
                    0x05, 0xF0, 0x2D, 0x79, 0x5F,
                ],
                &[0, 1, 2, 255, 254, 0, 0, 0, 127, 128, 65, 66, 67],
            ),
        ];
        for (encoded, expected) in cases {
            let decoded = bzz_decode(encoded, 1 << 20).expect("decodes DjVuLibre bzz stream");
            assert_eq!(decoded.as_slice(), *expected);
        }
        let repeat_bzz: &[u8] = &[
            0xFF, 0xFE, 0xFA, 0xFE, 0xFF, 0x76, 0x84, 0x24, 0xA6, 0x50, 0xBA, 0x8F, 0x07, 0x40,
            0xC5, 0x30, 0x6D, 0x4A, 0xB7, 0xC3, 0xD8, 0x5F, 0x04, 0x32, 0x01, 0x37, 0xC9, 0xBB,
            0x2A, 0xF2, 0xC2, 0xBC, 0x47, 0xFC, 0xE5, 0xAE, 0xF5, 0xB6, 0xBA, 0x9B, 0xF4, 0x79,
            0xD5, 0x71, 0x19, 0x63,
        ];
        let repeat_expected = b"DjVu BZZ repeated phrase! ".repeat(10);
        let decoded_repeat = bzz_decode(repeat_bzz, 1 << 20).expect("decodes repeated bzz");
        assert_eq!(decoded_repeat, repeat_expected);
    }

    #[test]
    fn decodes_real_djvulibre_c44_iw44_bit_for_bit_against_ddjvu() {
        type RefCase = (&'static str, &'static [u8], u32, u32, u8, u64);
        let cases: &[RefCase] = &[
            ("color", REF_COLOR_DJVU, 32, 32, 3, 0xF451_15DB_0EF1_8E0F),
            (
                "color_half",
                REF_COLOR_HALF_DJVU,
                32,
                32,
                3,
                0xB30B_6E72_1556_2206,
            ),
            ("gray", REF_GRAY_DJVU, 32, 32, 1, 0xBA40_C51A_B36F_C345),
            ("odd", REF_ODD_DJVU, 20, 18, 3, 0xDA6F_634A_B55F_A955),
        ];
        for &(name, bytes, w, h, comps, expected_hash) in cases {
            let doc = DjVuDocument::open(Arc::from(bytes), &OpenOptions::default())
                .expect("opens DjVuLibre c44 file");
            assert!(
                doc.take_warnings().is_empty(),
                "{name}: unexpected warnings"
            );
            let raster = decode_first_page_raster(&doc, 0);
            assert_eq!(
                (raster.width, raster.height, raster.components),
                (w, h, comps),
                "{name}: raster geometry mismatch"
            );
            let RasterSamples::Eight(samples) = &raster.samples else {
                panic!("{name}: expected 8-bit samples");
            };
            assert_eq!(
                fnv1a_64(samples),
                expected_hash,
                "{name}: decoded pixels differ from DjVuLibre ddjvu ground truth"
            );
        }
    }

    #[test]
    fn opens_real_djvulibre_multipage_djvm_with_dirm_navm_txtz_and_iw44() {
        let doc = DjVuDocument::open(Arc::from(REF_MULTI_DJVU), &OpenOptions::default())
            .expect("opens real DjVuLibre multi-page DJVM");
        assert!(
            doc.take_warnings().is_empty(),
            "valid DJVM must open with zero warnings"
        );
        assert_eq!(doc.page_count(&CancelToken::new()).ok(), Some(2));
        assert_eq!(doc.page_text(0), Some("Hidden text \n"));
        assert_eq!(doc.page_text(1), Some("PageTwo "));

        let p0_words: Vec<&str> = doc.page_zones(0)[0].children[0]
            .children
            .iter()
            .map(|z| z.text.trim())
            .collect();
        assert_eq!(p0_words, vec!["Hidden", "text"]);

        let outline = doc.outline();
        assert_eq!(outline.len(), 2);
        assert_eq!(outline[0].title, "First Page");
        assert_eq!(
            outline[0].target,
            Some(LinkTarget::Internal(Destination::page_top(0)))
        );
        assert_eq!(outline[1].title, "Second Page");
        assert_eq!(
            outline[1].target,
            Some(LinkTarget::Internal(Destination::page_top(1)))
        );

        let r0 = decode_first_page_raster(&doc, 0);
        let RasterSamples::Eight(px0) = &r0.samples else {
            panic!("expected 8-bit page 0");
        };
        assert_eq!(fnv1a_64(px0), 0xF451_15DB_0EF1_8E0F);

        let r1 = decode_first_page_raster(&doc, 1);
        let RasterSamples::Eight(px1) = &r1.samples else {
            panic!("expected 8-bit page 1");
        };
        assert_eq!(fnv1a_64(px1), 0xBA40_C51A_B36F_C345);
    }

    fn iff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len() + 1);
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
        if !body.len().is_multiple_of(2) {
            out.push(0);
        }
        out
    }

    fn iff_form(kind: &[u8; 4], children: &[Vec<u8>]) -> Vec<u8> {
        let mut body = kind.to_vec();
        for c in children {
            body.extend_from_slice(c);
        }
        iff_chunk(b"FORM", &body)
    }

    fn info_chunk(width: u16, height: u16, dpi: u16) -> Vec<u8> {
        let mut body = Vec::with_capacity(10);
        body.extend_from_slice(&width.to_be_bytes());
        body.extend_from_slice(&height.to_be_bytes());
        body.push(24); // minor
        body.push(0); // major
        body.extend_from_slice(&dpi.to_le_bytes()); // little-endian DPI
        body.push(22); // gamma 2.2
        body.push(1); // upright orientation
        iff_chunk(b"INFO", &body)
    }

    fn push_u24(out: &mut Vec<u8>, v: usize) {
        out.push(((v >> 16) & 0xFF) as u8);
        out.push(((v >> 8) & 0xFF) as u8);
        out.push((v & 0xFF) as u8);
    }

    fn push_shifted(out: &mut Vec<u8>, v: i32) {
        out.extend_from_slice(&((v + 0x8000) as u16).to_be_bytes());
    }

    /// Builds a binary `TXTa` payload with a page zone containing one word zone.
    fn build_txta_payload(
        word: &str,
        x: i32,
        y_from_top: i32,
        w: i32,
        h: i32,
        page_w: i32,
        page_h: i32,
    ) -> Vec<u8> {
        let mut raw = Vec::new();
        push_u24(&mut raw, word.len());
        raw.extend_from_slice(word.as_bytes());
        raw.push(1); // version

        // Page zone (type 1): (0, 0, page_w, page_h), 1 child
        raw.push(1);
        push_shifted(&mut raw, 0);
        push_shifted(&mut raw, 0);
        push_shifted(&mut raw, page_w);
        push_shifted(&mut raw, page_h);
        push_shifted(&mut raw, 0);
        push_u24(&mut raw, word.len());
        push_u24(&mut raw, 1);

        // Child word zone (type 6): first child has `ymax = parent.ymax - ry`, so `ry = y_from_top`.
        raw.push(6);
        push_shifted(&mut raw, x);
        push_shifted(&mut raw, y_from_top);
        push_shifted(&mut raw, w);
        push_shifted(&mut raw, h);
        push_shifted(&mut raw, 0);
        push_u24(&mut raw, word.len());
        push_u24(&mut raw, 0);
        raw
    }

    #[test]
    fn bzz_round_trips_arbitrary_payloads() {
        for sample in [
            b"banana".as_slice(),
            b"Pure-Rust DjVu BZZ compression round-trip test with repeated phrases! repeated phrases!".as_slice(),
            b"\x00\x01\x02\xFF\xFE\x00\x00\x00\x7F\x80".as_slice(),
        ] {
            let encoded = bzz_encode(sample);
            let decoded = bzz_decode(&encoded, 1 << 20).expect("BZZ decodes");
            assert_eq!(decoded, sample);
        }
    }

    #[test]
    fn opens_single_page_djvu_with_info_bgjp_and_txta() {
        let mut img =
            ImageData::new(4, 4, 8, SampleModel::Rgb, AlphaMode::None, 1024).expect("image buffer");
        img.data.fill(200);
        let jpeg_bytes = encode::jpeg(&img, 90).expect("encodes valid JPEG");

        let txta = build_txta_payload("DjVuHello", 100, 50, 200, 40, 600, 800);
        let form = iff_form(
            b"DJVU",
            &[
                info_chunk(600, 800, 300),
                iff_chunk(b"BGjp", &jpeg_bytes),
                iff_chunk(b"TXTa", &txta),
            ],
        );
        let mut file = b"AT&T".to_vec();
        file.extend(form);

        let doc = DjVuDocument::open(Arc::from(file), &OpenOptions::default())
            .expect("single-page DjVu opens");
        assert_eq!(doc.format(), DocumentFormat::DjVu);
        assert_eq!(doc.page_count(&CancelToken::new()).ok(), Some(1));
        let (w_pt, h_pt) = doc.page_size(0).expect("page size");
        assert!((w_pt - 144.0).abs() < 0.01); // 600 * 72 / 300
        assert!((h_pt - 192.0).abs() < 0.01); // 800 * 72 / 300
        assert_eq!(doc.page_text(0), Some("DjVuHello"));

        // Verify bottom-up -> top-down coordinate conversion on the child word zone.
        let word_zone = &doc.page_zones(0)[0].children[0];
        assert_eq!(word_zone.text, "DjVuHello");
        // y_from_top = 50 px -> 50 * 72 / 300 = 12.0 pt, height = 40 px -> 9.6 pt.
        assert!((word_zone.bbox.x0 - 24.0).abs() < 0.05);
        assert!((word_zone.bbox.y0 - 12.0).abs() < 0.05);
        assert!((word_zone.bbox.y1 - 21.6).abs() < 0.05);

        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("page display list");
        let events: Vec<&Event> = list.events().collect();
        assert!(events.iter().any(|e| matches!(e, Event::FillImage { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::IgnoreText { .. })));
    }

    #[test]
    fn opens_bundled_multipage_djvm_with_dirm_navm_thum_txtz_and_iw44() {
        // Minimal 1-slice grayscale IW44 BG44 chunk (all zero coefficients -> uniform mid-gray).
        let mut bg44_body = vec![0, 1, 0x81, 2, 0, 16, 0, 16, 0x8A];
        bg44_body.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);

        let page1_txtz = bzz_encode(&build_txta_payload("ChapterOne", 10, 20, 80, 20, 300, 400));
        let page1 = iff_form(
            b"DJVU",
            &[
                info_chunk(300, 400, 300),
                iff_chunk(b"BG44", &bg44_body),
                iff_chunk(b"TXTz", &page1_txtz),
            ],
        );
        let thumb = iff_form(b"THUM", &[iff_chunk(b"TH44", &[0, 0])]);
        let page2 = iff_form(
            b"DJVU",
            &[
                info_chunk(300, 400, 300),
                iff_chunk(
                    b"TXTa",
                    b"(page 0 0 300 400 (word 10 350 90 380 \"ChapterTwo\"))",
                ),
            ],
        );

        // Build NAVM payload (2 bookmarks: root "Book" -> child "Second Page" pointing to #2).
        let mut navm_plain = Vec::new();
        navm_plain.extend_from_slice(&2_u16.to_be_bytes());
        // Entry 1: 1 child, "Book", "#p1.djvu"
        navm_plain.push(1);
        push_u24(&mut navm_plain, 4);
        navm_plain.extend_from_slice(b"Book");
        push_u24(&mut navm_plain, 8);
        navm_plain.extend_from_slice(b"#p1.djvu");
        // Entry 2: 0 children, "Second Page", "#2"
        navm_plain.push(0);
        push_u24(&mut navm_plain, 11);
        navm_plain.extend_from_slice(b"Second Page");
        push_u24(&mut navm_plain, 2);
        navm_plain.extend_from_slice(b"#2");
        let navm_chunk = iff_chunk(b"NAVM", &bzz_encode(&navm_plain));

        // Build DIRM BZZ body for 3 bundled components: p1.djvu (page), t1 (thumb), p2.djvu (page).
        let mut dirm_plain = Vec::new();
        push_u24(&mut dirm_plain, page1.len());
        push_u24(&mut dirm_plain, thumb.len());
        push_u24(&mut dirm_plain, page2.len());
        dirm_plain.extend_from_slice(&[1, 2, 1]); // page, thumbnail, page
        dirm_plain.extend_from_slice(b"p1.djvu\0t1\0p2.djvu\0");
        let dirm_bzz = bzz_encode(&dirm_plain);

        // Compute bundled file offsets: 4 ("AT&T") + 12 ("FORM" + len + "DJVM") + dirm_chunk + navm_chunk.
        let dirm_payload_len = 3 + 3 * 4 + dirm_bzz.len();
        let dirm_chunk_len =
            8 + dirm_payload_len + usize::from(!dirm_payload_len.is_multiple_of(2));
        let off_page1 = 4 + 12 + dirm_chunk_len + navm_chunk.len();
        let off_thumb = off_page1 + page1.len();
        let off_page2 = off_thumb + thumb.len();

        let mut dirm_payload = Vec::with_capacity(dirm_payload_len);
        dirm_payload.push(0x81); // bundled, version 1
        dirm_payload.extend_from_slice(&3_u16.to_be_bytes());
        dirm_payload.extend_from_slice(&(off_page1 as u32).to_be_bytes());
        dirm_payload.extend_from_slice(&(off_thumb as u32).to_be_bytes());
        dirm_payload.extend_from_slice(&(off_page2 as u32).to_be_bytes());
        dirm_payload.extend_from_slice(&dirm_bzz);
        let dirm_chunk = iff_chunk(b"DIRM", &dirm_payload);
        assert_eq!(dirm_chunk.len(), dirm_chunk_len);

        let form = iff_form(b"DJVM", &[dirm_chunk, navm_chunk, page1, thumb, page2]);
        let mut file = b"AT&T".to_vec();
        file.extend(form);

        let doc = DjVuDocument::open(Arc::from(file), &OpenOptions::default())
            .expect("multi-page DJVM opens");
        assert_eq!(doc.page_count(&CancelToken::new()).ok(), Some(2));
        assert_eq!(doc.page_text(0), Some("ChapterOne"));
        assert_eq!(doc.page_text(1), Some("ChapterTwo"));

        let outline = doc.outline();
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].title, "Book");
        assert_eq!(
            outline[0].target,
            Some(LinkTarget::Internal(Destination::page_top(0)))
        );
        assert_eq!(outline[0].children.len(), 1);
        assert_eq!(outline[0].children[0].title, "Second Page");
        assert_eq!(
            outline[0].children[0].target,
            Some(LinkTarget::Internal(Destination::page_top(1)))
        );

        let list0 = doc
            .display_list(0, &PageOptions::default())
            .expect("page 0 renders with IW44 BG44 + TXTz");
        assert!(list0.events().any(|e| matches!(e, Event::FillImage { .. })));
        let list1 = doc
            .display_list(1, &PageOptions::default())
            .expect("page 1 renders with TXTa");
        assert!(list1.events().any(|e| matches!(e, Event::FillText { .. })));
    }

    #[test]
    fn djvu_sjbz_returns_explicit_unsupported_error_instead_of_painting_unmasked_fg() {
        let mut fg44_body = vec![0, 1, 0x81, 2, 0, 16, 0, 16, 0x8A];
        fg44_body.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
        let form = iff_form(
            b"DJVU",
            &[
                info_chunk(300, 400, 300),
                iff_chunk(b"Sjbz", &[0x00, 0x01, 0x02, 0x03]),
                iff_chunk(b"FG44", &fg44_body),
            ],
        );
        let mut file = b"AT&T".to_vec();
        file.extend(form);

        let doc =
            DjVuDocument::open(Arc::from(file), &OpenOptions::default()).expect("container parses");
        let err = doc
            .display_list(0, &PageOptions::default())
            .expect_err("Sjbz JB2 page must fail explicitly");
        let msg = err.to_string();
        assert!(
            msg.contains("DjVu JB2 (Sjbz) bitonal mask compression is not supported"),
            "unexpected error message: {msg}"
        );
    }

    #[test]
    fn iw44_zigzag_is_bijective_and_places_dc_at_origin() {
        let mut seen = [[false; 32]; 32];
        for &(x, y) in &IW44_ZIGZAG_XY {
            assert!(x < 32 && y < 32);
            assert!(
                !seen[usize::from(y)][usize::from(x)],
                "duplicate coordinate ({x}, {y})"
            );
            seen[usize::from(y)][usize::from(x)] = true;
        }
        assert_eq!(IW44_ZIGZAG_XY[0], (0, 0));
        // Band 1 (indices 16..32) must all have x % 8 == 4, y % 8 == 0.
        for &(x, y) in &IW44_ZIGZAG_XY[16..32] {
            assert_eq!(x % 8, 4);
            assert_eq!(y % 8, 0);
        }
        // Band 9 (indices 768..1024) must all have odd x and odd y.
        for &(x, y) in &IW44_ZIGZAG_XY[768..1024] {
            assert_eq!(x % 2, 1);
            assert_eq!(y % 2, 1);
        }

        // Unpacking a single DC coefficient places it at (0, 0) of the 32x32 block.
        let mut block = Iw44Block::default();
        let mut dc_bucket = [0_i32; 16];
        dc_bucket[0] = 640;
        block.buckets[0] = Some(dc_bucket);
        let plane = unpack_iw44_blocks(&[block], 32, 32);
        assert_eq!(plane[0], 640);
        assert!(plane[1..].iter().all(|&v| v == 0));
    }

    #[test]
    fn djvu_security_rejects_truncated_bzz_and_deduplicates_incl() {
        // 1-byte `[0x00]` must fail immediately on EOF instead of amplifying to 208 MiB.
        assert!(bzz_decode(&[0x00], 64 << 20).is_err());

        // `size == 1` block must be rejected as corrupt instead of looping indefinitely.
        let mut zp = ZpEncoder::new();
        zp.encode_raw_bits(1, 24);
        zp.encode_raw_bits(0, 24);
        let one_byte_block = zp.finish();
        assert!(matches!(
            bzz_decode(&one_byte_block, 1 << 20),
            Err(ReflowError::Corrupt(_))
        ));

        // Repeated `INCL` chunks pointing to the same `DJVI` must be deduplicated cleanly.
        let shared_body = iff_chunk(b"INFO", &[0, 10, 0, 10, 24, 0, 44, 1, 22, 1]);
        let djvi = iff_form(b"DJVI", &[shared_body]);
        let incl = iff_chunk(b"INCL", b"shared.djvi");
        let page = iff_form(
            b"DJVU",
            &[info_chunk(100, 100, 100), incl.clone(), incl.clone(), incl],
        );
        let mut dirm_plain = Vec::new();
        push_u24(&mut dirm_plain, djvi.len());
        push_u24(&mut dirm_plain, page.len());
        dirm_plain.extend_from_slice(&[0, 1]); // shared, page
        dirm_plain.extend_from_slice(b"shared.djvi\0p1.djvu\0");
        let dirm_bzz = bzz_encode(&dirm_plain);
        let dirm_payload_len = 3 + 2 * 4 + dirm_bzz.len();
        let dirm_chunk_len =
            8 + dirm_payload_len + usize::from(!dirm_payload_len.is_multiple_of(2));
        let off_djvi = 4 + 12 + dirm_chunk_len;
        let off_page = off_djvi + djvi.len();
        let mut dirm_payload = Vec::with_capacity(dirm_payload_len);
        dirm_payload.push(0x81);
        dirm_payload.extend_from_slice(&2_u16.to_be_bytes());
        dirm_payload.extend_from_slice(&(off_djvi as u32).to_be_bytes());
        dirm_payload.extend_from_slice(&(off_page as u32).to_be_bytes());
        dirm_payload.extend_from_slice(&dirm_bzz);
        let dirm_chunk = iff_chunk(b"DIRM", &dirm_payload);
        let form = iff_form(b"DJVM", &[dirm_chunk, djvi, page]);
        let mut file = b"AT&T".to_vec();
        file.extend(form);

        let doc = DjVuDocument::open(Arc::from(file), &OpenOptions::default()).expect("opens");
        let _ = doc
            .display_list(0, &PageOptions::default())
            .expect("renders");
    }

    #[test]
    fn djvu_zp_table_matches_authentic_v3_states_and_stays_in_bounds() {
        assert_eq!(ZP_TABLE.len(), 251);
        for (idx, &(p, m, up, dn)) in ZP_TABLE.iter().enumerate() {
            assert!(
                usize::from(up) < ZP_TABLE.len() && usize::from(dn) < ZP_TABLE.len(),
                "state {idx} transitions out of bounds: up={up}, dn={dn}"
            );
            assert!(p <= 0x8000 && m <= 0x7FFF, "state {idx} invalid p/m");
        }
        // State 0 (initial 50/50) branches symmetrically into MPS=0 (84) and MPS=1 (145).
        assert_eq!(zp_params(0), (0x8000, 0x0000, 84, 145));
        // Terminal ultra-skewed states 81 (MPS=1) and 82 (MPS=0) saturate on MPS.
        assert_eq!(zp_params(81), (0x0001, 0x7FFF, 81, 79));
        assert_eq!(zp_params(82), (0x0001, 0x7FFF, 82, 80));
        // Final table state 250 matches DjVuLibre ZPCodec default_ztable.
        assert_eq!(zp_params(250), (0x481A, 0x0000, 230, 246));
    }

    #[test]
    fn djvu_iw44_symmetric_refinement_converges_without_upward_bias() {
        // Drive band 0 DC coefficient through discovery at step 0x4000 (`coeff = 0x5800` = 1.375 * thres),
        // then refine with `ctx_mant = 0` at step 0x2000 -> `(0x5800 + 0x0800) - 0x2000 + 0x1000 = 0x5000`,
        // then `encode_iw(0)` at step 0x1000 -> `0x4800`, then `encode_iw(1)` at step 0x0800 -> `0x4C00`.
        let mut enc = ZpEncoder::new();
        let mut ctx_bucket_0_0 = 0_u8;
        let mut ctx_bucket_0_4 = 0_u8;
        let mut ctx_start_1 = 0_u8;
        let mut ctx_mant = 0_u8;
        // Slice 0 (band 0, step = 0x4000): nbucket=1 (<16 -> no root bit),
        // bucket 0 becomes significant, coeff[0] becomes significant (+, mag = 0x5800).
        enc.encode(1, &mut ctx_bucket_0_0);
        enc.encode(1, &mut ctx_start_1);
        enc.encode_iw(0); // positive sign
        // Slice 10 (band 0, step_lo[0] = 0x2000):
        //   bucket 0 already ACTIVE -> ctx_bucket[0][4] = 0 (no new coeffs in bucket 0),
        //   mantissa refinement: coeff = 0x5800 <= 3 * 0x2000 -> ctx_mant = 0 -> 0x5000.
        enc.encode(0, &mut ctx_bucket_0_4);
        enc.encode(0, &mut ctx_mant);
        // Slice 20 (band 0, step_lo[0] = 0x1000):
        //   ctx_bucket[0][4] = 0, mantissa: 0x5000 > 3 * 0x1000 -> IWdecoder(0) -> 0x4800.
        enc.encode(0, &mut ctx_bucket_0_4);
        enc.encode_iw(0);
        // Slice 30 (band 0, step_lo[0] = 0x0800):
        //   ctx_bucket[0][4] = 0, mantissa: 0x4800 > 3 * 0x0800 -> IWdecoder(1) -> 0x4C00.
        enc.encode(0, &mut ctx_bucket_0_4);
        enc.encode_iw(1);
        let payload = enc.finish();

        let mut zp = ZpDecoder::new(&payload);
        let mut state = Iw44ChannelState::new();
        let mut blocks = vec![Iw44Block::default()];
        // Run 31 slices (0..=30): bands 1..9 in slices 1..9, 11..19, 21..29 are all null slices.
        for _ in 0..31 {
            state.decode_slice(&mut zp, &mut blocks);
        }
        assert_eq!(blocks[0].buckets[0].expect("bucket 0 allocated")[0], 0x4C00);
    }

    #[test]
    fn djvu_sexpr_utf8_octal_orientation_and_glyph_id_resolution() {
        // S-expr UTF-8 and octal escape decoding.
        let mut pos = 0_usize;
        assert_eq!(
            read_sexpr_string("\"café \\303\\251 \\037\"", &mut pos).as_deref(),
            Some("café é \x1F")
        );

        // Orientation 6 (90 deg CCW) rotates both page dimensions and text box without stretching.
        let info_rot90 = DjVuPageInfo {
            width: 300,
            height: 600,
            minor_version: 24,
            major_version: 0,
            dpi: 300,
            gamma_x10: 22,
            orientation: 6,
        };
        // Swapped page size: 600/300*72 = 144 pt wide, 300/300*72 = 72 pt tall.
        assert_eq!(info_rot90.page_size_pt(), (144.0, 72.0));
        // Stored top-right corner box [250..300, 500..600] rotates 90 deg CCW to upright top-left
        // [0..24 pt, 0..12 pt].
        let rect = djvu_box_to_page_rect(250, 500, 300, 600, info_rot90);
        assert!((rect.x0 - 0.0).abs() < 0.05, "rect={rect:?}");
        assert!((rect.y0 - 0.0).abs() < 0.05, "rect={rect:?}");
        assert!((rect.x1 - 24.0).abs() < 0.05, "rect={rect:?}");
        assert!((rect.y1 - 12.0).abs() < 0.05, "rect={rect:?}");

        // Text-only page must map characters through TrueType `font.glyph_for_char`, NOT scalar codepoint.
        let fonts = FontLibrary::bundled();
        let helv = fonts
            .find("Helvetica", &FallbackQuery::default())
            .expect("bundled Helvetica");
        let expected_a_gid = helv.glyph_for_char('A').expect("Helvetica glyph for 'A'");
        let info = DjVuPageInfo {
            width: 300,
            height: 400,
            minor_version: 24,
            major_version: 0,
            dpi: 300,
            gamma_x10: 22,
            orientation: 1,
        };
        let layer = parse_sexpr_text_chunk(b"(page 0 0 300 400 (word 10 350 90 380 \"A\"))", info)
            .expect("parses sexpr");
        let page_rect = Rect::new(0.0, 0.0, 72.0, 96.0);
        let mut builder = DisplayList::builder(page_rect);
        emit_djvu_text(&mut builder, &layer, &fonts, false, page_rect);
        let dl = builder.finish();
        let first_gid = dl
            .events()
            .find_map(|e| match e {
                Event::FillText { text, .. } => text.spans.first()?.glyphs.first()?.id,
                _ => None,
            })
            .expect("emitted FillText glyph");
        assert_eq!(first_gid, expected_a_gid);
    }
}
