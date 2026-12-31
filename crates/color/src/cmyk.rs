//! Built-in device CMYK, used when no CMYK profile is supplied.
//!
//! Overlapping halftone dots are modeled with the full 16-primary Yule-Nielsen spectral
//! Neugebauer equations (`2^4 = 16` combinations of C, M, Y, and K) in a three-band press
//! spectral reflectance basis. Separating the red reflectance band from CIE `X`'s secondary blue
//! lobe keeps light cyan tints and cyan-yellow greens saturated while matching coated-paper
//! offset solids, and modeling all eight K-overprint primaries in physical press reflectance space
//! above the coated-paper surface specular floor with K-C-M-Y press-sequence wet-ink trapping
//! followed by post-mix ISO 18619 black-point compensation maps high-coverage rich blacks
//! (`>= 300%` total ink coverage) smoothly to true `(0, 0, 0)` while keeping single-ink `100% K`
//! dark charcoal (`~(33, 33, 33)`) and preserving dark shadow chroma across `K = 25%–100%`.
//! Raising band reflectances by the coated-paper Yule-Nielsen factor (`n = 1.24`) and applying
//! per-ink ISO 12647-2 tone value increase (dot gain) curves reproduces coated offset printing
//! across highlights, midtones, K-overprints, and solids. Callers that prefer pure `(0, 0, 0)`
//! black for single-ink `100% K` can opt into the pure-black toggle.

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
/// wide-gamut CIE `a*` needed for accurate cyan and green tints. Satisfies
/// `w_b > w_r * SPECTRAL_B_COUPLING` so D50 luminance stays strictly increasing in all three
/// spectral bands.
const SPECTRAL_G_COUPLING: f32 = 0.164;
const SPECTRAL_B_COUPLING: f32 = 0.136;

/// Coated-paper Yule-Nielsen exponent applied to the three spectral reflectance bands.
const YULE_NIELSEN_N: f32 = 1.24;

/// Coated-paper surface specular reflectance floor removed after mixing by ISO 18619 black-point
/// compensation (`display = (press - floor) / (1 - floor)`).
const PRESS_SURFACE_FLOOR: f32 = 0.0072;

/// Fraction of [`PRESS_SURFACE_FLOOR`] retained in solid magenta's absorbed green band to model
/// coated magenta's slight out-of-sRGB-gamut negative green lobe without violating monotonicity.
const MAGENTA_GREEN_FLOOR_SCALE: f32 = 0.67;

/// Per-ink asymmetry factors for the ISO 12647-2 coated-paper cubic TVI curve
/// (`x + g * x * (1 - x) * (a - x)`), peaking in the 40–45% midtone range.
const TVI_ASYMMETRY: [f32; 3] = [1.44, 1.44, 1.62];

/// Per-ink coated-paper dot-gain weights for `[C, M, Y]` in the asymmetric TVI curve.
const TVI_GAIN: [f32; 3] = [0.52, 0.42, 0.377];

/// Wet-ink trapping exponents for `[C, M, Y]` printed over `100% K` in K-C-M-Y offset sequence.
const BLACK_INK_TRAPPING: [f32; 3] = [0.96, 0.94, 1.04];

/// Wet-on-wet trapping reduction factor when two colored inks overprint `100% K`.
const BLACK_TWO_INK_TRAPPING_SCALE: f32 = 0.84;

/// CMY band absorption exponents under `100% K` for single-ink and two-ink wet overprints.
const BLACK_CMY_SINGLE_GAMMA: f32 = 0.90;
const BLACK_CMY_MULTI_GAMMA: f32 = 1.00;

/// Square root of display-referred relative luminance for coated-paper black ink at
/// `k = 0.00, 0.25, 0.50, 0.75, 1.00`.
///
/// Produces `100% K ≈ (33, 33, 33)`, `75% K ≈ (99, 99, 99)`, `50% K ≈ (151, 151, 151)`,
/// `25% K ≈ (201, 201, 201)`, and `0% K = (255, 255, 255)` in sRGB (matching coated offset
/// printing under ISO 18619 black-point compensation) while staying strictly decreasing and
/// invertible for neutral grays.
const BLACK_ROOT_KNOTS: [f32; 5] = [1.0, 0.766, 0.558, 0.352, 0.122];

