//! Bitmaps coded pixel by pixel (T.88, 6.2 and 6.3).
//!
//! The probability of each pixel depends on pixels decoded before it, its *context*. A few of
//! those, the adaptive pixels, can be placed anywhere by the file.

use super::arith::{ArithmeticDecoder, Context};
use super::bitmap::{Bitmap, Budget};
use crate::CodecError;

/// Position of an adaptive pixel relative to the pixel being decoded.
pub(super) type Offset = (i16, i16);

/// Blank pixels at each side of a row buffer. No offset reaches further.
const MARGIN: usize = 256;

/// The pixels that make up a context, apart from the adaptive ones that were moved.
///
/// The context number holds the pixels of row y - 2, then of row y - 1, then those to the left,
/// with the rightmost of each in the lowest bit.
struct Template {
    /// Pixels in the row two above, and how far the last lies to the right.
    above_2: (u32, usize),
    /// Pixels in the row above, and how far the last lies to the right.
    above_1: (u32, usize),
    /// Pixels to the left.
    left: u32,
    /// Context bit and usual position of each adaptive pixel.
    adaptive: &'static [(u32, Offset)],
    /// Context that decodes whether a row equals the one above.
    typical: usize,
}

const TEMPLATES: [Template; 4] = [
    Template {
        above_2: (5, 2),
        above_1: (7, 3),
        left: 4,
        adaptive: &[(4, (3, -1)), (10, (-3, -1)), (11, (2, -2)), (15, (-2, -2))],
        typical: 0x9B25,
    },
    Template {
        above_2: (4, 2),
        above_1: (6, 3),
        left: 3,
        adaptive: &[(3, (3, -1))],
        typical: 0x0795,
    },
    Template {
        above_2: (3, 1),
        above_1: (5, 2),
        left: 2,
        adaptive: &[(2, (2, -1))],
        typical: 0x00E5,
    },
    Template {
        above_2: (0, 0),
        above_1: (6, 2),
        left: 4,
        adaptive: &[(4, (2, -1))],
        typical: 0x0195,
    },
];

/// How to decode a generic region.
#[derive(Debug, Clone)]
pub(super) struct GenericParams {
    /// 0 to 3.
    pub(super) template: u8,
    /// Whether rows can be marked as equal to the one above.
    pub(super) typical: bool,
    /// Positions of the adaptive pixels; only template 0 uses the last three.
    pub(super) adaptive: [Offset; 4],
}

impl GenericParams {
    fn template(&self) -> &'static Template {
        &TEMPLATES[usize::from(self.template % 4)]
    }

    /// Fresh contexts for this template.
    pub(super) fn contexts(&self) -> Vec<Context> {
        let template = self.template();
        vec![0; 1 << (template.above_2.0 + template.above_1.0 + template.left)]
    }
}

