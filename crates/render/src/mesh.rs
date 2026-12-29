//! Triangle meshes and curved patches.
//!
//! Colors are blended in the space of the shading and converted pixel by pixel, so meshes with a
//! function show every step of it. A pixel belongs to the triangle that contains its center.

use rupdf_core::IntRect;
use rupdf_display::{DeviceError, Mesh, MeshPart};

use crate::geom::{Affine, Vec2, clamped, curve_point, curve_steps};
use crate::options::RenderOptions;
use crate::pixmap::MAX_COLORANTS;
use crate::shading::{ColorPipe, ColorTable};

/// Most steps along one side of a patch.
const MAX_STEPS: f64 = 256.0;
/// Steps that make the bend of colors between four corners invisible.
const COLOR_STEPS: f64 = 16.0;
/// Patches are drawn this many pixels larger, which hides cracks between neighbors that were cut
/// into different numbers of pieces.
const FRINGE: f64 = 0.125;
/// Span or coordinate magnitude beyond which triangles and patches are clipped/culled to the
/// clip window before tessellation or plane evaluation (prevents huge damaged mesh `DoS`).
const OVERSIZED_COORD: f64 = 4096.0;
/// Maximum recursive de Casteljau culling depth for oversized curved patches.
const MAX_CULL_DEPTH: u8 = 8;

/// Channel values at a mesh corner, stored inline for the common 1..=4 component case to avoid
/// per-vertex heap allocations during tessellation.
#[derive(Clone)]
enum SmallValues {
    Inline([f32; 4], usize),
    Heap(Vec<f32>),
}

impl SmallValues {
    fn from_fn(len: usize, mut f: impl FnMut(usize) -> f32) -> Self {
        if len <= 4 {
            let mut buf = [0.0_f32; 4];
            for (i, slot) in buf.iter_mut().take(len).enumerate() {
                *slot = f(i);
            }
            Self::Inline(buf, len)
        } else {
            Self::Heap((0..len).map(f).collect())
        }
    }

    fn as_slice(&self) -> &[f32] {
        match self {
            Self::Inline(buf, len) => &buf[..*len],
            Self::Heap(vec) => vec,
        }
    }

    fn lerp(&self, other: &Self, t: f32) -> Self {
        let a = self.as_slice();
        let b = other.as_slice();
        Self::from_fn(a.len(), |i| a[i] + (b[i] - a[i]) * t)
    }
}

/// The pixels of a mesh, with colors still in the space of the shading.
pub(crate) struct MeshRaster {
    area: IntRect,
    /// Values per pixel.
    size: usize,
    values: Vec<u16>,
    present: Vec<bool>,
    /// Turns single values into colors.
    table: Option<ColorTable>,
}

/// A corner with its values, from 0 to 65535.
#[derive(Clone)]
struct Corner {
    point: Vec2,
    values: SmallValues,
}

impl MeshRaster {
    pub(crate) fn new(
        mesh: &Mesh,
        matrix: &Affine,
        pipe: &ColorPipe<'_>,
        window: IntRect,
        options: &RenderOptions,
    ) -> Result<Self, DeviceError> {
        let size = if mesh.color.is_some() {
            1
        } else {
            pipe.space.components()
        };
        let pixels = window.width() as usize * window.height() as usize;
        let bytes = pixels.saturating_mul(size * size_of::<u16>() + size_of::<bool>());
        if bytes > options.limits.max_bitmap {
            return Err(DeviceError::LimitExceeded("mesh bitmap"));
        }
        let mut raster = Self {
            area: window,
            size,
            values: vec![0; pixels * size],
            present: vec![false; pixels],
            table: None,
        };
        let domain = value_range(mesh);
        let encode = |color: &[f32]| -> SmallValues {
            SmallValues::from_fn(size, |component| {
                let value = color.get(component).copied().unwrap_or(0.0);
                if mesh.color.is_some() {
                    let share = f64::from((value - domain[0]) / (domain[1] - domain[0]));
                    // A mesh of one color gives NaN here.
                    clamped(share, 0.0, 1.0) as f32 * 65_535.0
                } else {
                    f32::from(pipe.encode(component, value))
                }
            })
        };
        for part in mesh.parts.iter() {
            options.cancel.check()?;
            match part {
                MeshPart::Triangle(corners) => {
                    let corners = corners.each_ref().map(|corner| Corner {
                        point: matrix.apply_point(corner.point),
                        values: encode(&corner.color),
                    });
                    raster.triangle(corners.each_ref(), 0.0);
                }
                MeshPart::Patch { points, colors } => {
                    let points = points.map(|point| matrix.apply_point(point));
                    let colors = colors.each_ref().map(|color| encode(color));
                    raster.patch(&points, &colors, options.tolerance(), 0);
                }
            }
        }
        if let Some(color) = &mesh.color {
            // Meshes change color quickly, so the table gets its full size.
            raster.table = Some(pipe.table(&**color, domain, f64::INFINITY));
        }
        Ok(raster)
    }

