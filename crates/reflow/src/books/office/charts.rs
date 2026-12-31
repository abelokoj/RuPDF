//! Shared `OOXML` and `OpenDocument` chart extraction and inline `SVG` chart rendering.

use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::fmt::Write as _;

use rupdf_core::xml::{Node, escape_attribute};

use super::super::markup::{push_text, squeeze};
use super::{MAX_COLS, attr_local};

/// Maximum data points plotted per series in an inline `SVG` chart.
const MAX_PLOT_POINTS: usize = 64;
/// Maximum series plotted in one chart.
const MAX_PLOT_SERIES: usize = 16;

/// Default Office-inspired series palette.
const SERIES_PALETTE: [&str; 8] = [
    "#4f81bd", "#c0504d", "#9bbb59", "#8064a2", "#4bacc6", "#f79646", "#2c4d75", "#772c2a",
];

/// Supported chart visual families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ChartKind {
    #[default]
    Bar,
    HorizontalBar,
    Line,
    Pie,
    Scatter,
}

/// One data series extracted from a chart part.
#[derive(Debug, Clone, Default)]
pub(super) struct ChartSeriesData {
    pub(super) name: String,
    pub(super) values: Vec<Option<f64>>,
    pub(super) value_labels: Vec<String>,
    pub(super) color: Option<String>,
}

/// Normalized chart model shared by `PPTX`, `XLSX`, `ODP`, and `ODS` readers.
#[derive(Debug, Clone, Default)]
pub(super) struct ChartModel {
    pub(super) kind: ChartKind,
    /// Source XML chart tag or class (for diagnostics, e.g. `"barChart"` or `"chart:bar"`).
    pub(super) source_kind: String,
    pub(super) title: Option<String>,
    pub(super) category_axis_title: Option<String>,
    pub(super) value_axis_title: Option<String>,
    pub(super) categories: Vec<String>,
    pub(super) series: Vec<ChartSeriesData>,
    pub(super) show_legend: bool,
    pub(super) show_data_labels: bool,
    pub(super) extra_labels: Vec<String>,
}

impl ChartModel {
    /// Returns `true` when the chart carries at least a title, category, series, or label.
    pub(super) fn has_content(&self) -> bool {
        self.title.is_some()
            || !self.categories.is_empty()
            || !self.series.is_empty()
            || !self.extra_labels.is_empty()
    }
}