/// Decodes a bitmap into `bitmap`, which is white at first. Pixels black in `skip` stay white.
///
/// After an error the rows decoded before it remain. `contexts` must come from
/// [`GenericParams::contexts`] with the same template.
pub(super) fn decode_generic(
    decoder: &mut ArithmeticDecoder<'_>,
    contexts: &mut [Context],
    params: &GenericParams,
    skip: Option<&Bitmap>,
    bitmap: &mut Bitmap,
    budget: &mut Budget,
) -> Result<(), CodecError> {
    if bitmap.width() == 0 || bitmap.height() == 0 {
        return Ok(());
    }
    let template = params.template();
    let width = usize::try_from(bitmap.width()).map_err(|_| CodecError::LimitExceeded)?;
    let row_len = width
        .checked_add(2 * MARGIN)
        .ok_or(CodecError::LimitExceeded)?;
    let moved: Vec<(u32, Offset)> = template
        .adaptive
        .iter()
        .zip(params.adaptive)
        .filter(|((_, usual), actual)| usual != actual)
        .map(|(&(bit, _), actual)| (bit, actual))
        .collect();
    let row_count = 3_usize
        .checked_add(moved.len())
        .ok_or(CodecError::LimitExceeded)?;
    let buffer_bytes = row_len
        .checked_mul(row_count)
        .ok_or(CodecError::LimitExceeded)?;
    budget.use_memory(buffer_bytes)?;

    let result = (|| {
        let mut moved_rows = vec![vec![0_u8; row_len]; moved.len()];
        let fixed_mask = moved
            .iter()
            .fold(usize::MAX, |mask, &(bit, _)| mask & !(1_usize << bit));

        let mut above_2 = vec![0_u8; row_len];
        let mut above_1 = vec![0_u8; row_len];
        let mut current = vec![0_u8; row_len];
        let (count_2, right_2) = template.above_2;
        let (count_1, right_1) = template.above_1;
        let (mask_2, mask_1) = ((1_usize << count_2) - 1, (1_usize << count_1) - 1);
        let left_mask = (1_usize << template.left) - 1;

        let mut repeats = false;
        for y in 0..bitmap.height() {
            decoder.check()?;
            budget.use_work(width + 1)?;
            if params.typical {
                let context = contexts
                    .get_mut(template.typical)
                    .ok_or(CodecError::Corrupt("JBIG2 template"))?;
                repeats ^= decoder.bit(context) == 1;
                if repeats {
                    bitmap.repeat_row(y);
                    above_2.copy_from_slice(&above_1);
                    continue;
                }
            }
            for ((_, (_, dy)), row) in moved.iter().zip(&mut moved_rows) {
                if *dy < 0 {
                    bitmap.unpack(-(MARGIN as i64), i64::from(y) + i64::from(*dy), row);
                }
            }
            // The windows start with the pixels to the right that the first shift does not bring in.
            let window = |row: &[u8], right: usize| {
                let start = &row[MARGIN..MARGIN + right];
                start
                    .iter()
                    .fold(0_usize, |bits, &p| (bits << 1) | usize::from(p))
            };
            let mut bits_2 = window(&above_2, right_2);
            let mut bits_1 = window(&above_1, right_1);
            let mut left = 0_usize;
            if moved.is_empty() && skip.is_none() {
                let row_2 = &above_2[MARGIN + right_2..MARGIN + right_2 + width];
                let row_1 = &above_1[MARGIN + right_1..MARGIN + right_1 + width];
                let cur = &mut current[MARGIN..MARGIN + width];
                let left_shift = template.left;
                for ((dst, &p2), &p1) in cur.iter_mut().zip(row_2).zip(row_1) {
                    bits_2 = ((bits_2 << 1) | usize::from(p2)) & mask_2;
                    bits_1 = ((bits_1 << 1) | usize::from(p1)) & mask_1;
                    let number = (((bits_2 << count_1) | bits_1) << left_shift) | left;
                    let pixel = decoder.bit(&mut contexts[number]) as u8;
                    *dst = pixel;
                    left = ((left << 1) | usize::from(pixel)) & left_mask;
                }
            } else {
                current.fill(0);
                for x in MARGIN..MARGIN + width {
                    bits_2 = ((bits_2 << 1) | usize::from(above_2[x + right_2])) & mask_2;
                    bits_1 = ((bits_1 << 1) | usize::from(above_1[x + right_1])) & mask_1;
                    let mut pixel = 0;
                    if skip.is_none_or(|skip| skip.pixel((x - MARGIN) as i64, y.into()) == 0) {
                        let mut number = (((bits_2 << count_1) | bits_1) << template.left) | left;
                        number &= fixed_mask;
                        for ((bit, (dx, dy)), row) in moved.iter().zip(&moved_rows) {
                            let row = if *dy == 0 { &current } else { row };
                            let value = row.get(x.wrapping_add_signed((*dx).into()));
                            number |= usize::from(value.copied().unwrap_or(0)) << bit;
                        }
                        pixel = decoder.bit(&mut contexts[number]) as u8;
                    }
                    current[x] = pixel;
                    left = ((left << 1) | usize::from(pixel)) & left_mask;
                }
            }
            bitmap.pack(y, &current[MARGIN..MARGIN + width]);
            std::mem::swap(&mut above_2, &mut above_1);
            std::mem::swap(&mut above_1, &mut current);
        }
        Ok(())
    })();
    budget.release_memory(buffer_bytes);
    result
}