    fn patch(&mut self, points: &[Vec2; 16], colors: &[SmallValues; 4], tolerance: f64, depth: u8) {
        if self.misses(points) {
            return;
        }
        // Oversized or damaged patches (with control points far outside the page) are subdivided
        // with exact de Casteljau splitting so off-screen quadrants are culled in O(log N) instead
        // of generating tens of thousands of clipped triangles.
        if depth < MAX_CULL_DEPTH && self.is_oversized(points) {
            let (sub_pts, sub_cols) = split_patch(points, colors);
            // Preserve PDF patch fold order: larger v, then larger u on top.
            for (pts, cols) in sub_pts.iter().zip(sub_cols.iter()) {
                self.patch(pts, cols, tolerance, depth + 1);
            }
            return;
        }
        let row = |r: usize| [0, 1, 2, 3].map(|c| points[r * 4 + c]);
        let column = |c: usize| [0, 1, 2, 3].map(|r| points[r * 4 + c]);
        let steps = |line: &dyn Fn(usize) -> [Vec2; 4]| {
            let most = (0..4).fold(1.0_f64, |most, index| {
                let p = line(index);
                let length: f64 = p.windows(2).map(|pair| (pair[1] - pair[0]).length()).sum();
                most.max(curve_steps(&p, tolerance))
                    .max((length / 2.0).min(COLOR_STEPS))
            });
            most.min(MAX_STEPS).ceil() as u32
        };
        let (across, down) = (steps(&row), steps(&column));
        let size = self.size;
        let grid_row = |v: u32| -> Vec<Corner> {
            let v = f64::from(v) / f64::from(down);
            // The curve at this height, from the four columns.
            let curve = [0, 1, 2, 3].map(|c| curve_point(&column(c), v));
            (0..=across)
                .map(|u| {
                    let u = f64::from(u) / f64::from(across);
                    let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), u * v, (1.0 - u) * v];
                    let values = SmallValues::from_fn(size, |component| {
                        colors
                            .iter()
                            .zip(weights)
                            .map(|(color, weight)| color.as_slice()[component] * weight as f32)
                            .sum()
                    });
                    Corner {
                        point: curve_point(&curve, u),
                        values,
                    }
                })
                .collect()
        };
        // Where a patch folds over itself, the part with the larger v, then the larger u, is on top.
        let mut upper = grid_row(0);
        for lower in (1..=down).map(grid_row) {
            for (top, bottom) in upper.windows(2).zip(lower.windows(2)) {
                self.triangle([&top[0], &top[1], &bottom[1]], FRINGE);
                self.triangle([&top[0], &bottom[1], &bottom[0]], FRINGE);
            }
            upper = lower;
        }
    }

    /// Returns `true` when any point or span extends far past the clip area, warranting
    /// geometric clipping/culling before rasterization.
    fn is_oversized(&self, points: &[Vec2]) -> bool {
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for p in points {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
        (max_x - min_x) > OVERSIZED_COORD
            || (max_y - min_y) > OVERSIZED_COORD
            || min_x < f64::from(self.area.x0) - OVERSIZED_COORD
            || max_x > f64::from(self.area.x1) + OVERSIZED_COORD
            || min_y < f64::from(self.area.y0) - OVERSIZED_COORD
            || max_y > f64::from(self.area.y1) + OVERSIZED_COORD
    }

    /// Whether no point can touch a pixel, or a coordinate is not finite.
    fn misses(&self, points: &[Vec2]) -> bool {
        let area = self.area;
        let all = |test: &dyn Fn(&Vec2) -> bool| points.iter().all(test);
        !all(&|p| p.x.is_finite() && p.y.is_finite())
            || all(&|p| p.x + 1.0 < f64::from(area.x0))
            || all(&|p| p.x - 1.0 > f64::from(area.x1))
            || all(&|p| p.y + 1.0 < f64::from(area.y0))
            || all(&|p| p.y - 1.0 > f64::from(area.y1))
    }

    /// Paints a triangle, clipping oversized or off-page triangles against the clip window first.
    fn triangle(&mut self, corners: [&Corner; 3], fringe: f64) {
        let points = corners.map(|corner| corner.point);
        if self.misses(&points) {
            return;
        }
        let clip_x0 = f64::from(self.area.x0) - 2.0;
        let clip_x1 = f64::from(self.area.x1) + 2.0;
        let clip_y0 = f64::from(self.area.y0) - 2.0;
        let clip_y1 = f64::from(self.area.y1) + 2.0;
        if self.is_oversized(&points) {
            let clipped = clip_triangle_to_rect(corners, clip_x0, clip_y0, clip_x1, clip_y1);
            if clipped.len() < 3 {
                return;
            }
            for i in 1..(clipped.len() - 1) {
                self.fill_triangle([&clipped[0], &clipped[i], &clipped[i + 1]], fringe);
            }
            return;
        }
        // Quick geometric rejection when a non-oversized diagonal triangle's bbox touches the
        // clip box even though the triangle itself misses it completely.
        let outside_any_edge = points
            .iter()
            .any(|p| p.x < clip_x0 || p.x > clip_x1 || p.y < clip_y0 || p.y > clip_y1);
        if outside_any_edge && !triangle_touches_rect(&points, clip_x0, clip_y0, clip_x1, clip_y1) {
            return;
        }
        self.fill_triangle(corners, fringe);
    }

    /// Paints a triangle, and `fringe` pixels around it where nothing was painted yet.
    fn fill_triangle(&mut self, corners: [&Corner; 3], fringe: f64) {
        let points = corners.map(|corner| corner.point);
        let [a, b, c] = points;
        let (ab, ac) = (b - a, c - a);
        let area = ab.cross(ac);
        // Each value is a plane over the page; keep slopes on the stack for <= MAX_COLORANTS.
        let mut stack_slopes = [(0.0_f32, Vec2::default(), 0.0_f32, 0.0_f32); MAX_COLORANTS];
        let mut heap_slopes = Vec::new();
        let slopes: &mut [(f32, Vec2, f32, f32)] = if self.size <= MAX_COLORANTS {
            &mut stack_slopes[..self.size]
        } else {
            heap_slopes.resize(self.size, (0.0_f32, Vec2::default(), 0.0_f32, 0.0_f32));
            &mut heap_slopes
        };
        for (index, slot) in slopes.iter_mut().enumerate() {
            let v = corners.map(|corner| corner.values.as_slice()[index]);
            let (low, high) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
            let (ub, uc) = (f64::from(v[1] - v[0]), f64::from(v[2] - v[0]));
            let slope = Vec2::new(
                (ub * ac.y - uc * ab.y) / area,
                (uc * ab.x - ub * ac.x) / area,
            );
            *slot = if slope.x.is_finite() && slope.y.is_finite() {
                (v[0], slope, low, high)
            } else {
                (v[0], Vec2::default(), low, high)
            };
        }
        let top = a.y.min(b.y).min(c.y);
        let bottom = a.y.max(b.y).max(c.y);
        let limits = |v: f64, low: i32, high: i32| v.clamp(f64::from(low), f64::from(high)) as i32;
        let first = limits((top - fringe - 0.5).ceil(), self.area.y0, self.area.y1);
        let end = limits((bottom + fringe - 0.5).ceil(), self.area.y0, self.area.y1);
        for y in first..end {
            let center = f64::from(y) + 0.5;
            let Some((left, right)) = crossing(&points, center.clamp(top, bottom)) else {
                continue;
            };
            let is_inside = center >= top && center < bottom;
            let column = |x: f64| limits((x - 0.5).ceil(), self.area.x0, self.area.x1);
            let (x0, x1) = (column(left), column(right));
            let row = y.abs_diff(self.area.y0) as usize * self.area.width() as usize;
            for x in column(left - fringe)..column(right + fringe) {
                let index = row + x.abs_diff(self.area.x0) as usize;
                let is_own = is_inside && x >= x0 && x < x1;
                if !is_own && self.present[index] {
                    continue;
                }
                self.present[index] = true;
                let from = Vec2::new(f64::from(x) + 0.5, center) - a;
                let pixel = &mut self.values[index * self.size..(index + 1) * self.size];
                for (value, (start, slope, low, high)) in pixel.iter_mut().zip(slopes.iter()) {
                    let exact = f64::from(*start) + from.dot(*slope);
                    *value = ((exact as f32).max(*low).min(*high) + 0.5) as u16;
                }
            }
        }
    }

    /// Writes the colors of a row, and whether each pixel has one.
    pub(crate) fn colors(
        &self,
        y: i32,
        x0: i32,
        x1: i32,
        pipe: &ColorPipe<'_>,
        out: &mut Vec<u16>,
        present: &mut Vec<bool>,
    ) {
        let row = y.abs_diff(self.area.y0) as usize * self.area.width() as usize;
        let from = row + x0.abs_diff(self.area.x0) as usize;
        let to = row + x1.abs_diff(self.area.x0) as usize;
        present.extend_from_slice(self.present.get(from..to).unwrap_or(&[]));
        let values = self
            .values
            .get(from * self.size..to * self.size)
            .unwrap_or(&[]);
        match &self.table {
            Some(table) => {
                out.resize(values.len() * pipe.colorants, 0);
                for (color, value) in out.chunks_exact_mut(pipe.colorants).zip(values) {
                    table.color(f64::from(*value) / 65_535.0, color);
                }
            }
            None => *out = pipe.convert(values),
        }
    }
}

