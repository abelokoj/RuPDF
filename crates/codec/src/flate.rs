//! `FlateDecode` and `BrotliDecode`, both directions.

use std::cell::RefCell;

use brotli::enc::StandardAlloc;
use brotli::enc::backward_references::BrotliEncoderParams;
use brotli::{BrotliDecompressStream, BrotliResult, BrotliState};
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{
    DecompressorOxide, TINFL_LZ_DICT_SIZE, decompress, inflate_flags,
};

use crate::stream::{Engine, Status};
use crate::{CodecError, Decoded};

thread_local! {
    static FLATE_DECOMPRESSOR: RefCell<Box<DecompressorOxide>> = RefCell::new(Box::default());
}

/// Decides how to read Flate data from its first two bytes.
///
/// Returns `(bytes_to_skip, tinfl_flags, optional_warning)`. A low half of 8 names the deflate
/// method; raw deflate data does not start that way because it would mean a stored block with
/// nonzero padding.
fn inspect_header(
    first: u8,
    second: Option<u8>,
) -> Result<(usize, u32, Option<CodecError>), CodecError> {
    const DICTIONARY: u8 = 0x20;
    let word = u16::from_be_bytes([first, second.unwrap_or(0)]);
    if first & 0x0F != 8 {
        return Ok((0, 0, Some(CodecError::Corrupt("zlib header is missing"))));
    }
    if word % 31 != 0 || first >> 4 > 7 {
        return Ok((2, 0, Some(CodecError::Corrupt("zlib header is damaged"))));
    }
    if second.is_some_and(|flags| flags & DICTIONARY != 0) {
        return Err(CodecError::Unsupported("zlib preset dictionary"));
    }
    Ok((0, inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER, None))
}

/// Decodes a whole `FlateDecode` buffer without a row predictor directly into the output `Vec`,
/// reusing a thread-local `DecompressorOxide` and avoiding the 32 KiB wrapping window copy.
pub(crate) fn decode_flate_slice(input: &[u8], limit: usize) -> Decoded {
    const TOO_SHORT: CodecError = CodecError::Corrupt("deflate data ends too soon");
    let Some(&first) = input.first() else {
        return Decoded::failed(TOO_SHORT);
    };
    let (skip, header_flags, warning) = match inspect_header(first, input.get(1).copied()) {
        Ok(parsed) => parsed,
        Err(error) => return Decoded::failed(error),
    };
    let flags = header_flags | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let max_buf = limit.saturating_add(1);
    let initial = input
        .len()
        .saturating_mul(3)
        .clamp(64, 4 << 20)
        .min(max_buf);
    let mut out = vec![0_u8; initial];
    let mut rest = input.get(skip..).unwrap_or_default();
    let mut out_pos = 0_usize;

    let error = FLATE_DECOMPRESSOR.with(|cell| {
        let mut core = cell.borrow_mut();
        core.init();
        loop {
            let (status, read, written) = decompress(&mut core, rest, &mut out, out_pos, flags);
            out_pos += written;
            if out_pos > limit {
                out.truncate(limit);
                return Some(CodecError::LimitExceeded);
            }
            match status {
                TINFLStatus::Done => {
                    out.truncate(out_pos);
                    return warning;
                }
                TINFLStatus::Adler32Mismatch => {
                    out.truncate(out_pos);
                    return Some(CodecError::Corrupt("zlib checksum does not match"));
                }
                TINFLStatus::HasMoreOutput => {
                    rest = rest.get(read..).unwrap_or_default();
                    if out.len() >= max_buf {
                        out.truncate(out_pos.min(limit));
                        return Some(CodecError::LimitExceeded);
                    }
                    let next_len = out.len().saturating_mul(2).max(64).min(max_buf);
                    out.resize(next_len, 0);
                }
                TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
                    out.truncate(out_pos);
                    return Some(TOO_SHORT);
                }
                _ => {
                    out.truncate(out_pos);
                    return Some(CodecError::Corrupt("deflate data"));
                }
            }
        }
    });

    Decoded { data: out, error }
}

pub(crate) struct FlateDecoder {
    core: Box<DecompressorOxide>,
    /// Circular history buffer; its size must be a power of two.
    window: Box<[u8]>,
    position: usize,
    /// Flags for the decompressor, once the header has been examined.
    flags: Option<u32>,
    warning: Option<CodecError>,
}

impl FlateDecoder {
    pub(crate) fn new() -> Self {
        Self {
            core: Box::default(),
            window: vec![0; TINFL_LZ_DICT_SIZE].into_boxed_slice(),
            position: 0,
            flags: None,
            warning: None,
        }
    }

    fn read_header(&mut self, first: u8, second: Option<u8>) -> Result<usize, CodecError> {
        let (skip, flags, warning) = inspect_header(first, second)?;
        self.flags = Some(flags);
        self.warning = warning;
        Ok(skip)
    }
}