/// How to refine a bitmap.
#[derive(Debug, Clone)]
pub(super) struct RefinementParams {
    /// 0 or 1.
    pub(super) template: u8,
    /// Whether rows can be marked as predictable from the reference.
    pub(super) typical: bool,
    /// Positions of the adaptive pixels of template 0: one in the new bitmap, one in the reference.
    pub(super) adaptive: [Offset; 2],
}

/// Usual positions of the adaptive pixels of [`RefinementParams`].
pub(super) const REFINEMENT_OFFSETS: [Offset; 2] = [(-1, -1), (-1, -1)];

impl RefinementParams {
    /// Fresh contexts for this template.
    pub(super) fn contexts(&self) -> Vec<Context> {
        vec![0; if self.template == 0 { 1 << 13 } else { 1 << 10 }]
    }
}

/// Decodes `bitmap`, white at first, as a changed copy of `reference` moved by `shift`.
///
/// After an error the rows decoded before it remain. `contexts` must come from
/// [`RefinementParams::contexts`] with the same template.
pub(super) fn decode_refinement(
    decoder: &mut ArithmeticDecoder<'_>,
    contexts: &mut [Context],
    params: &RefinementParams,
    reference: &Bitmap,
    shift: (i32, i32),
    bitmap: &mut Bitmap,
    budget: &mut Budget,
) -> Result<(), CodecError> {
    if bitmap.width() == 0 || bitmap.height() == 0 {
        return Ok(());
    }

    /// Places in the row buffers below.
    const ABOVE: usize = 0;
    const CURRENT: usize = 1;
    const REFERENCE: usize = 2;
    const NEW_ADAPTIVE: usize = 5;
    const REFERENCE_ADAPTIVE: usize = 6;
    /// The context with only the center of the reference set.
    const PREDICTABLE: usize = 1;

    // Row buffer and horizontal offset of each context pixel. The center of the reference is
    // always in place 0, because it alone is set in the context for predictable rows.
    let [(new_dx, new_dy), (reference_dx, reference_dy)] = params.adaptive;
    let template_0: [(usize, i16); 13] = [
        (REFERENCE + 1, 0),
        (REFERENCE, 0),
        (REFERENCE, 1),
        (REFERENCE + 1, -1),
        (REFERENCE + 1, 1),
        (REFERENCE + 2, -1),
        (REFERENCE + 2, 0),
        (REFERENCE + 2, 1),
        (REFERENCE_ADAPTIVE, reference_dx),
        (if new_dy == 0 { CURRENT } else { NEW_ADAPTIVE }, new_dx),
        (ABOVE, 0),
        (ABOVE, 1),
        (CURRENT, -1),
    ];
    let template_1: [(usize, i16); 10] = [
        (REFERENCE + 1, 0),
        (REFERENCE, 0),
        (REFERENCE + 1, -1),
        (REFERENCE + 1, 1),
        (REFERENCE + 2, 0),
        (REFERENCE + 2, 1),
        (ABOVE, -1),
        (ABOVE, 0),
        (ABOVE, 1),
        (CURRENT, -1),
    ];
    let pixels = if params.template == 0 {
        &template_0[..]
    } else {
        &template_1[..]
    };

    let width = usize::try_from(bitmap.width()).map_err(|_| CodecError::LimitExceeded)?;
    let row_len = width
        .checked_add(2 * MARGIN)
        .ok_or(CodecError::LimitExceeded)?;
    let buffer_bytes = row_len.checked_mul(7).ok_or(CodecError::LimitExceeded)?;
    budget.use_memory(buffer_bytes)?;

    let result = (|| {
        let mut rows: [Vec<u8>; 7] = std::array::from_fn(|_| vec![0; row_len]);
        let reference_x = -(MARGIN as i64) - i64::from(shift.0);
        let mut predictable = false;
        for y in 0..bitmap.height() {
            decoder.check()?;
            budget.use_work((width + 1).saturating_mul(4))?;
            if params.typical {
                predictable ^= decoder.bit(&mut contexts[PREDICTABLE]) == 1;
            }
            let new_y = i64::from(y);
            let reference_y = new_y - i64::from(shift.1);
            for (row, dy) in rows[REFERENCE..].iter_mut().zip([-1, 0, 1]) {
                reference.unpack(reference_x, reference_y + dy, row);
            }
            if params.template == 0 {
                let new_y = new_y + i64::from(new_dy);
                bitmap.unpack(-(MARGIN as i64), new_y, &mut rows[NEW_ADAPTIVE]);
                let reference_y = reference_y + i64::from(reference_dy);
                reference.unpack(reference_x, reference_y, &mut rows[REFERENCE_ADAPTIVE]);
            }
            rows[CURRENT].fill(0);
            for x in MARGIN..MARGIN + width {
                let center = rows[REFERENCE + 1][x];
                let is_flat = |row: &Vec<u8>| row[x - 1..=x + 1].iter().all(|&p| p == center);
                let pixel = if predictable && rows[REFERENCE..REFERENCE + 3].iter().all(is_flat) {
                    center
                } else {
                    let number =
                        pixels
                            .iter()
                            .zip(0..)
                            .fold(0_usize, |number, (&(row, dx), bit)| {
                                let pixel = rows[row].get(x.wrapping_add_signed(dx.into()));
                                number | (usize::from(pixel.copied().unwrap_or(0)) << bit)
                            });
                    decoder.bit(&mut contexts[number]) as u8
                };
                rows[CURRENT][x] = pixel;
            }
            bitmap.pack(y, &rows[CURRENT][MARGIN..MARGIN + width]);
            rows.swap(ABOVE, CURRENT);
        }
        Ok(())
    })();
    budget.release_memory(buffer_bytes);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_width_row_buffers_respect_budget_without_oom() {
        let generic_params = GenericParams {
            template: 0,
            typical: false,
            adaptive: [(3, -1), (-3, -1), (2, -2), (-2, -2)],
        };
        let refinement_params = RefinementParams {
            template: 0,
            typical: false,
            adaptive: REFINEMENT_OFFSETS,
        };

        // width = u32::MAX, height = 0 must return immediately without allocating row buffers.
        let mut small_budget = Budget::new(1 << 20);
        let mut zero_height = small_budget
            .bitmap(u32::MAX, 0)
            .expect("zero-height bitmap fits in budget");
        let reference = small_budget
            .bitmap(1, 1)
            .expect("tiny reference bitmap fits in budget");
        let mut decoder = ArithmeticDecoder::new(&[]);
        assert_eq!(
            decode_generic(
                &mut decoder,
                &mut generic_params.contexts(),
                &generic_params,
                None,
                &mut zero_height,
                &mut small_budget,
            ),
            Ok(())
        );
        assert_eq!(
            decode_refinement(
                &mut decoder,
                &mut refinement_params.contexts(),
                &refinement_params,
                &reference,
                (0, 0),
                &mut zero_height,
                &mut small_budget,
            ),
            Ok(())
        );

        // width = 500_000_000, height = 1: 1-bit bitmap fits in 512 MiB,
        // but 1-byte/px row buffers must fail cleanly with LimitExceeded.
        let mut max_budget = Budget::new(512 * 1024 * 1024);
        let mut wide = max_budget
            .bitmap(500_000_000, 1)
            .expect("1-bit wide bitmap fits in 512 MiB budget");
        assert_eq!(
            decode_generic(
                &mut decoder,
                &mut generic_params.contexts(),
                &generic_params,
                None,
                &mut wide,
                &mut max_budget,
            ),
            Err(CodecError::LimitExceeded)
        );
        assert_eq!(
            decode_refinement(
                &mut decoder,
                &mut refinement_params.contexts(),
                &refinement_params,
                &reference,
                (0, 0),
                &mut wide,
                &mut max_budget,
            ),
            Err(CodecError::LimitExceeded)
        );
        max_budget.release(wide);
    }
}
