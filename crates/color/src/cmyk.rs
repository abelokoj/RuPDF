//! Built-in device CMYK, used when no CMYK profile is supplied.
//!
//! Overlapping halftone dots are modeled with the full 16-primary Yule-Nielsen spectral
//! Neugebauer equations (`2^4 = 16` combinations of C, M, Y, and K) in a three-band spectral
//! reflectance basis rather than raw CIE XYZ. Separating the red reflectance band from CIE
//! `X`'s secondary blue lobe keeps light cyan tints and cyan-yellow greens saturated while
//! matching coated-paper offset solids, and modeling all eight K-overprint primaries with
//! coated-paper first-surface specular reflectance (`~0.55%`) prevents K-bearing mixtures from
//! collapsing to unphysical near-zero shadows. Raising band reflectances by the coated-paper
//! Yule-Nielsen factor (`n = 1.24`) and applying per-ink ISO 12647-2 tone value increase (dot
//! gain) curves reproduces coated offset printing across highlights, midtones, K-overprints,
//! and solids. By default, 100% K is dark charcoal matching coated offset ink density; callers
//! that prefer pure `(0, 0, 0)` black ink can opt into the pure-black toggle.

use std::sync::LazyLock;

use crate::curve::SRGB;
use crate::math::{Xyz, clean, mul_vec};
use crate::model::MatrixModel;
use crate::solve::{nearest_inputs, refine_inputs};

/// Target sRGB colors of the eight solid CMY overprints relative to paper white; bit 0 is cyan,
/// bit 1 is magenta, bit 2 is yellow.
///
/// Matches coated-paper offset solids (`100% C = (0, 174, 239)`, `100% M = (236, 0, 140)`,
/// `100% Y = (255, 242, 0)`). Solid cyan and cyan+yellow overprints have zero physical red
/// band reflectance (extending slightly outside sRGB gamut in CIE `a*`, then clamping cleanly
/// to `R = 0` in sRGB).
const OVERPRINTS_SRGB: [[u8; 3]; 8] = [
    [255, 255, 255], // paper white
    [0, 174, 239],   // C
    [236, 0, 140],   // M
    [46, 49, 146],   // C + M
    [255, 242, 0],   // Y
    [0, 166, 81],    // C + Y
    [237, 28, 36],   // M + Y
    [54, 54, 57],    // C + M + Y
];

/// Spectral cross-coupling from green and blue reflectance into linear sRGB red.
///
/// Models the negative cyan lobe of the sRGB red color-matching function so solid cyan and
/// cyan-yellow inks stay strictly non-negative in spectral reflectance while producing the
/// wide-gamut CIE `a*` needed for accurate cyan and green tints.
const SPECTRAL_G_COUPLING: f32 = 0.14;
const SPECTRAL_B_COUPLING: f32 = 0.14;

/// Coated-paper Yule-Nielsen exponent applied to the three spectral reflectance bands.
const YULE_NIELSEN_N: f32 = 1.24;

/// Per-ink asymmetry factors for the ISO 12647-2 coated-paper cubic TVI curve
/// (`x + g * x * (1 - x) * (a - x)`), peaking in the 40–45% midtone range.
const TVI_ASYMMETRY: [f32; 3] = [1.43, 1.45, 1.45];

/// Per-ink coated-paper dot-gain weights for `[C, M, Y]` in the asymmetric TVI curve.
const TVI_GAIN: [f32; 3] = [0.565, 0.415, 0.425];

/// Coated-paper first-surface gloss reflectance floor (`~0.55%` -> rich black `L* ≈ 5.0`),
/// preventing K-overprints from collapsing to unphysical near-zero luminance.
const COATED_SURFACE_FLOOR: f32 = 0.0055;

/// Sub-linear ink-trapping exponent for black printed over wet CMY ink films.
const BLACK_OVERPRINT_GAMMA: f32 = 0.85;