/// Parses an `OOXML` `DrawingML` chart document (`ppt/charts/chart*.xml` or `xl/charts/chart*.xml`).
pub(super) fn parse_ooxml_chart(
    root: Node<'_>,
    resolve_fill_color: &dyn Fn(Node<'_>) -> Option<String>,
) -> Option<ChartModel> {
    let chart_node = root.child("chart").unwrap_or(root);
    let mut model = ChartModel {
        title: chart_node.child("title").and_then(extract_ooxml_title),
        show_legend: chart_node.child("legend").is_some(),
        ..ChartModel::default()
    };

    let plot = chart_node.child("plotArea").unwrap_or(chart_node);

    // Axis titles (`<c:catAx>`, `<c:dateAx>`, `<c:serAx>`, `<c:valAx>`).
    for elem in plot.elements() {
        match elem.local_name() {
            "catAx" | "dateAx" | "serAx" if model.category_axis_title.is_none() => {
                model.category_axis_title = elem.child("title").and_then(extract_ooxml_title);
            }
            "valAx" if model.value_axis_title.is_none() => {
                model.value_axis_title = elem.child("title").and_then(extract_ooxml_title);
            }
            _ => {}
        }
    }

    struct RawSeries {
        name: String,
        categories: BTreeMap<usize, String>,
        values: BTreeMap<usize, String>,
        color: Option<String>,
        data_labels: Vec<String>,
    }

    let mut raw_series: Vec<RawSeries> = Vec::new();

    for elem in plot.elements() {
        let name = elem.local_name();
        if !name.ends_with("Chart") {
            continue;
        }
        if model.source_kind.is_empty() {
            model.source_kind = name.to_owned();
            model.kind = classify_ooxml_chart(elem, name);
        }
        if elem.child("dLbls").is_some_and(ooxml_dlbls_show_values) {
            model.show_data_labels = true;
        }
        for ser in elem
            .elements()
            .filter(|n| n.matches("ser"))
            .take(MAX_PLOT_SERIES.saturating_sub(raw_series.len()))
        {
            if ser.child("dLbls").is_some_and(ooxml_dlbls_show_values) {
                model.show_data_labels = true;
            }
            let s_idx = raw_series.len();
            let s_name =
                extract_ooxml_series_tx(ser).unwrap_or_else(|| format!("Series {}", s_idx + 1));
            let categories = ser
                .child("cat")
                .or_else(|| ser.child("xVal"))
                .map(extract_ooxml_pts)
                .unwrap_or_default();
            let values = ser
                .child("val")
                .or_else(|| ser.child("yVal"))
                .map(extract_ooxml_pts)
                .unwrap_or_default();
            let color = ser.child("spPr").and_then(|sp| {
                sp.child("solidFill")
                    .and_then(resolve_fill_color)
                    .or_else(|| {
                        sp.child("ln")
                            .and_then(|ln| ln.child("solidFill"))
                            .and_then(resolve_fill_color)
                    })
            });
            let mut data_labels = Vec::new();
            if let Some(dlbls) = ser.child("dLbls") {
                for dlbl in dlbls.elements().filter(|n| n.matches("dLbl")) {
                    if let Some(txt) = dlbl.child("tx").and_then(extract_ooxml_tx_text) {
                        data_labels.push(txt);
                    }
                }
            }
            raw_series.push(RawSeries {
                name: s_name,
                categories,
                values,
                color,
                data_labels,
            });
        }
    }

    let total_pts = raw_series
        .iter()
        .filter_map(|s| {
            s.values
                .keys()
                .next_back()
                .copied()
                .into_iter()
                .chain(s.categories.keys().next_back().copied())
                .max()
                .map(|k| k.saturating_add(1))
        })
        .max()
        .unwrap_or(0)
        .min(MAX_PLOT_POINTS);

    let mut categories = Vec::with_capacity(total_pts);
    for i in 0..total_pts {
        let label = raw_series
            .iter()
            .find_map(|s| s.categories.get(&i).cloned())
            .unwrap_or_else(|| format!("{}", i + 1));
        categories.push(label);
    }
    model.categories = categories;

    for raw in raw_series {
        let mut values = Vec::with_capacity(total_pts);
        let mut value_labels = Vec::with_capacity(total_pts);
        for i in 0..total_pts {
            if let Some(s) = raw.values.get(&i) {
                let num = s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
                values.push(num);
                value_labels.push(format_chart_num_str(s));
            } else {
                values.push(None);
                value_labels.push(String::new());
            }
        }
        model.extra_labels.extend(raw.data_labels);
        model.series.push(ChartSeriesData {
            name: raw.name,
            values,
            value_labels,
            color: raw.color,
        });
    }

    if model.source_kind.is_empty() {
        model.source_kind = "chart".to_owned();
    }
    model.has_content().then_some(model)
}

fn classify_ooxml_chart(elem: Node<'_>, name: &str) -> ChartKind {
    match name {
        "barChart" | "bar3DChart" => {
            let is_horizontal = elem
                .child("barDir")
                .and_then(|d| attr_local(d, "val"))
                .is_some_and(|v| v.eq_ignore_ascii_case("bar"));
            if is_horizontal {
                ChartKind::HorizontalBar
            } else {
                ChartKind::Bar
            }
        }
        "pieChart" | "pie3DChart" | "ofPieChart" | "doughnutChart" => ChartKind::Pie,
        "scatterChart" | "bubbleChart" => ChartKind::Scatter,
        "lineChart" | "line3DChart" | "areaChart" | "area3DChart" | "radarChart" | "stockChart" => {
            ChartKind::Line
        }
        _ => ChartKind::Bar,
    }
}

fn ooxml_dlbls_show_values(dlbls: Node<'_>) -> bool {
    dlbls
        .child("showVal")
        .and_then(|n| attr_local(n, "val"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn extract_ooxml_title(title: Node<'_>) -> Option<String> {
    if let Some(tx) = title.child("tx") {
        return extract_ooxml_tx_text(tx);
    }
    let text = squeeze(&title.text());
    (!text.is_empty()).then_some(text)
}

/// Extracts text from an `OOXML` `<c:tx>` without leaking `<c:f>` spreadsheet formula references.
fn extract_ooxml_tx_text(tx: Node<'_>) -> Option<String> {
    if let Some(rich) = tx.child("rich") {
        let parts: Vec<String> = rich
            .find_all("p")
            .map(|p| squeeze(&p.text()))
            .filter(|s| !s.is_empty())
            .collect();
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    if let Some(cache) = tx.find("strCache").or_else(|| tx.child("strLit")) {
        let parts: Vec<String> = cache
            .elements()
            .filter(|n| n.matches("pt"))
            .filter_map(|pt| pt.child("v"))
            .map(|v| squeeze(&v.text()))
            .filter(|s| !s.is_empty())
            .collect();
        if !parts.is_empty() {
            return Some(parts.join(" "));
        }
    }
    tx.child("v")
        .map(|v| squeeze(&v.text()))
        .filter(|s| !s.is_empty())
}

fn extract_ooxml_series_tx(ser: Node<'_>) -> Option<String> {
    ser.child("tx").and_then(extract_ooxml_tx_text)
}

fn extract_ooxml_pts(container: Node<'_>) -> BTreeMap<usize, String> {
    // Handle multi-level category caches by combining levels per point index.
    if let Some(ml) = container.find("multiLvlStrCache") {
        let mut combined: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for lvl in ml.elements().filter(|n| n.matches("lvl")) {
            for (pos, pt) in lvl.elements().filter(|n| n.matches("pt")).enumerate() {
                let idx = attr_local(pt, "idx")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(pos);
                if idx < MAX_COLS
                    && let Some(v) = pt.child("v")
                {
                    let txt = squeeze(&v.text());
                    if !txt.is_empty() {
                        combined.entry(idx).or_default().push(txt);
                    }
                }
            }
        }
        return combined
            .into_iter()
            .map(|(k, parts)| (k, parts.join(" / ")))
            .collect();
    }

    let mut pts = BTreeMap::new();
    for (pos, pt) in container.find_all("pt").enumerate() {
        let idx = attr_local(pt, "idx")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(pos);
        if idx < MAX_COLS
            && let Some(v) = pt.child("v")
        {
            pts.insert(idx, v.text().trim().to_owned());
        }
    }
    pts
}

/// Parses an `OpenDocument` embedded chart (`Object N/content.xml` containing `<chart:chart>`).
pub(super) fn parse_odf_chart(root: Node<'_>) -> Option<ChartModel> {
    let chart_node = root
        .child("body")
        .and_then(|b| b.child("chart"))
        .and_then(|c| c.child("chart"))
        .or_else(|| root.find("chart"))?;
    if !chart_node.matches("chart") {
        return None;
    }

    // Read automatic chart styles for vertical bar direction and series fill/stroke colors.
    let mut style_colors: BTreeMap<String, String> = BTreeMap::new();
    let mut vertical_styles: Vec<String> = Vec::new();
    for container in ["styles", "automatic-styles"] {
        let Some(c) = root.child(container) else {
            continue;
        };
        for st in c.elements().filter(|n| n.matches("style")) {
            let Some(name) = attr_local(st, "name") else {
                continue;
            };
            if let Some(cp) = st.child("chart-properties")
                && attr_local(cp, "vertical") == Some("true")
            {
                vertical_styles.push(name.to_owned());
            }
            if let Some(gp) = st.child("graphic-properties") {
                let color = attr_local(gp, "fill-color")
                    .filter(|c| !c.eq_ignore_ascii_case("none"))
                    .or_else(|| attr_local(gp, "stroke-color"));
                if let Some(c) = color {
                    style_colors.insert(name.to_owned(), c.to_owned());
                }
            }
        }
    }

    let raw_class = attr_local(chart_node, "class").unwrap_or("chart:bar");
    let class_local = raw_class.rsplit(':').next().unwrap_or(raw_class);
    let plot_area = chart_node.child("plot-area");
    let plot_vertical = plot_area
        .and_then(|p| attr_local(p, "style-name"))
        .is_some_and(|sn| vertical_styles.iter().any(|v| v == sn));

    let kind = match class_local {
        "bar" if plot_vertical => ChartKind::HorizontalBar,
        "bar" => ChartKind::Bar,
        "circle" | "ring" => ChartKind::Pie,
        "scatter" | "bubble" => ChartKind::Scatter,
        "line" | "area" | "radar" | "filled-radar" | "stock" => ChartKind::Line,
        _ => ChartKind::Bar,
    };

    let main_title = chart_node
        .child("title")
        .map(|t| squeeze(&t.text()))
        .filter(|s| !s.is_empty());
    let subtitle = chart_node
        .child("subtitle")
        .map(|t| squeeze(&t.text()))
        .filter(|s| !s.is_empty());
    let title = match (main_title, subtitle) {
        (Some(t), Some(sub)) => Some(format!("{t} - {sub}")),
        (Some(t), None) => Some(t),
        (None, Some(sub)) => Some(sub),
        (None, None) => None,
    };

    let mut category_axis_title = None;
    let mut value_axis_title = None;
    let mut series_colors: Vec<Option<String>> = Vec::new();
    let mut show_data_labels = false;

    if let Some(pa) = plot_area {
        for child in pa.elements() {
            match child.local_name() {
                "axis" => {
                    let dim = attr_local(child, "dimension").unwrap_or("");
                    let ax_title = child
                        .child("title")
                        .map(|t| squeeze(&t.text()))
                        .filter(|s| !s.is_empty());
                    match dim {
                        "x" if category_axis_title.is_none() => category_axis_title = ax_title,
                        "y" if value_axis_title.is_none() => value_axis_title = ax_title,
                        _ => {}
                    }
                }
                "series" => {
                    let color = attr_local(child, "style-name")
                        .and_then(|sn| style_colors.get(sn))
                        .cloned();
                    series_colors.push(color);
                    if child.child("data-label").is_some() {
                        show_data_labels = true;
                    }
                }
                _ => {}
            }
        }
    }

    let mut model = ChartModel {
        kind,
        source_kind: raw_class.to_owned(),
        title,
        category_axis_title,
        value_axis_title,
        show_legend: chart_node.child("legend").is_some(),
        show_data_labels,
        ..ChartModel::default()
    };

    // Parse embedded `<table:table>` local data table (`local-table`).
    if let Some(table) = chart_node.child("table") {
        let mut header_rows: Vec<Vec<(String, Option<f64>)>> = Vec::new();
        let mut body_rows: Vec<Vec<(String, Option<f64>)>> = Vec::new();

        for child in table.elements() {
            match child.local_name() {
                "table-header-rows" => {
                    for row in child.elements().filter(|n| n.matches("table-row")) {
                        if header_rows.len() < 4 {
                            header_rows.push(parse_odf_chart_row(row));
                        }
                    }
                }
                "table-rows" => {
                    for row in child
                        .elements()
                        .filter(|n| n.matches("table-row"))
                        .take(MAX_PLOT_POINTS)
                    {
                        body_rows.push(parse_odf_chart_row(row));
                    }
                }
                "table-row" => {
                    if body_rows.len() < MAX_PLOT_POINTS {
                        body_rows.push(parse_odf_chart_row(child));
                    }
                }
                _ => {}
            }
        }

        // If `<table:table-header-rows>` was omitted, detect a string header row at row 0.
        if header_rows.is_empty()
            && body_rows.len() >= 2
            && body_rows[0]
                .iter()
                .skip(1)
                .any(|(txt, num)| !txt.is_empty() && num.is_none())
        {
            header_rows.push(body_rows.remove(0));
        }

        let max_cols = header_rows
            .iter()
            .chain(body_rows.iter())
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .min(MAX_PLOT_SERIES + 1);

        if max_cols >= 2 && !body_rows.is_empty() {
            let num_series = (max_cols - 1).min(MAX_PLOT_SERIES);
            let mut series_names: Vec<String> = (0..num_series)
                .map(|s| {
                    header_rows
                        .first()
                        .and_then(|hr| hr.get(s + 1))
                        .map(|(txt, _)| txt.trim().to_owned())
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| format!("Series {}", s + 1))
                })
                .collect();

            let mut categories = Vec::with_capacity(body_rows.len());
            let mut series_vals: Vec<Vec<Option<f64>>> = vec![Vec::new(); num_series];
            let mut series_lbls: Vec<Vec<String>> = vec![Vec::new(); num_series];

            for (r_idx, row) in body_rows.iter().enumerate() {
                let cat = row
                    .first()
                    .map(|(txt, _)| txt.trim().to_owned())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| format!("{}", r_idx + 1));
                categories.push(cat);
                for s in 0..num_series {
                    if let Some((txt, num)) = row.get(s + 1) {
                        series_vals[s].push(*num);
                        let lbl = if !txt.is_empty() {
                            txt.clone()
                        } else if let Some(n) = num {
                            format_chart_f64(*n)
                        } else {
                            String::new()
                        };
                        series_lbls[s].push(lbl);
                    } else {
                        series_vals[s].push(None);
                        series_lbls[s].push(String::new());
                    }
                }
            }

            model.categories = categories;
            for s in 0..num_series {
                model.series.push(ChartSeriesData {
                    name: std::mem::take(&mut series_names[s]),
                    values: std::mem::take(&mut series_vals[s]),
                    value_labels: std::mem::take(&mut series_lbls[s]),
                    color: series_colors.get(s).cloned().flatten(),
                });
            }
        }
    }

    model.has_content().then_some(model)
}

fn parse_odf_chart_row(row: Node<'_>) -> Vec<(String, Option<f64>)> {
    let mut cells = Vec::new();
    for cell in row.elements() {
        if cells.len() >= MAX_PLOT_SERIES + 2 {
            break;
        }
        if !cell.matches("table-cell") && !cell.matches("covered-table-cell") {
            continue;
        }
        let repeat = attr_local(cell, "number-columns-repeated")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .min((MAX_PLOT_SERIES + 2).saturating_sub(cells.len()));
        let text = squeeze(&cell.text());
        let num = attr_local(cell, "value")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .or_else(|| text.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let display = if !text.is_empty() {
            text
        } else if let Some(n) = num {
            format_chart_f64(n)
        } else {
            String::new()
        };
        for _ in 0..repeat {
            cells.push((display.clone(), num));
        }
    }
    // Trim trailing empty cells.
    while cells
        .last()
        .is_some_and(|(t, n)| t.is_empty() && n.is_none())
    {
        cells.pop();
    }
    cells
}

/// Renders a [`ChartModel`] as a self-contained inline `SVG` with crisp vector graphics and
/// real `<text>` elements for all titles, axes, categories, legend entries, and data values.
pub(super) fn render_chart_svg(model: &ChartModel, width_pt: f32, height_pt: f32) -> String {
    let w = width_pt.clamp(140.0, 1_440.0);
    let h = height_pt.clamp(90.0, 1_080.0);
    let title_fs = (h * 0.068).clamp(8.5, 13.0);
    let label_fs = (h * 0.045).clamp(6.0, 9.0);
    let val_fs = (h * 0.040).clamp(5.5, 8.0);

    let mut svg = String::with_capacity(2048);
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.1} {h:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" style=\"width:100%;height:100%;display:block;\">"
    );
    let _ = write!(
        svg,
        "<rect x=\"0.5\" y=\"0.5\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#ffffff\" stroke=\"#cbd5e0\" stroke-width=\"0.75\"/>",
        w - 1.0,
        h - 1.0
    );

    let mut top_y = 8.0_f32;
    if let Some(title) = &model.title {
        top_y += title_fs;
        svg_text(
            &mut svg,
            w * 0.5,
            top_y,
            title_fs,
            true,
            "middle",
            "#1a202c",
            title,
        );
        top_y += 6.0;
    }

    // Legend row under title (for non-pie charts; pie charts draw a side legend with slices).
    let show_series_legend = model.kind != ChartKind::Pie
        && !model.series.is_empty()
        && (model.show_legend
            || model.series.len() > 1
            || model.series.iter().any(|s| !s.name.is_empty()));
    if show_series_legend {
        let count = model.series.len();
        let cols_per_row = ((w - 20.0) / 88.0).floor().max(1.0) as usize;
        let rows = count.div_ceil(cols_per_row);
        let slot_w = (w - 20.0) / (count.min(cols_per_row) as f32);
        for (idx, ser) in model.series.iter().enumerate() {
            let row = idx / cols_per_row;
            let col = idx % cols_per_row;
            let lx = 10.0 + col as f32 * slot_w;
            let ly = top_y + row as f32 * (label_fs + 4.0);
            let color = series_color(ser, idx);
            let _ = write!(
                svg,
                "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"7\" height=\"7\" fill=\"{}\"/>",
                ly + 1.0,
                escape_attribute(color)
            );
            svg_text(
                &mut svg,
                lx + 10.0,
                ly + label_fs,
                label_fs,
                false,
                "start",
                "#2d3748",
                &ser.name,
            );
        }
        top_y += rows as f32 * (label_fs + 4.0) + 4.0;
    }

    let total_pts = model.series.len().saturating_mul(model.categories.len());
    let emit_value_labels = model.show_data_labels || total_pts <= 32;

    match model.kind {
        ChartKind::Pie => render_pie_plot(&mut svg, model, w, h, top_y, label_fs),
        ChartKind::HorizontalBar => render_hbar_plot(
            &mut svg,
            model,
            PlotBox {
                w,
                h,
                top_y,
                label_fs,
                val_fs,
                emit_value_labels,
            },
        ),
        ChartKind::Line | ChartKind::Scatter => render_line_plot(
            &mut svg,
            model,
            PlotBox {
                w,
                h,
                top_y,
                label_fs,
                val_fs,
                emit_value_labels,
            },
        ),
        ChartKind::Bar => render_bar_plot(
            &mut svg,
            model,
            PlotBox {
                w,
                h,
                top_y,
                label_fs,
                val_fs,
                emit_value_labels,
            },
        ),
    }

    if !model.extra_labels.is_empty() {
        let joined = model.extra_labels.join(" ");
        svg_text(
            &mut svg,
            w * 0.5,
            h - 3.0,
            val_fs,
            false,
            "middle",
            "#4a5568",
            &joined,
        );
    }

    svg.push_str("</svg>");
    svg
}

#[derive(Clone, Copy)]
struct PlotBox {
    w: f32,
    h: f32,
    top_y: f32,
    label_fs: f32,
    val_fs: f32,
    emit_value_labels: bool,
}

fn value_range(model: &ChartModel) -> (f64, f64) {
    let mut min_v = 0.0_f64;
    let mut max_v = 0.0_f64;
    let mut any = false;
    for ser in &model.series {
        for v in ser.values.iter().flatten() {
            if !any {
                min_v = v.min(0.0);
                max_v = v.max(0.0);
                any = true;
            } else {
                min_v = min_v.min(*v);
                max_v = max_v.max(*v);
            }
        }
    }
    if !any || (max_v - min_v).abs() < f64::EPSILON {
        (0.0, 1.0)
    } else {
        (min_v, max_v * 1.08)
    }
}

fn render_bar_plot(svg: &mut String, model: &ChartModel, pb: PlotBox) {
    let left_pad = if model.value_axis_title.is_some() {
        50.0_f32
    } else {
        38.0
    };
    let right_pad = 12.0_f32;
    let bottom_pad = if model.category_axis_title.is_some() {
        30.0_f32
    } else {
        20.0
    };
    let px0 = left_pad.min(pb.w * 0.35);
    let px1 = (pb.w - right_pad).max(px0 + 20.0);
    let py0 = (pb.top_y + 8.0).min(pb.h * 0.55);
    let py1 = (pb.h - bottom_pad).max(py0 + 20.0);
    let pw = px1 - px0;
    let ph = py1 - py0;

    let (min_v, max_v) = value_range(model);
    let span = (max_v - min_v).max(f64::EPSILON);
    let y_of = |v: f64| py1 - ((v - min_v) / span) as f32 * ph;
    let zero_y = y_of(0.0).clamp(py0, py1);

    draw_y_grid_and_axes(svg, model, px0, px1, py0, py1, min_v, max_v, pb.label_fs);

    let n_cats = model.categories.len().max(1);
    let n_ser = model.series.len().max(1);
    let group_w = pw / n_cats as f32;
    let inner_w = (group_w * 0.78).max(2.0);
    let bar_w = (inner_w / n_ser as f32).max(1.5);
    let group_margin = (group_w - bar_w * n_ser as f32) * 0.5;

    for (c_idx, cat) in model.categories.iter().enumerate() {
        let gx = px0 + c_idx as f32 * group_w;
        for (s_idx, ser) in model.series.iter().enumerate() {
            let Some(val) = ser.values.get(c_idx).copied().flatten() else {
                continue;
            };
            let vy = y_of(val).clamp(py0, py1);
            let bx = gx + group_margin + s_idx as f32 * bar_w;
            let (by, bh) = if val >= 0.0 {
                (vy, (zero_y - vy).max(1.0))
            } else {
                (zero_y, (vy - zero_y).max(1.0))
            };
            let color = series_color(ser, s_idx);
            let _ = write!(
                svg,
                "<rect x=\"{bx:.1}\" y=\"{by:.1}\" width=\"{:.1}\" height=\"{bh:.1}\" fill=\"{}\"/>",
                (bar_w - 0.8).max(1.0),
                escape_attribute(color)
            );
            if pb.emit_value_labels {
                let lbl = ser
                    .value_labels
                    .get(c_idx)
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| format_chart_f64(val));
                let ly = if val >= 0.0 {
                    (by - 2.0).max(py0 + pb.val_fs)
                } else {
                    (by + bh + pb.val_fs).min(py1)
                };
                svg_text(
                    svg,
                    bx + bar_w * 0.5,
                    ly,
                    pb.val_fs,
                    false,
                    "middle",
                    "#2d3748",
                    &lbl,
                );
            }
        }
        svg_text(
            svg,
            gx + group_w * 0.5,
            py1 + pb.label_fs + 2.0,
            pb.label_fs,
            false,
            "middle",
            "#2d3748",
            cat,
        );
    }

    if let Some(ax) = &model.category_axis_title {
        svg_text(
            svg,
            (px0 + px1) * 0.5,
            pb.h - 4.0,
            pb.label_fs,
            true,
            "middle",
            "#4a5568",
            ax,
        );
    }
}

fn render_hbar_plot(svg: &mut String, model: &ChartModel, pb: PlotBox) {
    let left_pad = 64.0_f32.min(pb.w * 0.35);
    let right_pad = 28.0_f32;
    let bottom_pad = if model.value_axis_title.is_some() {
        26.0_f32
    } else {
        18.0
    };
    let px0 = left_pad;
    let px1 = (pb.w - right_pad).max(px0 + 24.0);
    let py0 = (pb.top_y + 4.0).min(pb.h * 0.55);
    let py1 = (pb.h - bottom_pad).max(py0 + 20.0);
    let pw = px1 - px0;
    let ph = py1 - py0;

    let (min_v, max_v) = value_range(model);
    let span = (max_v - min_v).max(f64::EPSILON);
    let x_of = |v: f64| px0 + ((v - min_v) / span) as f32 * pw;
    let zero_x = x_of(0.0).clamp(px0, px1);

    // Vertical grid lines + X ticks.
    for tick in 0..=4 {
        let frac = tick as f64 / 4.0;
        let val = min_v + span * frac;
        let tx = x_of(val);
        let _ = write!(
            svg,
            "<line x1=\"{tx:.1}\" y1=\"{py0:.1}\" x2=\"{tx:.1}\" y2=\"{py1:.1}\" stroke=\"#e2e8f0\" stroke-width=\"0.5\"/>"
        );
        svg_text(
            svg,
            tx,
            py1 + pb.label_fs + 1.5,
            pb.label_fs,
            false,
            "middle",
            "#4a5568",
            &format_chart_f64(val),
        );
    }
    let _ = write!(
        svg,
        "<line x1=\"{px0:.1}\" y1=\"{py0:.1}\" x2=\"{px0:.1}\" y2=\"{py1:.1}\" stroke=\"#718096\" stroke-width=\"0.75\"/>\
         <line x1=\"{px0:.1}\" y1=\"{py1:.1}\" x2=\"{px1:.1}\" y2=\"{py1:.1}\" stroke=\"#718096\" stroke-width=\"0.75\"/>"
    );

    let n_cats = model.categories.len().max(1);
    let n_ser = model.series.len().max(1);
    let group_h = ph / n_cats as f32;
    let bar_h = ((group_h * 0.76) / n_ser as f32).max(2.0);
    let group_margin = (group_h - bar_h * n_ser as f32) * 0.5;

    for (c_idx, cat) in model.categories.iter().enumerate() {
        let gy = py0 + c_idx as f32 * group_h;
        svg_text(
            svg,
            px0 - 4.0,
            gy + group_h * 0.5 + pb.label_fs * 0.35,
            pb.label_fs,
            false,
            "end",
            "#2d3748",
            cat,
        );
        for (s_idx, ser) in model.series.iter().enumerate() {
            let Some(val) = ser.values.get(c_idx).copied().flatten() else {
                continue;
            };
            let vx = x_of(val).clamp(px0, px1);
            let by = gy + group_margin + s_idx as f32 * bar_h;
            let (bx, bw) = if val >= 0.0 {
                (zero_x, (vx - zero_x).max(1.0))
            } else {
                (vx, (zero_x - vx).max(1.0))
            };
            let color = series_color(ser, s_idx);
            let _ = write!(
                svg,
                "<rect x=\"{bx:.1}\" y=\"{by:.1}\" width=\"{bw:.1}\" height=\"{:.1}\" fill=\"{}\"/>",
                (bar_h - 0.8).max(1.0),
                escape_attribute(color)
            );
            if pb.emit_value_labels {
                let lbl = ser
                    .value_labels
                    .get(c_idx)
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| format_chart_f64(val));
                svg_text(
                    svg,
                    (bx + bw + 3.0).min(pb.w - 4.0),
                    by + bar_h * 0.5 + pb.val_fs * 0.35,
                    pb.val_fs,
                    false,
                    "start",
                    "#2d3748",
                    &lbl,
                );
            }
        }
    }

    if let Some(ax) = &model.value_axis_title {
        svg_text(
            svg,
            (px0 + px1) * 0.5,
            pb.h - 3.0,
            pb.label_fs,
            true,
            "middle",
            "#4a5568",
            ax,
        );
    }
    if let Some(ax) = &model.category_axis_title {
        svg_text(
            svg,
            6.0,
            pb.top_y + pb.label_fs,
            pb.label_fs,
            true,
            "start",
            "#4a5568",
            ax,
        );
    }
}

fn render_line_plot(svg: &mut String, model: &ChartModel, pb: PlotBox) {
    let left_pad = if model.value_axis_title.is_some() {
        50.0_f32
    } else {
        38.0
    };
    let right_pad = 14.0_f32;
    let bottom_pad = if model.category_axis_title.is_some() {
        30.0_f32
    } else {
        20.0
    };
    let px0 = left_pad.min(pb.w * 0.35);
    let px1 = (pb.w - right_pad).max(px0 + 20.0);
    let py0 = (pb.top_y + 8.0).min(pb.h * 0.55);
    let py1 = (pb.h - bottom_pad).max(py0 + 20.0);
    let pw = px1 - px0;
    let ph = py1 - py0;

    let (min_v, max_v) = value_range(model);
    let span = (max_v - min_v).max(f64::EPSILON);
    let y_of = |v: f64| py1 - ((v - min_v) / span) as f32 * ph;

    draw_y_grid_and_axes(svg, model, px0, px1, py0, py1, min_v, max_v, pb.label_fs);

    let n_cats = model.categories.len().max(1);
    let x_of = |idx: usize| {
        if n_cats <= 1 {
            px0 + pw * 0.5
        } else {
            px0 + (idx as f32 / (n_cats - 1) as f32) * pw
        }
    };

    for (c_idx, cat) in model.categories.iter().enumerate() {
        svg_text(
            svg,
            x_of(c_idx),
            py1 + pb.label_fs + 2.0,
            pb.label_fs,
            false,
            "middle",
            "#2d3748",
            cat,
        );
    }

    for (s_idx, ser) in model.series.iter().enumerate() {
        let color = series_color(ser, s_idx);
        let mut pts_attr = String::new();
        let mut coords: Vec<(f32, f32, usize, f64)> = Vec::new();
        for (c_idx, val_opt) in ser.values.iter().enumerate() {
            let Some(val) = *val_opt else {
                continue;
            };
            let cx = x_of(c_idx);
            let cy = y_of(val).clamp(py0, py1);
            if !pts_attr.is_empty() {
                pts_attr.push(' ');
            }
            let _ = write!(pts_attr, "{cx:.1},{cy:.1}");
            coords.push((cx, cy, c_idx, val));
        }
        if model.kind == ChartKind::Line && coords.len() >= 2 {
            let _ = write!(
                svg,
                "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"1.75\" points=\"{pts_attr}\"/>",
                escape_attribute(color)
            );
        }
        for (cx, cy, c_idx, val) in coords {
            let _ = write!(
                svg,
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"2.5\" fill=\"{}\"/>",
                escape_attribute(color)
            );
            if pb.emit_value_labels {
                let lbl = ser
                    .value_labels
                    .get(c_idx)
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| format_chart_f64(val));
                svg_text(
                    svg,
                    cx,
                    (cy - 4.0).max(py0 + pb.val_fs),
                    pb.val_fs,
                    false,
                    "middle",
                    "#2d3748",
                    &lbl,
                );
            }
        }
    }

    if let Some(ax) = &model.category_axis_title {
        svg_text(
            svg,
            (px0 + px1) * 0.5,
            pb.h - 4.0,
            pb.label_fs,
            true,
            "middle",
            "#4a5568",
            ax,
        );
    }
}

