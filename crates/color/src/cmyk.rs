//! Built-in device CMYK, used when no CMYK profile is supplied.
//!
//! Overlapping halftone dots are modeled with the Neugebauer equations: each of the
//! eight overprints of cyan, magenta and yellow covers the share of paper that random
//! dots would give it. Averaging square roots (Yule-Nielsen with n = 2) stands in for
//! dot gain. By default, the solid inks and black curve follow coated-paper offset
//! printing (matching standard SWOP/ISO Coated behavior where 100% K is dark charcoal).
//! Callers that prefer pure `(0, 0, 0)` black ink can opt into the pure-black toggle.

use std::sync::LazyLock;

use crate::curve::SRGB;
use crate::math::{Xyz, lab_to_xyz, mul_vec};
use crate::model::MatrixModel;
use crate::solve::{nearest_inputs, refine_inputs};

/// L*a*b* of the solid overprints relative to paper; bit 0 is cyan, 1 magenta, 2 yellow.
///
/// Standard coated-paper offset inks matching SWOP / ISO Coated rendering
/// (`100% C ≈ (0, 174, 239)`, `100% M ≈ (236, 0, 140)`, `100% Y ≈ (255, 242, 0)`).
const OVERPRINTS: [[f32; 3]; 8] = [
    [100.0, 0.0, 0.0],
    [66.19, -20.64, -43.73],
    [52.12, 80.30, -7.05],
    [25.42, 24.83, -55.07],
    [94.27, -9.82, 91.09],
    [59.74, -52.50, 33.01],
    [51.59, 74.05, 53.75],
    [22.70, 0.53, -1.90],
];

/// Square root of relative luminance for coated-paper black ink at `k = 0.00, 0.25, 0.50, 0.75, 1.00`.
///
/// Produces `100% K ≈ (32, 32, 32)`, `75% K ≈ (99, 99, 99)`, `50% K ≈ (149, 149, 149)`,
/// `25% K ≈ (200, 200, 200)`, and `0% K = (255, 255, 255)` in sRGB while staying strictly
/// decreasing and invertible for neutral grays.
const BLACK_ROOT_KNOTS: [f32; 5] = [1.0, 0.7596, 0.5469, 0.3531, 0.1202];

/// Square roots of the XYZ values of [`OVERPRINTS`].
static ROOTS: LazyLock<[[f32; 3]; 8]> =
    LazyLock::new(|| OVERPRINTS.map(|lab| lab_to_xyz(lab).map(f32::sqrt)));

static SRGB_MODEL: LazyLock<MatrixModel> = LazyLock::new(MatrixModel::srgb);

fn mix_inks(cmy: [f32; 3]) -> Xyz {
    let mut sum = [0.0_f32; 3];
    for (index, root) in ROOTS.iter().enumerate() {
        let mut weight = 1.0;
        for (bit, ink) in cmy.iter().enumerate() {
            weight *= if (index >> bit) & 1 == 1 {
                *ink
            } else {
                1.0 - ink
            };
        }
        for (s, r) in sum.iter_mut().zip(root) {
            *s += weight * r;
        }
    }
    sum.map(|s| s * s)
}

/// Evaluates the coated-paper black reflectance curve for `k` in `0..=1`.
fn black_light(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    let pos = k * 4.0;
    let idx = (pos as usize).min(3);
    let t = pos - idx as f32;
    let root = BLACK_ROOT_KNOTS[idx] + (BLACK_ROOT_KNOTS[idx + 1] - BLACK_ROOT_KNOTS[idx]) * t;
    root * root
}

/// Exact inverse of [`black_light`] for relative luminance in `0..=1`.
fn solve_black_light(light: f32) -> f32 {
    let root = light.clamp(0.0, 1.0).sqrt();
    if root >= BLACK_ROOT_KNOTS[0] {
        return 0.0;
    }
    if root <= BLACK_ROOT_KNOTS[4] {
        return 1.0;
    }
    for (idx, pair) in BLACK_ROOT_KNOTS.windows(2).enumerate() {
        let [hi, lo] = *pair else {
            continue;
        };
        if root >= lo {
            let t = (hi - root) / (hi - lo);
            return (idx as f32 + t) * 0.25;
        }
    }
    1.0
}

/// Converts built-in `DeviceCMYK` ink amounts in `0..=1` to D50 CIE XYZ.
///
/// When `pure_black` is `false` (the default), 100% black ink follows coated-paper offset
/// printing (`~sRGB (32, 32, 32)`). When `pure_black` is `true`, black scales along the sRGB
/// tone curve so `[0, 0, 0, 1]` maps to pure `[0.0, 0.0, 0.0]`.
#[must_use]
pub fn to_xyz_with_options(cmyk: [f32; 4], pure_black: bool) -> [f32; 3] {
    let [c, m, y, k] = cmyk;
    let light = if pure_black {
        SRGB.eval(1.0 - k)
    } else {
        black_light(k)
    };
    mix_inks([c, m, y]).map(|v| v * light)
}

/// Converts ink amounts in `0..=1` to D50 XYZ using the default coated-paper offset ink model.
pub(crate) fn to_xyz(cmyk: [f32; 4]) -> Xyz {
    to_xyz_with_options(cmyk, false)
}