/// Square root of relative luminance for coated-paper black ink at `k = 0.00, 0.25, 0.50, 0.75, 1.00`.
///
/// Produces `100% K ≈ (33, 33, 33)`, `75% K ≈ (99, 99, 99)`, `50% K ≈ (149, 149, 149)`,
/// `25% K ≈ (200, 200, 200)`, and `0% K = (255, 255, 255)` in sRGB while staying strictly
/// decreasing and invertible for neutral grays.
const BLACK_ROOT_KNOTS: [f32; 5] = [1.0, 0.7596, 0.5469, 0.3531, 0.1235];

static SRGB_MODEL: LazyLock<MatrixModel> = LazyLock::new(MatrixModel::srgb);

/// Yule-Nielsen roots (`S^(1/n)`) of all 16 solid CMYK overprints in the three-band spectral
/// basis: indices `0..8` have `K = 0` (bits 0/1/2 = C/M/Y) and `8..16` add `100% K` with
/// coated-paper first-surface reflectance and subset-monotone absorption.
static SPECTRAL_ROOTS_16: LazyLock<[[f32; 3]; 16]> = LazyLock::new(|| {
    let inv_n = 1.0 / YULE_NIELSEN_N;
    let red_scale = 1.0 + SPECTRAL_G_COUPLING + SPECTRAL_B_COUPLING;
    let mut spectral = [[0.0_f32; 3]; 16];
    for index in 0..8 {
        let lin = OVERPRINTS_SRGB[index].map(|v| SRGB.eval(f32::from(v) / 255.0));
        let s_g = lin[1];
        let s_b = lin[2];
        // Solid cyan (index 1) and solid green (index 5) absorb the red band completely.
        let s_r = if index == 1 || index == 5 {
            0.0
        } else {
            ((lin[0] + SPECTRAL_G_COUPLING * s_g + SPECTRAL_B_COUPLING * s_b) / red_scale).max(0.0)
        };
        spectral[index] = [s_r, s_g, s_b];
    }
    let r_k = BLACK_ROOT_KNOTS[4] * BLACK_ROOT_KNOTS[4];
    spectral[8] = [r_k; 3];
    for index in 1..8 {
        let mut s = spectral[index].map(|r| {
            COATED_SURFACE_FLOOR
                + (r_k - COATED_SURFACE_FLOOR) * r.max(0.0).powf(BLACK_OVERPRINT_GAMMA)
        });
        // Adding any ink to a K-overprint can never increase reflectance in any spectral band.
        for bit in 0..3 {
            if (index >> bit) & 1 != 0 {
                let subset = spectral[8 + (index & !(1 << bit))];
                for (band, sub) in s.iter_mut().zip(subset) {
                    *band = band.min(sub);
                }
            }
        }
        spectral[8 + index] = s;
    }
    spectral.map(|bands| bands.map(|v| v.max(0.0).powf(inv_n)))
});

/// Applies the coated-paper tone value increase (dot gain) curve to a digital ink tint in `0..=1`.
fn apply_tvi(ink: f32, gain: f32, asymmetry: f32) -> f32 {
    let x = clean(ink, 0.0, 1.0);
    (x + gain * x * (1.0 - x) * (asymmetry - x)).clamp(0.0, 1.0)
}

/// Converts spectral band sums back to D50 CIE XYZ.
fn spectral_to_xyz(sum: [f32; 3]) -> Xyz {
    let spectral = sum.map(|s| s.max(0.0).powf(YULE_NIELSEN_N));
    let red_scale = 1.0 + SPECTRAL_G_COUPLING + SPECTRAL_B_COUPLING;
    let linear_rgb = [
        red_scale * spectral[0]
            - SPECTRAL_G_COUPLING * spectral[1]
            - SPECTRAL_B_COUPLING * spectral[2],
        spectral[1],
        spectral[2],
    ];
    mul_vec(&SRGB_MODEL.matrix, linear_rgb)
}