impl Engine for FlateDecoder {
    fn step(
        &mut self,
        input: &[u8],
        eof: bool,
        out: &mut Vec<u8>,
        target: usize,
    ) -> Result<(usize, Status), CodecError> {
        const TOO_SHORT: CodecError = CodecError::Corrupt("deflate data ends too soon");
        let mut used = 0;
        let flags = match self.flags {
            Some(flags) => flags,
            None => {
                if input.len() < 2 && !eof {
                    return Ok((0, Status::NeedInput));
                }
                let first = *input.first().ok_or(TOO_SHORT)?;
                used = self.read_header(first, input.get(1).copied())?;
                self.flags.unwrap_or(0)
            }
        };
        let flags = if eof {
            flags
        } else {
            flags | inflate_flags::TINFL_FLAG_HAS_MORE_INPUT
        };
        while out.len() < target {
            let rest = input.get(used..).unwrap_or_default();
            let (status, read, written) =
                decompress(&mut self.core, rest, &mut self.window, self.position, flags);
            used += read;
            let end = self.position + written;
            out.extend_from_slice(self.window.get(self.position..end).unwrap_or_default());
            self.position = end % self.window.len();
            match status {
                TINFLStatus::HasMoreOutput if read + written > 0 => {}
                TINFLStatus::NeedsMoreInput => return Ok((used, Status::NeedInput)),
                TINFLStatus::Done => return Ok((used, Status::Done(self.warning.take()))),
                TINFLStatus::Adler32Mismatch => {
                    let warning = CodecError::Corrupt("zlib checksum does not match");
                    return Ok((used, Status::Done(Some(warning))));
                }
                TINFLStatus::FailedCannotMakeProgress => return Err(TOO_SHORT),
                _ => return Err(CodecError::Corrupt("deflate data")),
            }
        }
        Ok((used, Status::More))
    }
}

pub(crate) struct BrotliDecoder {
    state: Box<BrotliState<StandardAlloc, StandardAlloc, StandardAlloc>>,
    total: usize,
    buffer: Box<[u8]>,
}

impl BrotliDecoder {
    pub(crate) fn new() -> Self {
        let alloc = StandardAlloc::default();
        Self {
            // Strict mode refuses the "large window" extension and its windows of up to 1 GiB.
            state: Box::new(BrotliState::new_strict(alloc, alloc, alloc)),
            total: 0,
            buffer: vec![0; 16 * 1024].into_boxed_slice(),
        }
    }
}

impl Engine for BrotliDecoder {
    fn step(
        &mut self,
        input: &[u8],
        eof: bool,
        out: &mut Vec<u8>,
        target: usize,
    ) -> Result<(usize, Status), CodecError> {
        /// The decoder hands over its output only when it runs out of input, and loses the rest
        /// on an error. Small portions keep that loss small.
        const PORTION: usize = 64;
        let mut used = 0;
        while out.len() < target {
            let portion = &input[..input.len().min(used + PORTION)];
            let mut available_in = portion.len() - used;
            let mut available_out = self.buffer.len();
            let mut written = 0;
            let result = BrotliDecompressStream(
                &mut available_in,
                &mut used,
                portion,
                &mut available_out,
                &mut written,
                &mut self.buffer,
                &mut self.total,
                &mut self.state,
            );
            out.extend_from_slice(self.buffer.get(..written).unwrap_or_default());
            match result {
                BrotliResult::ResultSuccess => return Ok((used, Status::Done(None))),
                BrotliResult::ResultFailure => return Err(CodecError::Corrupt("Brotli data")),
                BrotliResult::NeedsMoreOutput => {}
                BrotliResult::NeedsMoreInput if used < input.len() => {}
                BrotliResult::NeedsMoreInput if eof => {
                    return Err(CodecError::Corrupt("Brotli data ends too soon"));
                }
                BrotliResult::NeedsMoreInput => return Ok((used, Status::NeedInput)),
            }
        }
        Ok((used, Status::More))
    }
}

/// Compresses `data` for `FlateDecode`, in zlib format.
///
/// `level` runs from 0 (stored) through 9 to 10 (smallest and slowest); higher values count as 10.
#[must_use]
pub fn encode_flate(data: &[u8], level: u8) -> Vec<u8> {
    compress_to_vec_zlib(data, level.min(10))
}

