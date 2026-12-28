//! Pure-Rust JPEG 2000 (`T.800`) codestream decoder with full bit-depth (`1..=31`), arbitrary
//! subsampling (`XRsiz` / `YRsiz` >= 1), reference-grid offsets (`XOsiz` / `YOsiz`), signed and
//! unsigned level shifting, and inverse MCT (`RCT` / `ICT`) after chroma upsampling.

use std::ops::Range;

use super::super::bytes::Endian;
use super::tier1::{
    CodeBlockStyle, SegmentSlice, StuffedBits, SubBandKind, Tier1Scratch, decode_code_block,
};
use crate::CodecError;

const BE: Endian = Endian::Big;
const CORRUPT: CodecError = CodecError::Corrupt("JPEG 2000 codestream");

const SOC: u16 = 0xff4f;
const SIZ: u16 = 0xff51;
const COD: u16 = 0xff52;
const COC: u16 = 0xff53;
const TLM: u16 = 0xff55;
const PLM: u16 = 0xff57;
const PLT: u16 = 0xff58;
const QCD: u16 = 0xff5c;
const QCC: u16 = 0xff5d;
const RGN: u16 = 0xff5e;
const POC: u16 = 0xff5f;
const PPM: u16 = 0xff60;
const PPT: u16 = 0xff61;
const CRG: u16 = 0xff63;
const COM: u16 = 0xff64;
const SOT: u16 = 0xff90;
const SOP: u16 = 0xff91;
const EPH: u16 = 0xff92;
const SOD: u16 = 0xff93;
const EOC: u16 = 0xffd9;

const MAX_DECOMP_LEVELS: u8 = 32;
const MAX_LAYERS: u16 = 64;
const MAX_BITPLANES: u8 = 31;
const MAX_POC_ENTRIES: usize = 256;

