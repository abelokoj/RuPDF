//! Shared spreadsheet print setup, smart width scaling, and horizontal column-band pagination.

use std::fmt::Write as _;

use rupdf_core::Diagnostics;

use super::super::markup::Pt;
use super::alpha_label;

/// Default portrait A4 paper dimensions in points.
const DEFAULT_PAPER_PT: (f32, f32) = (595.0, 842.0);
/// Default page margin in points.
const DEFAULT_MARGIN_PT: f32 = 36.0;
/// Space left and right of the text in a cell, together.
const CELL_PADDING_PT: f32 = 8.0;
/// Minimum automatic font/width scale before splitting columns across horizontal page bands.
const MIN_AUTO_SCALE: f32 = 0.60;
/// Minimum allowed scale when a sheet explicitly requests `fitToWidth`.
const MIN_FIT_SCALE: f32 = 0.35;
/// Maximum share of printable page width reserved for repeated header columns on continuation bands.
const MAX_REPEAT_WIDTH_RATIO: f32 = 0.45;
/// Outer table border allowance in points so fixed tables never clip on the right margin.
const TABLE_BORDER_SLACK_PT: f32 = 2.0;
/// Minimum readable column width in points after scaling.
const MIN_SCALED_COL_PT: f32 = 18.0;

/// Page orientation for a rendered worksheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SheetOrientation {
    Portrait,
    Landscape,
}

/// Workbook-declared print setup and pagination hints for a single worksheet.
#[derive(Debug, Clone, Default)]
pub(super) struct SheetPrintSetup {
    /// Base paper size `(short_side_pt, long_side_pt)` in portrait orientation.
    pub(super) paper_pt: Option<(f32, f32)>,
    /// Explicit left/right margin in points.
    pub(super) margin_pt: Option<f32>,
    /// Explicit page orientation, or `None` to choose automatically.
    pub(super) orientation: Option<SheetOrientation>,
    /// Whether fit-to-page mode (`fitToPage` / `scale-to-X`) is enabled.
    pub(super) fit_to_page: bool,
    /// Target horizontal page count (`Some(1)` = fit all columns on one page wide).
    pub(super) fit_to_width: Option<u32>,
    /// Target vertical page count (informational).
    pub(super) fit_to_height: Option<u32>,
    /// Explicit percentage scale (`10..=400`), honored when `!fit_to_page`.
    pub(super) scale_pct: Option<u32>,
    /// Optional repeating row-header column range `(start_col, end_col_inclusive)` in 0-based raw columns.
    pub(super) repeat_cols: Option<(usize, usize)>,
    /// Optional repeating header row range `(start_row, end_row_inclusive)` in 0-based raw rows.
    pub(super) repeat_rows: Option<(usize, usize)>,
    /// Optional print area `(r0, c0, r1, c1)` inclusive in 0-based raw indices.
    pub(super) print_area: Option<(usize, usize, usize, usize)>,
}

/// One horizontal slice of visible columns rendered as a page-width-safe table.
#[derive(Debug, Clone)]
pub(super) struct ColumnBand {
    /// Indices into the sheet's `visible_cols` slice rendered in this band (leading repeats first).
    pub(super) vis_indices: Vec<usize>,
    /// Resolved width in points for each entry in `vis_indices`.
    pub(super) widths_pt: Vec<f32>,
    /// Number of leading entries in `vis_indices` that are repeated row-header columns.
    pub(super) repeat_count: usize,
    /// First non-repeated visible column index in this band.
    pub(super) first_own_vis: usize,
    /// Last non-repeated visible column index in this band (inclusive).
    pub(super) last_own_vis: usize,
}

impl ColumnBand {
    /// Total border-box width in points for this band's `<table>`.
    pub(super) fn table_width_pt(&self) -> f32 {
        self.widths_pt.iter().sum::<f32>() + TABLE_BORDER_SLACK_PT
    }
}

/// Computed page setup, scale factor, typography adjustments, and horizontal column bands.
#[derive(Debug, Clone)]
pub(super) struct SheetLayoutPlan {
    pub(super) page_width_pt: f32,
    pub(super) page_height_pt: f32,
    pub(super) margin_pt: f32,
    pub(super) is_landscape: bool,
    pub(super) scale: f32,
    pub(super) font_size_pt: f32,
    pub(super) pad_v_pt: f32,
    pub(super) pad_h_pt: f32,
    pub(super) bands: Vec<ColumnBand>,
}