static SRGB_MODEL: LazyLock<MatrixModel> = LazyLock::new(MatrixModel::srgb);

/// Yule-Nielsen roots (`S^(1/n)`) of all 16 solid CMYK overprints in the coated-paper press
/// three-band spectral basis: indices `0..8` have `K = 0` (bits 0/1/2 = C/M/Y) and `8..16` add
/// `100% K` with K-C-M-Y wet-ink trapping and subset-monotone clamping above
/// [`PRESS_SURFACE_FLOOR`].
static SPECTRAL_ROOTS_16: LazyLock<[[f32; 3]; 16]> = LazyLock::new(|| {
    let inv_n = 1.0 / YULE_NIELSEN_N;
    let red_scale = 1.0 + SPECTRAL_G_COUPLING + SPECTRAL_B_COUPLING;
    let press_span = 1.0 - PRESS_SURFACE_FLOOR;
    let mut spectral = [[0.0_f32; 3]; 16];
    for (index, srgb) in OVERPRINTS_SRGB.iter().enumerate() {
        let press_lin =
            srgb.map(|v| PRESS_SURFACE_FLOOR + press_span * SRGB.eval(f32::from(v) / 255.0));
        let s_b = press_lin[2];
        // Solid magenta absorbs green slightly below the glossy surface floor (clamping cleanly
        // to `G = 0` in sRGB after ISO 18619 BPC).
        let s_g = if index == 2 {
            PRESS_SURFACE_FLOOR * MAGENTA_GREEN_FLOOR_SCALE
        } else {
            press_lin[1]
        };
        // Solid cyan (index 1) and solid green (index 5) absorb the red band completely.
        let s_r = if index == 1 || index == 5 {
            0.0
        } else {
            ((press_lin[0] + SPECTRAL_G_COUPLING * s_g + SPECTRAL_B_COUPLING * s_b) / red_scale)
                .max(0.0)
        };
        spectral[index] = [s_r, s_g, s_b];
    }
    let rk_disp = BLACK_ROOT_KNOTS[4] * BLACK_ROOT_KNOTS[4];
    let rk_press = PRESS_SURFACE_FLOOR + press_span * rk_disp;
    spectral[8] = [rk_press; 3];
    for index in 1..7 {
        let mut ink_count = 0_u32;
        let mut trap_sum = 0.0_f32;
        for (bit, &trap) in BLACK_INK_TRAPPING.iter().enumerate() {
            if (index >> bit) & 1 != 0 {
                ink_count += 1;
                trap_sum += trap;
            }
        }
        let mut k_exp = trap_sum / ink_count as f32;
        if ink_count >= 2 {
            k_exp *= BLACK_TWO_INK_TRAPPING_SCALE;
        }
        let cmy_exp = if ink_count == 1 {
            BLACK_CMY_SINGLE_GAMMA
        } else {
            BLACK_CMY_MULTI_GAMMA
        };
        let k_factor = rk_press.powf(k_exp);
        let mut s = spectral[index].map(|r| (k_factor * r.max(0.0).powf(cmy_exp)).max(0.0));
        // Adding any ink to a K-overprint can never increase reflectance in any spectral band.
        for bit in 0..3 {
            if (index >> bit) & 1 != 0 {
                let subset = spectral[8 + (index & !(1 << bit))];
                for (band, sub) in s.iter_mut().zip(subset) {
                    *band = band.min(sub);
                }
            }
        }
        for (band, base) in s.iter_mut().zip(spectral[index]) {
            *band = band.min(base);
        }
        spectral[8 + index] = s;
    }
    // 400% CMYK rich black sits at or below the press black point, mapping cleanly to display
    // `(0, 0, 0)` after post-mix ISO 18619 BPC while staying subset-monotone below 300% overprints.
    let mut rich = [PRESS_SURFACE_FLOOR; 3];
    for bit in 0..3 {
        let subset = spectral[8 + (7 & !(1 << bit))];
        for (band, sub) in rich.iter_mut().zip(subset) {
            *band = band.min(sub);
        }
    }
    spectral[15] = rich;
    spectral.map(|bands| bands.map(|v| v.max(0.0).powf(inv_n)))
});