fn render_pie_plot(
    svg: &mut String,
    model: &ChartModel,
    w: f32,
    h: f32,
    top_y: f32,
    label_fs: f32,
) {
    let Some(ser) = model.series.first() else {
        return;
    };
    let slices: Vec<(String, f64, String)> = model
        .categories
        .iter()
        .enumerate()
        .filter_map(|(i, cat)| {
            let v = ser.values.get(i).copied().flatten()?.abs();
            let lbl = ser
                .value_labels
                .get(i)
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| format_chart_f64(v));
            Some((cat.clone(), v, lbl))
        })
        .collect();
    let total: f64 = slices.iter().map(|(_, v, _)| *v).sum();

    let avail_h = (h - top_y - 10.0).max(30.0);
    let pie_area_w = w * 0.52;
    let r = (pie_area_w * 0.44).min(avail_h * 0.44).max(14.0);
    let cx = pie_area_w * 0.5 + 4.0;
    let cy = top_y + avail_h * 0.5;

    if total > 0.0 {
        let mut angle = -TAU * 0.25;
        for (idx, (_, val, _)) in slices.iter().enumerate() {
            if *val <= 0.0 {
                continue;
            }
            let frac = (*val / total) as f32;
            let color = SERIES_PALETTE[idx % SERIES_PALETTE.len()];
            if frac >= 0.999 {
                let _ = write!(
                    svg,
                    "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"{color}\"/>"
                );
                break;
            }
            let sweep = frac * TAU;
            let end_ang = angle + sweep;
            let x1 = cx + r * angle.cos();
            let y1 = cy + r * angle.sin();
            let x2 = cx + r * end_ang.cos();
            let y2 = cy + r * end_ang.sin();
            let large = i32::from(sweep > TAU * 0.5);
            let _ = write!(
                svg,
                "<path d=\"M{cx:.1} {cy:.1} L{x1:.1} {y1:.1} A{r:.1} {r:.1} 0 {large} 1 {x2:.1} {y2:.1} Z\" fill=\"{color}\" stroke=\"#ffffff\" stroke-width=\"0.9\"/>"
            );
            angle = end_ang;
        }
    }

    // Legend on the right containing series name (if non-empty) + every slice label & value.
    let lx = (pie_area_w + 10.0).min(w - 50.0);
    let mut ly = top_y + label_fs + 2.0;
    if !ser.name.is_empty() && ser.name != "Series 1" {
        svg_text(svg, lx, ly, label_fs, true, "start", "#1a202c", &ser.name);
        ly += label_fs + 4.0;
    }
    let step = (label_fs + 3.5).min((h - ly - 4.0).max(8.0) / slices.len().max(1) as f32);
    for (idx, (cat, val, val_lbl)) in slices.iter().enumerate() {
        let color = SERIES_PALETTE[idx % SERIES_PALETTE.len()];
        let _ = write!(
            svg,
            "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"6\" height=\"6\" fill=\"{color}\"/>",
            ly - 5.5
        );
        let pct_str = if total > 0.0 {
            format!(" ({:.0}%)", (*val / total) * 100.0)
        } else {
            String::new()
        };
        let entry = format!("{cat}: {val_lbl}{pct_str}");
        svg_text(
            svg,
            lx + 9.0,
            ly,
            label_fs,
            false,
            "start",
            "#2d3748",
            &entry,
        );
        ly += step.max(6.5);
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared axis grid geometry coordinates"
)]
fn draw_y_grid_and_axes(
    svg: &mut String,
    model: &ChartModel,
    px0: f32,
    px1: f32,
    py0: f32,
    py1: f32,
    min_v: f64,
    max_v: f64,
    label_fs: f32,
) {
    let span = (max_v - min_v).max(f64::EPSILON);
    let ph = py1 - py0;
    for tick in 0..=4 {
        let frac = tick as f64 / 4.0;
        let val = min_v + span * frac;
        let ty = py1 - (frac as f32) * ph;
        let _ = write!(
            svg,
            "<line x1=\"{px0:.1}\" y1=\"{ty:.1}\" x2=\"{px1:.1}\" y2=\"{ty:.1}\" stroke=\"#e2e8f0\" stroke-width=\"0.5\"/>"
        );
        svg_text(
            svg,
            px0 - 4.0,
            ty + label_fs * 0.35,
            label_fs,
            false,
            "end",
            "#4a5568",
            &format_chart_f64(val),
        );
    }
    let _ = write!(
        svg,
        "<line x1=\"{px0:.1}\" y1=\"{py0:.1}\" x2=\"{px0:.1}\" y2=\"{py1:.1}\" stroke=\"#718096\" stroke-width=\"0.75\"/>\
         <line x1=\"{px0:.1}\" y1=\"{py1:.1}\" x2=\"{px1:.1}\" y2=\"{py1:.1}\" stroke=\"#718096\" stroke-width=\"0.75\"/>"
    );
    if let Some(ax) = &model.value_axis_title {
        let mid_y = (py0 + py1) * 0.5;
        let tx = 10.0_f32;
        let _ = write!(
            svg,
            "<text x=\"{tx:.1}\" y=\"{mid_y:.1}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"{label_fs:.1}\" font-weight=\"bold\" fill=\"#4a5568\" transform=\"rotate(-90 {tx:.1} {mid_y:.1})\">"
        );
        push_text(svg, ax);
        svg.push_str("</text>");
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "SVG text element attributes for chart rendering"
)]
fn svg_text(
    svg: &mut String,
    x: f32,
    y: f32,
    font_size: f32,
    bold: bool,
    anchor: &str,
    fill: &str,
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    let weight = if bold { " font-weight=\"bold\"" } else { "" };
    let _ = write!(
        svg,
        "<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{anchor}\" font-family=\"sans-serif\" font-size=\"{font_size:.1}\"{weight} fill=\"{fill}\">"
    );
    push_text(svg, text);
    svg.push_str("</text>");
}