impl SheetLayoutPlan {
    /// Builds the `@page` and scaled table CSS rules for this worksheet plan.
    pub(super) fn page_css(&self) -> String {
        let mut css = format!(
            "@page {{ size: {} {}; margin: {}; }}",
            Pt(self.page_width_pt),
            Pt(self.page_height_pt),
            Pt(self.margin_pt),
        );
        let _ = write!(
            css,
            "\ntable.sheet {{ font-size: {}; }}
table.sheet td, table.sheet th {{ padding: {} {}; overflow-wrap: break-word; word-break: break-word; overflow: visible; }}
div.sheet-band-cont {{ break-before: page; page-break-before: always; }}
h3.sheet-band-title {{ font-size: 9.5pt; color: #4a5568; margin: 0 0 4pt 0; break-after: avoid; }}",
            Pt(self.font_size_pt),
            Pt(self.pad_v_pt),
            Pt(self.pad_h_pt),
        );
        css
    }
}

/// Maps `OOXML` / `BIFF8` numeric paper size codes to portrait `(width_pt, height_pt)`.
pub(super) const fn paper_size_pt(paper_code: u32) -> (f32, f32) {
    match paper_code {
        1 => (612.0, 792.0),  // US Letter
        3 => (792.0, 1224.0), // Tabloid
        5 => (612.0, 1008.0), // US Legal
        8 => (842.0, 1191.0), // A3
        11 => (420.0, 595.0), // A5
        _ => DEFAULT_PAPER_PT,
    }
}

/// Estimates a column's natural width in points from an optional explicit width and max cell text length.
pub(super) fn estimate_col_width_pt(explicit_pt: Option<f32>, max_chars: usize) -> f32 {
    if let Some(w) = explicit_pt
        && w.is_finite()
        && w > 0.0
    {
        return w.clamp(16.0, 360.0);
    }
    if max_chars == 0 {
        32.0
    } else {
        (max_chars as f32 * 5.2 + 10.0).clamp(28.0, 220.0)
    }
}

/// Writes cell text that may run over the empty cells after it, as spreadsheet programs show it.
///
/// `widths_pt` has the column of the text and the empty columns after it. The outer box has the
/// width of the first column, so that the text does not make this column wider.
pub(super) fn push_run_over(html: &mut String, widths_pt: &[f32], text: &str) {
    let inner = |width: f32| Pt((width - CELL_PADDING_PT).max(1.0));
    let (own, free) = (
        widths_pt.first().copied().unwrap_or(0.0),
        widths_pt.iter().sum(),
    );
    let _ = write!(
        html,
        "<div style=\"width:{}\"><div style=\"width:{}\">{text}</div></div>",
        inner(own),
        inner(free)
    );
}

/// Formats a human-readable column range label such as `"Columns I-O"` or `"Column A"`.
pub(super) fn column_range_label(first_raw_col: usize, last_raw_col: usize) -> String {
    let first = alpha_label(first_raw_col + 1, true);
    if first_raw_col == last_raw_col {
        format!("Column {first}")
    } else {
        let last = alpha_label(last_raw_col + 1, true);
        format!("Columns {first}-{last}")
    }
}

/// Plans orientation, smooth font/column scaling, and horizontal column-band pagination so
/// every visible column fits inside the printable page width without silent right-edge clipping.
pub(super) fn plan_sheet_layout(
    col_widths: &[f32],
    repeat_vis_cols: &[usize],
    setup: &SheetPrintSetup,
    base_font_pt: f32,
    sheet_name: &str,
    diagnostics: &Diagnostics,
) -> SheetLayoutPlan {
    let (raw_w, raw_h) = setup.paper_pt.unwrap_or(DEFAULT_PAPER_PT);
    let portrait_w = raw_w.min(raw_h).clamp(144.0, 4_000.0);
    let portrait_h = raw_w.max(raw_h).clamp(144.0, 4_000.0);
    let margin_pt = setup
        .margin_pt
        .unwrap_or(DEFAULT_MARGIN_PT)
        .clamp(12.0, 72.0);
    let portrait_printable = (portrait_w - 2.0 * margin_pt).max(120.0);

    let total_natural_w: f32 = col_widths.iter().copied().sum();
    let is_landscape = match setup.orientation {
        Some(SheetOrientation::Landscape) => true,
        Some(SheetOrientation::Portrait) => false,
        None => total_natural_w > portrait_printable - TABLE_BORDER_SLACK_PT,
    };

    let (page_width_pt, page_height_pt) = if is_landscape {
        (portrait_h, portrait_w)
    } else {
        (portrait_w, portrait_h)
    };
    let printable_width_pt = (page_width_pt - 2.0 * margin_pt).max(120.0);
    let usable_w = (printable_width_pt - TABLE_BORDER_SLACK_PT).max(100.0);

    if col_widths.is_empty() {
        return SheetLayoutPlan {
            page_width_pt,
            page_height_pt,
            margin_pt,
            is_landscape,
            scale: 1.0,
            font_size_pt: base_font_pt,
            pad_v_pt: 2.0,
            pad_h_pt: 4.0,
            bands: Vec::new(),
        };
    }

    let mut clean_repeats: Vec<usize> = repeat_vis_cols
        .iter()
        .copied()
        .filter(|&c| c < col_widths.len())
        .collect();
    clean_repeats.sort_unstable();
    clean_repeats.dedup();

    // When `fitToPage` is enabled and `fitToWidth` is omitted, OOXML defaults it to 1 unless
    // `fitToHeight` is explicitly requested on its own.
    let effective_fit_width = if setup.fit_to_page {
        match (setup.fit_to_width, setup.fit_to_height) {
            (Some(0), _) => None,
            (Some(fw), _) => Some(fw),
            (None, Some(fh)) if fh > 0 => None,
            (None, _) => Some(1),
        }
    } else {
        None
    };

    // Determine target scale according to explicit fit-to-page, explicit percentage scale, or auto.
    let (scale, mut bands, any_clamped) = if let Some(fw) = effective_fit_width {
        let target_total = usable_w * (fw as f32);
        let needed = if total_natural_w > 0.0 {
            (target_total / total_natural_w).min(1.0)
        } else {
            1.0
        };
        if needed >= MIN_FIT_SCALE {
            if fw == 1 {
                let (band, clamped) = single_band_fit(col_widths, needed, usable_w);
                (needed, vec![band], clamped)
            } else {
                let (packed, clamped) =
                    pack_column_bands(col_widths, &clean_repeats, needed, usable_w);
                (needed, packed, clamped)
            }
        } else {
            let fallback_scale = MIN_AUTO_SCALE;
            let (packed, clamped) =
                pack_column_bands(col_widths, &clean_repeats, fallback_scale, usable_w);
            diagnostics.warn(format!(
                "sheet '{sheet_name}': fitToWidth={fw} required scaling below {:.0}%; split across {} horizontal page band(s) to preserve all columns",
                MIN_FIT_SCALE * 100.0,
                packed.len()
            ));
            (fallback_scale, packed, clamped)
        }
    } else if !setup.fit_to_page
        && let Some(pct) = setup.scale_pct
        && pct > 0
    {
        let s = (pct as f32 / 100.0).clamp(MIN_FIT_SCALE, 2.0);
        let (packed, clamped) = pack_column_bands(col_widths, &clean_repeats, s, usable_w);
        (s, packed, clamped)
    } else if total_natural_w <= usable_w {
        let (band, clamped) = single_band_fit(col_widths, 1.0, usable_w);
        (1.0, vec![band], clamped)
    } else if total_natural_w * MIN_AUTO_SCALE <= usable_w {
        let s = (usable_w / total_natural_w).clamp(MIN_AUTO_SCALE, 1.0);
        let (band, clamped) = single_band_fit(col_widths, s, usable_w);
        (s, vec![band], clamped)
    } else {
        // Multi-band auto layout: compute minimum bands needed at 60%, then choose the largest
        // comfortable scale in [0.60, 0.85] that keeps the exact same band count.
        let (min_packed, min_clamped) =
            pack_column_bands(col_widths, &clean_repeats, MIN_AUTO_SCALE, usable_w);
        let min_band_count = min_packed.len();
        let mut chosen = (MIN_AUTO_SCALE, min_packed, min_clamped);
        for candidate in [0.85_f32, 0.78, 0.72, 0.66] {
            let (packed, clamped) =
                pack_column_bands(col_widths, &clean_repeats, candidate, usable_w);
            if packed.len() <= min_band_count {
                chosen = (candidate, packed, clamped);
                break;
            }
        }
        chosen
    };

    if any_clamped {
        diagnostics.warn(format!(
            "sheet '{sheet_name}': narrowed oversized column(s) to fit printable page width ({})",
            Pt(printable_width_pt)
        ));
    }

    // Defensive final guarantee: every band's width fits within `usable_w`.
    for band in &mut bands {
        let sum: f32 = band.widths_pt.iter().sum();
        if sum > usable_w && sum > 0.0 {
            let ratio = usable_w / sum;
            for w in &mut band.widths_pt {
                *w = (*w * ratio).max(4.0);
            }
        }
    }

    let font_scale = scale.clamp(0.45, 1.25);
    let font_size_pt = (base_font_pt * font_scale).clamp(5.0, base_font_pt * 1.25);
    let pad_v_pt = (2.0 * font_scale).clamp(1.0, 2.5);
    let pad_h_pt = (4.0 * font_scale).clamp(1.5, 4.5);

    SheetLayoutPlan {
        page_width_pt,
        page_height_pt,
        margin_pt,
        is_landscape,
        scale,
        font_size_pt,
        pad_v_pt,
        pad_h_pt,
        bands,
    }
}

fn single_band_fit(col_widths: &[f32], scale: f32, usable_w: f32) -> (ColumnBand, bool) {
    let mut clamped = false;
    let mut widths: Vec<f32> = col_widths
        .iter()
        .map(|&w| {
            let scaled = (w * scale).max(MIN_SCALED_COL_PT.min(usable_w));
            if scaled > usable_w {
                clamped = true;
                usable_w
            } else {
                scaled
            }
        })
        .collect();
    let sum: f32 = widths.iter().sum();
    if sum > usable_w && sum > 0.0 {
        let ratio = usable_w / sum;
        for w in &mut widths {
            *w = (*w * ratio).max(4.0);
        }
    }
    let last_own = col_widths.len().saturating_sub(1);
    (
        ColumnBand {
            vis_indices: (0..col_widths.len()).collect(),
            widths_pt: widths,
            repeat_count: 0,
            first_own_vis: 0,
            last_own_vis: last_own,
        },
        clamped,
    )
}

fn pack_column_bands(
    col_widths: &[f32],
    repeat_vis_cols: &[usize],
    scale: f32,
    usable_w: f32,
) -> (Vec<ColumnBand>, bool) {
    let mut any_clamped = false;
    let scaled: Vec<f32> = col_widths
        .iter()
        .map(|&w| {
            let s = (w * scale).max(MIN_SCALED_COL_PT.min(usable_w));
            if s > usable_w {
                any_clamped = true;
                usable_w
            } else {
                s
            }
        })
        .collect();

    // Only prepend repeated header columns on continuation bands when they leave ample room.
    let repeat_total: f32 = repeat_vis_cols.iter().map(|&c| scaled[c]).sum();
    let active_repeats: &[usize] =
        if !repeat_vis_cols.is_empty() && repeat_total <= usable_w * MAX_REPEAT_WIDTH_RATIO {
            repeat_vis_cols
        } else {
            &[]
        };

    let mut bands: Vec<ColumnBand> = Vec::new();
    let mut cursor = 0_usize;
    while cursor < scaled.len() {
        let is_continuation = !bands.is_empty();
        let mut vis_indices = Vec::new();
        let mut widths_pt = Vec::new();
        let mut used = 0.0_f32;
        let mut repeat_count = 0_usize;

        if is_continuation {
            for &rc in active_repeats {
                if rc < cursor {
                    vis_indices.push(rc);
                    widths_pt.push(scaled[rc]);
                    used += scaled[rc];
                    repeat_count += 1;
                }
            }
        }

        let first_own_vis = cursor;
        while cursor < scaled.len() {
            let w = scaled[cursor];
            let has_own = cursor > first_own_vis;
            if has_own && used + w > usable_w + 0.01 {
                break;
            }
            vis_indices.push(cursor);
            widths_pt.push(w);
            used += w;
            cursor += 1;
        }
        let last_own_vis = cursor.saturating_sub(1);

        // If `repeat_cols + single wide col` slightly exceeded `usable_w`, scale down proportionally.
        if used > usable_w && used > 0.0 {
            let ratio = usable_w / used;
            for w in &mut widths_pt {
                *w = (*w * ratio).max(4.0);
            }
        }

        bands.push(ColumnBand {
            vis_indices,
            widths_pt,
            repeat_count,
            first_own_vis,
            last_own_vis,
        });
    }

    (bands, any_clamped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printable_w(plan: &SheetLayoutPlan) -> f32 {
        plan.page_width_pt - 2.0 * plan.margin_pt
    }

    #[test]
    fn narrow_sheet_stays_portrait_and_unscaled() {
        let diag = Diagnostics::new();
        let widths = [80.0, 90.0, 70.0];
        let plan = plan_sheet_layout(
            &widths,
            &[],
            &SheetPrintSetup::default(),
            9.5,
            "Narrow",
            &diag,
        );
        assert!(!plan.is_landscape);
        assert_eq!(plan.bands.len(), 1);
        assert!((plan.scale - 1.0).abs() < 1e-4);
        assert!(plan.bands[0].table_width_pt() <= printable_w(&plan) + 0.1);
        assert!(diag.take().is_empty());
    }

    #[test]
    fn medium_sheet_switches_to_landscape_and_scales_smoothly() {
        let diag = Diagnostics::new();
        // 10 columns x 95pt = 950pt > portrait (523pt) and > landscape (770pt),
        // but 950 * 0.60 = 570pt <= 768pt -> fits on 1 landscape page smoothly!
        let widths = [95.0; 10];
        let plan = plan_sheet_layout(
            &widths,
            &[],
            &SheetPrintSetup::default(),
            9.5,
            "Medium",
            &diag,
        );
        assert!(plan.is_landscape);
        assert_eq!(plan.bands.len(), 1);
        assert!(plan.scale >= 0.60 && plan.scale < 0.90);
        assert!(plan.bands[0].table_width_pt() <= printable_w(&plan) + 0.1);
    }

    #[test]
    fn wide_15_column_sheet_splits_into_column_bands_with_repeating_headers() {
        let diag = Diagnostics::new();
        // 15 wide columns x 110pt = 1650pt -> requires 2+ horizontal bands on landscape A4.
        let widths = [110.0; 15];
        let plan = plan_sheet_layout(
            &widths,
            &[0],
            &SheetPrintSetup::default(),
            9.5,
            "Wide15",
            &diag,
        );
        assert!(plan.is_landscape);
        assert!(plan.bands.len() >= 2, "expected multi-band split");
        // Every column 0..15 appears as an own column across bands, and band 1+ repeats col 0.
        let mut covered = vec![false; 15];
        for (idx, band) in plan.bands.iter().enumerate() {
            assert!(
                band.table_width_pt() <= printable_w(&plan) + 0.5,
                "band {idx} width {} exceeds printable {}",
                band.table_width_pt(),
                printable_w(&plan)
            );
            if idx > 0 {
                assert_eq!(band.repeat_count, 1);
                assert_eq!(band.vis_indices[0], 0);
            }
            for &c in &band.vis_indices[band.repeat_count..] {
                covered[c] = true;
            }
        }
        assert!(
            covered.iter().all(|&c| c),
            "every column must be covered: {covered:?}"
        );
    }

    #[test]
    fn explicit_fit_to_width_1_fits_on_one_band_or_warns_when_extreme() {
        let diag = Diagnostics::new();
        let setup = SheetPrintSetup {
            fit_to_page: true,
            fit_to_width: Some(1),
            ..SheetPrintSetup::default()
        };
        let moderate = [100.0; 14]; // 1400pt -> 768/1400 = 0.55 >= 0.35 -> 1 band!
        let plan = plan_sheet_layout(&moderate, &[], &setup, 9.5, "Fit1", &diag);
        assert_eq!(plan.bands.len(), 1);
        assert!(plan.bands[0].table_width_pt() <= printable_w(&plan) + 0.5);
        assert!(diag.take().is_empty());

        let extreme = [100.0; 30]; // 3000pt -> 768/3000 = 0.256 < 0.35 -> split + warn!
        let plan2 = plan_sheet_layout(&extreme, &[], &setup, 9.5, "Extreme", &diag);
        assert!(plan2.bands.len() >= 2);
        assert!(
            diag.take()
                .iter()
                .any(|w| w.contains("fitToWidth=1") && w.contains("band")),
            "expected diagnostic warning for extreme fitToWidth"
        );
    }

    #[test]
    fn text_over_empty_cells_keeps_its_column_width() {
        let mut html = String::new();
        push_run_over(&mut html, &[40.0, 60.0], "text");
        assert!(html.starts_with("<div style=\"width:32"), "{html}");
        assert!(html.contains("<div style=\"width:92"), "{html}");
    }
}
