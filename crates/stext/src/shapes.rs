//! Finds straight lines and rectangles in painted paths.

use rupdf_core::{ColorRgba8, Matrix, Path, PathSegment, Point, Rect};

use crate::Tuning;
use crate::frame::overlap;
use crate::raw::{Panel, Rule, Shapes};

/// Distance in points by which corners may miss their place.
const CORNER_TOLERANCE: f32 = 0.2;
/// A line is level when it is this many times longer than its rise.
const LEVEL_RATIO: f32 = 50.0;
/// Most corners that a path with the shape of a rectangle has.
const MAX_CORNERS: usize = 8;

/// How a path is painted.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Painting {
    Fill(ColorRgba8),
    /// Drawn along, with this line width in page space.
    Stroke(ColorRgba8, f32),
}

/// One path and where it is painted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PaintedPath<'page> {
    pub(crate) path: &'page Path,
    pub(crate) transform: Matrix,
    pub(crate) painting: Painting,
    pub(crate) clip: Rect,
    pub(crate) seq: u32,
}

/// Fixed-capacity stack buffer for rectangle candidate corners (up to [`MAX_CORNERS`]).
#[derive(Clone, Copy)]
struct Corners {
    pts: [Point; MAX_CORNERS],
    len: u8,
}

impl Corners {
    const fn new() -> Self {
        Self {
            pts: [Point::new(0.0, 0.0); MAX_CORNERS],
            len: 0,
        }
    }

    const fn with_first(point: Point) -> Self {
        let mut pts = [Point::new(0.0, 0.0); MAX_CORNERS];
        pts[0] = point;
        Self { pts, len: 1 }
    }

    fn len(&self) -> usize {
        usize::from(self.len)
    }

    fn push(&mut self, point: Point) {
        let idx = self.len();
        if idx < MAX_CORNERS {
            self.pts[idx] = point;
            self.len += 1;
        }
    }

    fn as_slice(&self) -> &[Point] {
        &self.pts[..self.len()]
    }

    fn as_mut_slice(&mut self) -> &mut [Point] {
        let len = self.len();
        &mut self.pts[..len]
    }
}

/// Returns `true` when a path is one upright rectangle.
pub(crate) fn is_rectangle(path: &Path, transform: Matrix) -> bool {
    let mut corners = Corners::new();
    for (index, segment) in path.segments().iter().enumerate() {
        match *segment {
            PathSegment::MoveTo(point) if index == 0 => corners.push(point),
            PathSegment::LineTo(point) if corners.len() < MAX_CORNERS => corners.push(point),
            PathSegment::Close => {}
            _ => return false,
        }
    }
    for corner in corners.as_mut_slice() {
        *corner = transform.transform_point(*corner);
    }
    rectangle(corners.as_slice()).is_some_and(|area| !area.is_empty())
}

/// Returns the bounds of points that all lie on the corners of their bounds.
fn rectangle(corners: &[Point]) -> Option<Rect> {
    let area = corners
        .iter()
        .fold(Rect::INVALID, |area, corner| area.enclose_point(*corner));
    let near = |a: f32, b: f32| (a - b).abs() <= CORNER_TOLERANCE;
    let on_corner = |p: &Point| {
        (near(p.x, area.x0) || near(p.x, area.x1)) && (near(p.y, area.y0) || near(p.y, area.y1))
    };
    // Every side must run along an axis, which rules out triangles and crossed shapes.
    let mut sides = corners.iter().zip(corners.iter().cycle().skip(1));
    let is_upright = sides.all(|(a, b)| near(a.x, b.x) || near(a.y, b.y));
    (corners.len() >= 2 && is_upright && corners.iter().all(on_corner)).then_some(area)
}

impl Shapes {
    /// Adds the lines and rectangles of a path. Returns `false` when there was no room left.
    #[cfg(test)]
    pub(crate) fn add(&mut self, painted: &PaintedPath<'_>, tuning: &Tuning) -> bool {
        self.add_with(painted, tuning, true)
    }

    /// Adds the lines (and optionally background panels) of a path.
    pub(crate) fn add_with(
        &mut self,
        painted: &PaintedPath<'_>,
        tuning: &Tuning,
        collect_panels: bool,
    ) -> bool {
        // Corners of the current part; `None` once it cannot be a rectangle.
        let mut corners: Option<Corners> = Some(Corners::new());
        let mut start = Point::default();
        let mut current = Point::default();
        for segment in painted.path.segments() {
            if self.rules.len() >= tuning.max_rules
                || (collect_panels && self.panels.len() >= tuning.max_rules)
            {
                return false;
            }
            match *segment {
                PathSegment::MoveTo(point) => {
                    self.finish_part(corners.take(), painted, tuning, collect_panels);
                    start = painted.transform.transform_point(point);
                    current = start;
                    corners = Some(Corners::with_first(start));
                }
                PathSegment::LineTo(point) => {
                    let point = painted.transform.transform_point(point);
                    self.add_side(current, point, painted, tuning, collect_panels);
                    current = point;
                    corners = corners.filter(|known| known.len() < MAX_CORNERS);
                    if let Some(known) = &mut corners {
                        known.push(point);
                    }
                }
                PathSegment::CurveTo(_, _, end) => {
                    current = painted.transform.transform_point(end);
                    corners = None;
                }
                PathSegment::Close => {
                    self.add_side(current, start, painted, tuning, collect_panels);
                    self.finish_part(corners.take(), painted, tuning, collect_panels);
                    current = start;
                    corners = Some(Corners::with_first(start));
                }
            }
        }
        self.finish_part(corners, painted, tuning, collect_panels);
        true
    }