/// Geometry of a decoded codestream canvas before tile rows are streamed into the output image.
#[derive(Debug, Clone, Copy)]
pub(super) struct CodestreamLayout {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) skipped_levels: u8,
    pub(super) num_components: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect32 {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

impl Rect32 {
    const fn width(self) -> u32 {
        self.x1.saturating_sub(self.x0)
    }

    const fn height(self) -> u32 {
        self.y1.saturating_sub(self.y0)
    }

    const fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    fn intersect(self, other: Self) -> Self {
        let x0 = self.x0.max(other.x0);
        let y0 = self.y0.max(other.y0);
        let x1 = self.x1.min(other.x1).max(x0);
        let y1 = self.y1.min(other.y1).max(y0);
        Self { x0, y0, x1, y1 }
    }
}

#[derive(Debug, Clone, Copy)]
struct ComponentSiz {
    precision: u8,
    dx: u32,
    dy: u32,
}

#[derive(Debug, Clone)]
struct SizHeader {
    xsiz: u32,
    ysiz: u32,
    xosiz: u32,
    yosiz: u32,
    xtsiz: u32,
    ytsiz: u32,
    xtosiz: u32,
    ytosiz: u32,
    components: Vec<ComponentSiz>,
}

impl SizHeader {
    fn num_x_tiles(&self) -> u32 {
        (self.xsiz - self.xtosiz).div_ceil(self.xtsiz)
    }

    fn num_y_tiles(&self) -> u32 {
        (self.ysiz - self.ytosiz).div_ceil(self.ytsiz)
    }

    fn num_tiles(&self) -> u32 {
        self.num_x_tiles() * self.num_y_tiles()
    }

    fn tile_rect(&self, idx: u32) -> Rect32 {
        let nx = self.num_x_tiles();
        let tx = idx % nx;
        let ty = idx / nx;
        let x0 = (self.xtosiz + tx * self.xtsiz).max(self.xosiz);
        let y0 = (self.ytosiz + ty * self.ytsiz).max(self.yosiz);
        let x1 = (self
            .xtosiz
            .saturating_add((tx + 1).saturating_mul(self.xtsiz)))
        .min(self.xsiz);
        let y1 = (self
            .ytosiz
            .saturating_add((ty + 1).saturating_mul(self.ytsiz)))
        .min(self.ysiz);
        Rect32 { x0, y0, x1, y1 }
    }

    fn has_subsampling(&self) -> bool {
        self.components.iter().any(|c| c.dx != 1 || c.dy != 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wavelet {
    Irreversible97,
    Reversible53,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progression {
    Lrcp,
    Rlcp,
    Rpcl,
    Pcrl,
    Cprl,
}

impl Progression {
    const fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(Self::Lrcp),
            1 => Some(Self::Rlcp),
            2 => Some(Self::Rpcl),
            3 => Some(Self::Pcrl),
            4 => Some(Self::Cprl),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct CodingParams {
    use_sop: bool,
    use_eph: bool,
    decomp_levels: u8,
    cb_width_exp: u8,
    cb_height_exp: u8,
    cb_style: CodeBlockStyle,
    wavelet: Wavelet,
    precincts: Vec<(u8, u8)>,
}

#[derive(Debug, Clone)]
struct CodDefault {
    progression: Progression,
    num_layers: u16,
    mct: bool,
    params: CodingParams,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuantStyle {
    None,
    ScalarDerived,
    ScalarExpounded,
}

#[derive(Debug, Clone)]
struct QuantParams {
    style: QuantStyle,
    guard_bits: u8,
    steps: Vec<(u16, u16)>,
}

impl QuantParams {
    fn exponent_mantissa(
        &self,
        kind: SubBandKind,
        res: u8,
        decomp_levels: u8,
    ) -> Option<(u16, u16)> {
        let sub_idx = match kind {
            SubBandKind::LowLow => 0,
            SubBandKind::HighLow => 0,
            SubBandKind::LowHigh => 1,
            SubBandKind::HighHigh => 2,
        };
        match self.style {
            QuantStyle::None | QuantStyle::ScalarExpounded => {
                let idx = if res == 0 {
                    0
                } else {
                    1 + (usize::from(res) - 1) * 3 + sub_idx
                };
                self.steps.get(idx).copied()
            }
            QuantStyle::ScalarDerived => {
                let (e0, mantissa) = *self.steps.first()?;
                let nb = if res == 0 {
                    u16::from(decomp_levels)
                } else {
                    u16::from(decomp_levels) + 1 - u16::from(res)
                };
                let exp = e0.checked_sub(u16::from(decomp_levels))?.checked_add(nb)?;
                Some((exp, mantissa))
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PocVolume {
    res_start: u8,
    comp_start: u16,
    layer_end: u16,
    res_end: u8,
    comp_end: u16,
    progression: Progression,
}

#[derive(Debug, Clone)]
struct TileComponentCfg {
    siz: ComponentSiz,
    coding: CodingParams,
    quant: QuantParams,
    roi_shift: u8,
}

enum PacketSource<'a> {
    Merged(StuffedBits<'a>),
    Separated {
        headers: Vec<StuffedBits<'a>>,
        header_idx: usize,
        body: StuffedBits<'a>,
    },
}

impl<'a> PacketSource<'a> {
    fn header_at_end(&self) -> bool {
        match self {
            Self::Merged(r) => r.at_end(),
            Self::Separated {
                headers,
                header_idx,
                ..
            } => headers
                .get(*header_idx..)
                .is_none_or(|rest| rest.iter().all(StuffedBits::at_end)),
        }
    }

    fn header(&mut self) -> Option<&mut StuffedBits<'a>> {
        match self {
            Self::Merged(r) => Some(r),
            Self::Separated {
                headers,
                header_idx,
                ..
            } => {
                while *header_idx + 1 < headers.len() && headers[*header_idx].at_end() {
                    *header_idx += 1;
                }
                headers.get_mut(*header_idx)
            }
        }
    }

    fn body(&mut self) -> &mut StuffedBits<'a> {
        match self {
            Self::Merged(r) => r,
            Self::Separated { body, .. } => body,
        }
    }
}

struct TileState<'a> {
    rect: Rect32,
    progression: Progression,
    num_layers: u16,
    mct: bool,
    poc: Vec<PocVolume>,
    components: Vec<TileComponentCfg>,
    parts: Vec<PacketSource<'a>>,
}

#[derive(Debug, Clone)]
struct TagTree {
    levels: Vec<(Vec<TagNode>, usize)>,
}

#[derive(Debug, Clone, Copy, Default)]
struct TagNode {
    low: u32,
    known: bool,
}

impl TagTree {
    fn new(width: usize, height: usize) -> Self {
        if width == 0 || height == 0 {
            return Self { levels: Vec::new() };
        }
        let mut levels = vec![(vec![TagNode::default(); width * height], width)];
        while let Some((nodes, w)) = levels.last().filter(|(n, _)| n.len() > 1) {
            let nw = w.div_ceil(2);
            let nh = nodes.len().div_ceil(*w).div_ceil(2);
            levels.push((vec![TagNode::default(); nw * nh], nw));
        }
        Self { levels }
    }

    fn read(
        &mut self,
        x: usize,
        y: usize,
        threshold: u32,
        bits: &mut StuffedBits<'_>,
    ) -> Option<u32> {
        let mut low = 0_u32;
        for (lvl, (nodes, w)) in self.levels.iter_mut().enumerate().rev() {
            let node = &mut nodes[(y >> lvl) * *w + (x >> lvl)];
            low = low.max(node.low);
            while low < threshold && !node.known {
                if bits.read_bit()? == 1 {
                    node.known = true;
                } else {
                    low += 1;
                }
            }
            node.low = low;
        }
        Some(low)
    }
}

struct CodeBlockState<'a> {
    rect: Rect32,
    x_idx: usize,
    y_idx: usize,
    included: bool,
    missing_planes: u8,
    l_block: u32,
    total_passes: u8,
    non_empty_layers: u8,
    pending: Vec<(u8, u8, usize)>,
    segments: Vec<SegmentSlice<'a>>,
}

struct PrecinctState<'a> {
    inclusion: TagTree,
    zero_planes: TagTree,
    blocks: Vec<CodeBlockState<'a>>,
}

struct SubBandState<'a> {
    kind: SubBandKind,
    res: u8,
    rect: Rect32,
    precincts: Vec<PrecinctState<'a>>,
}

struct ResolutionGeom {
    rect: Rect32,
    ppx: u8,
    ppy: u8,
    num_px: u32,
    num_py: u32,
    subbands: Range<usize>,
}

enum TileSamples {
    I32(Vec<i32>),
    I64(Vec<i64>),
    F32(Vec<f32>),
}

impl TileSamples {
    #[inline]
    fn as_i64(&self, idx: usize) -> i64 {
        match self {
            Self::I32(v) => i64::from(v[idx]),
            Self::I64(v) => v[idx],
            Self::F32(v) => v[idx].round() as i64,
        }
    }

    #[inline]
    fn as_f32(&self, idx: usize) -> f32 {
        match self {
            Self::I32(v) => v[idx] as f32,
            Self::I64(v) => v[idx] as f32,
            Self::F32(v) => v[idx],
        }
    }
}

trait RevSample: Copy + Default {
    fn from_i64(v: i64) -> Self;
    fn to_i64(self) -> i64;
}

impl RevSample for i32 {
    #[inline]
    fn from_i64(v: i64) -> Self {
        v as Self
    }

    #[inline]
    fn to_i64(self) -> i64 {
        i64::from(self)
    }
}

impl RevSample for i64 {
    #[inline]
    fn from_i64(v: i64) -> Self {
        v
    }

    #[inline]
    fn to_i64(self) -> i64 {
        self
    }
}

/// Decodes a bare JPEG 2000 codestream (`0xFF4F 0xFF51 ...`), streaming each decoded tile directly
/// into the output created by `make_output` via `write_row`.
pub(super) fn decode_codestream_into<O>(
    stream: &[u8],
    max_reduce: u8,
    limit: usize,
    make_output: impl FnOnce(CodestreamLayout) -> Result<O, CodecError>,
    mut write_row: impl FnMut(&mut O, u32, u32, &[u32]),
) -> Result<(CodestreamLayout, O), CodecError> {
    if BE.u16(stream, 0) != Some(SOC) || BE.u16(stream, 2) != Some(SIZ) {
        return Err(CORRUPT);
    }
    let siz_len = usize::from(BE.u16(stream, 4).ok_or(CORRUPT)?);
    if siz_len < 41 {
        return Err(CORRUPT);
    }
    let siz_body = stream.get(6..4 + siz_len).ok_or(CORRUPT)?;
    let siz = parse_siz(siz_body)?;
    let num_comps = siz.components.len();

    let mut pos = 4 + siz_len;
    let mut main_cod: Option<CodDefault> = None;
    let mut main_coc: Vec<Option<CodingParams>> = vec![None; num_comps];
    let mut main_qcd: Option<QuantParams> = None;
    let mut main_qcc: Vec<Option<QuantParams>> = vec![None; num_comps];
    let mut main_roi: Vec<u8> = vec![0; num_comps];
    let mut main_poc: Vec<PocVolume> = Vec::new();
    let mut ppm_chunks: Vec<(u8, &[u8])> = Vec::new();

    // Parse main header up to first SOT.
    loop {
        let marker = BE.u16(stream, pos).ok_or(CORRUPT)?;
        if marker == SOT {
            break;
        }
        pos += 2;
        if (0xff30..=0xff3f).contains(&marker) {
            continue;
        }
        let seg_len = usize::from(BE.u16(stream, pos).ok_or(CORRUPT)?);
        if seg_len < 2 {
            return Err(CORRUPT);
        }
        let body = stream.get(pos + 2..pos + seg_len).ok_or(CORRUPT)?;
        pos += seg_len;
        match marker {
            COD => main_cod = Some(parse_cod(body)?),
            COC => {
                let (c, params) = parse_coc(body, num_comps)?;
                main_coc[c] = Some(params);
            }
            QCD => main_qcd = Some(parse_qcd(body)?),
            QCC => {
                let (c, q) = parse_qcc(body, num_comps)?;
                main_qcc[c] = Some(q);
            }
            RGN => {
                let (c, shift) = parse_rgn(body, num_comps)?;
                main_roi[c] = shift;
            }
            POC => {
                let entries = parse_poc(body, num_comps)?;
                if main_poc.len().saturating_add(entries.len()) > MAX_POC_ENTRIES {
                    return Err(CodecError::LimitExceeded);
                }
                main_poc.extend(entries);
            }
            PPM => {
                if let Some((z, rest)) = body.split_first() {
                    ppm_chunks.push((*z, rest));
                }
            }
            TLM | PLM | CRG | COM => {}
            _ => return Err(CodecError::Unsupported("JPEG 2000 main header marker")),
        }
    }

    let cod = main_cod.ok_or(CORRUPT)?;
    let qcd = main_qcd.ok_or(CORRUPT)?;

    // Validate minimum output sample count and tile * component metadata budget BEFORE allocating
    // per-tile state so a tiny hostile codestream cannot allocate gigabytes.
    let max_possible_skip = if siz.has_subsampling() {
        0
    } else {
        max_reduce.min(31)
    };
    let min_scale = 1_u32 << max_possible_skip;
    let min_out_w = siz
        .xsiz
        .div_ceil(min_scale)
        .saturating_sub(siz.xosiz.div_ceil(min_scale))
        .max(1);
    let min_out_h = siz
        .ysiz
        .div_ceil(min_scale)
        .saturating_sub(siz.yosiz.div_ceil(min_scale))
        .max(1);
    let min_out_samples = (min_out_w as usize)
        .checked_mul(min_out_h as usize)
        .and_then(|p| p.checked_mul(num_comps))
        .ok_or(CodecError::LimitExceeded)?;
    if min_out_samples > limit {
        return Err(CodecError::LimitExceeded);
    }

    const TILE_COMP_COST: usize = 256;
    let num_tiles = siz.num_tiles() as usize;
    let tile_comp_budget = num_tiles
        .checked_mul(num_comps)
        .and_then(|n| n.checked_mul(TILE_COMP_COST))
        .ok_or(CodecError::LimitExceeded)?;
    if tile_comp_budget > limit {
        return Err(CodecError::LimitExceeded);
    }

    ppm_chunks.sort_by_key(|&(z, _)| z);
    let ppm_packets = split_ppm_packets(&ppm_chunks);

    let base_components: Vec<TileComponentCfg> = (0..num_comps)
        .map(|c| {
            let mut coding = main_coc[c].clone().unwrap_or_else(|| cod.params.clone());
            coding.use_sop |= cod.params.use_sop;
            coding.use_eph |= cod.params.use_eph;
            let quant = main_qcc[c].clone().unwrap_or_else(|| qcd.clone());
            TileComponentCfg {
                siz: siz.components[c],
                coding,
                quant,
                roi_shift: main_roi[c],
            }
        })
        .collect();

    let mut tiles: Vec<TileState<'_>> = (0..num_tiles)
        .map(|idx| TileState {
            rect: siz.tile_rect(idx as u32),
            progression: cod.progression,
            num_layers: cod.num_layers,
            mct: cod.mct,
            poc: main_poc.clone(),
            components: base_components.clone(),
            parts: Vec::new(),
        })
        .collect();

    // Parse all tile-parts.
    let mut tile_part_seq = 0_usize;
    while pos + 2 <= stream.len() {
        let Some(marker) = BE.u16(stream, pos) else {
            break;
        };
        if marker == EOC {
            break;
        }
        if marker != SOT {
            break;
        }
        let lsot = usize::from(BE.u16(stream, pos + 2).ok_or(CORRUPT)?);
        if lsot != 10 || pos + 12 > stream.len() {
            return Err(CORRUPT);
        }
        let isot = usize::from(BE.u16(stream, pos + 4).ok_or(CORRUPT)?);
        let psot = BE.u32(stream, pos + 6).ok_or(CORRUPT)? as usize;
        if isot >= tiles.len() {
            return Err(CORRUPT);
        }
        let part_end = if psot == 0 {
            if stream.ends_with(&[0xff, 0xd9]) {
                stream.len() - 2
            } else {
                stream.len()
            }
        } else {
            if psot < 14 {
                return Err(CORRUPT);
            }
            (pos + psot).min(stream.len())
        };
        pos += 12;

        let tile = &mut tiles[isot];
        let mut ppt_chunks: Vec<(u8, &[u8])> = Vec::new();
        let mut found_sod = false;
        while pos + 2 <= part_end {
            let m = BE.u16(stream, pos).ok_or(CORRUPT)?;
            pos += 2;
            if m == SOD {
                found_sod = true;
                break;
            }
            if m == EOC {
                break;
            }
            if (0xff30..=0xff3f).contains(&m) {
                continue;
            }
            let slen = usize::from(BE.u16(stream, pos).ok_or(CORRUPT)?);
            if slen < 2 || pos + slen > part_end {
                return Err(CORRUPT);
            }
            let body = &stream[pos + 2..pos + slen];
            pos += slen;
            match m {
                COD => {
                    let tcod = parse_cod(body)?;
                    tile.progression = tcod.progression;
                    tile.num_layers = tcod.num_layers;
                    tile.mct = tcod.mct;
                    for comp in &mut tile.components {
                        comp.coding = tcod.params.clone();
                    }
                    validate_tile_budget(tile, limit)?;
                }
                COC => {
                    let (c, mut params) = parse_coc(body, num_comps)?;
                    params.use_sop |= tile.components[c].coding.use_sop;
                    params.use_eph |= tile.components[c].coding.use_eph;
                    tile.components[c].coding = params;
                    validate_tile_budget(tile, limit)?;
                }
                QCD => {
                    let tqcd = parse_qcd(body)?;
                    for comp in &mut tile.components {
                        comp.quant = tqcd.clone();
                    }
                }
                QCC => {
                    let (c, q) = parse_qcc(body, num_comps)?;
                    tile.components[c].quant = q;
                }
                RGN => {
                    let (c, shift) = parse_rgn(body, num_comps)?;
                    tile.components[c].roi_shift = shift;
                }
                POC => {
                    let entries = parse_poc(body, num_comps)?;
                    if tile.poc.len().saturating_add(entries.len()) > MAX_POC_ENTRIES {
                        return Err(CodecError::LimitExceeded);
                    }
                    tile.poc.extend(entries);
                }
                PPT => {
                    if let Some((z, rest)) = body.split_first() {
                        ppt_chunks.push((*z, rest));
                    }
                }
                PLT | COM => {}
                _ => return Err(CodecError::Unsupported("JPEG 2000 tile-part marker")),
            }
        }

        if found_sod && pos <= part_end {
            let body_slice = &stream[pos..part_end];
            ppt_chunks.sort_by_key(|&(z, _)| z);
            let mut sep_headers: Vec<StuffedBits<'_>> = ppt_chunks
                .into_iter()
                .map(|(_, data)| StuffedBits::new(data))
                .collect();
            if let Some(ppm_data) = ppm_packets.get(tile_part_seq)
                && !ppm_data.is_empty()
            {
                sep_headers.push(StuffedBits::new(ppm_data));
            }
            let part = if sep_headers.is_empty() {
                PacketSource::Merged(StuffedBits::new(body_slice))
            } else {
                PacketSource::Separated {
                    headers: sep_headers,
                    header_idx: 0,
                    body: StuffedBits::new(body_slice),
                }
            };
            tile.parts.push(part);
        }
        pos = part_end;
        tile_part_seq += 1;
    }

    // Only skip wavelet decomposition levels internally when no component is subsampled.
    let min_decomp = tiles
        .iter()
        .flat_map(|t| t.components.iter().map(|c| c.coding.decomp_levels))
        .min()
        .unwrap_or(0);
    let skipped_levels = if siz.has_subsampling() {
        0
    } else {
        max_reduce.min(min_decomp).min(31)
    };

    let global_rect = if skipped_levels == 0 {
        Rect32 {
            x0: siz.xosiz,
            y0: siz.yosiz,
            x1: siz.xsiz,
            y1: siz.ysiz,
        }
    } else {
        let scale = 1_u32 << skipped_levels;
        Rect32 {
            x0: siz.xosiz.div_ceil(scale),
            y0: siz.yosiz.div_ceil(scale),
            x1: siz.xsiz.div_ceil(scale),
            y1: siz.ysiz.div_ceil(scale),
        }
    };
    let out_w = global_rect.width();
    let out_h = global_rect.height();
    if out_w == 0 || out_h == 0 {
        return Err(CORRUPT);
    }
    let out_pixels = (out_w as usize)
        .checked_mul(out_h as usize)
        .ok_or(CodecError::LimitExceeded)?;
    if out_pixels.saturating_mul(num_comps) > limit {
        return Err(CodecError::LimitExceeded);
    }

    let layout = CodestreamLayout {
        width: out_w,
        height: out_h,
        skipped_levels,
        num_components: num_comps,
    };
    let mut output = make_output(layout)?;
    let mut row_buf: Vec<u32> = Vec::new();

    for tile in &mut tiles {
        if tile.rect.is_empty() {
            continue;
        }
        let tile_out_rect = if skipped_levels == 0 {
            tile.rect
        } else {
            let scale = 1_u32 << skipped_levels;
            Rect32 {
                x0: tile.rect.x0.div_ceil(scale),
                y0: tile.rect.y0.div_ceil(scale),
                x1: tile.rect.x1.div_ceil(scale),
                y1: tile.rect.y1.div_ceil(scale),
            }
        }
        .intersect(global_rect);
        if tile_out_rect.is_empty() {
            continue;
        }
        if tile.parts.is_empty() {
            let row_w = tile_out_rect.width() as usize;
            row_buf.resize(row_w * num_comps, 0);
            for pixel in row_buf.chunks_exact_mut(num_comps) {
                for (dst, cs) in pixel.iter_mut().zip(&siz.components) {
                    *dst = 1_u32 << (cs.precision - 1);
                }
            }
            let out_x0 = tile_out_rect.x0 - global_rect.x0;
            for y in tile_out_rect.y0..tile_out_rect.y1 {
                write_row(&mut output, out_x0, y - global_rect.y0, &row_buf);
            }
            continue;
        }
        decode_tile_into(
            tile,
            skipped_levels,
            (tile_out_rect, global_rect),
            limit,
            &mut row_buf,
            |x0, y, row| write_row(&mut output, x0, y, row),
        )?;
    }

    Ok((layout, output))
}

/// Validates estimated precinct, code-block, and progression packet memory for `tile` against
/// `limit` before allocating any tile-level structures.
fn validate_tile_budget(tile: &TileState<'_>, limit: usize) -> Result<(), CodecError> {
    if tile.rect.is_empty() {
        return Ok(());
    }
    const PRECINCT_COST: usize = 128;
    const CODEBLOCK_COST: usize = 160;
    const PACKET_COST: usize = 32;

    let layers = usize::from(tile.num_layers);
    let mut total_res_precincts = 0_usize;
    let mut total_sb_precincts = 0_usize;
    let mut total_code_blocks = 0_usize;

    for comp in &tile.components {
        let tc_rect = Rect32 {
            x0: tile.rect.x0.div_ceil(comp.siz.dx),
            y0: tile.rect.y0.div_ceil(comp.siz.dy),
            x1: tile.rect.x1.div_ceil(comp.siz.dx),
            y1: tile.rect.y1.div_ceil(comp.siz.dy),
        };
        let nl = comp.coding.decomp_levels;
        for r in 0..=usize::from(nl) {
            let r_u8 = r as u8;
            let scale = 1_u64 << u32::from(nl - r_u8);
            let r_rect = Rect32 {
                x0: (u64::from(tc_rect.x0).div_ceil(scale)) as u32,
                y0: (u64::from(tc_rect.y0).div_ceil(scale)) as u32,
                x1: (u64::from(tc_rect.x1).div_ceil(scale)) as u32,
                y1: (u64::from(tc_rect.y1).div_ceil(scale)) as u32,
            };
            let (ppx, ppy) = comp.coding.precincts.get(r).copied().unwrap_or((15, 15));
            if r > 0 && (ppx == 0 || ppy == 0) {
                return Err(CORRUPT);
            }
            if r_rect.is_empty() {
                continue;
            }
            let num_px = u64::from(r_rect.x1.div_ceil(1_u32 << ppx) - (r_rect.x0 >> ppx));
            let num_py = u64::from(r_rect.y1.div_ceil(1_u32 << ppy) - (r_rect.y0 >> ppy));
            let num_prec_u64 = num_px
                .checked_mul(num_py)
                .ok_or(CodecError::LimitExceeded)?;
            let num_prec = usize::try_from(num_prec_u64).map_err(|_| CodecError::LimitExceeded)?;

            let sb_count: usize = if r == 0 { 1 } else { 3 };
            total_res_precincts = total_res_precincts
                .checked_add(num_prec)
                .ok_or(CodecError::LimitExceeded)?;
            total_sb_precincts = total_sb_precincts
                .checked_add(
                    num_prec
                        .checked_mul(sb_count)
                        .ok_or(CodecError::LimitExceeded)?,
                )
                .ok_or(CodecError::LimitExceeded)?;

            let sub_ppx = if r == 0 { ppx } else { ppx - 1 };
            let sub_ppy = if r == 0 { ppy } else { ppy - 1 };
            let cb_w = 1_u32 << comp.coding.cb_width_exp.min(sub_ppx);
            let cb_h = 1_u32 << comp.coding.cb_height_exp.min(sub_ppy);
            let decomp_level = if r == 0 { nl } else { nl - (r_u8 - 1) };
            let kinds: &[SubBandKind] = if r == 0 {
                &[SubBandKind::LowLow]
            } else {
                &[
                    SubBandKind::HighLow,
                    SubBandKind::LowHigh,
                    SubBandKind::HighHigh,
                ]
            };
            for &kind in kinds {
                let sb_rect = subband_rect(tc_rect, decomp_level, kind);
                if sb_rect.is_empty() {
                    continue;
                }
                let nx = u64::from(sb_rect.x1.div_ceil(cb_w) - sb_rect.x0 / cb_w);
                let ny = u64::from(sb_rect.y1.div_ceil(cb_h) - sb_rect.y0 / cb_h);
                let blocks = nx
                    .checked_mul(ny)
                    .and_then(|v| usize::try_from(v).ok())
                    .ok_or(CodecError::LimitExceeded)?;
                total_code_blocks = total_code_blocks
                    .checked_add(blocks)
                    .ok_or(CodecError::LimitExceeded)?;
            }

            let prec_bytes = total_sb_precincts
                .checked_mul(PRECINCT_COST)
                .ok_or(CodecError::LimitExceeded)?;
            let cb_bytes = total_code_blocks
                .checked_mul(CODEBLOCK_COST)
                .ok_or(CodecError::LimitExceeded)?;
            let pkt_bytes = total_res_precincts
                .checked_mul(layers)
                .and_then(|n| n.checked_mul(PACKET_COST))
                .ok_or(CodecError::LimitExceeded)?;
            let est = prec_bytes
                .checked_add(cb_bytes)
                .and_then(|v| v.checked_add(pkt_bytes))
                .ok_or(CodecError::LimitExceeded)?;
            if est > limit {
                return Err(CodecError::LimitExceeded);
            }
        }
    }
    Ok(())
}

fn split_ppm_packets(chunks: &[(u8, &[u8])]) -> Vec<Vec<u8>> {
    if chunks.is_empty() {
        return Vec::new();
    }
    let mut combined = Vec::new();
    for &(_, slice) in chunks {
        combined.extend_from_slice(slice);
    }
    let mut packets = Vec::new();
    let mut pos = 0;
    while pos + 4 <= combined.len() {
        let nppm = u32::from_be_bytes([
            combined[pos],
            combined[pos + 1],
            combined[pos + 2],
            combined[pos + 3],
        ]) as usize;
        pos += 4;
        let end = (pos + nppm).min(combined.len());
        packets.push(combined[pos..end].to_vec());
        pos = end;
    }
    packets
}

struct CompEmitMeta {
    cw: usize,
    ch: usize,
    dx: usize,
    dy: usize,
    comp_x0: usize,
    comp_y0: usize,
    x_off: usize,
    y_off: usize,
    shift: i64,
    max_val: i64,
}

fn decode_tile_into<'a>(
    tile: &mut TileState<'a>,
    skipped_levels: u8,
    (tile_out_rect, global_rect): (Rect32, Rect32),
    limit: usize,
    row_buf: &mut Vec<u32>,
    mut write_row: impl FnMut(u32, u32, &[u32]),
) -> Result<(), CodecError> {
    validate_tile_budget(tile, limit)?;
    let num_comps = tile.components.len();
    let mut comp_res: Vec<Vec<ResolutionGeom>> = Vec::with_capacity(num_comps);
    let mut subbands: Vec<SubBandState<'a>> = Vec::new();

    for comp in &tile.components {
        let tc_rect = Rect32 {
            x0: tile.rect.x0.div_ceil(comp.siz.dx),
            y0: tile.rect.y0.div_ceil(comp.siz.dy),
            x1: tile.rect.x1.div_ceil(comp.siz.dx),
            y1: tile.rect.y1.div_ceil(comp.siz.dy),
        };
        let nl = comp.coding.decomp_levels;
        let num_res = usize::from(nl) + 1;
        let mut resolutions = Vec::with_capacity(num_res);

        for r in 0..num_res {
            let r_u8 = r as u8;
            let scale = 1_u64 << u32::from(nl - r_u8);
            let r_rect = Rect32 {
                x0: (u64::from(tc_rect.x0).div_ceil(scale)) as u32,
                y0: (u64::from(tc_rect.y0).div_ceil(scale)) as u32,
                x1: (u64::from(tc_rect.x1).div_ceil(scale)) as u32,
                y1: (u64::from(tc_rect.y1).div_ceil(scale)) as u32,
            };
            let (ppx, ppy) = comp.coding.precincts.get(r).copied().unwrap_or((15, 15));
            if r > 0 && (ppx == 0 || ppy == 0) {
                return Err(CORRUPT);
            }
            let num_px = if r_rect.is_empty() {
                0
            } else {
                r_rect.x1.div_ceil(1_u32 << ppx) - (r_rect.x0 >> ppx)
            };
            let num_py = if r_rect.is_empty() {
                0
            } else {
                r_rect.y1.div_ceil(1_u32 << ppy) - (r_rect.y0 >> ppy)
            };

            let sb_start = subbands.len();
            let kinds: &[SubBandKind] = if r == 0 {
                &[SubBandKind::LowLow]
            } else {
                &[
                    SubBandKind::HighLow,
                    SubBandKind::LowHigh,
                    SubBandKind::HighHigh,
                ]
            };
            let decomp_level = if r == 0 { nl } else { nl - (r_u8 - 1) };
            for &kind in kinds {
                let sb_rect = subband_rect(tc_rect, decomp_level, kind);
                let precincts = build_precincts(
                    r_u8,
                    r_rect,
                    sb_rect,
                    (ppx, ppy),
                    (num_px, num_py),
                    (comp.coding.cb_width_exp, comp.coding.cb_height_exp),
                );
                subbands.push(SubBandState {
                    kind,
                    res: r_u8,
                    rect: sb_rect,
                    precincts,
                });
            }
            let sb_end = subbands.len();
            resolutions.push(ResolutionGeom {
                rect: r_rect,
                ppx,
                ppy,
                num_px,
                num_py,
                subbands: sb_start..sb_end,
            });
        }
        comp_res.push(resolutions);
    }

    // Build packet progression sequence `(layer, res, comp, precinct)` for this tile.
    let order = build_progression_packets(tile, &comp_res);
    let mut order_iter = order.into_iter();
    for part in &mut tile.parts {
        while !part.header_at_end() {
            let Some((layer, res, comp_idx, prec_idx)) = order_iter.next() else {
                break;
            };
            let comp = &tile.components[comp_idx];
            if comp.coding.use_sop && part.body().peek_u16_aligned() == Some(SOP) {
                let _ = part.body().skip_aligned_bytes(6);
            }
            let Some(hdr) = part.header() else {
                break;
            };
            let Some(non_empty) = hdr.read_bit() else {
                break;
            };
            let sb_range = comp_res[comp_idx][usize::from(res)].subbands.clone();
            if non_empty != 0 {
                let ok = parse_packet_header(
                    hdr,
                    layer,
                    prec_idx,
                    &comp.coding,
                    &mut subbands[sb_range.clone()],
                );
                if ok.is_none() {
                    break;
                }
            }
            if let Some(hdr) = part.header() {
                hdr.align();
                if comp.coding.use_eph && hdr.peek_u16_aligned() == Some(EPH) {
                    let _ = hdr.skip_aligned_bytes(2);
                }
            }
            if non_empty != 0 {
                let body = part.body();
                for sb in &mut subbands[sb_range] {
                    let Some(prec) = sb.precincts.get_mut(prec_idx) else {
                        continue;
                    };
                    for cb in &mut prec.blocks {
                        for (seg_idx, passes, byte_len) in std::mem::take(&mut cb.pending) {
                            if let Some(slice) = body.read_aligned_bytes(byte_len) {
                                cb.segments.push(SegmentSlice {
                                    seg_idx,
                                    passes,
                                    data: slice,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // Reconstruct each component in this tile via Tier-1 + 2D IDWT (using 32-bit integer buffers
    // for <= 16-bit reversible components) and stream finished rows directly to the output image.
    let tile_mct_all_reversible = tile.mct
        && num_comps >= 3
        && tile.components[..3].iter().all(|c| {
            c.coding.wavelet == Wavelet::Reversible53 && c.quant.style == QuantStyle::None
        });
    let tile_mct_fits_i32 =
        tile_mct_all_reversible && tile.components[..3].iter().all(|c| c.siz.precision <= 16);

    let mut cb_scratch = CbScratch::default();
    let mut tile_planes: Vec<(Rect32, TileSamples)> = Vec::with_capacity(num_comps);
    for (comp_idx, comp) in tile.components.iter().enumerate() {
        let max_res = comp.coding.decomp_levels.saturating_sub(skipped_levels);
        let exact_int = comp.coding.wavelet == Wavelet::Reversible53
            && comp.quant.style == QuantStyle::None
            && (!tile.mct || comp_idx >= 3 || tile_mct_all_reversible);
        let use_i32 = exact_int
            && comp.siz.precision <= 16
            && (!tile.mct || comp_idx >= 3 || tile_mct_fits_i32);
        let (samples, rect) = if use_i32 {
            let (buf, rect) = reconstruct_component_int::<i32>(
                comp,
                &comp_res[comp_idx],
                &subbands,
                max_res,
                &mut cb_scratch,
            )?;
            (TileSamples::I32(buf), rect)
        } else if exact_int {
            let (buf, rect) = reconstruct_component_int::<i64>(
                comp,
                &comp_res[comp_idx],
                &subbands,
                max_res,
                &mut cb_scratch,
            )?;
            (TileSamples::I64(buf), rect)
        } else {
            let (buf, rect) = reconstruct_component_float(
                comp,
                &comp_res[comp_idx],
                &subbands,
                max_res,
                &mut cb_scratch,
            )?;
            (TileSamples::F32(buf), rect)
        };
        tile_planes.push((rect, samples));
    }

    // Stream tile rows directly into output with on-the-fly chroma upsampling, inverse MCT, and
    // DC level shifting.
    let area_w = tile_out_rect.width() as usize;
    let area_h = tile_out_rect.height() as usize;
    let out_x0 = tile_out_rect.x0 - global_rect.x0;
    let out_y0 = tile_out_rect.y0 - global_rect.y0;
    row_buf.resize(area_w * num_comps, 0);

    let tile_x0 = tile_out_rect.x0 as usize;
    let tile_y0 = tile_out_rect.y0 as usize;
    let comp_meta: Vec<CompEmitMeta> = tile
        .components
        .iter()
        .zip(&tile_planes)
        .map(|(comp, (rect, _))| CompEmitMeta {
            cw: rect.width() as usize,
            ch: rect.height() as usize,
            dx: if skipped_levels == 0 {
                comp.siz.dx as usize
            } else {
                1
            },
            dy: if skipped_levels == 0 {
                comp.siz.dy as usize
            } else {
                1
            },
            comp_x0: rect.x0 as usize,
            comp_y0: rect.y0 as usize,
            x_off: tile_out_rect.x0.saturating_sub(rect.x0) as usize,
            y_off: tile_out_rect.y0.saturating_sub(rect.y0) as usize,
            shift: 1_i64 << (comp.siz.precision - 1),
            max_val: (1_i64 << comp.siz.precision) - 1,
        })
        .collect();

    let sample_idx = |c: usize, lx: usize, ly: usize| -> Option<usize> {
        let meta = &comp_meta[c];
        if meta.cw == 0 || meta.ch == 0 {
            return None;
        }
        let sx = if meta.dx == 1 {
            (meta.x_off + lx).min(meta.cw - 1)
        } else {
            ((tile_x0 + lx) / meta.dx)
                .saturating_sub(meta.comp_x0)
                .min(meta.cw - 1)
        };
        let sy = if meta.dy == 1 {
            (meta.y_off + ly).min(meta.ch - 1)
        } else {
            ((tile_y0 + ly) / meta.dy)
                .saturating_sub(meta.comp_y0)
                .min(meta.ch - 1)
        };
        Some(sy * meta.cw + sx)
    };

    let mct_active = tile.mct && num_comps >= 3;
    let mct_wavelet = tile.components[0].coding.wavelet;

    for ly in 0..area_h {
        for lx in 0..area_w {
            let base = lx * num_comps;
            let start_c = if mct_active {
                if tile_mct_all_reversible {
                    let y0 = sample_idx(0, lx, ly).map_or(0, |i| tile_planes[0].1.as_i64(i));
                    let y1 = sample_idx(1, lx, ly).map_or(0, |i| tile_planes[1].1.as_i64(i));
                    let y2 = sample_idx(2, lx, ly).map_or(0, |i| tile_planes[2].1.as_i64(i));
                    let g = y0 - ((y1 + y2) >> 2);
                    let r = y2 + g;
                    let b = y1 + g;
                    for (c, val) in [r, g, b].into_iter().enumerate() {
                        let meta = &comp_meta[c];
                        row_buf[base + c] = (val + meta.shift).clamp(0, meta.max_val) as u32;
                    }
                } else {
                    let y0 = sample_idx(0, lx, ly).map_or(0.0, |i| tile_planes[0].1.as_f32(i));
                    let y1 = sample_idx(1, lx, ly).map_or(0.0, |i| tile_planes[1].1.as_f32(i));
                    let y2 = sample_idx(2, lx, ly).map_or(0.0, |i| tile_planes[2].1.as_f32(i));
                    let rgb = if mct_wavelet == Wavelet::Reversible53 {
                        let g = y0 - ((y1 + y2) * 0.25).floor();
                        [y2 + g, g, y1 + g]
                    } else {
                        [
                            y0 + 1.402 * y2,
                            y0 - 0.344_13 * y1 - 0.714_14 * y2,
                            y0 + 1.772 * y1,
                        ]
                    };
                    for (c, val) in rgb.into_iter().enumerate() {
                        let meta = &comp_meta[c];
                        row_buf[base + c] = ((val + meta.shift as f32).round() as i64)
                            .clamp(0, meta.max_val)
                            as u32;
                    }
                }
                3
            } else {
                0
            };

            for c in start_c..num_comps {
                let meta = &comp_meta[c];
                let out_val = match (&tile_planes[c].1, sample_idx(c, lx, ly)) {
                    (_, None) => meta.shift.clamp(0, meta.max_val) as u32,
                    (TileSamples::I32(vals), Some(idx)) => {
                        (i64::from(vals[idx]) + meta.shift).clamp(0, meta.max_val) as u32
                    }
                    (TileSamples::I64(vals), Some(idx)) => {
                        (vals[idx] + meta.shift).clamp(0, meta.max_val) as u32
                    }
                    (TileSamples::F32(vals), Some(idx)) => {
                        ((vals[idx] + meta.shift as f32).round() as i64).clamp(0, meta.max_val)
                            as u32
                    }
                };
                row_buf[base + c] = out_val;
            }
        }
        write_row(out_x0, out_y0 + ly as u32, row_buf);
    }
    Ok(())
}

fn subband_rect(tc_rect: Rect32, decomp_level: u8, kind: SubBandKind) -> Rect32 {
    if decomp_level == 0 {
        return tc_rect;
    }
    let xb = u64::from(matches!(kind, SubBandKind::HighLow | SubBandKind::HighHigh));
    let yb = u64::from(matches!(kind, SubBandKind::LowHigh | SubBandKind::HighHigh));
    let num_x = (1_u64 << (decomp_level - 1)) * xb;
    let num_y = (1_u64 << (decomp_level - 1)) * yb;
    let denom = 1_u64 << decomp_level;
    Rect32 {
        x0: (u64::from(tc_rect.x0).saturating_sub(num_x).div_ceil(denom)) as u32,
        y0: (u64::from(tc_rect.y0).saturating_sub(num_y).div_ceil(denom)) as u32,
        x1: (u64::from(tc_rect.x1).saturating_sub(num_x).div_ceil(denom)) as u32,
        y1: (u64::from(tc_rect.y1).saturating_sub(num_y).div_ceil(denom)) as u32,
    }
}

fn build_precincts<'a>(
    res: u8,
    r_rect: Rect32,
    sb_rect: Rect32,
    (ppx, ppy): (u8, u8),
    (num_px, num_py): (u32, u32),
    (xcb, ycb): (u8, u8),
) -> Vec<PrecinctState<'a>> {
    if num_px == 0 || num_py == 0 {
        return Vec::new();
    }
    let sub_ppx = if res == 0 { ppx } else { ppx - 1 };
    let sub_ppy = if res == 0 { ppy } else { ppy - 1 };
    let pw = 1_u32 << sub_ppx;
    let ph = 1_u32 << sub_ppy;
    let px_origin = (r_rect.x0 >> ppx) << sub_ppx;
    let py_origin = (r_rect.y0 >> ppy) << sub_ppy;
    let cb_w = 1_u32 << xcb.min(sub_ppx);
    let cb_h = 1_u32 << ycb.min(sub_ppy);

    let mut precincts = Vec::with_capacity((num_px * num_py) as usize);
    for py in 0..num_py {
        let p_y0 = py_origin.saturating_add(py.saturating_mul(ph));
        let p_y1 = p_y0.saturating_add(ph);
        for px in 0..num_px {
            let p_x0 = px_origin.saturating_add(px.saturating_mul(pw));
            let p_x1 = p_x0.saturating_add(pw);
            let area = Rect32 {
                x0: p_x0,
                y0: p_y0,
                x1: p_x1,
                y1: p_y1,
            }
            .intersect(sb_rect);
            if area.is_empty() {
                precincts.push(PrecinctState {
                    inclusion: TagTree::new(0, 0),
                    zero_planes: TagTree::new(0, 0),
                    blocks: Vec::new(),
                });
                continue;
            }
            let cbx0 = area.x0 / cb_w;
            let cbx1 = area.x1.div_ceil(cb_w);
            let cby0 = area.y0 / cb_h;
            let cby1 = area.y1.div_ceil(cb_h);
            let nx = (cbx1 - cbx0) as usize;
            let ny = (cby1 - cby0) as usize;
            let mut blocks = Vec::with_capacity(nx * ny);
            for (yi, cby) in (cby0..cby1).enumerate() {
                for (xi, cbx) in (cbx0..cbx1).enumerate() {
                    let cb_rect = Rect32 {
                        x0: cbx.saturating_mul(cb_w),
                        y0: cby.saturating_mul(cb_h),
                        x1: cbx.saturating_add(1).saturating_mul(cb_w),
                        y1: cby.saturating_add(1).saturating_mul(cb_h),
                    }
                    .intersect(area);
                    blocks.push(CodeBlockState {
                        rect: cb_rect,
                        x_idx: xi,
                        y_idx: yi,
                        included: false,
                        missing_planes: 0,
                        l_block: 3,
                        total_passes: 0,
                        non_empty_layers: 0,
                        pending: Vec::new(),
                        segments: Vec::new(),
                    });
                }
            }
            precincts.push(PrecinctState {
                inclusion: TagTree::new(nx, ny),
                zero_planes: TagTree::new(nx, ny),
                blocks,
            });
        }
    }
    precincts
}

fn parse_packet_header(
    hdr: &mut StuffedBits<'_>,
    layer: u16,
    prec_idx: usize,
    coding: &CodingParams,
    subbands: &mut [SubBandState<'_>],
) -> Option<()> {
    const MAX_PASSES: u8 = 1 + 3 * (MAX_BITPLANES - 1);
    for sb in subbands {
        let prec = sb.precincts.get_mut(prec_idx)?;
        for cb in &mut prec.blocks {
            let included = if cb.included {
                hdr.read_bit()? == 1
            } else {
                prec.inclusion
                    .read(cb.x_idx, cb.y_idx, u32::from(layer) + 1, hdr)?
                    <= u32::from(layer)
            };
            if !included {
                continue;
            }
            if !cb.included {
                cb.missing_planes = prec.zero_planes.read(cb.x_idx, cb.y_idx, u32::MAX, hdr)? as u8;
                cb.included = true;
            }
            let added_passes = read_coding_passes(hdr)?;
            while hdr.read_bit()? == 1 {
                cb.l_block = cb.l_block.checked_add(1)?;
            }
            let prev = cb.total_passes;
            let next = prev.checked_add(added_passes)?;
            if next > MAX_PASSES {
                return None;
            }
            let seg_of = |pass_idx: u8| -> u8 {
                if coding.cb_style.term_all {
                    pass_idx
                } else if coding.cb_style.bypass {
                    if pass_idx < 10 {
                        0
                    } else {
                        1 + 2 * ((pass_idx - 10) / 3) + u8::from((pass_idx - 10) % 3 == 2)
                    }
                } else {
                    cb.non_empty_layers
                }
            };
            let mut cur_seg = seg_of(prev);
            let mut seg_passes = 0_u8;
            for p in prev..next {
                let s = seg_of(p);
                if s != cur_seg {
                    let len_bits = cb.l_block + seg_passes.ilog2();
                    if len_bits > 31 {
                        return None;
                    }
                    let byte_len = hdr.read_bits(len_bits as u8)? as usize;
                    cb.pending.push((cur_seg, seg_passes, byte_len));
                    cur_seg = s;
                    seg_passes = 1;
                } else {
                    seg_passes += 1;
                }
            }
            if seg_passes > 0 {
                let len_bits = cb.l_block + seg_passes.ilog2();
                if len_bits > 31 {
                    return None;
                }
                let byte_len = hdr.read_bits(len_bits as u8)? as usize;
                cb.pending.push((cur_seg, seg_passes, byte_len));
            }
            cb.total_passes = next;
            cb.non_empty_layers = cb.non_empty_layers.saturating_add(1);
        }
    }
    Some(())
}

fn read_coding_passes(hdr: &mut StuffedBits<'_>) -> Option<u8> {
    if hdr.peek_bits(1) == Some(0) {
        hdr.read_bit()?;
        Some(1)
    } else if hdr.peek_bits(2) == Some(0b10) {
        hdr.read_bits(2)?;
        Some(2)
    } else if let Some(v @ 0b1100..=0b1110) = hdr.peek_bits(4) {
        hdr.read_bits(4)?;
        Some((3 + (v - 0b1100)) as u8)
    } else if hdr.peek_bits(9) == Some(0x1ff) {
        hdr.read_bits(9)?;
        Some((37 + hdr.read_bits(7)?) as u8)
    } else if hdr.peek_bits(4) == Some(0b1111) {
        hdr.read_bits(4)?;
        Some((6 + hdr.read_bits(5)?) as u8)
    } else {
        None
    }
}

fn build_progression_packets(
    tile: &TileState<'_>,
    comp_res: &[Vec<ResolutionGeom>],
) -> Vec<(u16, u8, usize, usize)> {
    let max_res = comp_res.iter().map(Vec::len).max().unwrap_or(0) as u8;
    let num_comps = tile.components.len() as u16;
    let volumes: Vec<PocVolume> = if tile.poc.is_empty() {
        vec![PocVolume {
            res_start: 0,
            comp_start: 0,
            layer_end: tile.num_layers,
            res_end: max_res,
            comp_end: num_comps,
            progression: tile.progression,
        }]
    } else {
        tile.poc.clone()
    };

    let mut seen: Vec<Vec<Vec<Vec<bool>>>> = comp_res
        .iter()
        .map(|res_list| {
            res_list
                .iter()
                .map(|rg| {
                    let np = (rg.num_px * rg.num_py) as usize;
                    vec![vec![false; np]; usize::from(tile.num_layers)]
                })
                .collect()
        })
        .collect();

    let mut out = Vec::new();
    let mut emit = |layer: u16, res: u8, comp: usize, prec: usize| {
        if let Some(flag) = seen
            .get_mut(comp)
            .and_then(|r| r.get_mut(usize::from(res)))
            .and_then(|l| l.get_mut(usize::from(layer)))
            .and_then(|p| p.get_mut(prec))
            && !*flag
        {
            *flag = true;
            out.push((layer, res, comp, prec));
        }
    };

    for vol in volumes {
        let r_start = vol.res_start;
        let r_end = vol.res_end.min(max_res);
        let c_start = usize::from(vol.comp_start).min(comp_res.len());
        let c_end = usize::from(vol.comp_end).min(comp_res.len());
        let l_end = vol.layer_end.min(tile.num_layers);

        match vol.progression {
            Progression::Lrcp => {
                for l in 0..l_end {
                    for r in r_start..r_end {
                        for (c, res_list) in comp_res.iter().enumerate().take(c_end).skip(c_start) {
                            if let Some(rg) = res_list.get(usize::from(r)) {
                                for p in 0..(rg.num_px * rg.num_py) as usize {
                                    emit(l, r, c, p);
                                }
                            }
                        }
                    }
                }
            }
            Progression::Rlcp => {
                for r in r_start..r_end {
                    for l in 0..l_end {
                        for (c, res_list) in comp_res.iter().enumerate().take(c_end).skip(c_start) {
                            if let Some(rg) = res_list.get(usize::from(r)) {
                                for p in 0..(rg.num_px * rg.num_py) as usize {
                                    emit(l, r, c, p);
                                }
                            }
                        }
                    }
                }
            }
            Progression::Rpcl => {
                for r in r_start..r_end {
                    let (dx_min, dy_min) = min_grid_steps(tile, comp_res, c_start..c_end, r..r + 1);
                    for_grid_positions(tile.rect, (dx_min, dy_min), |x, y| {
                        for (c, res_list) in comp_res.iter().enumerate().take(c_end).skip(c_start) {
                            if let Some(p) = precinct_at(tile, res_list, c, r, x, y) {
                                for l in 0..l_end {
                                    emit(l, r, c, p);
                                }
                            }
                        }
                    });
                }
            }
            Progression::Pcrl => {
                let (dx_min, dy_min) =
                    min_grid_steps(tile, comp_res, c_start..c_end, r_start..r_end);
                for_grid_positions(tile.rect, (dx_min, dy_min), |x, y| {
                    for (c, res_list) in comp_res.iter().enumerate().take(c_end).skip(c_start) {
                        for r in r_start..r_end {
                            if let Some(p) = precinct_at(tile, res_list, c, r, x, y) {
                                for l in 0..l_end {
                                    emit(l, r, c, p);
                                }
                            }
                        }
                    }
                });
            }
            Progression::Cprl => {
                for c in c_start..c_end {
                    let (dx_min, dy_min) = min_grid_steps(tile, comp_res, c..c + 1, r_start..r_end);
                    for_grid_positions(tile.rect, (dx_min, dy_min), |x, y| {
                        for r in r_start..r_end {
                            if let Some(p) = precinct_at(tile, &comp_res[c], c, r, x, y) {
                                for l in 0..l_end {
                                    emit(l, r, c, p);
                                }
                            }
                        }
                    });
                }
            }
        }
    }
    out
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

fn min_grid_steps(
    tile: &TileState<'_>,
    comp_res: &[Vec<ResolutionGeom>],
    comps: Range<usize>,
    res_range: Range<u8>,
) -> (u64, u64) {
    let mut step_x_gcd = 0_u64;
    let mut step_y_gcd = 0_u64;
    let fallback_x = u64::from(tile.rect.width()).max(1);
    let fallback_y = u64::from(tile.rect.height()).max(1);
    for c in comps {
        let comp = &tile.components[c];
        let nl = comp.coding.decomp_levels;
        for r in res_range.clone() {
            let Some(rg) = comp_res[c].get(usize::from(r)) else {
                continue;
            };
            if rg.num_px == 0 || rg.num_py == 0 {
                continue;
            }
            let shift_x = u32::from(rg.ppx) + u32::from(nl - r);
            let shift_y = u32::from(rg.ppy) + u32::from(nl - r);
            let step_x = 1_u64
                .checked_shl(shift_x)
                .and_then(|s| s.checked_mul(u64::from(comp.siz.dx)))
                .unwrap_or(fallback_x);
            step_x_gcd = if step_x_gcd == 0 {
                step_x
            } else {
                gcd_u64(step_x_gcd, step_x)
            };
            let step_y = 1_u64
                .checked_shl(shift_y)
                .and_then(|s| s.checked_mul(u64::from(comp.siz.dy)))
                .unwrap_or(fallback_y);
            step_y_gcd = if step_y_gcd == 0 {
                step_y
            } else {
                gcd_u64(step_y_gcd, step_y)
            };
        }
    }
    let step_x = if step_x_gcd == 0 {
        fallback_x
    } else {
        step_x_gcd
    };
    let step_y = if step_y_gcd == 0 {
        fallback_y
    } else {
        step_y_gcd
    };
    (step_x.max(1), step_y.max(1))
}

fn for_grid_positions(rect: Rect32, (step_x, step_y): (u64, u64), mut f: impl FnMut(u32, u32)) {
    if rect.is_empty() {
        return;
    }
    let x1 = u64::from(rect.x1);
    let y1 = u64::from(rect.y1);
    let mut y = u64::from(rect.y0);
    while y < y1 {
        let mut x = u64::from(rect.x0);
        while x < x1 {
            f(x as u32, y as u32);
            let next_x = ((x / step_x) + 1).saturating_mul(step_x);
            x = if next_x > x { next_x } else { break };
        }
        let next_y = ((y / step_y) + 1).saturating_mul(step_y);
        y = if next_y > y { next_y } else { break };
    }
}

fn precinct_at(
    tile: &TileState<'_>,
    res_list: &[ResolutionGeom],
    comp_idx: usize,
    res: u8,
    x: u32,
    y: u32,
) -> Option<usize> {
    let rg = res_list.get(usize::from(res))?;
    if rg.num_px == 0 || rg.num_py == 0 {
        return None;
    }
    let comp = &tile.components[comp_idx];
    let nl_minus_r = u32::from(comp.coding.decomp_levels - res);
    let r_scale = 1_u64 << nl_minus_r;
    let step_x = u64::from(comp.siz.dx) * (1_u64 << (u32::from(rg.ppx) + nl_minus_r));
    let step_y = u64::from(comp.siz.dy) * (1_u64 << (u32::from(rg.ppy) + nl_minus_r));
    let hit_x = u64::from(x).is_multiple_of(step_x)
        || (x == tile.rect.x0
            && !(u64::from(rg.rect.x0) * r_scale)
                .is_multiple_of(1_u64 << (u32::from(rg.ppx) + nl_minus_r)));
    let hit_y = u64::from(y).is_multiple_of(step_y)
        || (y == tile.rect.y0
            && !(u64::from(rg.rect.y0) * r_scale)
                .is_multiple_of(1_u64 << (u32::from(rg.ppy) + nl_minus_r)));
    if !hit_x || !hit_y {
        return None;
    }
    let trx = (u64::from(x).div_ceil(u64::from(comp.siz.dx) * r_scale)) as u32;
    let try_pos = (u64::from(y).div_ceil(u64::from(comp.siz.dy) * r_scale)) as u32;
    let px = (trx >> rg.ppx).checked_sub(rg.rect.x0 >> rg.ppx)?;
    let py = (try_pos >> rg.ppy).checked_sub(rg.rect.y0 >> rg.ppy)?;
    if px < rg.num_px && py < rg.num_py {
        Some((py * rg.num_px + px) as usize)
    } else {
        None
    }
}

/// Scratch buffers reused across all code-blocks decoded within a tile.
#[derive(Default)]
struct CbScratch {
    vals: Vec<i32>,
    lowest: Vec<u8>,
    tier1: Tier1Scratch,
}

fn reconstruct_component_int<T: RevSample>(
    comp: &TileComponentCfg,
    resolutions: &[ResolutionGeom],
    subbands: &[SubBandState<'_>],
    max_res: u8,
    scratch: &mut CbScratch,
) -> Result<(Vec<T>, Rect32), CodecError> {
    let ll_sb = &subbands[resolutions[0].subbands.start];
    let mut cur = decode_subband_int::<T>(comp, ll_sb, scratch)?;
    let mut cur_rect = resolutions[0].rect;

    for rg in &resolutions[1..=usize::from(max_res)] {
        let sbs = &subbands[rg.subbands.clone()];
        let hl = decode_subband_int::<T>(comp, &sbs[0], scratch)?;
        let lh = decode_subband_int::<T>(comp, &sbs[1], scratch)?;
        let hh = decode_subband_int::<T>(comp, &sbs[2], scratch)?;
        cur = idwt_2d_53_int(&cur, &hl, &lh, &hh, rg.rect);
        cur_rect = rg.rect;
    }
    Ok((cur, cur_rect))
}

fn decode_subband_int<T: RevSample>(
    comp: &TileComponentCfg,
    sb: &SubBandState<'_>,
    scratch: &mut CbScratch,
) -> Result<Vec<T>, CodecError> {
    let w = sb.rect.width() as usize;
    let h = sb.rect.height() as usize;
    let mut out = vec![T::default(); w * h];
    if w == 0 || h == 0 {
        return Ok(out);
    }
    let (exp, _) = comp
        .quant
        .exponent_mantissa(sb.kind, sb.res, comp.coding.decomp_levels)
        .ok_or(CORRUPT)?;
    let total_bp = u16::from(comp.quant.guard_bits)
        .checked_add(exp)
        .and_then(|v| v.checked_sub(1))
        .ok_or(CORRUPT)?;
    if total_bp > u16::from(MAX_BITPLANES) {
        return Err(CORRUPT);
    }
    let roi = comp.roi_shift;
    let effective_bp = (total_bp as u8).saturating_add(roi).min(MAX_BITPLANES);

    for prec in &sb.precincts {
        for cb in &prec.blocks {
            if cb.segments.is_empty() || cb.rect.is_empty() {
                continue;
            }
            let cb_w = cb.rect.width() as usize;
            let cb_h = cb.rect.height() as usize;
            scratch.vals.resize(cb_w * cb_h, 0);
            scratch.lowest.resize(cb_w * cb_h, 0);
            decode_code_block(
                cb_w,
                cb_h,
                sb.kind,
                effective_bp,
                cb.missing_planes,
                comp.coding.cb_style,
                &cb.segments,
                &mut scratch.tier1,
                &mut scratch.vals,
                &mut scratch.lowest,
            );
            let x_off = (cb.rect.x0 - sb.rect.x0) as usize;
            let y_off = (cb.rect.y0 - sb.rect.y0) as usize;
            for y in 0..cb_h {
                let dst_row = &mut out[(y_off + y) * w + x_off..(y_off + y) * w + x_off + cb_w];
                let src_row = &scratch.vals[y * cb_w..(y + 1) * cb_w];
                let low_row = &scratch.lowest[y * cb_w..(y + 1) * cb_w];
                for ((dst, &val), &low) in dst_row.iter_mut().zip(src_row).zip(low_row) {
                    if val == 0 {
                        continue;
                    }
                    let mut mag = i64::from(val.unsigned_abs());
                    if low > 0 {
                        mag |= 1_i64 << (low - 1);
                    }
                    if roi > 0 && mag >= (1_i64 << total_bp) {
                        mag >>= roi;
                    }
                    *dst = T::from_i64(if val < 0 { -mag } else { mag });
                }
            }
        }
    }
    Ok(out)
}

fn reconstruct_component_float(
    comp: &TileComponentCfg,
    resolutions: &[ResolutionGeom],
    subbands: &[SubBandState<'_>],
    max_res: u8,
    scratch: &mut CbScratch,
) -> Result<(Vec<f32>, Rect32), CodecError> {
    let ll_sb = &subbands[resolutions[0].subbands.start];
    let mut cur = decode_subband_float(comp, ll_sb, scratch)?;
    let mut cur_rect = resolutions[0].rect;

    for rg in &resolutions[1..=usize::from(max_res)] {
        let sbs = &subbands[rg.subbands.clone()];
        let hl = decode_subband_float(comp, &sbs[0], scratch)?;
        let lh = decode_subband_float(comp, &sbs[1], scratch)?;
        let hh = decode_subband_float(comp, &sbs[2], scratch)?;
        cur = idwt_2d_float(&cur, &hl, &lh, &hh, rg.rect, comp.coding.wavelet);
        cur_rect = rg.rect;
    }
    Ok((cur, cur_rect))
}

fn decode_subband_float(
    comp: &TileComponentCfg,
    sb: &SubBandState<'_>,
    scratch: &mut CbScratch,
) -> Result<Vec<f32>, CodecError> {
    let w = sb.rect.width() as usize;
    let h = sb.rect.height() as usize;
    let mut out = vec![0.0_f32; w * h];
    if w == 0 || h == 0 {
        return Ok(out);
    }
    let (exp, mantissa) = comp
        .quant
        .exponent_mantissa(sb.kind, sb.res, comp.coding.decomp_levels)
        .ok_or(CORRUPT)?;
    let total_bp = u16::from(comp.quant.guard_bits)
        .checked_add(exp)
        .and_then(|v| v.checked_sub(1))
        .ok_or(CORRUPT)?;
    if total_bp > u16::from(MAX_BITPLANES) {
        return Err(CORRUPT);
    }
    let step = if comp.quant.style == QuantStyle::None {
        1.0_f32
    } else {
        let gain: i32 = match sb.kind {
            SubBandKind::LowLow => 0,
            SubBandKind::HighLow | SubBandKind::LowHigh => 1,
            SubBandKind::HighHigh => 2,
        };
        let rb = i32::from(comp.siz.precision) + gain;
        2.0_f32.powi(rb - i32::from(exp)) * (1.0 + f32::from(mantissa) / 2048.0)
    };
    let quantized = comp.quant.style != QuantStyle::None;
    let roi = comp.roi_shift;
    let effective_bp = (total_bp as u8).saturating_add(roi).min(MAX_BITPLANES);

    for prec in &sb.precincts {
        for cb in &prec.blocks {
            if cb.segments.is_empty() || cb.rect.is_empty() {
                continue;
            }
            let cb_w = cb.rect.width() as usize;
            let cb_h = cb.rect.height() as usize;
            scratch.vals.resize(cb_w * cb_h, 0);
            scratch.lowest.resize(cb_w * cb_h, 0);
            decode_code_block(
                cb_w,
                cb_h,
                sb.kind,
                effective_bp,
                cb.missing_planes,
                comp.coding.cb_style,
                &cb.segments,
                &mut scratch.tier1,
                &mut scratch.vals,
                &mut scratch.lowest,
            );
            let x_off = (cb.rect.x0 - sb.rect.x0) as usize;
            let y_off = (cb.rect.y0 - sb.rect.y0) as usize;
            for y in 0..cb_h {
                let dst_row = &mut out[(y_off + y) * w + x_off..(y_off + y) * w + x_off + cb_w];
                let src_row = &scratch.vals[y * cb_w..(y + 1) * cb_w];
                let low_row = &scratch.lowest[y * cb_w..(y + 1) * cb_w];
                for ((dst, &val), &low) in dst_row.iter_mut().zip(src_row).zip(low_row) {
                    if val == 0 {
                        continue;
                    }
                    let mut mag = val.unsigned_abs() as f32;
                    if quantized || low > 0 {
                        mag += 0.5 * (1_u32 << low) as f32;
                    }
                    if roi > 0 && mag >= (1_u64 << total_bp) as f32 {
                        mag /= (1_u32 << roi) as f32;
                    }
                    let scaled = mag * step;
                    *dst = if val < 0 { -scaled } else { scaled };
                }
            }
        }
    }
    Ok(out)
}

fn interleave_2d<T: Copy + Default>(
    ll: &[T],
    hl: &[T],
    lh: &[T],
    hh: &[T],
    rect: Rect32,
) -> Vec<T> {
    let w = rect.width() as usize;
    let h = rect.height() as usize;
    let mut out = vec![T::default(); w * h];
    if w == 0 || h == 0 {
        return out;
    }
    let u0 = rect.x0;
    let u1 = rect.x1;
    let v0 = rect.y0;
    let v1 = rect.y1;
    let num_u_low = (u1.div_ceil(2) - u0.div_ceil(2)) as usize;
    let num_u_high = (u1 / 2 - u0 / 2) as usize;
    let num_v_low = (v1.div_ceil(2) - v0.div_ceil(2)) as usize;
    let num_v_high = (v1 / 2 - v0 / 2) as usize;

    let (first_w, second_w, first_even, second_even, first_odd, second_odd) =
        if u0.is_multiple_of(2) {
            (num_u_low, num_u_high, ll, hl, lh, hh)
        } else {
            (num_u_high, num_u_low, hl, ll, hh, lh)
        };
    let even_row_start = (v0 & 1) as usize;
    let odd_row_start = 1 - even_row_start;

    for r in 0..num_v_low {
        let out_y = even_row_start + r * 2;
        if out_y >= h {
            break;
        }
        interleave_line(
            &first_even[r * first_w..(r + 1) * first_w],
            &second_even[r * second_w..(r + 1) * second_w],
            &mut out[out_y * w..(out_y + 1) * w],
        );
    }
    for r in 0..num_v_high {
        let out_y = odd_row_start + r * 2;
        if out_y >= h {
            break;
        }
        interleave_line(
            &first_odd[r * first_w..(r + 1) * first_w],
            &second_odd[r * second_w..(r + 1) * second_w],
            &mut out[out_y * w..(out_y + 1) * w],
        );
    }
    out
}

fn interleave_line<T: Copy>(first: &[T], second: &[T], out: &mut [T]) {
    let pairs = first.len().min(second.len());
    for i in 0..pairs {
        out[i * 2] = first[i];
        out[i * 2 + 1] = second[i];
    }
    if first.len() > pairs {
        out[pairs * 2] = first[pairs];
    }
}

fn mirror_left(idx: usize) -> usize {
    if idx > 0 { idx - 1 } else { 1 }
}

fn mirror_right(idx: usize, len: usize) -> usize {
    if idx + 1 < len { idx + 1 } else { len - 2 }
}

fn idwt_1d_53_int<T: RevSample>(line: &mut [T], start_coord: u32) {
    let len = line.len();
    if len == 0 {
        return;
    }
    if len == 1 {
        if !start_coord.is_multiple_of(2) {
            line[0] = T::from_i64(line[0].to_i64() >> 1);
        }
        return;
    }
    let first_even = (start_coord & 1) as usize;
    let first_odd = 1 - first_even;
    for i in (first_even..len).step_by(2) {
        let left = line[mirror_left(i)].to_i64();
        let right = line[mirror_right(i, len)].to_i64();
        line[i] = T::from_i64(line[i].to_i64() - ((left + right + 2) >> 2));
    }
    for i in (first_odd..len).step_by(2) {
        let left = line[mirror_left(i)].to_i64();
        let right = line[mirror_right(i, len)].to_i64();
        line[i] = T::from_i64(line[i].to_i64() + ((left + right) >> 1));
    }
}

fn idwt_1d_53_int_8<T: RevSample>(strip: &mut [[T; 8]], start_coord: u32) {
    let len = strip.len();
    let first_even = (start_coord & 1) as usize;
    let first_odd = 1 - first_even;
    for i in (first_even..len).step_by(2) {
        let left = strip[mirror_left(i)];
        let right = strip[mirror_right(i, len)];
        let cur = &mut strip[i];
        for k in 0..8 {
            cur[k] =
                T::from_i64(cur[k].to_i64() - ((left[k].to_i64() + right[k].to_i64() + 2) >> 2));
        }
    }
    for i in (first_odd..len).step_by(2) {
        let left = strip[mirror_left(i)];
        let right = strip[mirror_right(i, len)];
        let cur = &mut strip[i];
        for k in 0..8 {
            cur[k] = T::from_i64(cur[k].to_i64() + ((left[k].to_i64() + right[k].to_i64()) >> 1));
        }
    }
}

fn idwt_2d_53_int<T: RevSample>(ll: &[T], hl: &[T], lh: &[T], hh: &[T], rect: Rect32) -> Vec<T> {
    let w = rect.width() as usize;
    let h = rect.height() as usize;
    let mut buf = interleave_2d(ll, hl, lh, hh, rect);
    if w == 0 || h == 0 {
        return buf;
    }
    for row in buf.chunks_exact_mut(w) {
        idwt_1d_53_int(row, rect.x0);
    }
    if h == 1 {
        if !rect.y0.is_multiple_of(2) {
            for val in &mut buf {
                *val = T::from_i64(val.to_i64() >> 1);
            }
        }
        return buf;
    }
    let chunks = w / 8;
    if chunks > 0 {
        let mut strip = vec![[T::default(); 8]; h];
        for chunk in 0..chunks {
            let x = chunk * 8;
            for (y, slot) in strip.iter_mut().enumerate() {
                slot.copy_from_slice(&buf[y * w + x..y * w + x + 8]);
            }
            idwt_1d_53_int_8(&mut strip, rect.y0);
            for (y, row) in strip.iter().enumerate() {
                buf[y * w + x..y * w + x + 8].copy_from_slice(row);
            }
        }
    }
    let rem_start = chunks * 8;
    if rem_start < w {
        let mut col = vec![T::default(); h];
        for x in rem_start..w {
            for (y, slot) in col.iter_mut().enumerate() {
                *slot = buf[y * w + x];
            }
            idwt_1d_53_int(&mut col, rect.y0);
            for (y, &val) in col.iter().enumerate() {
                buf[y * w + x] = val;
            }
        }
    }
    buf
}

fn idwt_1d_float_8(strip: &mut [[f32; 8]], start_coord: u32, wavelet: Wavelet) {
    let len = strip.len();
    let first_even = (start_coord & 1) as usize;
    let first_odd = 1 - first_even;
    match wavelet {
        Wavelet::Reversible53 => {
            for i in (first_even..len).step_by(2) {
                let left = strip[mirror_left(i)];
                let right = strip[mirror_right(i, len)];
                let cur = &mut strip[i];
                for k in 0..8 {
                    cur[k] -= ((left[k] + right[k] + 2.0) * 0.25).floor();
                }
            }
            for i in (first_odd..len).step_by(2) {
                let left = strip[mirror_left(i)];
                let right = strip[mirror_right(i, len)];
                let cur = &mut strip[i];
                for k in 0..8 {
                    cur[k] += ((left[k] + right[k]) * 0.5).floor();
                }
            }
        }
        Wavelet::Irreversible97 => {
            const NEG_ALPHA: f32 = 1.586_134_3;
            const NEG_BETA: f32 = 0.052_980_117;
            const NEG_GAMMA: f32 = -0.882_911_1;
            const NEG_DELTA: f32 = -0.443_506_87;
            const KAPPA: f32 = 1.230_174_1;
            const INV_KAPPA: f32 = 1.0 / KAPPA;

            let (k0, k1) = if first_even == 0 {
                (KAPPA, INV_KAPPA)
            } else {
                (INV_KAPPA, KAPPA)
            };
            for (idx, row) in strip.iter_mut().enumerate() {
                let scale = if idx.is_multiple_of(2) { k0 } else { k1 };
                for val in row.iter_mut() {
                    *val *= scale;
                }
            }
            for (start, factor) in [
                (first_even, NEG_DELTA),
                (first_odd, NEG_GAMMA),
                (first_even, NEG_BETA),
                (first_odd, NEG_ALPHA),
            ] {
                for i in (start..len).step_by(2) {
                    let left = strip[mirror_left(i)];
                    let right = strip[mirror_right(i, len)];
                    let cur = &mut strip[i];
                    for k in 0..8 {
                        cur[k] += factor * (left[k] + right[k]);
                    }
                }
            }
        }
    }
}

fn idwt_1d_float(line: &mut [f32], start_coord: u32, wavelet: Wavelet) {
    let len = line.len();
    if len == 0 {
        return;
    }
    if len == 1 {
        if !start_coord.is_multiple_of(2) {
            line[0] *= 0.5;
        }
        return;
    }
    let first_even = (start_coord & 1) as usize;
    let first_odd = 1 - first_even;
    match wavelet {
        Wavelet::Reversible53 => {
            for i in (first_even..len).step_by(2) {
                let left = line[mirror_left(i)];
                let right = line[mirror_right(i, len)];
                line[i] -= ((left + right + 2.0) * 0.25).floor();
            }
            for i in (first_odd..len).step_by(2) {
                let left = line[mirror_left(i)];
                let right = line[mirror_right(i, len)];
                line[i] += ((left + right) * 0.5).floor();
            }
        }
        Wavelet::Irreversible97 => {
            const NEG_ALPHA: f32 = 1.586_134_3;
            const NEG_BETA: f32 = 0.052_980_117;
            const NEG_GAMMA: f32 = -0.882_911_1;
            const NEG_DELTA: f32 = -0.443_506_87;
            const KAPPA: f32 = 1.230_174_1;
            const INV_KAPPA: f32 = 1.0 / KAPPA;

            let (k0, k1) = if first_even == 0 {
                (KAPPA, INV_KAPPA)
            } else {
                (INV_KAPPA, KAPPA)
            };
            for (idx, val) in line.iter_mut().enumerate() {
                *val *= if idx.is_multiple_of(2) { k0 } else { k1 };
            }
            for (start, factor) in [
                (first_even, NEG_DELTA),
                (first_odd, NEG_GAMMA),
                (first_even, NEG_BETA),
                (first_odd, NEG_ALPHA),
            ] {
                for i in (start..len).step_by(2) {
                    let left = line[mirror_left(i)];
                    let right = line[mirror_right(i, len)];
                    line[i] += factor * (left + right);
                }
            }
        }
    }
}

fn idwt_2d_float(
    ll: &[f32],
    hl: &[f32],
    lh: &[f32],
    hh: &[f32],
    rect: Rect32,
    wavelet: Wavelet,
) -> Vec<f32> {
    let w = rect.width() as usize;
    let h = rect.height() as usize;
    let mut buf = interleave_2d(ll, hl, lh, hh, rect);
    if w == 0 || h == 0 {
        return buf;
    }
    for row in buf.chunks_exact_mut(w) {
        idwt_1d_float(row, rect.x0, wavelet);
    }
    if h == 1 {
        if !rect.y0.is_multiple_of(2) {
            for val in &mut buf {
                *val *= 0.5;
            }
        }
        return buf;
    }
    let chunks = w / 8;
    if chunks > 0 {
        let mut strip = vec![[0.0_f32; 8]; h];
        for chunk in 0..chunks {
            let x = chunk * 8;
            for (y, slot) in strip.iter_mut().enumerate() {
                slot.copy_from_slice(&buf[y * w + x..y * w + x + 8]);
            }
            idwt_1d_float_8(&mut strip, rect.y0, wavelet);
            for (y, row) in strip.iter().enumerate() {
                buf[y * w + x..y * w + x + 8].copy_from_slice(row);
            }
        }
    }
    let rem_start = chunks * 8;
    if rem_start < w {
        let mut col = vec![0.0_f32; h];
        for x in rem_start..w {
            for (y, slot) in col.iter_mut().enumerate() {
                *slot = buf[y * w + x];
            }
            idwt_1d_float(&mut col, rect.y0, wavelet);
            for (y, &val) in col.iter().enumerate() {
                buf[y * w + x] = val;
            }
        }
    }
    buf
}

fn parse_siz(body: &[u8]) -> Result<SizHeader, CodecError> {
    if body.len() < 36 {
        return Err(CORRUPT);
    }
    let u32_at = |off: usize| BE.u32(body, off).ok_or(CORRUPT);
    let xsiz = u32_at(2)?;
    let ysiz = u32_at(6)?;
    let xosiz = u32_at(10)?;
    let yosiz = u32_at(14)?;
    let xtsiz = u32_at(18)?;
    let ytsiz = u32_at(22)?;
    let xtosiz = u32_at(26)?;
    let ytosiz = u32_at(30)?;
    let csiz = usize::from(BE.u16(body, 34).ok_or(CORRUPT)?);
    if csiz == 0
        || csiz > 255
        || body.len() < 36 + csiz * 3
        || xosiz >= xsiz
        || yosiz >= ysiz
        || xtsiz == 0
        || ytsiz == 0
        || xtosiz > xosiz
        || ytosiz > yosiz
        || xtosiz.checked_add(xtsiz).is_none_or(|v| v <= xosiz)
        || ytosiz.checked_add(ytsiz).is_none_or(|v| v <= yosiz)
    {
        return Err(CORRUPT);
    }
    let nx = u64::from((xsiz - xtosiz).div_ceil(xtsiz));
    let ny = u64::from((ysiz - ytosiz).div_ceil(ytsiz));
    if nx * ny > 65_535 {
        return Err(CORRUPT);
    }

    let mut components = Vec::with_capacity(csiz);
    for entry in body[36..36 + csiz * 3].as_chunks::<3>().0 {
        let ssiz = entry[0];
        let precision = (ssiz & 0x7f) + 1;
        let dx = u32::from(entry[1]);
        let dy = u32::from(entry[2]);
        if precision == 0 || precision > MAX_BITPLANES || dx == 0 || dy == 0 {
            return Err(CORRUPT);
        }
        components.push(ComponentSiz { precision, dx, dy });
    }
    Ok(SizHeader {
        xsiz,
        ysiz,
        xosiz,
        yosiz,
        xtsiz,
        ytsiz,
        xtosiz,
        ytosiz,
        components,
    })
}

fn parse_coding_params(flags: u8, body: &[u8]) -> Result<CodingParams, CodecError> {
    if body.len() < 5 {
        return Err(CORRUPT);
    }
    let decomp_levels = body[0];
    if decomp_levels > MAX_DECOMP_LEVELS {
        return Err(CORRUPT);
    }
    let cb_width_exp = body[1].checked_add(2).ok_or(CORRUPT)?;
    let cb_height_exp = body[2].checked_add(2).ok_or(CORRUPT)?;
    if cb_width_exp > 10 || cb_height_exp > 10 || cb_width_exp + cb_height_exp > 12 {
        return Err(CORRUPT);
    }
    let cb_style = CodeBlockStyle::from_u8(body[3]);
    let wavelet = match body[4] {
        0 => Wavelet::Irreversible97,
        1 => Wavelet::Reversible53,
        _ => return Err(CORRUPT),
    };
    let has_precincts = (flags & 0x01) != 0;
    let num_res = usize::from(decomp_levels) + 1;
    let mut precincts = Vec::with_capacity(num_res);
    if has_precincts {
        if body.len() < 5 + num_res {
            return Err(CORRUPT);
        }
        for &byte in &body[5..5 + num_res] {
            let ppx = byte & 0x0f;
            let ppy = byte >> 4;
            precincts.push((ppx, ppy));
        }
    } else {
        precincts.resize(num_res, (15, 15));
    }
    Ok(CodingParams {
        use_sop: (flags & 0x02) != 0,
        use_eph: (flags & 0x04) != 0,
        decomp_levels,
        cb_width_exp,
        cb_height_exp,
        cb_style,
        wavelet,
        precincts,
    })
}

fn parse_cod(body: &[u8]) -> Result<CodDefault, CodecError> {
    if body.len() < 10 {
        return Err(CORRUPT);
    }
    let flags = body[0];
    let progression = Progression::from_u8(body[1]).ok_or(CORRUPT)?;
    let num_layers = BE.u16(body, 2).ok_or(CORRUPT)?;
    if num_layers == 0 || num_layers > MAX_LAYERS {
        return Err(CORRUPT);
    }
    let mct = match body[4] {
        0 => false,
        1 => true,
        _ => return Err(CORRUPT),
    };
    let params = parse_coding_params(flags, &body[5..])?;
    Ok(CodDefault {
        progression,
        num_layers,
        mct,
        params,
    })
}

fn parse_coc(body: &[u8], num_comps: usize) -> Result<(usize, CodingParams), CodecError> {
    let (comp, off) = if num_comps < 257 {
        (usize::from(*body.first().ok_or(CORRUPT)?), 1)
    } else {
        (usize::from(BE.u16(body, 0).ok_or(CORRUPT)?), 2)
    };
    if comp >= num_comps || body.len() <= off {
        return Err(CORRUPT);
    }
    let flags = body[off];
    let params = parse_coding_params(flags, &body[off + 1..])?;
    Ok((comp, params))
}

fn parse_qcd(body: &[u8]) -> Result<QuantParams, CodecError> {
    let &sqcd = body.first().ok_or(CORRUPT)?;
    let guard_bits = sqcd >> 5;
    let style = match sqcd & 0x1f {
        0 => QuantStyle::None,
        1 => QuantStyle::ScalarDerived,
        2 => QuantStyle::ScalarExpounded,
        _ => return Err(CORRUPT),
    };
    let rest = &body[1..];
    let steps: Vec<(u16, u16)> = if style == QuantStyle::None {
        rest.iter().map(|&b| (u16::from(b >> 3), 0_u16)).collect()
    } else {
        rest.as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| {
                let val = u16::from_be_bytes(pair);
                (val >> 11, val & 0x07ff)
            })
            .collect()
    };
    if steps.is_empty() {
        return Err(CORRUPT);
    }
    Ok(QuantParams {
        style,
        guard_bits,
        steps,
    })
}

fn parse_qcc(body: &[u8], num_comps: usize) -> Result<(usize, QuantParams), CodecError> {
    let (comp, off) = if num_comps < 257 {
        (usize::from(*body.first().ok_or(CORRUPT)?), 1)
    } else {
        (usize::from(BE.u16(body, 0).ok_or(CORRUPT)?), 2)
    };
    if comp >= num_comps || body.len() <= off {
        return Err(CORRUPT);
    }
    Ok((comp, parse_qcd(&body[off..])?))
}

fn parse_rgn(body: &[u8], num_comps: usize) -> Result<(usize, u8), CodecError> {
    let (comp, off) = if num_comps < 257 {
        (usize::from(*body.first().ok_or(CORRUPT)?), 1)
    } else {
        (usize::from(BE.u16(body, 0).ok_or(CORRUPT)?), 2)
    };
    if comp >= num_comps || body.len() < off + 2 {
        return Err(CORRUPT);
    }
    if body[off] != 0 {
        return Err(CodecError::Unsupported("JPEG 2000 ROI style"));
    }
    let shift = body[off + 1];
    if shift > MAX_BITPLANES {
        return Err(CORRUPT);
    }
    Ok((comp, shift))
}

fn parse_poc(body: &[u8], num_comps: usize) -> Result<Vec<PocVolume>, CodecError> {
    let entry_len = if num_comps < 257 { 7 } else { 9 };
    if body.is_empty() || !body.len().is_multiple_of(entry_len) {
        return Err(CORRUPT);
    }
    let mut out = Vec::with_capacity(body.len() / entry_len);
    for chunk in body.chunks_exact(entry_len) {
        let (res_start, comp_start, layer_end, res_end, comp_end, prog_byte) = if entry_len == 7 {
            (
                chunk[0],
                u16::from(chunk[1]),
                u16::from_be_bytes([chunk[2], chunk[3]]),
                chunk[4],
                u16::from(chunk[5]),
                chunk[6],
            )
        } else {
            (
                chunk[0],
                u16::from_be_bytes([chunk[1], chunk[2]]),
                u16::from_be_bytes([chunk[3], chunk[4]]),
                chunk[5],
                u16::from_be_bytes([chunk[6], chunk[7]]),
                chunk[8],
            )
        };
        let progression = Progression::from_u8(prog_byte).ok_or(CORRUPT)?;
        out.push(PocVolume {
            res_start,
            comp_start,
            layer_end,
            res_end,
            comp_end,
            progression,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_grid_steps_handles_shift_32_and_above_in_u64() {
        let coding = CodingParams {
            use_sop: false,
            use_eph: false,
            decomp_levels: 20,
            cb_width_exp: 4,
            cb_height_exp: 4,
            cb_style: CodeBlockStyle::from_u8(0),
            wavelet: Wavelet::Reversible53,
            precincts: vec![(15, 15); 21],
        };
        let tile = TileState {
            rect: Rect32 {
                x0: 0,
                y0: 0,
                x1: 1_000_000,
                y1: 1_000_000,
            },
            progression: Progression::Rpcl,
            num_layers: 1,
            mct: false,
            poc: Vec::new(),
            components: vec![TileComponentCfg {
                siz: ComponentSiz {
                    precision: 8,
                    dx: 1,
                    dy: 1,
                },
                coding,
                quant: QuantParams {
                    style: QuantStyle::None,
                    guard_bits: 2,
                    steps: vec![(8, 0); 61],
                },
                roi_shift: 0,
            }],
            parts: Vec::new(),
        };
        let comp_res = vec![vec![ResolutionGeom {
            rect: Rect32 {
                x0: 0,
                y0: 0,
                x1: 1,
                y1: 1,
            },
            ppx: 15,
            ppy: 15,
            num_px: 1,
            num_py: 1,
            subbands: 0..1,
        }]];

        // shift = 15 + 20 = 35 >= 32: must compute 1_u64 << 35 instead of falling back to 1.
        let steps = min_grid_steps(&tile, &comp_res, 0..1, 0..1);
        assert_eq!(steps, (1_u64 << 35, 1_u64 << 35));

        let mut visits = 0_usize;
        for_grid_positions(tile.rect, steps, |_, _| visits += 1);
        assert_eq!(visits, 1);
    }
}