/// Applies the coated-paper tone value increase (dot gain) curve to a digital ink tint in `0..=1`.
fn apply_tvi(ink: f32, gain: f32, asymmetry: f32) -> f32 {
    let x = clean(ink, 0.0, 1.0);
    (x + gain * x * (1.0 - x) * (asymmetry - x)).clamp(0.0, 1.0)
}

/// Converts press spectral band sums back to display-referred D50 CIE XYZ with ISO 18619
/// black-point compensation.
fn spectral_to_xyz(sum: [f32; 3]) -> Xyz {
    let spectral = sum.map(|s| s.max(0.0).powf(YULE_NIELSEN_N));
    let red_scale = 1.0 + SPECTRAL_G_COUPLING + SPECTRAL_B_COUPLING;
    let press_linear = [
        red_scale * spectral[0]
            - SPECTRAL_G_COUPLING * spectral[1]
            - SPECTRAL_B_COUPLING * spectral[2],
        spectral[1],
        spectral[2],
    ];
    let inv_scale = 1.0 / (1.0 - PRESS_SURFACE_FLOOR);
    let display_linear = press_linear.map(|v| (v - PRESS_SURFACE_FLOOR) * inv_scale);
    mul_vec(&SRGB_MODEL.matrix, display_linear).map(|v| v.max(0.0))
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

/// Converts nominal black ink `k` in `0..=1` into its effective Yule-Nielsen dot area in press
/// reflectance space so that neutral `[0, 0, 0, k]` reproduces [`black_light`] exactly after BPC.
fn black_effective_area(k: f32) -> f32 {
    let inv_n = 1.0 / YULE_NIELSEN_N;
    let press_span = 1.0 - PRESS_SURFACE_FLOOR;
    let bk_press = PRESS_SURFACE_FLOOR + press_span * black_light(k);
    let rk_press = PRESS_SURFACE_FLOOR + press_span * (BLACK_ROOT_KNOTS[4] * BLACK_ROOT_KNOTS[4]);
    let k_root = bk_press.powf(inv_n);
    let k1_root = rk_press.powf(inv_n);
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
/// coated-paper Yule-Nielsen spectral Neugebauer model with ISO 18619 black-point compensation
/// (`100% K ≈ sRGB (33, 33, 33)`, rich black `100% CMYK = sRGB (0, 0, 0)`). When `pure_black`
/// is `true`, black scales along the sRGB tone curve so `[0, 0, 0, 1]` maps to `[0.0, 0.0, 0.0]`.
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
    fn k_overprints_match_coated_bpc_reference_and_4d_monotonicity() {
        let srgb8_to_lab = |rgb: [u8; 3]| {
            let lin = rgb.map(|v| SRGB.eval(f32::from(v) / 255.0));
            xyz_to_lab(mul_vec(&SRGB_MODEL.matrix, lin))
        };
        let cie76 = |a: [f32; 3], b: [f32; 3]| {
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
        };

        let default_cmyk = ColorSpace::device_cmyk();
        // Rich blacks (>= 300% TAC) must map cleanly near display (0, 0, 0) under ISO 18619 BPC
        // (matching coated offset press profiles rendered via Acrobat, MuPDF, and PDFium).
        let rich_400 = cmyk_to_srgb8(&default_cmyk, [1.0, 1.0, 1.0, 1.0]);
        assert!(
            rich_400.iter().all(|&c| c <= 4),
            "400% CMYK rich black must map to <= (4,4,4), got {rich_400:?}"
        );
        let rich_325 = cmyk_to_srgb8(&default_cmyk, [0.75, 0.75, 0.75, 1.0]);
        assert!(
            rich_325.iter().all(|&c| c <= 8),
            "325% CMYK rich black (0.75,0.75,0.75,1.0) must map to <= (8,8,8), got {rich_325:?}"
        );

        // Published FOGRA39 / SWOP v2 + ISO 18619 BPC K-overprint shadow and mid-K targets.
        let ck = cmyk_to_srgb8(&default_cmyk, [1.0, 0.0, 0.0, 1.0]);
        assert!(
            ck[0] <= 4 && ck[1] <= 16 && (24..=38).contains(&ck[2]),
            "C+K BPC shadow out of coated range: {ck:?}"
        );
        let mk = cmyk_to_srgb8(&default_cmyk, [0.0, 1.0, 0.0, 1.0]);
        assert!(
            (20..=36).contains(&mk[0]) && mk[1] <= 6 && mk[2] <= 12,
            "M+K BPC shadow out of coated range: {mk:?}"
        );
        let yk = cmyk_to_srgb8(&default_cmyk, [0.0, 0.0, 1.0, 1.0]);
        assert!(
            (18..=35).contains(&yk[0]) && (16..=33).contains(&yk[1]) && yk[2] <= 8,
            "Y+K BPC shadow out of coated range: {yk:?}"
        );
        let cy_k = cmyk_to_srgb8(&default_cmyk, [1.0, 0.0, 1.0, 1.0]);
        assert!(
            cy_k[0] <= 4 && (4..=16).contains(&cy_k[1]) && cy_k[2] <= 4,
            "C+Y+K BPC shadow out of coated range: {cy_k:?}"
        );
        let my_k = cmyk_to_srgb8(&default_cmyk, [0.0, 1.0, 1.0, 1.0]);
        assert!(
            (18..=34).contains(&my_k[0]) && my_k[1] <= 4 && my_k[2] <= 4,
            "M+Y+K BPC shadow out of coated range: {my_k:?}"
        );
        let violet_k50 = cmyk_to_srgb8(&default_cmyk, [0.75, 1.0, 0.0, 0.5]);
        assert!(
            (48..=66).contains(&violet_k50[0])
                && violet_k50[1] <= 10
                && (76..=92).contains(&violet_k50[2]),
            "75%C 100%M 50%K BPC shadow out of coated range: {violet_k50:?}"
        );
        let red_k50 = cmyk_to_srgb8(&default_cmyk, [0.0, 1.0, 1.0, 0.5]);
        assert!(
            (130..=148).contains(&red_k50[0]) && red_k50[1] <= 8 && red_k50[2] <= 8,
            "100%M 100%Y 50%K BPC shadow out of coated range: {red_k50:?}"
        );
        let mid_cmyk = cmyk_to_srgb8(&default_cmyk, [0.5, 0.5, 0.5, 0.5]);
        assert!(
            (66..=86).contains(&mid_cmyk[0])
                && (60..=78).contains(&mid_cmyk[1])
                && (58..=76).contains(&mid_cmyk[2]),
            "50% CMYK midtone neutral out of coated range: {mid_cmyk:?}"
        );

        // Verify mean CIE76 across the 19 coated offset reference patches stays well below 1.0.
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

        // Verify strict luminance monotonicity across the full 4D CMYK hypercube (500+ grid walks).
        for ink in 0..4 {
            for a in 0..=4 {
                for b in 0..=4 {
                    for c in 0..=4 {
                        let fixed = [a as f32 * 0.25, b as f32 * 0.25, c as f32 * 0.25];
                        let mut last_y = f32::MAX;
                        for step in 0..=10 {
                            let mut cmyk = [0.0_f32; 4];
                            let mut fi = 0;
                            for (j, slot) in cmyk.iter_mut().enumerate() {
                                *slot = if j == ink {
                                    step as f32 * 0.1
                                } else {
                                    let v = fixed[fi];
                                    fi += 1;
                                    v
                                };
                            }
                            let y = to_xyz(cmyk)[1];
                            assert!(
                                y <= last_y + 1e-6,
                                "non-monotone luminance for ink={ink} cmyk={cmyk:?}: {y} > {last_y}"
                            );
                            last_y = y;
                        }
                    }
                }
            }
        }
    }
}