    /// Adds one side of a stroked path.
    fn add_side(
        &mut self,
        a: Point,
        b: Point,
        painted: &PaintedPath<'_>,
        tuning: &Tuning,
        collect_panels: bool,
    ) {
        let Painting::Stroke(color, width) = painted.painting else {
            return;
        };
        let (dx, dy) = ((b.x - a.x).abs(), (b.y - a.y).abs());
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        let half = width / 2.0;
        let area = Rect::new(a.x, a.y, b.x, b.y);
        if dx > dy * LEVEL_RATIO {
            self.add_area(
                area.inset(0.0, -half),
                Some(color),
                painted,
                tuning,
                collect_panels,
            );
        } else if dy > dx * LEVEL_RATIO {
            self.add_area(
                area.inset(-half, 0.0),
                Some(color),
                painted,
                tuning,
                collect_panels,
            );
        }
    }

    /// Adds a finished part of a path if it is a rectangle.
    fn finish_part(
        &mut self,
        corners: Option<Corners>,
        painted: &PaintedPath<'_>,
        tuning: &Tuning,
        collect_panels: bool,
    ) {
        if !collect_panels && matches!(painted.painting, Painting::Stroke(..)) {
            return;
        }
        let Some(area) = corners.and_then(|corners| rectangle(corners.as_slice())) else {
            return;
        };
        match painted.painting {
            Painting::Fill(color) => {
                self.add_area(area, Some(color), painted, tuning, collect_panels);
            }
            // The sides are already there; the inside may frame other content.
            Painting::Stroke(..) => {
                if area.width().min(area.height()) > tuning.rule_thickness {
                    self.add_area(area, None, painted, tuning, collect_panels);
                }
            }
        }
    }

    fn add_area(
        &mut self,
        area: Rect,
        fill: Option<ColorRgba8>,
        painted: &PaintedPath<'_>,
        tuning: &Tuning,
        collect_panels: bool,
    ) {
        let area = overlap(area, painted.clip);
        if !area.is_valid() {
            return;
        }
        let (width, height) = (area.width(), area.height());
        if height <= tuning.rule_thickness && width > height {
            self.rules.push(Rule {
                is_horizontal: true,
                at: f32::midpoint(area.y0, area.y1),
                from: area.x0,
                to: area.x1,
                thickness: height,
            });
        } else if width <= tuning.rule_thickness && height > width {
            self.rules.push(Rule {
                is_horizontal: false,
                at: f32::midpoint(area.x0, area.x1),
                from: area.y0,
                to: area.y1,
                thickness: width,
            });
        } else if collect_panels && width > 0.0 && height > 0.0 {
            self.panels.push(Panel {
                area,
                fill,
                seq: painted.seq,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes(path: &Path, painting: Painting) -> Shapes {
        let mut shapes = Shapes::default();
        let painted = PaintedPath {
            path,
            transform: Matrix::IDENTITY,
            painting,
            clip: Rect::INFINITE,
            seq: 0,
        };
        assert!(shapes.add(&painted, &Tuning::DEFAULT));
        shapes
    }

    #[test]
    fn a_stroked_rectangle_has_four_sides_and_a_frame() {
        let mut path = Path::new();
        path.rect(Rect::new(10.0, 10.0, 60.0, 40.0));
        let found = shapes(&path, Painting::Stroke(ColorRgba8::BLACK, 1.0));
        assert_eq!(found.rules.len(), 4);
        assert_eq!(found.panels.len(), 1);
        assert_eq!(found.panels[0].fill, None);
        assert!(is_rectangle(&path, Matrix::IDENTITY));
    }

    #[test]
    fn thin_filled_rectangles_are_lines() {
        let mut path = Path::new();
        path.rect(Rect::new(0.0, 10.0, 100.0, 10.5));
        path.rect(Rect::new(0.0, 20.0, 100.0, 40.0));
        let found = shapes(&path, Painting::Fill(ColorRgba8::BLACK));
        assert_eq!(found.rules.len(), 1);
        assert!(found.rules[0].is_horizontal && (found.rules[0].at - 10.25).abs() < 1e-3);
        assert_eq!(found.panels.len(), 1);
        assert!(!is_rectangle(&path, Matrix::IDENTITY));
    }

    #[test]
    fn slanted_shapes_are_ignored() {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0))
            .line_to(Point::new(50.0, 50.0))
            .line_to(Point::new(0.0, 50.0))
            .close();
        let found = shapes(&path, Painting::Fill(ColorRgba8::BLACK));
        assert!(found.rules.is_empty() && found.panels.is_empty());
    }
}
