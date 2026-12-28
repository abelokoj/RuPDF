//! Type 3 fonts: glyphs drawn by content streams (ISO 32000-2, 9.6.4).

use std::collections::HashMap;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard};

use rupdf_core::{Matrix, Rect};
use rupdf_display::{DisplayList, Event, GlyphDrawing, GlyphProgram};
use rupdf_font::GlyphId;

use super::interpret::{Frame, Interpreter};
use super::state::GraphicsState;
use crate::resource::PdfFont;
use crate::syntax::Dict;

/// Glyph programs kept for one document.
const MAX_PROGRAMS: usize = 512;

/// The area glyphs may use, in em. Real ones stay below 10.
const GLYPH_SPACE: Rect = Rect {
    x0: -1000.0,
    y0: -1000.0,
    x1: 1000.0,
    y1: 1000.0,
};

/// The glyph programs of a document. Pages share them, so renderers can keep the glyphs.
#[derive(Debug, Clone, Default)]
pub(super) struct Programs {
    known: Arc<Mutex<HashMap<ProgramKey, Arc<Type3Program>>>>,
}

/// Addresses of a font and of the resources of the page, if the font depends on them. The
/// program keeps both alive.
type ProgramKey = (usize, usize);

/// A Type 3 font whose glyphs are drawn when they are first shown.
#[derive(Debug)]
pub(super) struct Type3Program {
    font: Arc<PdfFont>,
    resources: Arc<Dict>,
    glyphs: Mutex<HashMap<GlyphId, Glyph>>,
}

#[derive(Debug, Clone)]
struct Glyph {
    /// `None` if there is no such glyph, or its colors are mixed.
    drawing: Option<GlyphDrawing>,
    kind: GlyphKind,
}

/// How a glyph gets its colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GlyphKind {
    /// Either from the text or from itself.
    Uniform,
    /// Partly from the text and partly from itself.
    Mixed,
}

impl Type3Program {
    fn glyphs(&self) -> MutexGuard<'_, HashMap<GlyphId, Glyph>> {
        self.glyphs.lock().expect("glyph lock poisoned")
    }
}

impl GlyphProgram for Type3Program {
    fn name(&self) -> &str {
        self.font.name()
    }

    fn glyph_bounds(&self, glyph: GlyphId) -> Rect {
        let drawing = self.glyph(glyph);
        drawing.map_or(Rect::INVALID, |drawing| match drawing {
            GlyphDrawing::Shape(list) | GlyphDrawing::Colored(list) => list.bounds(),
        })
    }

    fn glyph(&self, glyph: GlyphId) -> Option<GlyphDrawing> {
        self.glyphs().get(&glyph)?.drawing.clone()
    }
}

/// Stands for a font of which nothing but the name is known.
#[derive(Debug)]
pub(super) struct NoGlyphs {
    name: Box<str>,
}

impl NoGlyphs {
    pub(super) fn new(name: &str) -> Self {
        Self { name: name.into() }
    }
}

impl GlyphProgram for NoGlyphs {
    fn name(&self) -> &str {
        &self.name
    }

    fn glyph_bounds(&self, _glyph: GlyphId) -> Rect {
        Rect::INVALID
    }

    fn glyph(&self, _glyph: GlyphId) -> Option<GlyphDrawing> {
        None
    }
}

impl Interpreter<'_, '_> {
    /// Returns the glyph program of a Type 3 font.
    pub(super) fn program(&self, font: &Arc<PdfFont>) -> Arc<Type3Program> {
        let own = font.type3().and_then(|type3| type3.resources.as_ref());
        let page = &self.frame.resources;
        let outside = own.map_or(Arc::as_ptr(page) as usize, |_| 0);
        let key = (Arc::as_ptr(font) as usize, outside);
        let mut known = self.programs.known.lock().expect("program lock poisoned");
        if known.len() >= MAX_PROGRAMS && !known.contains_key(&key) {
            known.clear();
        }
        let program = known.entry(key).or_insert_with(|| {
            Arc::new(Type3Program {
                font: Arc::clone(font),
                resources: own.map_or_else(|| Arc::clone(page), |own| Arc::new(own.clone())),
                glyphs: Mutex::default(),
            })
        });
        Arc::clone(program)
    }

