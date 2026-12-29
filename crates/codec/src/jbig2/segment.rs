//! Segment headers and the fields that several kinds of segment share (T.88, 7.2 and 7.4).

use super::bitmap::Operator;
use super::generic::Offset;
use crate::CodecError;
use crate::bits::Bits;

const TRUNCATED: CodecError = CodecError::Corrupt("JBIG2 data ends too soon");
const BAD_HEADER: CodecError = CodecError::Corrupt("JBIG2 segment header");

/// Immediate generic region kinds that may carry an unknown (`0xFFFFFFFF`) data length (T.88,
/// 7.2.7).
const IMMEDIATE_GENERIC_REGION: u32 = 38;
const IMMEDIATE_LOSSLESS_GENERIC_REGION: u32 = 39;

/// Reads a big-endian number of 1 to 4 bytes.
pub(super) fn number(bits: &mut Bits<'_>, bytes: u32) -> Result<u32, CodecError> {
    bits.read(bytes * 8).ok_or(TRUNCATED)
}

/// Reads the positions of `N` adaptive pixels.
pub(super) fn offsets<const N: usize>(bits: &mut Bits<'_>) -> Result<[Offset; N], CodecError> {
    let mut offsets = [(0, 0); N];
    for offset in &mut offsets {
        // Signed bytes.
        let [x, y] = [number(bits, 1)?, number(bits, 1)?].map(|byte| i16::from(byte as u8 as i8));
        *offset = (x, y);
    }
    Ok(offsets)
}

#[derive(Debug, Clone)]
pub(super) struct SegmentHeader {
    pub(super) number: u32,
    pub(super) kind: u32,
    /// 0 for segments that belong to no single page.
    pub(super) page: u32,
    /// Numbers of the segments this one uses.
    pub(super) referred: Vec<u32>,
    /// Length of the data, or `None` if only the data itself shows where it ends.
    pub(super) length: Option<usize>,
}

impl SegmentHeader {
    pub(super) fn parse(bits: &mut Bits<'_>) -> Result<Self, CodecError> {
        let own_number = number(bits, 4)?;
        let flags = number(bits, 1)?;
        let count = match bits.read(3).ok_or(TRUNCATED)? {
            // The long form has a bit for each segment, and one for this segment.
            7 => {
                let count = bits.read(29).ok_or(TRUNCATED)?;
                bits.take_bytes(count as usize / 8 + 1).ok_or(TRUNCATED)?;
                count
            }
            count @ 0..=4 => {
                bits.align();
                count
            }
            _ => return Err(BAD_HEADER),
        };
        let number_bytes = match own_number {
            0..=256 => 1,
            257..=65_536 => 2,
            _ => 4,
        };
        let referred = (0..count)
            .map(|_| number(bits, number_bytes))
            .collect::<Result<Vec<_>, _>>()?;
        let page = number(bits, if flags & 0x40 == 0 { 1 } else { 4 })?;
        let length = number(bits, 4)?;
        Ok(Self {
            number: own_number,
            kind: flags & 0x3F,
            page,
            referred,
            length: (length != u32::MAX).then_some(length as usize),
        })
    }

    /// Takes the data of this segment, or what there is of it, along with whether an unknown-length
    /// generic region actually carried a trailing marker + 4-byte row count.
    pub(super) fn take_data<'a>(
        &self,
        bits: &mut Bits<'a>,
    ) -> Result<(&'a [u8], bool), CodecError> {
        let rest = bits.rest();
        let (length, has_row_count) = match self.length {
            Some(length) => (length, false),
            None if matches!(
                self.kind,
                IMMEDIATE_GENERIC_REGION | IMMEDIATE_LOSSLESS_GENERIC_REGION
            ) =>
            {
                open_length(rest)
            }
            None => return Err(BAD_HEADER),
        };
        let slice = bits.take_bytes(length.min(rest.len())).unwrap_or(rest);
        Ok((slice, has_row_count && slice.len() >= length))
    }
}

/// Finds the end of a generic region of unknown length: a marker, then the 4-byte row count.
///
/// Returns `(byte_length, has_row_count)`. When the end marker was stripped/omitted, consumes the
/// remaining bytes and reports `has_row_count == false` so compressed payload bytes are never
/// misinterpreted as a trailing row count.
fn open_length(data: &[u8]) -> (usize, bool) {
    /// Bytes before the adaptive-template offsets or MMR data: 17-byte region info + 1 flags byte.
    const HEADER: usize = 18;
    let flags = data.get(HEADER - 1).copied().unwrap_or(0);
    let uses_mmr = flags & 1 != 0;
    let marker = if uses_mmr { [0x00, 0x00] } else { [0xFF, 0xAC] };
    // Skip adaptive-template offset bytes in arithmetic generic regions (8 bytes for template 0,
    // 2 bytes for templates 1..=3) so an AT offset pair cannot falsely match `0xFF 0xAC`.
    let at_bytes = if uses_mmr {
        0
    } else if (flags >> 1) & 3 == 0 {
        8
    } else {
        2
    };
    let coded_start = HEADER + at_bytes;
    let coded = data.get(coded_start..).unwrap_or_default();
    match coded.windows(2).position(|pair| pair == marker) {
        Some(position) => {
            let end = coded_start + position + 2 + 4;
            (end, end <= data.len())
        }
        None => (data.len(), false),
    }
}

/// Where a region goes on the page (7.4.1).
#[derive(Debug, Clone, Copy)]
pub(super) struct RegionInfo {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) operator: Operator,
}

impl RegionInfo {
    pub(super) fn parse(bits: &mut Bits<'_>) -> Result<Self, CodecError> {
        Ok(Self {
            width: number(bits, 4)?,
            height: number(bits, 4)?,
            // Positions are unsigned, but no page is that large, and some encoders write
            // negative numbers.
            x: number(bits, 4)? as i32,
            y: number(bits, 4)? as i32,
            operator: Operator::from_bits(number(bits, 1)? & 7),
        })
    }
}