/// Compresses `data` for `BrotliDecode`.
///
/// `quality` runs from 0 (fastest) to 11 (smallest); higher values count as 11.
#[must_use]
pub fn encode_brotli(data: &[u8], quality: u8) -> Vec<u8> {
    let params = BrotliEncoderParams {
        quality: i32::from(quality.min(11)),
        size_hint: data.len(),
        ..BrotliEncoderParams::default()
    };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut &*data, &mut out, &params)
        .expect("reading a slice and writing a Vec cannot fail");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decoded, Filter, Predictor, decode};

    /// "Hello, zlib!" in zlib format.
    const HELLO: [u8; 20] = [
        120, 156, 243, 72, 205, 201, 201, 215, 81, 168, 202, 201, 76, 82, 4, 0, 27, 101, 4, 19,
    ];

    fn flate(data: &[u8], limit: usize) -> Decoded {
        decode(data, &Filter::Flate(Predictor::default()), limit)
    }

    fn brotli(data: &[u8], limit: usize) -> Decoded {
        decode(data, &Filter::Brotli(Predictor::default()), limit)
    }

    fn noise(len: usize) -> Vec<u8> {
        let mut state = 1_u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8 & 0x1F
        };
        (0..len).map(|_| next()).collect()
    }

    #[test]
    fn zlib_known_answer() {
        let decoded = flate(&HELLO, 100);
        assert_eq!(
            (&decoded.data[..], decoded.error),
            (&b"Hello, zlib!"[..], None)
        );
    }

    #[test]
    fn missing_or_damaged_headers_and_checksums_are_only_warnings() {
        let mut bad_header = HELLO;
        bad_header[1] ^= 1;
        let mut bad_checksum = HELLO;
        bad_checksum[19] ^= 1;
        for data in [&HELLO[2..], &bad_header, &bad_checksum] {
            let decoded = flate(data, 100);
            assert_eq!(decoded.data, b"Hello, zlib!", "input {data:?}");
            assert!(matches!(decoded.error, Some(CodecError::Corrupt(_))));
        }
    }

    #[test]
    fn flate_returns_what_precedes_the_damage() {
        let data = noise(200_000);
        let encoded = encode_flate(&data, 6);
        let decoded = flate(&encoded[..encoded.len() / 2], usize::MAX);
        assert!(decoded.error.is_some());
        assert!(decoded.data.len() > 50_000 && data.starts_with(&decoded.data));
        for input in [&[0_u8; 0][..], &[0x78], &[0x78, 0x9C], &[0xFF; 50]] {
            assert!(flate(input, 100).error.is_some(), "input {input:?}");
        }
    }

    #[test]
    fn limits_apply_while_decoding() {
        let bomb = encode_flate(&vec![0; 50_000_000], 9);
        let decoded = flate(&bomb, 1000);
        assert_eq!(decoded.data.len(), 1000);
        assert_eq!(decoded.error, Some(CodecError::LimitExceeded));
        let exact = flate(&HELLO, 12);
        assert_eq!((exact.data.len(), exact.error), (12, None));
        let bomb = encode_brotli(&vec![0; 5_000_000], 5);
        assert_eq!(brotli(&bomb, 1000).error, Some(CodecError::LimitExceeded));
    }

    #[test]
    fn flate_round_trips_at_every_level() {
        let data = noise(100_000);
        for level in [0, 1, 6, 9, 255] {
            let decoded = flate(&encode_flate(&data, level), data.len());
            assert_eq!(decoded.error, None, "level {level}");
            assert!(decoded.data == data, "level {level}");
        }
        assert_eq!(flate(&encode_flate(&[], 6), 0), Decoded::default());
    }

    #[test]
    fn brotli_known_answer() {
        // Written by the reference encoder at quality 11.
        let encoded = [
            0x1b, 0x22, 0x00, 0x00, 0x9c, 0x09, 0x76, 0xcc, 0x95, 0x29, 0x35, 0x1b, 0xa4, 0xaf,
            0x85, 0x88, 0xa4, 0xde, 0x94, 0x5c, 0x5d, 0x83, 0x18, 0x41, 0xd1, 0xa9, 0x34, 0xb6,
            0x52, 0x46, 0xa0, 0xa2, 0xc4, 0x36, 0x05, 0xdf, 0x92, 0x98, 0x02,
        ];
        let decoded = brotli(&encoded, 100);
        assert_eq!(decoded.data, b"RuPDF Brotli test RuPDF Brotli test");
        assert_eq!(decoded.error, None);
    }

    #[test]
    fn brotli_round_trips_and_survives_damage() {
        let data = noise(100_000);
        let mut encoded = encode_brotli(&data, 5);
        assert!(brotli(&encoded, data.len()).data == data);
        let cut = brotli(&encoded[..encoded.len() / 2], usize::MAX);
        assert!(cut.error.is_some());
        assert!(cut.data.len() > 10_000 && data.starts_with(&cut.data));
        let middle = encoded.len() / 2;
        encoded[middle..].fill(0xFF);
        assert!(brotli(&encoded, 1 << 24).data.len() > 10_000);
        assert!(brotli(&[], 10).error.is_some());
    }
}