    /// Makes sure a glyph is drawn, and tells how it gets its colors.
    pub(super) fn glyph_kind(&mut self, program: &Type3Program, glyph: GlyphId) -> GlyphKind {
        if let Some(known) = program.glyphs().get(&glyph) {
            return known.kind;
        }
        // The glyph is drawn outside the lock, because it may show text itself.
        let drawn = self.record_glyph(program, glyph);
        let kind = drawn.kind;
        if self.stopped.is_none() {
            program.glyphs().insert(glyph, drawn);
        }
        kind
    }

    fn record_glyph(&mut self, program: &Type3Program, glyph: GlyphId) -> Glyph {
        let nothing = Glyph {
            drawing: None,
            kind: GlyphKind::Uniform,
        };
        let Some(type3) = program.font.type3() else {
            return nothing;
        };
        let Some(procedure) = type3.procedure(glyph) else {
            return nothing;
        };
        let mut state = GraphicsState::new(type3.matrix);
        state.fill.is_inherited = true;
        state.stroke.is_inherited = true;
        let frame = Frame::new(state, Arc::clone(&program.resources));
        let outer = mem::take(&mut self.glyph_colors);
        let events = self.record(&procedure, frame, None, GLYPH_SPACE);
        let colors = mem::replace(&mut self.glyph_colors, outer);
        if colors.inherited_stroke || (colors.inherited_fill && colors.own) {
            return Glyph {
                drawing: None,
                kind: GlyphKind::Mixed,
            };
        }
        let bounds = events
            .iter()
            .filter(|event| paints(event))
            .fold(Rect::INVALID, |area, event| area.enclose(event.bounds()));
        let mut list = DisplayList::builder(bounds);
        for event in events.iter() {
            list.push(event.clone());
        }
        let list = Arc::new(list.finish());
        Glyph {
            drawing: Some(if colors.own {
                GlyphDrawing::Colored(list)
            } else {
                GlyphDrawing::Shape(list)
            }),
            kind: GlyphKind::Uniform,
        }
    }

    /// Draws a glyph as content of the page. `matrix` maps from em to user space.
    pub(super) fn draw_glyph(&mut self, program: &Type3Program, glyph: GlyphId, matrix: Matrix) {
        let Some(type3) = program.font.type3() else {
            return;
        };
        let Some(procedure) = type3.procedure(glyph) else {
            return;
        };
        if self.hidden > 0 {
            return;
        }
        self.close_mask();
        let mut state = self.state().clone();
        state.ctm = type3.matrix.concat(matrix).concat(state.ctm);
        state.clips = 0;
        let frame = Frame::new(state, Arc::clone(&program.resources));
        self.tags.muted += 1;
        self.draw_stream(&procedure, frame, None);
        self.tags.muted -= 1;
    }
}

/// Returns whether an event leaves marks.
const fn paints(event: &Event) -> bool {
    matches!(
        event,
        Event::FillPath { .. }
            | Event::StrokePath { .. }
            | Event::FillText { .. }
            | Event::StrokeText { .. }
            | Event::FillShading { .. }
            | Event::FillImage { .. }
            | Event::FillStencil { .. }
            | Event::BeginTile(_)
    )
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<Programs>();
    assert_shared::<Type3Program>();
};

#[cfg(test)]
mod tests {
    use rupdf_display::{Event, GlyphDrawing, TextFont};
    use rupdf_font::GlyphId;

    use super::super::testing::{events, page_file, stream_object};