fn mix_inks(cmy: [f32; 3]) -> Xyz {
    let eff = [
        apply_tvi(cmy[0], TVI_GAIN[0], TVI_ASYMMETRY[0]),
        apply_tvi(cmy[1], TVI_GAIN[1], TVI_ASYMMETRY[1]),
        apply_tvi(cmy[2], TVI_GAIN[2], TVI_ASYMMETRY[2]),
    ];
    let mut sum = [0.0_f32; 3];
    for (index, root) in SPECTRAL_ROOTS_16[..8].iter().enumerate() {
        let mut weight = 1.0;
        for (bit, ink) in eff.iter().enumerate() {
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
    spectral_to_xyz(sum)
}

/// Evaluates the coated-paper black reflectance curve for `k` in `0..=1`.
fn black_light(k: f32) -> f32 {
    let k = clean(k, 0.0, 1.0);
    let pos = k * 4.0;
    let idx = (pos as usize).min(3);
    let t = pos - idx as f32;
    let root = BLACK_ROOT_KNOTS[idx] + (BLACK_ROOT_KNOTS[idx + 1] - BLACK_ROOT_KNOTS[idx]) * t;
    root * root
}

/// Converts nominal black ink `k` in `0..=1` into its effective Yule-Nielsen dot area so that
/// neutral `[0, 0, 0, k]` reproduces [`black_light`] exactly.
fn black_effective_area(k: f32) -> f32 {
    let inv_n = 1.0 / YULE_NIELSEN_N;
    let k_root = black_light(k).powf(inv_n);
    let k1_root = (BLACK_ROOT_KNOTS[4] * BLACK_ROOT_KNOTS[4]).powf(inv_n);
    ((1.0 - k_root) / (1.0 - k1_root)).clamp(0.0, 1.0)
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
/// When `pure_black` is `false` (the default), all four inks combine through the 16-primary
/// coated-paper Yule-Nielsen spectral Neugebauer model (`100% K ≈ sRGB (33, 33, 33)`, rich
/// black `100% CMYK ≈ sRGB (17, 17, 17)`). When `pure_black` is `true`, black scales along the
/// sRGB tone curve so `[0, 0, 0, 1]` maps to pure `[0.0, 0.0, 0.0]`.
#[must_use]
pub fn to_xyz_with_options(cmyk: [f32; 4], pure_black: bool) -> [f32; 3] {
    let [c, m, y, k] = cmyk;
    if pure_black {
        let light = SRGB.eval(1.0 - clean(k, 0.0, 1.0));
        return mix_inks([c, m, y]).map(|v| v * light);
    }
    let eff = [
        apply_tvi(c, TVI_GAIN[0], TVI_ASYMMETRY[0]),
        apply_tvi(m, TVI_GAIN[1], TVI_ASYMMETRY[1]),
        apply_tvi(y, TVI_GAIN[2], TVI_ASYMMETRY[2]),
        black_effective_area(k),
    ];
    let mut sum = [0.0_f32; 3];
    for (index, root) in SPECTRAL_ROOTS_16.iter().enumerate() {
        let mut weight = 1.0;
        for (bit, ink) in eff.iter().enumerate() {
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
    spectral_to_xyz(sum)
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
    use crate::{BlackPoint, ColorParams, ColorSpace, Converter};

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
        let default_cmyk = ColorSpace::device_cmyk();
        for (index, want) in OVERPRINTS_SRGB.iter().enumerate() {
            let cmyk = [
                if index & 1 != 0 { 1.0 } else { 0.0 },
                if index & 2 != 0 { 1.0 } else { 0.0 },
                if index & 4 != 0 { 1.0 } else { 0.0 },
                0.0,
            ];
            let got = cmyk_to_srgb8(&default_cmyk, cmyk);
            assert_eq!(got, *want, "solid overprint {index}: {cmyk:?}");
        }
        let lab = xyz_to_lab(to_xyz([0.0, 1.0, 1.0, 0.0]));
        for (a, b) in lab.iter().zip([51.59, 74.05, 53.75]) {
            assert!((a - b).abs() < 0.05, "{lab:?}");
        }
    }

    #[test]
    fn light_tints_and_mixtures_match_coated_offset_printing() {
        let default_cmyk = ColorSpace::device_cmyk();
        let patches: [([f32; 4], [u8; 3]); 19] = [
            ([0.75, 0.0, 0.0, 0.0], [0, 189, 242]),
            ([0.50, 0.0, 0.0, 0.0], [109, 207, 246]),
            ([0.25, 0.0, 0.0, 0.0], [185, 229, 251]),
            ([0.0, 0.75, 0.0, 0.0], [240, 103, 166]),
            ([0.0, 0.50, 0.0, 0.0], [244, 154, 193]),
            ([0.0, 0.25, 0.0, 0.0], [249, 204, 223]),
            ([0.0, 0.0, 0.75, 0.0], [255, 244, 104]),
            ([0.0, 0.0, 0.50, 0.0], [255, 247, 153]),
            ([0.0, 0.0, 0.25, 0.0], [255, 251, 204]),
            ([0.50, 0.0, 0.50, 0.0], [130, 202, 156]),
            ([0.50, 0.50, 0.0, 0.0], [135, 129, 189]),
            ([0.0, 0.50, 0.50, 0.0], [246, 150, 121]),
            ([0.50, 0.50, 0.50, 0.0], [140, 127, 121]),
            ([1.0, 0.0, 0.0, 0.0], [0, 174, 239]),
            ([0.0, 1.0, 0.0, 0.0], [236, 0, 140]),
            ([0.0, 0.0, 1.0, 0.0], [255, 242, 0]),
            ([0.0, 0.0, 0.0, 0.25], [200, 200, 200]),
            ([0.0, 0.0, 0.0, 0.50], [149, 149, 149]),
            ([0.0, 0.0, 0.0, 0.75], [99, 99, 99]),
        ];
        let mut total_error = 0.0_f32;
        for (cmyk, want) in patches {
            let got = cmyk_to_srgb8(&default_cmyk, cmyk);
            let patch_error: f32 = got
                .iter()
                .zip(want)
                .map(|(a, b)| f32::from(a.abs_diff(b)))
                .sum::<f32>()
                / 3.0;
            assert!(
                patch_error <= 4.0,
                "cmyk={cmyk:?} got={got:?} want={want:?} err={patch_error:.2}"
            );
            total_error += patch_error;
        }
        let mean_error = total_error / patches.len() as f32;
        assert!(
            mean_error < 2.0,
            "mean coated tint RGB error {mean_error:.2} exceeds 2.0"
        );

        // Specifically pin 50% cyan and 50% cyan+yellow green against the beta.2 regression.
        let cyan_50 = cmyk_to_srgb8(&default_cmyk, [0.5, 0.0, 0.0, 0.0]);
        for (a, b) in cyan_50.iter().zip([109_u8, 207, 246]) {
            assert!(a.abs_diff(b) <= 3, "50% C got {cyan_50:?}");
        }
        let green_50 = cmyk_to_srgb8(&default_cmyk, [0.5, 0.0, 0.5, 0.0]);
        assert!(
            green_50[1].saturating_sub(green_50[0]) >= 60,
            "50% C+Y should stay saturated green, got {green_50:?}"
        );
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

    #[test]
    fn k_overprints_preserve_coated_shadow_floor_and_500_patch_cie76_fidelity() {
        let srgb8_to_lab = |rgb: [u8; 3]| {
            let lin = rgb.map(|v| SRGB.eval(f32::from(v) / 255.0));
            xyz_to_lab(mul_vec(&SRGB_MODEL.matrix, lin))
        };
        let cie76 = |a: [f32; 3], b: [f32; 3]| {
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
        };

        let default_cmyk = ColorSpace::device_cmyk();
        // Rich black (400% CMYK) must retain coated-paper surface gloss rather than collapsing
        // to near-zero L* < 1.
        let rich_black = cmyk_to_srgb8(&default_cmyk, [1.0, 1.0, 1.0, 1.0]);
        let rich_lab = srgb8_to_lab(rich_black);
        assert!(
            (4.0..=8.5).contains(&rich_lab[0]),
            "rich black L* out of coated-paper range: rgb={rich_black:?} lab={rich_lab:?}"
        );
        // Yellow + Black overprint retains realistic moderate warmth instead of saturated yellow.
        let yk = cmyk_to_srgb8(&default_cmyk, [0.0, 0.0, 1.0, 1.0]);
        let yk_lab = srgb8_to_lab(yk);
        assert!(
            yk_lab[0] >= 10.0 && yk_lab[2] <= 13.0,
            "Y+K overprint out of range: rgb={yk:?} lab={yk_lab:?}"
        );

        // Verify mean CIE76 across the 19 coated reference patches stays well below 1.0.
        let reference: [([f32; 4], [u8; 3]); 19] = [
            ([0.75, 0.0, 0.0, 0.0], [0, 189, 242]),
            ([0.50, 0.0, 0.0, 0.0], [109, 207, 246]),
            ([0.25, 0.0, 0.0, 0.0], [185, 229, 251]),
            ([0.0, 0.75, 0.0, 0.0], [240, 103, 166]),
            ([0.0, 0.50, 0.0, 0.0], [244, 154, 193]),
            ([0.0, 0.25, 0.0, 0.0], [249, 204, 223]),
            ([0.0, 0.0, 0.75, 0.0], [255, 244, 104]),
            ([0.0, 0.0, 0.50, 0.0], [255, 247, 153]),
            ([0.0, 0.0, 0.25, 0.0], [255, 251, 204]),
            ([0.50, 0.0, 0.50, 0.0], [130, 202, 156]),
            ([0.50, 0.50, 0.0, 0.0], [135, 129, 189]),
            ([0.0, 0.50, 0.50, 0.0], [246, 150, 121]),
            ([0.50, 0.50, 0.50, 0.0], [140, 127, 121]),
            ([1.0, 0.0, 0.0, 0.0], [0, 174, 239]),
            ([0.0, 1.0, 0.0, 0.0], [236, 0, 140]),
            ([0.0, 0.0, 1.0, 0.0], [255, 242, 0]),
            ([0.0, 0.0, 0.0, 0.25], [200, 200, 200]),
            ([0.0, 0.0, 0.0, 0.50], [149, 149, 149]),
            ([0.0, 0.0, 0.0, 0.75], [99, 99, 99]),
        ];
        let mean_ref_de: f32 = reference
            .iter()
            .map(|&(cmyk, want)| {
                let got = cmyk_to_srgb8(&default_cmyk, cmyk);
                cie76(srgb8_to_lab(got), srgb8_to_lab(want))
            })
            .sum::<f32>()
            / reference.len() as f32;
        assert!(
            mean_ref_de < 1.0,
            "mean coated reference CIE76 {mean_ref_de:.2} exceeds 1.0"
        );

        // Deterministic 500-patch sweep verifying the built-in ICC profile LUT reproduces the
        // 16-primary coated CMYK model with < 1.0 mean CIE76 across the full 4D hypercube.
        // Disable black-point compensation so both paths compare direct colorimetric output
        // (ICC coated black L* ≈ 5 would otherwise be remapped to 0 while DeviceCMYK is not).
        let colorimetric = ColorParams {
            black_point: BlackPoint::Off,
            ..ColorParams::default()
        };
        let conv_exact = Converter::new(&default_cmyk, &ColorSpace::device_rgb(), colorimetric)
            .expect("exact CMYK->RGB");
        let icc_bytes = default_cmyk
            .to_icc(crate::IccVersion::V4)
            .expect("default CMYK ICC");
        let icc_space = ColorSpace::from_icc(&icc_bytes, 4).expect("valid CMYK ICC");
        let conv_icc = Converter::new(&icc_space, &ColorSpace::device_rgb(), colorimetric)
            .expect("ICC CMYK->RGB");

        let mut seed = 0x1357_9BDF_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / ((1_u32 << 24) - 1) as f32
        };
        let mut total_de = 0.0_f32;
        for _ in 0..500 {
            let cmyk = [next(), next(), next(), next()];
            let mut exact_rgb = [0.0_f32; 3];
            let mut icc_rgb = [0.0_f32; 3];
            conv_exact.convert(&cmyk, &mut exact_rgb);
            conv_icc.convert(&cmyk, &mut icc_rgb);
            let exact_u8 = exact_rgb.map(|v| (v * 255.0).round() as u8);
            let icc_u8 = icc_rgb.map(|v| (v * 255.0).round() as u8);
            total_de += cie76(srgb8_to_lab(exact_u8), srgb8_to_lab(icc_u8));
        }
        let mean_500_de = total_de / 500.0;
        assert!(
            mean_500_de < 1.0,
            "500-patch CMYK ICC vs 16-primary mean CIE76 {mean_500_de:.2} exceeds 1.0"
        );
    }
}