fn series_color(ser: &ChartSeriesData, idx: usize) -> &str {
    ser.color
        .as_deref()
        .unwrap_or(SERIES_PALETTE[idx % SERIES_PALETTE.len()])
}

pub(super) fn format_chart_num_str(raw: &str) -> String {
    let Ok(n) = raw.trim().parse::<f64>() else {
        return raw.trim().to_owned();
    };
    format_chart_f64(n)
}

pub(super) fn format_chart_f64(n: f64) -> String {
    if !n.is_finite() {
        return String::new();
    }
    if n == 0.0 {
        return "0".to_owned();
    }
    let abs = n.abs();
    if n.fract().abs() < 1e-9 && abs < 1e14 {
        return format!("{:.0}", n.round());
    }
    if (1e-4..1e6).contains(&abs) {
        let exp = abs.log10().floor() as i32;
        let decimals = (5 - exp).clamp(0, 10) as usize;
        let s = format!("{n:.decimals$}");
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s
        }
    } else {
        let s = format!("{n:.5e}");
        if let Some((mant, exp)) = s.split_once('e') {
            let trimmed = if mant.contains('.') {
                mant.trim_end_matches('0').trim_end_matches('.')
            } else {
                mant
            };
            format!("{trimmed}e{exp}")
        } else {
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use rupdf_core::xml::Document;

    use super::*;

    #[test]
    fn parses_ooxml_bar_chart_skipping_formula_strings_and_renders_svg() {
        let xml = br#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <c:chart>
              <c:title><c:tx><c:strRef><c:f>Sheet1!$A$1</c:f><c:strCache><c:pt idx="0"><c:v>Quarterly Sales</c:v></c:pt></c:strCache></c:strRef></c:tx></c:title>
              <c:plotArea>
                <c:barChart>
                  <c:barDir val="col"/>
                  <c:ser>
                    <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:pt idx="0"><c:v>North</c:v></c:pt></c:strCache></c:strRef></c:tx>
                    <c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strCache></c:strRef></c:cat>
                    <c:val><c:numRef><c:numCache><c:pt idx="0"><c:v>120</c:v></c:pt><c:pt idx="1"><c:v>185</c:v></c:pt></c:numCache></c:numRef></c:val>
                  </c:ser>
                </c:barChart>
                <c:catAx><c:title><c:tx><c:rich><a:p><a:r><a:t>Quarter</a:t></a:r></a:p></c:rich></c:tx></c:title></c:catAx>
                <c:valAx><c:title><c:tx><c:rich><a:p><a:r><a:t>USD</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx>
              </c:plotArea>
              <c:legend/>
            </c:chart>
        </c:chartSpace>"#;
        let doc = Document::parse(xml).expect("valid chart XML");
        let model = parse_ooxml_chart(doc.root().expect("root"), &|_| None).expect("parses chart");
        assert_eq!(model.kind, ChartKind::Bar);
        assert_eq!(model.title.as_deref(), Some("Quarterly Sales"));
        assert_eq!(model.category_axis_title.as_deref(), Some("Quarter"));
        assert_eq!(model.value_axis_title.as_deref(), Some("USD"));
        assert_eq!(model.series[0].name, "North");
        assert!(!model.title.as_deref().unwrap_or("").contains("Sheet1"));

        let svg = render_chart_svg(&model, 320.0, 200.0);
        let parsed_svg = Document::parse(svg.as_bytes()).expect("well-formed SVG XML");
        assert_eq!(parsed_svg.root().expect("svg root").local_name(), "svg");
        assert!(svg.contains("Quarterly Sales"));
        assert!(svg.contains("North"));
        assert!(svg.contains("Q1") && svg.contains("Q2"));
        assert!(svg.contains("120") && svg.contains("185"));
        assert!(svg.contains("Quarter") && svg.contains("USD"));
    }

    #[test]
    fn parses_odf_pie_chart_and_renders_well_formed_svg() {
        let xml = br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:chart="urn:oasis:names:tc:opendocument:xmlns:chart:1.0"
            xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
            <office:body><office:chart>
              <chart:chart chart:class="chart:circle">
                <chart:title><text:p>Market Share</text:p></chart:title>
                <chart:legend/>
                <chart:plot-area/>
                <table:table table:name="local-table">
                  <table:table-header-rows>
                    <table:table-row>
                      <table:table-cell/>
                      <table:table-cell office:value-type="string"><text:p>Share</text:p></table:table-cell>
                    </table:table-row>
                  </table:table-header-rows>
                  <table:table-rows>
                    <table:table-row>
                      <table:table-cell office:value-type="string"><text:p>Alpha</text:p></table:table-cell>
                      <table:table-cell office:value-type="float" office:value="60"><text:p>60</text:p></table:table-cell>
                    </table:table-row>
                    <table:table-row>
                      <table:table-cell office:value-type="string"><text:p>Beta</text:p></table:table-cell>
                      <table:table-cell office:value-type="float" office:value="40"><text:p>40</text:p></table:table-cell>
                    </table:table-row>
                  </table:table-rows>
                </table:table>
              </chart:chart>
            </office:chart></office:body>
        </office:document-content>"#;
        let doc = Document::parse(xml).expect("valid ODF chart XML");
        let model = parse_odf_chart(doc.root().expect("root")).expect("parses ODF chart");
        assert_eq!(model.kind, ChartKind::Pie);
        assert_eq!(model.title.as_deref(), Some("Market Share"));
        assert_eq!(model.categories, vec!["Alpha", "Beta"]);
        assert_eq!(model.series[0].values, vec![Some(60.0), Some(40.0)]);

        let svg = render_chart_svg(&model, 300.0, 200.0);
        let parsed_svg = Document::parse(svg.as_bytes()).expect("well-formed pie SVG XML");
        assert_eq!(parsed_svg.root().expect("svg root").local_name(), "svg");
        assert!(svg.contains("Market Share"));
        assert!(svg.contains("Alpha: 60"));
        assert!(svg.contains("Beta: 40"));
    }
}