    #[test]
    fn stroked_type3_glyphs_use_live_page_stroke_and_fill_colors() {
        let square = stream_object("", "100 0 0 0 80 80 d1 0 0 80 80 re S");
        let triangle = stream_object("", "100 0 0 0 80 80 d1 0 0 m 80 0 l 40 80 l b*");
        let font = "<< /Type /Font /Subtype /Type3 \
                    /FontBBox [0 0 100 100] /FontMatrix [0.01 0 0 0.01 0 0] \
                    /CharProcs << /square 11 0 R /triangle 12 0 R >> \
                    /Encoding << /Differences [97 /square /triangle] >> \
                    /FirstChar 97 /LastChar 98 /Widths [100 100] >>";
        let file = page_file(
            "0 0 1 rg 1 0 0 RG BT /F1 20 Tf 10 20 Td (ab) Tj ET",
            "/Resources << /Font << /F1 10 0 R >> >>",
            &[(10, font), (11, &square), (12, &triangle)],
        );

        let mut stroke_colors: Vec<Vec<f32>> = Vec::new();
        let mut fill_colors: Vec<Vec<f32>> = Vec::new();
        for event in events(&file) {
            match event {
                Event::StrokePath { paint, .. } => stroke_colors.push(paint.components.to_vec()),
                Event::FillPath { paint, .. } => fill_colors.push(paint.components.to_vec()),
                _ => {}
            }
        }
        // Both /square (S) and /triangle (b*) must emit StrokePath with live RED stroke [1, 0, 0].
        assert_eq!(
            stroke_colors.len(),
            2,
            "expected 2 red strokes: {stroke_colors:?}"
        );
        assert!(
            stroke_colors
                .iter()
                .all(|c| c.as_slice() == [1.0, 0.0, 0.0]),
            "strokes must use live page red stroke color, got {stroke_colors:?}"
        );
        // /triangle (b*) must also emit FillPath with live BLUE fill [0, 0, 1].
        assert_eq!(
            fill_colors.len(),
            1,
            "expected 1 blue fill: {fill_colors:?}"
        );
        assert_eq!(fill_colors[0].as_slice(), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn invalid_radial_shading_inside_type3_glyph_is_skipped_cleanly() {
        let broken = stream_object("", "1000 0 d0 /Sh0 sh");
        let valid = stream_object("", "1000 0 d0 1 0 0 rg 0 0 500 500 re f");
        let bad_shading = "<< /ShadingType 3 /ColorSpace /DeviceRGB \
                           /Coords [500 500 -10 500 500 500] \
                           /Function << /FunctionType 2 /Domain [0 1] \
                           /C0 [1 0 0] /C1 [0 0 1] /N 1 >> >>";
        let font = "<< /Type /Font /Subtype /Type3 \
                    /FontBBox [0 0 1000 1000] /FontMatrix [0.001 0 0 0.001 0 0] \
                    /CharProcs << /bad 11 0 R /good 12 0 R >> \
                    /Encoding << /Type /Encoding /Differences [97 /bad /good] >> \
                    /FirstChar 97 /LastChar 98 /Widths [1000 1000] \
                    /Resources << /Shading << /Sh0 13 0 R >> >> >>";
        let file = page_file(
            "BT /F1 50 Tf 10 10 Td (ab) Tj ET",
            "/Resources << /Font << /F1 10 0 R >> >>",
            &[(10, font), (11, &broken), (12, &valid), (13, bad_shading)],
        );

        let recorded = events(&file);
        let program = recorded
            .iter()
            .find_map(|event| match event {
                Event::FillText { text, .. } => {
                    text.spans.iter().find_map(|span| match &span.font {
                        TextFont::Program(program) => Some(program),
                        TextFont::Font(_) => None,
                    })
                }
                _ => None,
            })
            .expect("Type 3 text event");

        // Negative radial radius is invalid and must not paint anything for glyph 'a'.
        let bad_events = match program.glyph(GlyphId(97)) {
            Some(GlyphDrawing::Shape(list) | GlyphDrawing::Colored(list)) => list.len(),
            None => 0,
        };
        assert_eq!(bad_events, 0, "invalid radial shading must emit no events");

        // The following valid glyph 'b' in the same text run must still render normally.
        let good_has_fill = match program.glyph(GlyphId(98)) {
            Some(GlyphDrawing::Shape(list) | GlyphDrawing::Colored(list)) => list
                .events()
                .any(|event| matches!(event, Event::FillPath { .. })),
            None => false,
        };
        assert!(good_has_fill, "subsequent valid Type 3 glyph must render");
    }
}