/// Splits a cubic Bezier curve at `t = 0.5` via exact de Casteljau subdivision.
fn split_cubic(p: [Vec2; 4]) -> ([Vec2; 4], [Vec2; 4]) {
    let mid = |a: Vec2, b: Vec2| Vec2::new(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
    let p01 = mid(p[0], p[1]);
    let p12 = mid(p[1], p[2]);
    let p23 = mid(p[2], p[3]);
    let p012 = mid(p01, p12);
    let p123 = mid(p12, p23);
    let p0123 = mid(p012, p123);
    ([p[0], p01, p012, p0123], [p0123, p123, p23, p[3]])
}

/// Splits a 4×4 bicubic tensor patch into four sub-patches in PDF paint order
/// `(v0, u0)`, `(v0, u1)`, `(v1, u0)`, `(v1, u1)`.
fn split_patch(
    points: &[Vec2; 16],
    colors: &[SmallValues; 4],
) -> ([[Vec2; 16]; 4], [[SmallValues; 4]; 4]) {
    // First split each of the 4 rows horizontally into left (u in 0..0.5) and right (u in 0.5..1).
    let mut left_rows = [[Vec2::default(); 4]; 4];
    let mut right_rows = [[Vec2::default(); 4]; 4];
    for r in 0..4 {
        let row = [0, 1, 2, 3].map(|c| points[r * 4 + c]);
        let (l, rg) = split_cubic(row);
        left_rows[r] = l;
        right_rows[r] = rg;
    }
    let split_half = |rows: &[[Vec2; 4]; 4]| -> ([Vec2; 16], [Vec2; 16]) {
        let mut top = [Vec2::default(); 16];
        let mut bottom = [Vec2::default(); 16];
        for c in 0..4 {
            let col = [rows[0][c], rows[1][c], rows[2][c], rows[3][c]];
            let (t, b) = split_cubic(col);
            for r in 0..4 {
                top[r * 4 + c] = t[r];
                bottom[r * 4 + c] = b[r];
            }
        }
        (top, bottom)
    };
    let (tl, bl) = split_half(&left_rows);
    let (tr, br) = split_half(&right_rows);

    let c0 = &colors[0];
    let c1 = &colors[1];
    let c2 = &colors[2];
    let c3 = &colors[3];
    let top_mid = c0.lerp(c1, 0.5);
    let bot_mid = c3.lerp(c2, 0.5);
    let left_mid = c0.lerp(c3, 0.5);
    let right_mid = c1.lerp(c2, 0.5);
    let center = top_mid.lerp(&bot_mid, 0.5);
    let sub_colors = [
        [
            c0.clone(),
            top_mid.clone(),
            center.clone(),
            left_mid.clone(),
        ],
        [top_mid, c1.clone(), right_mid.clone(), center.clone()],
        [left_mid, center.clone(), bot_mid.clone(), c3.clone()],
        [center, right_mid, c2.clone(), bot_mid],
    ];
    ([tl, tr, bl, br], sub_colors)
}

/// Signed distance from a point to an axis-aligned clip boundary (positive is inside).
type ClipPlaneFn = fn(Vec2, f64) -> f64;

/// Clip boundary predicates for `[x0, x1] × [y0, y1]`.
const CLIP_PLANES: [ClipPlaneFn; 4] = [
    |p, b| p.x - b,
    |p, b| b - p.x,
    |p, b| p.y - b,
    |p, b| b - p.y,
];

/// Sutherland-Hodgman clips a triangle (with interpolated corner values) to `[x0, x1] × [y0, y1]`.
fn clip_triangle_to_rect(corners: [&Corner; 3], x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Corner> {
    let mut poly = vec![corners[0].clone(), corners[1].clone(), corners[2].clone()];
    let mut next = Vec::with_capacity(8);
    let bounds = [x0, x1, y0, y1];
    for (signed_dist, bound) in CLIP_PLANES.into_iter().zip(bounds) {
        if poly.is_empty() {
            break;
        }
        next.clear();
        let mut prev = poly[poly.len() - 1].clone();
        let mut prev_d = signed_dist(prev.point, bound);
        for curr in &poly {
            let curr_d = signed_dist(curr.point, bound);
            let prev_in = prev_d >= 0.0;
            let curr_in = curr_d >= 0.0;
            if prev_in != curr_in {
                let denom = prev_d - curr_d;
                let t = if denom.abs() > 1e-30 {
                    (prev_d / denom).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                next.push(Corner {
                    point: Vec2::new(
                        prev.point.x + (curr.point.x - prev.point.x) * t,
                        prev.point.y + (curr.point.y - prev.point.y) * t,
                    ),
                    values: prev.values.lerp(&curr.values, t as f32),
                });
            }
            if curr_in {
                next.push(curr.clone());
            }
            prev = curr.clone();
            prev_d = curr_d;
        }
        std::mem::swap(&mut poly, &mut next);
    }
    poly
}

/// Fast point-only Sutherland-Hodgman test checking whether a triangle intersects `[x0, x1] × [y0, y1]`.
fn triangle_touches_rect(points: &[Vec2; 3], x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    let mut poly = [Vec2::default(); 8];
    let mut next = [Vec2::default(); 8];
    poly[0] = points[0];
    poly[1] = points[1];
    poly[2] = points[2];
    let mut len = 3_usize;
    let bounds = [x0, x1, y0, y1];
    for (signed_dist, bound) in CLIP_PLANES.into_iter().zip(bounds) {
        if len < 3 {
            return false;
        }
        let mut out_len = 0_usize;
        let mut prev = poly[len - 1];
        let mut prev_d = signed_dist(prev, bound);
        for &curr in &poly[..len] {
            let curr_d = signed_dist(curr, bound);
            let prev_in = prev_d >= 0.0;
            let curr_in = curr_d >= 0.0;
            if prev_in != curr_in && out_len < next.len() {
                let denom = prev_d - curr_d;
                let t = if denom.abs() > 1e-30 {
                    (prev_d / denom).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                next[out_len] = Vec2::new(
                    prev.x + (curr.x - prev.x) * t,
                    prev.y + (curr.y - prev.y) * t,
                );
                out_len += 1;
            }
            if curr_in && out_len < next.len() {
                next[out_len] = curr;
                out_len += 1;
            }
            prev = curr;
            prev_d = curr_d;
        }
        poly[..out_len].copy_from_slice(&next[..out_len]);
        len = out_len;
    }
    len >= 3
}

/// The smallest and largest function input of a mesh.
fn value_range(mesh: &Mesh) -> [f32; 2] {
    let mut range = [f32::INFINITY, f32::NEG_INFINITY];
    let mut add = |color: &[f32]| {
        if let Some(value) = color.first().filter(|value| value.is_finite()) {
            range = [range[0].min(*value), range[1].max(*value)];
        }
    };
    for part in mesh.parts.iter() {
        match part {
            MeshPart::Triangle(corners) => corners.iter().for_each(|corner| add(&corner.color)),
            MeshPart::Patch { colors, .. } => colors.iter().for_each(|color| add(color)),
        }
    }
    if range[0] <= range[1] {
        range
    } else {
        [0.0, 1.0]
    }
}

/// Where a horizontal line enters and leaves a triangle.
fn crossing(points: &[Vec2; 3], y: f64) -> Option<(f64, f64)> {
    let mut range = (f64::INFINITY, f64::NEG_INFINITY);
    for (from, to) in [(0, 1), (1, 2), (2, 0)] {
        let (from, to) = (points[from], points[to]);
        // Neighbors must get the same number for a shared edge, whatever its direction.
        let (top, bottom) = if (from.y, from.x) <= (to.y, to.x) {
            (from, to)
        } else {
            (to, from)
        };
        if y < top.y || y > bottom.y {
            continue;
        }
        let (first, last) = if top.y == bottom.y {
            (top.x, bottom.x)
        } else {
            let share = (y - top.y) / (bottom.y - top.y);
            let x = top.x + (bottom.x - top.x) * share;
            (x, x)
        };
        range = (range.0.min(first), range.1.max(last));
    }
    (range.0 <= range.1).then_some(range)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rupdf_color::{ColorParams, ColorSpace, Separations};
    use rupdf_core::Point;
    use rupdf_display::{ColorFunction, MeshVertex};

    use super::*;
    use crate::inks::Inks;

    /// Draws a mesh in gray; empty pixels are `None`.
    fn draw(mesh: &Mesh, window: IntRect) -> Vec<Option<u8>> {
        let space = ColorSpace::device_gray();
        let inks = Inks::new(&space, Separations::new()).expect("gray");
        let link = inks.link(&space, ColorParams::default()).expect("gray");
        let pipe = ColorPipe {
            space: &space,
            link: &link,
            colorants: 1,
        };
        let options = RenderOptions::default();
        let raster = MeshRaster::new(mesh, &Affine::IDENTITY, &pipe, window, &options)
            .expect("small window");
        let mut pixels = Vec::new();
        for y in window.y0..window.y1 {
            let (mut colors, mut present) = (Vec::new(), Vec::new());
            raster.colors(y, window.x0, window.x1, &pipe, &mut colors, &mut present);
            let row = colors.iter().zip(&present);
            pixels.extend(row.map(|(color, is_present)| {
                is_present.then(|| (f32::from(*color) / 257.0).round() as u8)
            }));
        }
        pixels
    }

    fn vertex(x: f32, y: f32, value: f32) -> MeshVertex {
        MeshVertex {
            point: Point::new(x, y),
            color: Arc::new([value]),
        }
    }

    fn mesh(parts: Vec<MeshPart>, color: Option<Arc<dyn ColorFunction>>) -> Mesh {
        Mesh {
            parts: parts.into(),
            color,
        }
    }

    /// A flat square patch with colors rising from left to right.
    fn square(left: f32, side: f32) -> MeshPart {
        let points = std::array::from_fn(|index| {
            Point::new(
                left + side * (index % 4) as f32 / 3.0,
                side * (index / 4) as f32 / 3.0,
            )
        });
        let color = |value: f32| -> Arc<[f32]> { Arc::new([value]) };
        MeshPart::Patch {
            points: Box::new(points),
            colors: Box::new([color(0.0), color(1.0), color(1.0), color(0.0)]),
        }
    }

    #[test]
    fn neighboring_triangles_share_no_pixel_and_leave_no_gap() {
        let (a, b) = (vertex(0.0, 0.0, 0.0), vertex(4.0, 0.0, 1.0));
        let (c, d) = (vertex(4.0, 4.0, 1.0), vertex(0.0, 4.0, 0.0));
        let parts = vec![
            MeshPart::Triangle([a.clone(), b, c.clone()]),
            MeshPart::Triangle([a, c, d]),
        ];
        let row = [Some(32), Some(96), Some(159), Some(223)];
        let got = draw(&mesh(parts, None), IntRect::new(0, 0, 4, 4));
        assert_eq!(got, row.repeat(4));
    }

    #[test]
    fn pixels_outside_stay_empty() {
        let parts = vec![MeshPart::Triangle([
            vertex(0.0, 0.0, 1.0),
            vertex(2.0, 0.0, 1.0),
            vertex(0.0, 2.0, 1.0),
        ])];
        let got = draw(&mesh(parts, None), IntRect::new(0, 0, 3, 2));
        assert_eq!(got, [Some(255), None, None, None, None, None]);
    }

    #[test]
    fn patches_blend_their_corners() {
        let got = draw(
            &mesh(vec![square(0.0, 4.0)], None),
            IntRect::new(0, 0, 4, 4),
        );
        for (index, value) in got.into_iter().enumerate() {
            let want = [32, 96, 159, 223][index % 4];
            assert!(value.is_some_and(|v| v.abs_diff(want) <= 1), "{value:?}");
        }
    }

    #[test]
    fn windows_do_not_change_pixels() {
        let mesh = mesh(vec![square(0.3, 9.1), square(4.7, 6.3)], None);
        let whole = draw(&mesh, IntRect::new(0, 0, 12, 12));
        let part = draw(&mesh, IntRect::new(5, 3, 9, 7));
        for y in 0..4 {
            for x in 0..4 {
                assert_eq!(part[y * 4 + x], whole[(y + 3) * 12 + x + 5]);
            }
        }
    }

    #[test]
    fn functions_apply_to_every_pixel() {
        struct Step;
        impl ColorFunction for Step {
            fn eval(&self, input: &[f32], output: &mut [f32]) {
                output.fill(if input[0] < 7.0 { 0.0 } else { 1.0 });
            }
        }
        let parts = vec![MeshPart::Triangle([
            vertex(0.0, 0.0, 5.0),
            vertex(0.0, 9.0, 5.0),
            vertex(8.0, 0.0, 9.0),
        ])];
        let got = draw(&mesh(parts, Some(Arc::new(Step))), IntRect::new(0, 0, 6, 1));
        assert_eq!(
            got,
            [Some(0), Some(0), Some(0), Some(0), Some(255), Some(255)]
        );
    }

    #[test]
    fn oversized_and_off_page_triangles_clip_cleanly() {
        // Huge triangle spanning [-1e6, 1e6] clipped to a small 8x8 window.
        let huge = vec![MeshPart::Triangle([
            vertex(-1_000_000.0, -1_000_000.0, 0.5),
            vertex(1_000_000.0, -1_000_000.0, 0.5),
            vertex(0.0, 1_000_000.0, 0.5),
        ])];
        let got = draw(&mesh(huge, None), IntRect::new(0, 0, 8, 8));
        assert_eq!(got.len(), 64);
        assert!(
            got.iter().all(|v| v.is_some_and(|c| c.abs_diff(128) <= 1)),
            "clipped oversized triangle should paint solid mid-gray: {got:?}"
        );

        // Diagonal triangle whose bounding box overlaps (0..8, 0..8) even though the triangle
        // itself lies strictly above-right of the window.
        let off_diag = vec![MeshPart::Triangle([
            vertex(0.0, 20.0, 1.0),
            vertex(20.0, 20.0, 1.0),
            vertex(20.0, 0.0, 1.0),
        ])];
        let empty = draw(&mesh(off_diag, None), IntRect::new(0, 0, 4, 4));
        assert!(empty.iter().all(Option::is_none), "{empty:?}");

        // Huge damaged patch with 1e5 coordinates culls off-screen quadrants cleanly.
        let damaged_patch = draw(
            &mesh(vec![square(-50_000.0, 100_000.0)], None),
            IntRect::new(0, 0, 8, 8),
        );
        assert!(
            damaged_patch
                .iter()
                .all(|v| v.is_some_and(|c| c.abs_diff(128) <= 2)),
            "culled oversized patch should paint near 50% gray at origin: {damaged_patch:?}"
        );
    }
}