/// Converts D50 XYZ to ink amounts, printing the gray part of a color with black ink.
pub(crate) fn from_xyz_with_options(xyz: Xyz, pure_black: bool) -> [f32; 4] {
    let brightest = SRGB_MODEL.inverse_matrix.map_or(xyz[1], |inverse| {
        let linear = mul_vec(&inverse, xyz);
        linear[0].max(linear[1]).max(linear[2])
    });
    if brightest.is_nan() || brightest <= 1e-6 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let light = brightest.min(1.0);
    let (k, cmy_light) = if pure_black {
        (1.0 - SRGB.solve(light), light)
    } else {
        let k = solve_black_light(light);
        (k, black_light(k).max(1e-6))
    };
    let mut cmy = [0.0; 3];
    nearest_inputs(xyz.map(|v| v / cmy_light), &mut cmy, |v| {
        mix_inks([v[0], v[1], v[2]])
    });
    let mut inks = [cmy[0], cmy[1], cmy[2], k];
    // Colored inks also absorb a little of the light they should pass, so the first guess
    // can be too dark. Trading some black ink for color corrects that.
    refine_inputs(xyz, &mut inks, |v| {
        to_xyz_with_options([v[0], v[1], v[2], v[3]], pure_black)
    });
    inks
}

/// Converts D50 XYZ to ink amounts using the default coated-paper offset ink model.
pub(crate) fn from_xyz(xyz: Xyz) -> [f32; 4] {
    from_xyz_with_options(xyz, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{D50, xyz_to_lab};
    use crate::{ColorParams, ColorSpace, Converter};

    fn cmyk_to_srgb8(space: &ColorSpace, cmyk: [f32; 4]) -> [u8; 3] {
        let conv = Converter::new(space, &ColorSpace::device_rgb(), ColorParams::default())
            .expect("device CMYK to RGB converter");
        let mut rgb = [0.0; 3];
        conv.convert(&cmyk, &mut rgb);
        rgb.map(|v| (v * 255.0).round() as u8)
    }

    #[test]
    fn paper_is_white_and_inks_match_coated_offset_and_pure_black_toggle() {
        let paper = to_xyz([0.0; 4]);
        for (a, b) in paper.iter().zip(D50) {
            assert!((a - b).abs() < 1e-5);
        }

        // Default coated-paper inks match standard offset profiles (MuPDF/PDFium/Poppler).
        let default_cmyk = ColorSpace::device_cmyk();
        let k100 = cmyk_to_srgb8(&default_cmyk, [0.0, 0.0, 0.0, 1.0]);
        let k75 = cmyk_to_srgb8(&default_cmyk, [0.0, 0.0, 0.0, 0.75]);
        let k50 = cmyk_to_srgb8(&default_cmyk, [0.0, 0.0, 0.0, 0.5]);
        let cyan = cmyk_to_srgb8(&default_cmyk, [1.0, 0.0, 0.0, 0.0]);
        let magenta = cmyk_to_srgb8(&default_cmyk, [0.0, 1.0, 0.0, 0.0]);
        for (got, want) in [
            (k100, [32, 32, 32]),
            (k75, [99, 99, 99]),
            (k50, [149, 149, 149]),
            (cyan, [0, 174, 239]),
            (magenta, [236, 0, 140]),
        ] {
            for (a, b) in got.iter().zip(want) {
                assert!(a.abs_diff(b) <= 2, "got {got:?}, want ~{want:?}");
            }
        }

        // Pure-black toggle restores exact (0, 0, 0) for 100% K while keeping coated C/M/Y.
        assert_eq!(to_xyz_with_options([0.0, 0.0, 0.0, 1.0], true), [0.0; 3]);
        let pure_cmyk = ColorSpace::device_cmyk_pure_black();
        assert_eq!(cmyk_to_srgb8(&pure_cmyk, [0.0, 0.0, 0.0, 1.0]), [0, 0, 0]);
        let pure_cyan = cmyk_to_srgb8(&pure_cmyk, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(pure_cyan, cyan);
    }

    #[test]
    fn solid_inks_have_their_listed_colors() {
        let lab = xyz_to_lab(to_xyz([0.0, 1.0, 1.0, 0.0]));
        for (a, b) in lab.iter().zip(OVERPRINTS[6]) {
            assert!((a - b).abs() < 0.05, "{lab:?}");
        }
    }

    #[test]
    fn grays_use_black_ink_only() {
        for k in [0.0, 0.1, 0.5, 0.75, 1.0] {
            let xyz = to_xyz([0.0, 0.0, 0.0, k]);
            let cmyk = from_xyz(xyz);
            assert!(cmyk[..3].iter().all(|v| *v < 0.01), "k={k}: {cmyk:?}");
            assert!((cmyk[3] - k).abs() < 1e-3, "k={k}: {cmyk:?}");
        }
        for level in [0.0, 0.1, 0.5, 0.9, 1.0] {
            let xyz = D50.map(|w| w * SRGB.eval(level));
            let cmyk = from_xyz_with_options(xyz, true);
            assert!(cmyk[..3].iter().all(|v| *v < 0.01), "{cmyk:?}");
            assert!((cmyk[3] - (1.0 - level)).abs() < 1e-3, "{cmyk:?}");
        }
    }

    #[test]
    fn more_ink_is_never_lighter() {
        for pure_black in [false, true] {
            for ink in 0..4 {
                let mut last = f32::MAX;
                for step in 0..=20 {
                    let mut cmyk = [0.1; 4];
                    cmyk[ink] = step as f32 / 20.0;
                    let y = to_xyz_with_options(cmyk, pure_black)[1];
                    assert!(
                        y <= last,
                        "pure_black={pure_black} ink {ink} at step {step}"
                    );
                    last = y;
                }
            }
        }
    }
}
