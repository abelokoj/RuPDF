//! Drawing the part of a strip that is on a page.
//!
//! Positions are kept in the coordinates of the text, where `x` runs along the lines. Boxes are
//! turned to the sides of the page just before they are drawn, so that images and borders in
//! vertical text look as the style says.

mod decor;
mod gradient;

use std::collections::HashSet;
use std::sync::Arc;

use rupdf_core::{CancelToken, Matrix, Path, Point, Quad, Rect};
use rupdf_display::{
    BlendMode, DisplayList, DisplayListBuilder, Event, FillRule, Group, Interpolation, LineJoin,
    ListNumbering, MetatextKind, Paint, StrokeStyle, StructureAttributes, StructureRole,
    TableScope, Text, TextFont, TextSpan,
};
use rupdf_font::Font;

use super::counters::CounterStyle;
use super::css::{
    DecorationLines, DecorationStyle, EmptyCells, Float, ImageRendering, ListStyle, ObjectFit,
    Overflow, Position, Rgba, Sides, Style, TransformStep, WritingMode,
};
use super::dom::{Dom, Namespace, NodeId};
use super::layout::{Columns, Fragment, FragmentKind, InlineBox, LineContent, Placed, TextRun};
use super::math::{MathItem, MathLayout};
use super::pages::{Slice, Window};
use super::resource::{Graphic, Resources};

/// Farthest that a clip along the lines reaches.
const FAR: f32 = 100_000.0;

/// Most ancestors of a text that are looked at for its meaning.
const MAX_ANCESTORS: usize = 512;

/// Upper bound on DOM nodes walked while serializing `MathML` for PDF/UA-2 `/AF`.
const MAX_MATHML_NODES: usize = 4_096;

/// Upper bound on serialized `MathML` XML size in bytes.
const MAX_MATHML_BYTES: usize = 256 * 1024;

/// What is on a page.
#[derive(Debug)]
pub(super) struct Painted {
    pub(super) list: DisplayList,
    /// The areas of each `a` element.
    pub(super) links: Vec<(NodeId, Vec<Quad>)>,
}

/// Where a fragment is drawn.
#[derive(Debug, Clone, Copy)]
pub(super) struct View {
    /// Maps the coordinates of boxes to the page.
    pub(super) page: Matrix,
    pub(super) mode: WritingMode,
    /// The part of the strip that is shown.
    pub(super) window: Window,
    /// Content below this is cut off by a box around it.
    clip: f32,
}

impl View {
    /// Creates a view of a box whose content is in `area`.
    pub(super) fn new(mode: WritingMode, area: Rect, page: Matrix) -> Self {
        let corner = match mode {
            WritingMode::VerticalRl => (area.x1, area.y0),
            _ => (area.x0, area.y0),
        };
        Self {
            page: Matrix::translate(corner.0, corner.1).concat(page),
            mode,
            window: Window::whole(),
            clip: f32::INFINITY,
        }
    }

    /// Turns an area along the lines into one along the sides of the page.
    fn turned(&self, area: Rect) -> Rect {
        let Rect { x0, y0, x1, y1 } = area;
        match self.mode {
            WritingMode::Horizontal => area,
            WritingMode::VerticalRl => Rect::new(-y1, x0, -y0, x1),
            WritingMode::VerticalLr => Rect::new(y0, x0, y1, x1),
        }
    }

    /// Returns the matrix for text in a line between two heights.
    fn line(&self, top: f32, bottom: f32) -> Matrix {
        match self.mode {
            WritingMode::Horizontal => Matrix::IDENTITY,
            WritingMode::VerticalRl => Matrix::new(0.0, 1.0, -1.0, 0.0, 0.0, 0.0),
            // The letters lean to the right, also where lines pile up to the right.
            WritingMode::VerticalLr => Matrix::new(0.0, 1.0, -1.0, 0.0, top + bottom, 0.0),
        }
    }

    fn shows(&self, top: f32, bottom: f32) -> bool {
        top < self.clip && self.window.shows(top, bottom.min(self.clip))
    }
}

/// Distinguishes a DOM element from synthetic structure wrappers anchored to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum StructKind {
    /// The DOM element itself.
    Element,
    /// Synthetic `Lbl` wrapping a list item's generated `::marker`.
    ListLabel,
    /// Synthetic `LBody` wrapping a list item's content (and nested lists).
    ListBody,
    /// Synthetic `LI` grouping `<dt>`/`<dd>` siblings directly under `<dl>`.
    DefItem,
    /// Synthetic `P` wrapping bare inline/text content directly under `<body>`.
    SyntheticParagraph,
}

/// Identifies an open structure element on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct StructKey {
    node: NodeId,
    kind: StructKind,
}

/// What an element means for readers.
#[derive(Debug, Default)]
struct Meaning {
    /// Elements around it that have a role, from the outside in.
    path: Vec<(StructKey, StructureRole)>,
    link: Option<NodeId>,
    is_artifact: bool,
}

/// A box that is drawn above or below the content around it.
struct Layer<'f> {
    fragment: &'f Fragment,
    x: f32,
    y: f32,
    view: View,
}

impl Layer<'_> {
    fn order(&self) -> (i32, Option<NodeId>) {
        (self.fragment.style.z_index.unwrap_or(0), self.fragment.node)
    }
}

/// Cache key for [`Painter::known`]: `(element_node, body_text_source_node, is_marker)`.
type MeaningKey = (Option<NodeId>, Option<NodeId>, bool);

/// Draws fragments onto one page.
pub(super) struct Painter<'p> {
    out: DisplayListBuilder,
    /// Area of the page.
    bounds: Rect,
    dom: &'p Dom,
    resources: &'p Resources,
    cancel: &'p CancelToken,
    /// The element whose background covers the page.
    canvas: Option<NodeId>,
    steps: usize,
    links: Vec<(NodeId, Vec<Quad>)>,
    /// Structure elements that are open.
    open: Vec<StructKey>,
    known: (Option<MeaningKey>, Arc<Meaning>),
    /// Element `/ID` values already emitted on this page so `/IDTree` stays unique.
    used_ids: HashSet<String>,
    /// Whether what is drawn has no meaning, such as a header that was shown before.
    is_artifact: bool,
    /// Whether text is drawn as the shape for a background.
    is_mask: bool,
}

impl<'p> Painter<'p> {
    pub(super) fn new(
        bounds: Rect,
        dom: &'p Dom,
        resources: &'p Resources,
        cancel: &'p CancelToken,
    ) -> Self {
        Self {
            out: DisplayList::builder(bounds),
            bounds,
            dom,
            resources,
            cancel,
            canvas: None,
            steps: 0,
            links: Vec::new(),
            open: Vec::new(),
            known: (None, Arc::default()),
            used_ids: HashSet::new(),
            is_artifact: false,
            is_mask: false,
        }
    }

    pub(super) fn finish(mut self) -> Painted {
        self.close_structure();
        Painted {
            list: self.out.finish(),
            links: self.links,
        }
    }

    /// Fills the page with the background of the root element or the body.
    pub(super) fn canvas(&mut self, style: &Arc<Style>, node: Option<NodeId>) {
        self.canvas = node;
        let none = Sides::default();
        let bounds = self.bounds;
        self.with_artifact(|this| {
            this.backgrounds(style, bounds, &none, &none, Matrix::IDENTITY);
        });
    }

    /// Draws a box that is not in the strip. It is an artifact if it is not part of the text, such
    /// as one in the margin of a page.
    pub(super) fn fixed(
        &mut self,
        fragment: &Fragment,
        x: f32,
        y: f32,
        view: View,
        is_artifact: bool,
    ) {
        if is_artifact {
            self.begin_artifact();
        }
        self.layer(fragment, x, y, view, true);
        if is_artifact {
            self.end_artifact();
        }
    }

    /// Draws the background and border of the page box or a margin box.
    pub(super) fn page_box(
        &mut self,
        style: &Arc<Style>,
        area: Rect,
        border: &Sides<f32>,
        padding: &Sides<f32>,
    ) {
        self.with_artifact(|this| {
            this.decorate(style, area, border, padding, Matrix::IDENTITY);
        });
    }

    /// Draws the thin separator rule above bottom-of-page footnotes.
    pub(super) fn footnote_rule(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        thickness: f32,
        color: Rgba,
        view: View,
    ) {
        let area = view.turned(Rect::new(x, y, x + width, y + thickness));
        self.begin_artifact();
        self.rule(area, super::css::BorderStyle::Solid, color, view.page);
        self.end_artifact();
    }

    fn begin_artifact(&mut self) {
        self.close_structure();
        self.out.push(Event::BeginStructure {
            role: Some(StructureRole::Artifact),
            name: Arc::from(StructureRole::Artifact.name()),
            index: 0,
            attrs: artifact_attrs(),
        });
        self.is_artifact = true;
    }

    fn end_artifact(&mut self) {
        self.is_artifact = false;
        self.out.push(Event::EndStructure);
    }

    /// Draws decorative content inside an `/Artifact` scope without closing enclosing logical
    /// structure elements (such as a `Table` or `List` spanning multiple boxes).
    fn with_artifact(&mut self, draw: impl FnOnce(&mut Self)) {
        if self.is_artifact || self.is_mask {
            draw(self);
            return;
        }
        self.out.push(Event::BeginStructure {
            role: Some(StructureRole::Artifact),
            name: Arc::from(StructureRole::Artifact.name()),
            index: 0,
            attrs: artifact_attrs(),
        });
        self.is_artifact = true;
        draw(self);
        self.is_artifact = false;
        self.out.push(Event::EndStructure);
    }

    /// Draws a slice of a strip with its top left corner at the given place.
    pub(super) fn slice(&mut self, strip: &Fragment, slice: &Slice, x: f32, y: f32, view: View) {
        if let Some(header) = slice.header {
            let was_artifact = self.is_artifact;
            if !was_artifact {
                self.begin_artifact();
            }
            self.window(strip, header, x, y, view);
            if !was_artifact {
                self.end_artifact();
            }
        }
        self.window(strip, slice.main, x, y, view);
    }

    fn window(&mut self, strip: &Fragment, window: Window, x: f32, y: f32, view: View) {
        let top = y + window.offset - window.top;
        let view = View {
            window: window.moved(top),
            clip: f32::INFINITY,
            ..view
        };
        self.layer(strip, x, top, view, true);
    }

    fn is_stopped(&mut self) -> bool {
        self.steps += 1;
        self.steps.is_multiple_of(256) && self.cancel.is_cancelled()
    }

    /// Whether any of a fragment can be in the window.
    fn is_near(fragment: &Fragment, y: f32, view: &View) -> bool {
        let (top, bottom) = fragment.extent();
        y + top <= view.window.bottom && y + bottom >= view.window.top && y + top <= view.clip
    }

    /// Draws a fragment with everything in it. `is_context` is false if the positioned boxes
    /// inside are drawn with those around it.
    fn layer(&mut self, fragment: &Fragment, x: f32, y: f32, mut view: View, is_context: bool) {
        if self.is_stopped() || !Self::is_near(fragment, y, &view) {
            return;
        }
        let style = &fragment.style;
        let area = view.turned(Rect::new(x, y, x + fragment.width, y + fragment.height));
        if !style.transform.is_empty() {
            let matrix = transform(style, area);
            if !matrix.is_finite() {
                return;
            }
            view.page = matrix.concat(view.page);
        }
        let has_group = style.opacity < 1.0 || style.blend_mode != BlendMode::Normal;
        if has_group {
            if style.opacity <= 0.0 {
                return;
            }
            self.close_structure();
            self.out.push(Event::BeginGroup(Arc::new(Group {
                area: self.bounds,
                transform: Matrix::IDENTITY,
                space: None,
                isolated: true,
                knockout: false,
                blend_mode: style.blend_mode,
                alpha: style.opacity,
            })));
        }
        self.own_box(fragment, x, y, view);
        let is_clipped = style.overflow == Overflow::Hidden;
        if is_clipped {
            let physical = physical(style, view.mode);
            let border = fragment.border.turned_back(view.mode);
            let path = decor::rounded(area, &decor::radii(&physical, area), &border);
            self.clip(path, view.page);
            view.clip = view.clip.min(y + fragment.height);
        }
        let mut layers = Vec::new();
        if is_context {
            collect_layers(fragment, x, y, view, &mut layers);
            layers.sort_by_key(Layer::order);
        }
        let above = layers.partition_point(|layer| layer.order().0 < 0);
        let (below, above) = layers.split_at(above);
        for layer in below {
            self.positioned(layer);
        }
        self.blocks(fragment, x, y, view);
        self.floats(fragment, x, y, view);
        self.content(fragment, x, y, view);
        for layer in above {
            self.positioned(layer);
        }
        if is_clipped {
            self.unclip();
        }
        if has_group {
            self.close_structure();
            self.out.push(Event::EndGroup);
        }
    }

    fn positioned(&mut self, layer: &Layer<'_>) {
        let style = &layer.fragment.style;
        let is_context = style.is_stacking_context() || style.overflow == Overflow::Hidden;
        self.layer(layer.fragment, layer.x, layer.y, layer.view, is_context);
    }

    /// Draws the background and border of a box.
    fn own_box(&mut self, fragment: &Fragment, x: f32, y: f32, view: View) {
        let (top, bottom) = (y, y + fragment.height);
        let is_plain = matches!(fragment.kind, FragmentKind::Line(_));
        if is_plain || !fragment.style.is_visible() || !view.window.touches(top, bottom) {
            return;
        }
        if self.canvas.is_some() && fragment.node == self.canvas {
            return;
        }
        let is_unit = matches!(
            fragment.kind,
            FragmentKind::Replaced { .. }
                | FragmentKind::Math(_)
                | FragmentKind::Columns(_)
                | FragmentKind::Turned(_)
        );
        if is_unit && !view.shows(top, bottom) {
            return;
        }
        if !decor::has_decoration(&fragment.style, &fragment.border) {
            return;
        }
        let style = physical(&fragment.style, view.mode);
        let border = fragment.border.turned_back(view.mode);
        let padding = fragment.padding.turned_back(view.mode);
        let area = view.turned(Rect::new(x, y, x + fragment.width, y + fragment.height));
        let is_cut = if is_unit {
            view.window.cuts(top, bottom)
        } else {
            view.window.is_cut(top, bottom)
        };
        if is_cut {
            self.clip_window(&view, 0.0);
        }
        if style.clips_background_to_text() && !self.is_mask {
            // The text is the shape through which the background shows.
            self.close_structure();
            self.out
                .push(Event::BeginMask(Arc::new(rupdf_display::Mask {
                    area: self.bounds,
                    transform: Matrix::IDENTITY,
                    kind: rupdf_display::MaskKind::Alpha,
                    transfer: None,
                })));
            self.is_mask = true;
            self.content(fragment, x, y, view);
            self.is_mask = false;
            self.close_structure();
            self.out.push(Event::EndMask);
            self.with_artifact(|this| {
                this.backgrounds(&style, area, &border, &padding, view.page);
            });
            self.out.push(Event::PopClip);
        }
        self.with_artifact(|this| {
            this.decorate(&style, area, &border, &padding, view.page);
        });
        if is_cut {
            self.unclip();
        }
    }

    /// Draws the backgrounds and borders of the blocks inside a fragment.
    fn blocks(&mut self, fragment: &Fragment, x: f32, y: f32, view: View) {
        match &fragment.kind {
            FragmentKind::Flow | FragmentKind::Items => {
                for child in &fragment.children {
                    self.block(fragment, child, x, y, view);
                }
            }
            FragmentKind::Table(parts) => {
                for band in &parts.bands {
                    self.own_box(&band.fragment, x + band.x, y + band.y, view);
                }
                for child in &fragment.children {
                    let cell = &child.fragment;
                    let is_hidden = cell.style.empty_cells == EmptyCells::Hide
                        && cell.children.is_empty()
                        && parts.borders.is_empty();
                    if !is_hidden {
                        self.block(fragment, child, x, y, view);
                    }
                }
                if parts.borders.is_empty() || !fragment.style.is_visible() {
                    return;
                }
                let (top, bottom) = (y, y + fragment.height);
                let widest = parts
                    .borders
                    .iter()
                    .map(|line| line.width)
                    .fold(0.0, f32::max);
                let is_cut = view.window.is_cut(top, bottom);
                if is_cut {
                    self.clip_window(&view, widest / 2.0);
                }
                self.with_artifact(|this| {
                    for line in &parts.borders {
                        let half = line.width / 2.0;
                        let area = Rect::new(
                            x + line.from.0.min(line.to.0) - half,
                            y + line.from.1.min(line.to.1) - half,
                            x + line.from.0.max(line.to.0) + half,
                            y + line.from.1.max(line.to.1) + half,
                        );
                        if view.window.touches(area.y0, area.y1) {
                            this.rule(view.turned(area), line.style, line.color, view.page);
                        }
                    }
                });
                if is_cut {
                    self.unclip();
                }
            }
            _ => {}
        }
    }

    fn block(&mut self, parent: &Fragment, child: &Placed, x: f32, y: f32, view: View) {
        let inner = &child.fragment;
        let (x, y) = (x + child.x, y + child.y);
        if is_layer(inner) || is_atomic(parent, inner) || !Self::is_near(inner, y, &view) {
            return;
        }
        if self.is_stopped() {
            return;
        }
        self.own_box(inner, x, y, view);
        self.blocks(inner, x, y, view);
    }

    fn floats(&mut self, fragment: &Fragment, x: f32, y: f32, view: View) {
        if !matches!(
            fragment.kind,
            FragmentKind::Flow | FragmentKind::Items | FragmentKind::Table(_)
        ) {
            return;
        }
        for child in &fragment.children {
            let inner = &child.fragment;
            let (x, y) = (x + child.x, y + child.y);
            if is_layer(inner) || !Self::is_near(inner, y, &view) {
                continue;
            }
            if inner.style.float != Float::None {
                self.layer(inner, x, y, view, true);
            } else if !is_atomic(fragment, inner) {
                self.floats(inner, x, y, view);
            }
        }
    }

    /// Draws the lines and images in a fragment.
    fn content(&mut self, fragment: &Fragment, x: f32, y: f32, view: View) {
        let (top, bottom) = (y, y + fragment.height);
        match &fragment.kind {
            FragmentKind::Flow | FragmentKind::Items | FragmentKind::Table(_) => {
                for child in &fragment.children {
                    let inner = &child.fragment;
                    let (x, y) = (x + child.x, y + child.y);
                    if is_layer(inner)
                        || inner.style.float != Float::None
                        || !Self::is_near(inner, y, &view)
                    {
                        continue;
                    }
                    if self.is_stopped() {
                        return;
                    }
                    if is_atomic(fragment, inner) {
                        self.layer(inner, x, y, view, true);
                    } else {
                        self.content(inner, x, y, view);
                    }
                }
                return;
            }
            _ if !view.shows(top, bottom) => return,
            _ => {}
        }
        let is_cut = view.window.cuts(top, bottom);
        let inner_view = unit_view(view, top, bottom);
        if is_cut {
            self.clip_window(&view, 0.0);
        }
        let edges = fragment.border.plus(&fragment.padding);
        let inner = Rect::new(
            x + edges.left,
            y + edges.top,
            x + fragment.width - edges.right,
            y + fragment.height - edges.bottom,
        );
        match &fragment.kind {
            FragmentKind::Line(line) => self.line(fragment, line, x, y, inner_view),
            FragmentKind::Replaced { graphic, alternate } => {
                if fragment.style.is_visible() {
                    let area = view.turned(inner);
                    self.image(fragment, graphic.as_deref(), alternate.as_ref(), area, view);
                }
            }
            FragmentKind::Math(math) => {
                let matrix = view.line(inner.y0, inner.y1).concat(view.page);
                if fragment.node.is_some_and(|n| is_aria_hidden(self.dom, n)) {
                    self.with_artifact(|this| {
                        this.math(math, inner.x0, inner.y0 + math.ascent, matrix);
                    });
                } else {
                    self.enter(fragment.node, Some(&fragment.style));
                    self.math(math, inner.x0, inner.y0 + math.ascent, matrix);
                }
            }
            FragmentKind::Columns(columns) => {
                self.columns(fragment, columns, inner, inner_view);
            }
            FragmentKind::Turned(child) => {
                let own = View::new(child.style.writing_mode, view.turned(inner), view.page);
                self.layer(child, 0.0, 0.0, own, true);
            }
            FragmentKind::Flow | FragmentKind::Items | FragmentKind::Table(_) => {}
        }
        if is_cut {
            self.unclip();
        }
    }

    fn columns(&mut self, fragment: &Fragment, columns: &Columns, area: Rect, view: View) {
        for (x, slice) in &columns.slices {
            self.slice(&columns.strip, slice, area.x0 + x, area.y0, view);
        }
        let style = &fragment.style;
        if !style.column_rule_style.is_visible() || style.column_rule_width <= 0.0 {
            return;
        }
        let mut starts: Vec<f32> = columns.slices.iter().map(|(x, _)| *x).collect();
        starts.sort_by(f32::total_cmp);
        let color = style.column_rule_color.or_current(style.color);
        self.with_artifact(|this| {
            for &start in starts.iter().skip(1) {
                let middle = area.x0 + start - columns.gap / 2.0;
                let half = style.column_rule_width / 2.0;
                let rule = Rect::new(middle - half, area.y0, middle + half, area.y1);
                this.rule(view.turned(rule), style.column_rule_style, color, view.page);
            }
        });
    }

    fn image(
        &mut self,
        fragment: &Fragment,
        graphic: Option<&Graphic>,
        alternate: Option<&Arc<str>>,
        area: Rect,
        view: View,
    ) {
        let is_decorative = fragment
            .node
            .is_none_or(|n| is_decorative_graphic(self.dom, n));
        if is_decorative {
            self.with_artifact(|this| {
                this.paint_image_body(fragment, graphic, None, area, view);
            });
            return;
        }
        self.enter(fragment.node, Some(&fragment.style));
        self.link(area, view.page);
        self.paint_image_body(fragment, graphic, alternate, area, view);
    }

    fn paint_image_body(
        &mut self,
        fragment: &Fragment,
        graphic: Option<&Graphic>,
        alternate: Option<&Arc<str>>,
        area: Rect,
        view: View,
    ) {
        let style = &fragment.style;
        let Some(graphic) = graphic else {
            return;
        };
        if self.is_mask || !(area.width() > 0.0 && area.height() > 0.0) {
            return;
        }
        let natural = graphic.natural_size();
        let whole = (area.width(), area.height());
        let ratio = natural.ratio.unwrap_or(whole.0 / whole.1);
        let own = (
            natural.width.unwrap_or(whole.0),
            natural.height.unwrap_or(whole.1),
        );
        let contained = (whole.0.min(whole.1 * ratio), whole.1.min(whole.0 / ratio));
        let size = match style.object_fit {
            ObjectFit::Fill => whole,
            ObjectFit::Contain => contained,
            ObjectFit::Cover => (whole.0.max(whole.1 * ratio), whole.1.max(whole.0 / ratio)),
            ObjectFit::None => own,
            ObjectFit::ScaleDown if own.0 < contained.0 => own,
            ObjectFit::ScaleDown => contained,
        };
        let x = area.x0 + style.object_position.0.resolve(whole.0 - size.0);
        let y = area.y0 + style.object_position.1.resolve(whole.1 - size.1);
        let place = Rect::new(x, y, x + size.0, y + size.1);
        let is_cut = size.0 > whole.0 + 0.01 || size.1 > whole.1 + 0.01;
        if is_cut {
            self.clip(rect_path(area), view.page);
        }
        let alternate = alternate.filter(|text| !text.is_empty() && !is_cut && !self.is_artifact);
        if let Some(text) = alternate {
            self.out.push(Event::BeginMetatext {
                kind: MetatextKind::Alternate,
                text: Arc::clone(text),
            });
        }
        graphic.draw(&mut self.out, place, view.page, interpolation(style));
        if alternate.is_some() {
            self.out.push(Event::EndMetatext);
        }
        if is_cut {
            self.unclip();
        }
    }

    /// Draws the content of a line whose top left corner is at the given place.
    fn line(&mut self, fragment: &Fragment, line: &LineContent, x: f32, y: f32, view: View) {
        let (top, bottom) = (y, y + fragment.height);
        let turn = view.line(top, bottom);
        for own in &line.boxes {
            self.inline_box(own, x, y, turn, view);
        }
        for run in &line.runs {
            self.run(run, line, x, y, turn, view);
        }
        for child in &fragment.children {
            let inner = &child.fragment;
            if !is_layer(inner) {
                let own_y = line_child_y(fragment, child, y, &view);
                self.layer(inner, x + child.x, own_y, view, true);
            }
        }
    }

    fn inline_box(&mut self, own: &InlineBox, x: f32, y: f32, turn: Matrix, view: View) {
        if !own.style.is_visible() || !decor::has_decoration(&own.style, &own.style.border_width) {
            return;
        }
        let keep = |sides: Sides<f32>| Sides {
            left: if own.has_left { sides.left } else { 0.0 },
            right: if own.has_right { sides.right } else { 0.0 },
            ..sides
        };
        let border = keep(own.style.border_width).turned_back(view.mode);
        let padding = keep(own.style.padding.map(|side| side.resolve(0.0)));
        let padding = padding.turned_back(view.mode);
        let (x, y) = (x + own.x, y + own.y);
        let area = turn.transform_rect(Rect::new(x, y, x + own.width, y + own.height));
        let style = physical(&own.style, view.mode);
        self.with_artifact(|this| {
            this.decorate(&style, area, &border, &padding, view.page);
        });
    }

    fn run(&mut self, run: &TextRun, line: &LineContent, x: f32, y: f32, turn: Matrix, view: View) {
        let style = &run.style;
        if !style.is_visible() || run.glyphs.is_empty() {
            return;
        }
        let hide_as_artifact = run.node.map_or(
            !self.is_artifact && !self.is_mask && self.open.is_empty(),
            |n| is_aria_hidden(self.dom, n),
        );
        if hide_as_artifact {
            self.with_artifact(|this| {
                this.paint_run_body(run, line, x, y, turn, view);
            });
            return;
        }
        let source_node = run.source.map(|(n, _)| n).or_else(|| {
            run.is_hyphen
                .then(|| {
                    self.open
                        .first()
                        .filter(|k| k.kind == StructKind::SyntheticParagraph)
                        .map(|k| k.node)
                })
                .flatten()
        });
        self.enter_with(run.node, source_node, run.is_marker, Some(style));
        self.paint_run_body(run, line, x, y, turn, view);
    }

    fn paint_run_body(
        &mut self,
        run: &TextRun,
        line: &LineContent,
        x: f32,
        y: f32,
        turn: Matrix,
        view: View,
    ) {
        let style = &run.style;
        let (x, baseline) = (x + run.x, y + run.baseline);
        let size = style.font_size;
        let matrix = turn.concat(view.page);
        let area = Rect::new(
            x,
            baseline - run.font.ascent() * size,
            x + run.width,
            baseline - run.font.descent() * size,
        );
        self.link(area, matrix);

        let has_own_lines = style.decoration_line != DecorationLines::default();
        let line_baseline = if has_own_lines {
            baseline
        } else {
            y + run.line_baseline
        };
        if !self.is_mask {
            self.text_lines(run, x, line_baseline, matrix, false);
        }
        let middle = baseline - (run.font.ascent() + run.font.descent()) / 2.0 * size;
        let glyphs = run.glyphs.iter().map(|glyph| {
            let text = if run.is_hyphen {
                "-"
            } else {
                let (start, end) = glyph.text;
                line.text.get(start as usize..end as usize).unwrap_or("")
            };
            let origin = if run.is_upright {
                Point::new(x + glyph.x, middle - glyph.y)
            } else {
                Point::new(x + glyph.x, baseline + glyph.y)
            };
            (glyph, origin, text)
        });
        let mut text = Text::default();
        let mut scale = f32::NAN;
        for (glyph, origin, content) in glyphs {
            if scale.to_bits() != glyph.scale.to_bits() {
                scale = glyph.scale;
                let own = size * scale;
                let (em, mode) = if run.is_upright {
                    (
                        Matrix::new(0.0, -own, -own, 0.0, 0.0, 0.0),
                        rupdf_font::WritingMode::Vertical,
                    )
                } else {
                    (
                        Matrix::scale(own, -own),
                        rupdf_font::WritingMode::Horizontal,
                    )
                };
                let mut span = TextSpan::new(TextFont::Font(run.font.clone()), em, mode);
                span.bidi_level = run.level;
                span.language.clone_from(&style.language);
                text.spans.push(span);
            }
            if let Some(span) = text.spans.last_mut() {
                let code = content.chars().next().map_or(0, u32::from);
                let advance = if size * scale > 0.0 {
                    glyph.advance / (size * scale)
                } else {
                    0.0
                };
                span.push(Some(glyph.glyph), origin, advance, code, content);
            }
        }
        if run.is_hyphen {
            self.out.push(Event::BeginMetatext {
                kind: MetatextKind::ActualText,
                text: Arc::from("\u{ad}"),
            });
        }
        self.text(&Arc::new(text), style, turn, view.page);
        if run.is_hyphen {
            self.out.push(Event::EndMetatext);
        }
        if !self.is_mask {
            self.text_lines(run, x, line_baseline, matrix, true);
        }
    }

    /// Draws text with its shadows.
    fn text(&mut self, text: &Arc<Text>, style: &Style, turn: Matrix, page: Matrix) {
        let transform = turn.concat(page);
        let stroke = (style.text_stroke_width > 0.0).then(|| {
            Arc::new(StrokeStyle {
                width: style.text_stroke_width,
                ..StrokeStyle::default()
            })
        });
        if self.is_mask {
            self.out.push(Event::FillText {
                text: Arc::clone(text),
                transform,
                paint: Paint::gray(0.0),
            });
            if let Some(stroke) = stroke {
                self.out.push(Event::StrokeText {
                    text: Arc::clone(text),
                    style: stroke,
                    transform,
                    paint: Paint::gray(0.0),
                });
            }
            return;
        }
        for shadow in style.text_shadow.iter().rev() {
            let color = shadow.color.or_current(style.color);
            if color.alpha <= 0.0 {
                continue;
            }
            // shortcut: a blurred shadow is a ring of faint copies. Use a blur in the renderer
            // once the display list has one.
            let (copies, alpha) = if shadow.blur > 0.0 {
                (8_u8, color.alpha / 5.0)
            } else {
                (1, color.alpha)
            };
            for copy in 0..copies {
                let angle = f32::from(copy) * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                let radius = shadow.blur / 3.0;
                let shift = Matrix::translate(
                    shadow.offset.0 + radius * cos,
                    shadow.offset.1 + radius * sin,
                );
                self.out.push(Event::FillText {
                    text: Arc::clone(text),
                    transform: turn.concat(shift).concat(page),
                    paint: paint(Rgba { alpha, ..color }),
                });
            }
        }
        let fill_color = style.text_fill_color.or_current(style.color);
        let stroke_color = style.text_stroke_color.or_current(style.color);
        let mut painted = false;
        if fill_color.alpha > 0.0 {
            self.out.push(Event::FillText {
                text: Arc::clone(text),
                transform,
                paint: paint(fill_color),
            });
            painted = true;
        }
        if let Some(stroke) = stroke
            && stroke_color.alpha > 0.0
        {
            self.out.push(Event::StrokeText {
                text: Arc::clone(text),
                style: stroke,
                transform,
                paint: paint(stroke_color),
            });
            painted = true;
        }
        if !painted {
            self.out.push(Event::IgnoreText {
                text: Arc::clone(text),
                transform,
            });
        }
    }

    /// Draws the lines along a text: those below it, or the one through it.
    fn text_lines(
        &mut self,
        run: &TextRun,
        x: f32,
        baseline: f32,
        matrix: Matrix,
        is_through: bool,
    ) {
        for decoration in run.style.decorations.iter() {
            let size = decoration.font_size;
            let metrics = run.font.metrics();
            let thickness = |own: Option<rupdf_font::Stroke>| {
                let usual = own.map_or(1.0 / 16.0, |stroke| stroke.thickness);
                decoration.thickness.unwrap_or(usual * size).max(0.1)
            };
            let mut tops: Vec<(f32, f32)> = Vec::new();
            let lines = decoration.lines;
            if is_through {
                if lines.line_through {
                    let height = metrics
                        .strikeout
                        .map_or(0.3, |stroke| stroke.position - stroke.thickness / 2.0);
                    let width = thickness(metrics.strikeout);
                    tops.push((baseline - height * size - width / 2.0, width));
                }
            } else {
                if lines.underline {
                    let below = decoration.offset.unwrap_or_else(|| {
                        -metrics.underline.map_or(-0.1, |stroke| stroke.position) * size
                    });
                    tops.push((baseline + below, thickness(metrics.underline)));
                }
                if lines.overline {
                    let width = thickness(metrics.underline);
                    tops.push((baseline - metrics.ascent * size, width));
                }
            }
            for (top, width) in tops {
                let area = Rect::new(x, top, x + run.width, top + width);
                match decoration.style {
                    DecorationStyle::Wavy => {
                        self.wave(area, decoration.color, matrix);
                    }
                    style => self.rule(
                        if style == DecorationStyle::Double {
                            Rect {
                                y1: top + 3.0 * width,
                                ..area
                            }
                        } else {
                            area
                        },
                        match style {
                            DecorationStyle::Double => super::css::BorderStyle::Double,
                            DecorationStyle::Dotted => super::css::BorderStyle::Dotted,
                            DecorationStyle::Dashed => super::css::BorderStyle::Dashed,
                            _ => super::css::BorderStyle::Solid,
                        },
                        decoration.color,
                        matrix,
                    ),
                }
            }
        }
    }

    fn wave(&mut self, area: Rect, color: Rgba, matrix: Matrix) {
        let width = area.height();
        let step = (width * 3.0).max(area.width() / 5000.0).max(0.01);
        let middle = (area.y0 + area.y1) / 2.0 + width;
        let mut path = Path::new();
        path.move_to(Point::new(area.x0, middle));
        let mut x = area.x0;
        let mut up = -2.0 * width;
        while x < area.x1 {
            let next = (x + step).min(area.x1);
            path.quad_to(
                Point::new((x + next) / 2.0, middle + up),
                Point::new(next, middle),
            );
            up = -up;
            x = next;
        }
        self.stroke(
            path,
            StrokeStyle {
                width,
                ..StrokeStyle::default()
            },
            color,
            matrix,
        );
    }

    /// Draws a formula with its origin at the given place.
    fn math(&mut self, math: &MathLayout, x: f32, y: f32, matrix: Matrix) {
        for item in &math.items {
            match item {
                MathItem::Glyphs {
                    x: own_x,
                    y: own_y,
                    font,
                    style,
                    size,
                    text,
                    glyphs,
                } => {
                    if style.is_visible() {
                        let origin = Point::new(x + own_x, y + own_y);
                        let text = math_text(font, *size, text, glyphs, origin);
                        self.text(&Arc::new(text), style, Matrix::IDENTITY, matrix);
                    }
                }
                MathItem::Rule {
                    x: own_x,
                    y: own_y,
                    width,
                    height,
                    style,
                } => {
                    let (x, y) = (x + own_x, y + own_y);
                    self.fill(
                        rect_path(Rect::new(x, y, x + width, y + height)),
                        style.color,
                        matrix,
                    );
                }
                MathItem::Stroke {
                    points,
                    width,
                    style,
                } => {
                    let mut path = Path::new();
                    for (index, point) in points.iter().enumerate() {
                        let point = Point::new(x + point.0, y + point.1);
                        if index == 0 {
                            path.move_to(point);
                        } else {
                            path.line_to(point);
                        }
                    }
                    let stroke = StrokeStyle {
                        width: *width,
                        join: LineJoin::Miter,
                        ..StrokeStyle::default()
                    };
                    self.stroke(path, stroke, style.color, matrix);
                }
            }
        }
    }

    /// Notes that something was drawn inside a link.
    fn link(&mut self, area: Rect, matrix: Matrix) {
        let Some(link) = self.known.1.link.filter(|_| !self.is_artifact) else {
            return;
        };
        let quad = matrix.transform_quad(Quad::from_rect(area));
        match self.links.last_mut() {
            Some((last, areas)) if *last == link => {
                // Join pieces of one line.
                if let Some(last) = areas.last_mut()
                    && is_joined(last, &quad)
                {
                    last.ur = quad.ur;
                    last.lr = quad.lr;
                } else {
                    areas.push(quad);
                }
            }
            _ => self.links.push((link, vec![quad])),
        }
    }

    /// Opens the structure elements around a node, and closes others.
    fn enter(&mut self, node: Option<NodeId>, leaf_style: Option<&Style>) {
        self.enter_with(node, None, false, leaf_style);
    }

    fn enter_with(
        &mut self,
        node: Option<NodeId>,
        source_node: Option<NodeId>,
        is_marker: bool,
        leaf_style: Option<&Style>,
    ) {
        let body_source = source_node.filter(|_| {
            node.is_some_and(|n| self.dom.is_html(n, "body") || self.dom.is_html(n, "html"))
        });
        let cache_key = Some((node, body_source, is_marker));
        if self.known.0 != cache_key {
            self.known = (
                cache_key,
                Arc::new(self.meaning(node, body_source, is_marker)),
            );
        }
        if self.is_artifact || self.is_mask {
            return;
        }
        let meaning = Arc::clone(&self.known.1);
        if meaning.is_artifact {
            return;
        }
        let same = self
            .open
            .iter()
            .zip(&meaning.path)
            .take_while(|(open, (key, _))| *open == key)
            .count();
        while self.open.len() > same {
            self.open.pop();
            self.out.push(Event::EndStructure);
        }
        let nearest_list = meaning
            .path
            .iter()
            .rev()
            .find(|(_, role)| *role == StructureRole::List)
            .map(|(key, _)| key.node);
        for &(key, role) in meaning.path.iter().skip(same) {
            self.open.push(key);
            let list_style = if role == StructureRole::List && nearest_list == Some(key.node) {
                leaf_style
            } else {
                None
            };
            let attrs = self.build_structure_attrs(key, role, list_style);
            let index = match key.kind {
                StructKind::Element | StructKind::DefItem | StructKind::SyntheticParagraph => {
                    key.node.0
                }
                StructKind::ListLabel => 0,
                StructKind::ListBody => 1,
            };
            self.out.push(Event::BeginStructure {
                role: Some(role),
                name: Arc::from(role.name()),
                index,
                attrs,
            });
        }
    }

    /// Closes all structure elements. Clips and groups must not overlap them.
    fn close_structure(&mut self) {
        if self.is_artifact {
            return;
        }
        for _ in self.open.drain(..) {
            self.out.push(Event::EndStructure);
        }
    }

    fn meaning(
        &self,
        node: Option<NodeId>,
        source_node: Option<NodeId>,
        is_marker: bool,
    ) -> Meaning {
        let mut meaning = Meaning::default();
        let Some(start) = node else {
            return meaning;
        };
        if is_aria_hidden(self.dom, start) {
            meaning.is_artifact = true;
            return meaning;
        }
        let mut chain: Vec<(NodeId, StructureRole)> = Vec::new();
        let mut next = Some(start);
        for _ in 0..MAX_ANCESTORS {
            let Some(cur) = next else {
                break;
            };
            if self.dom.is_html(cur, "a") && self.dom.attribute(cur, "href").is_some() {
                meaning.link.get_or_insert(cur);
            }
            if let Some(r) = role(self.dom, cur) {
                chain.push((cur, r));
            }
            next = self.dom.parent_element(cur);
        }
        chain.reverse();

        let innermost_li = chain
            .iter()
            .rev()
            .find(|(_, r)| *r == StructureRole::ListItem)
            .map(|(n, _)| *n);

        for (cur, r) in chain {
            // `<dt>` / `<dd>` directly inside `<dl>` need a synthetic `LI` wrapper so
            // `L -> LI -> (Lbl, LBody)` satisfies PDF/UA-1 (7.2 tests 18-19) and PDF/UA-2.
            if matches!(r, StructureRole::Label | StructureRole::ListBody)
                && self
                    .dom
                    .parent_element(cur)
                    .is_some_and(|p| self.dom.is_html(p, "dl"))
            {
                let def_node = def_item_lead(self.dom, cur);
                meaning.path.push((
                    StructKey {
                        node: def_node,
                        kind: StructKind::DefItem,
                    },
                    StructureRole::ListItem,
                ));
            }
            meaning.path.push((
                StructKey {
                    node: cur,
                    kind: StructKind::Element,
                },
                r,
            ));
            if r == StructureRole::ListItem && self.dom.is_html(cur, "li") {
                if is_marker && innermost_li == Some(cur) {
                    meaning.path.push((
                        StructKey {
                            node: cur,
                            kind: StructKind::ListLabel,
                        },
                        StructureRole::Label,
                    ));
                } else {
                    meaning.path.push((
                        StructKey {
                            node: cur,
                            kind: StructKind::ListBody,
                        },
                        StructureRole::ListBody,
                    ));
                }
            }
        }

        let needs_block_wrapper = meaning.path.is_empty()
            || meaning
                .path
                .first()
                .is_some_and(|(_, r)| is_inline_only_role(*r));
        if needs_block_wrapper {
            let anchor = synthetic_paragraph_anchor(self.dom, start, source_node);
            meaning.path.insert(
                0,
                (
                    StructKey {
                        node: anchor,
                        kind: StructKind::SyntheticParagraph,
                    },
                    StructureRole::Paragraph,
                ),
            );
        }

        meaning
    }

    fn build_structure_attrs(
        &mut self,
        key: StructKey,
        role: StructureRole,
        leaf_style: Option<&Style>,
    ) -> Option<Box<StructureAttributes>> {
        if key.kind != StructKind::Element {
            return None;
        }
        let node = key.node;
        let dom = self.dom;
        let mut attrs = StructureAttributes::default();

        if let Some(raw_id) = non_empty_attr(dom, node, "id")
            && self.used_ids.insert(raw_id.clone())
        {
            attrs.id = Some(raw_id);
        } else if matches!(role, StructureRole::Note | StructureRole::FeNote) {
            let synthetic = format!("note-{}", node.0);
            if self.used_ids.insert(synthetic.clone()) {
                attrs.id = Some(synthetic);
            }
        }

        attrs.language =
            non_empty_attr(dom, node, "lang").or_else(|| non_empty_attr(dom, node, "xml:lang"));

        let is_abbr = dom.is_html(node, "abbr") || dom.is_html(node, "acronym");
        if is_abbr {
            attrs.expansion = non_empty_attr(dom, node, "title");
        } else {
            attrs.title = non_empty_attr(dom, node, "title");
        }

        match role {
            StructureRole::Figure => {
                attrs.alt = figure_alt_text(dom, node);
            }
            StructureRole::Formula => {
                let mml = serialize_mathml(dom, node);
                if !mml.is_empty() {
                    attrs.math_ml = Some(mml);
                }
                attrs.alt = non_empty_attr(dom, node, "alttext")
                    .or_else(|| non_empty_attr(dom, node, "aria-label"))
                    .or_else(|| non_empty_attr(dom, node, "alt"))
                    .or_else(|| non_empty_attr(dom, node, "title"))
                    .or_else(|| math_alt_text(dom, node));
            }
            StructureRole::Link => {
                attrs.alt = link_description(dom, node);
            }
            StructureRole::Table => {
                attrs.table_summary = non_empty_attr(dom, node, "summary")
                    .or_else(|| non_empty_attr(dom, node, "aria-description"));
            }
            StructureRole::TableHeader => {
                attrs.table_scope = Some(resolve_th_scope(dom, node));
                attrs.row_span = parse_span_attr(dom, node, "rowspan");
                attrs.col_span = parse_span_attr(dom, node, "colspan");
                attrs.headers = parse_headers_attr(dom, node);
            }
            StructureRole::TableData => {
                attrs.row_span = parse_span_attr(dom, node, "rowspan");
                attrs.col_span = parse_span_attr(dom, node, "colspan");
                attrs.headers = parse_headers_attr(dom, node);
            }
            StructureRole::List => {
                attrs.list_numbering = list_numbering_for(dom, node, leaf_style);
            }
            StructureRole::Span if attrs.title.is_none() => {
                attrs.title = non_empty_attr(dom, node, "aria-label");
            }
            _ => {}
        }

        (attrs != StructureAttributes::default()).then(|| Box::new(attrs))
    }

    fn clip(&mut self, path: Path, transform: Matrix) {
        self.close_structure();
        self.out.push(Event::ClipPath {
            path: Arc::new(path),
            rule: FillRule::NonZero,
            transform,
        });
    }

    fn unclip(&mut self) {
        self.close_structure();
        self.out.push(Event::PopClip);
    }

    /// Clips to the part of the strip that is on the page.
    fn clip_window(&mut self, view: &View, extra: f32) {
        let top = view.window.top.max(-FAR) - extra;
        let bottom = view.window.bottom.min(FAR) + extra;
        let area = view.turned(Rect::new(-FAR, top, FAR, bottom));
        self.clip(rect_path(area), view.page);
    }

    fn fill(&mut self, path: Path, color: Rgba, transform: Matrix) {
        self.fill_with(path, FillRule::NonZero, color, transform);
    }

    fn fill_with(&mut self, path: Path, rule: FillRule, color: Rgba, transform: Matrix) {
        if color.alpha > 0.0 {
            self.out.push(Event::FillPath {
                path: Arc::new(path),
                rule,
                transform,
                paint: paint(color),
            });
        }
    }

    fn stroke(&mut self, path: Path, style: StrokeStyle, color: Rgba, transform: Matrix) {
        if color.alpha > 0.0 {
            self.out.push(Event::StrokePath {
                path: Arc::new(path),
                style: Arc::new(style),
                transform,
                paint: paint(color),
            });
        }
    }
}

/// Whether a box is drawn apart from the content around it.
fn is_layer(fragment: &Fragment) -> bool {
    fragment.style.position != Position::Static || fragment.style.is_stacking_context()
}

/// Whether nothing outside is drawn between the parts of a box.
fn is_atomic(parent: &Fragment, child: &Fragment) -> bool {
    matches!(parent.kind, FragmentKind::Items | FragmentKind::Line(_))
        || child.style.float != Float::None
        || child.style.overflow == Overflow::Hidden
}

/// Collects the boxes inside a fragment that are drawn apart.
fn collect_layers<'f>(
    fragment: &'f Fragment,
    x: f32,
    y: f32,
    view: View,
    layers: &mut Vec<Layer<'f>>,
) {
    let mut inner_view = view;
    if let FragmentKind::Line(_) = &fragment.kind {
        let (top, bottom) = (y, y + fragment.height);
        if fragment.children.is_empty() || !view.shows(top, bottom) {
            return;
        }
        inner_view = unit_view(view, top, bottom);
    }
    for child in &fragment.children {
        let inner = &*child.fragment;
        let own_x = x + child.x;
        let own_y = line_child_y(fragment, child, y, &view);
        if !Painter::is_near(inner, own_y, &inner_view) {
            continue;
        }
        let is_layer = is_layer(inner);
        if is_layer {
            layers.push(Layer {
                fragment: inner,
                x: own_x,
                y: own_y,
                view: inner_view,
            });
        }
        let is_closed = inner.style.overflow == Overflow::Hidden
            || inner.style.is_stacking_context()
            || !is_layer && is_atomic(fragment, inner);
        if !is_closed {
            collect_layers(inner, own_x, own_y, inner_view, layers);
        }
    }
}

/// Returns the view for what is inside a unit: everything, unless the unit is cut.
fn unit_view(view: View, top: f32, bottom: f32) -> View {
    if view.window.cuts(top, bottom) {
        view
    } else {
        View {
            window: Window::whole(),
            ..view
        }
    }
}

/// Returns the top of a box in its parent. In lines that pile up to the right the letters lean
/// the other way than the lines, and so do the boxes among them.
fn line_child_y(parent: &Fragment, child: &Placed, y: f32, view: &View) -> f32 {
    if view.mode == WritingMode::VerticalLr && matches!(parent.kind, FragmentKind::Line(_)) {
        y + parent.height - child.y - child.fragment.height
    } else {
        y + child.y
    }
}

/// Returns the style with the sides of the page.
fn physical(style: &Arc<Style>, mode: WritingMode) -> Arc<Style> {
    if mode.is_vertical() {
        Arc::new(style.turned_back())
    } else {
        Arc::clone(style)
    }
}

fn paint(color: Rgba) -> Paint {
    let [red, green, blue] = color.rgb;
    Paint::rgb(red, green, blue).with_alpha(color.alpha)
}

fn interpolation(style: &Style) -> Interpolation {
    match style.image_rendering {
        ImageRendering::Auto => Interpolation::Automatic,
        ImageRendering::Smooth => Interpolation::Smooth,
        ImageRendering::Pixelated => Interpolation::Nearest,
    }
}

fn rect_path(area: Rect) -> Path {
    let mut path = Path::new();
    path.rect(area);
    path
}

/// Returns the matrix of the `transform` property for a border box.
fn transform(style: &Style, area: Rect) -> Matrix {
    let (width, height) = (area.width(), area.height());
    let x = area.x0 + style.transform_origin.0.resolve(width);
    let y = area.y0 + style.transform_origin.1.resolve(height);
    // The last step is the first to be applied.
    let steps = style.transform.iter().rev().map(|step| match step {
        TransformStep::Translate(x, y) => Matrix::translate(x.resolve(width), y.resolve(height)),
        TransformStep::Linear([a, b, c, d]) => Matrix::new(*a, *b, *c, *d, 0.0, 0.0),
        TransformStep::Matrix([a, b, c, d, e, f]) => Matrix::new(*a, *b, *c, *d, *e, *f),
    });
    steps
        .fold(Matrix::translate(-x, -y), Matrix::concat)
        .concat(Matrix::translate(x, y))
}

fn math_text(
    font: &Font,
    size: (f32, f32),
    text: &str,
    glyphs: &[super::layout::RunGlyph],
    origin: Point,
) -> Text {
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut scale = f32::NAN;
    for glyph in glyphs {
        if scale.to_bits() != glyph.scale.to_bits() {
            scale = glyph.scale;
            spans.push(TextSpan::new(
                TextFont::Font(font.clone()),
                Matrix::scale(size.0 * scale, -size.1 * scale),
                rupdf_font::WritingMode::Horizontal,
            ));
        }
        if let Some(span) = spans.last_mut() {
            let (start, end) = glyph.text;
            let content = text.get(start as usize..end as usize).unwrap_or("");
            let code = content.chars().next().map_or(0, u32::from);
            let place = Point::new(origin.x + glyph.x, origin.y + glyph.y);
            let advance = glyph.advance / (size.0 * scale).max(f32::MIN_POSITIVE);
            span.push(Some(glyph.glyph), place, advance, code, content);
        }
    }
    Text { spans }
}

/// Whether one area continues another in the same line.
fn is_joined(last: &Quad, next: &Quad) -> bool {
    let is_close =
        |a: Point, b: Point, limit: f32| (a.x - b.x).abs() < limit && (a.y - b.y).abs() < limit;
    is_close(last.ur, next.ul, 1.0) && is_close(last.lr, next.ll, 1.0)
}

fn artifact_attrs() -> Option<Box<StructureAttributes>> {
    let mut attrs = StructureAttributes::default();
    attrs.is_artifact = true;
    Some(Box::new(attrs))
}

const fn is_inline_only_role(role: StructureRole) -> bool {
    matches!(
        role,
        StructureRole::Span
            | StructureRole::Em
            | StructureRole::Strong
            | StructureRole::Link
            | StructureRole::Code
            | StructureRole::Quote
            | StructureRole::Ruby
            | StructureRole::RubyBase
            | StructureRole::RubyText
            | StructureRole::RubyPunctuation
            | StructureRole::Label
            | StructureRole::Reference
    )
}

/// Anchors a synthetic `P` wrapper (for bare text or inline elements directly inside `<body>`)
/// to the first DOM node of its contiguous inline run in document order so `TagTree` keeps exact
/// reading order relative to sibling headings, paragraphs, and lists.
fn synthetic_paragraph_anchor(dom: &Dom, start: NodeId, source_node: Option<NodeId>) -> NodeId {
    let body = dom.find(dom.root(), "body", None);
    let mut cur = if Some(start) == body || dom.is_html(start, "html") {
        source_node.unwrap_or(start)
    } else {
        start
    };
    if let Some(body_id) = body {
        while let Some(parent) = dom.parent(cur) {
            if parent == body_id || parent == dom.root() {
                break;
            }
            cur = parent;
        }
    }
    while let Some(prev) = dom.previous_sibling(cur) {
        if is_block_barrier(dom, prev) {
            break;
        }
        cur = prev;
    }
    cur
}

fn is_block_barrier(dom: &Dom, node: NodeId) -> bool {
    let Some(el) = dom.element(node) else {
        return false;
    };
    if role(dom, node).is_some_and(|r| !is_inline_only_role(r)) {
        return true;
    }
    el.namespace == Namespace::Html
        && matches!(
            &*el.name,
            "hr" | "div"
                | "p"
                | "pre"
                | "table"
                | "ul"
                | "ol"
                | "dl"
                | "menu"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "section"
                | "article"
                | "aside"
                | "nav"
                | "header"
                | "footer"
                | "main"
                | "blockquote"
                | "figure"
                | "form"
                | "fieldset"
                | "address"
                | "details"
                | "summary"
        )
}

fn non_empty_attr(dom: &Dom, node: NodeId, name: &str) -> Option<String> {
    let value = dom.attribute(node, name)?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn normalize_ws(raw: &str) -> Option<String> {
    let mut out = String::new();
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    (!out.is_empty()).then_some(out)
}

fn has_role_token(dom: &Dom, node: NodeId, target: &str) -> bool {
    dom.attribute(node, "role").is_some_and(|val| {
        val.split_ascii_whitespace()
            .any(|tok| tok.eq_ignore_ascii_case(target))
    })
}

fn has_presentation_role(dom: &Dom, node: NodeId) -> bool {
    has_role_token(dom, node, "presentation") || has_role_token(dom, node, "none")
}

fn is_aria_hidden(dom: &Dom, node: NodeId) -> bool {
    let mut cur = Some(node);
    for _ in 0..MAX_ANCESTORS {
        let Some(id) = cur else {
            break;
        };
        if dom
            .attribute(id, "aria-hidden")
            .is_some_and(|val| val.trim().eq_ignore_ascii_case("true"))
        {
            return true;
        }
        cur = dom.parent_element(id);
    }
    false
}

fn is_footnote_role(dom: &Dom, node: NodeId) -> bool {
    if dom.attribute(node, "class").is_some_and(|val| {
        val.split_ascii_whitespace()
            .any(|tok| tok == "rupdf-footnote-body")
    }) {
        return true;
    }
    if has_role_token(dom, node, "doc-footnote") || has_role_token(dom, node, "doc-endnote") {
        return true;
    }
    dom.element(node).is_some_and(|element| {
        element.attributes.iter().any(|(key, val)| {
            (key.eq_ignore_ascii_case("epub:type") || key.ends_with(":type"))
                && val
                    .split_ascii_whitespace()
                    .any(|tok| tok == "footnote" || tok == "endnote")
        })
    })
}

fn in_presentation_table(dom: &Dom, node: NodeId) -> bool {
    let mut cur = dom.parent_element(node);
    for _ in 0..8 {
        let Some(id) = cur else {
            break;
        };
        if dom.is_html(id, "table") {
            return has_presentation_role(dom, id);
        }
        if !matches!(
            dom.name(id),
            Some("thead" | "tbody" | "tfoot" | "tr" | "colgroup" | "col")
        ) {
            break;
        }
        cur = dom.parent_element(id);
    }
    false
}

fn figure_has_inner_media(dom: &Dom, node: NodeId) -> bool {
    dom.descendants(node).any(|child| {
        dom.element(child).is_some_and(|el| {
            matches!(
                (el.namespace, &*el.name),
                (Namespace::Html, "img" | "image" | "table")
                    | (Namespace::Svg, "svg")
                    | (Namespace::MathMl, "math")
            )
        })
    })
}

fn sibling_figcaption_text(dom: &Dom, node: NodeId) -> Option<String> {
    let mut cur = dom.parent_element(node);
    for _ in 0..4 {
        let Some(parent) = cur else {
            break;
        };
        if dom.is_html(parent, "figure") {
            let cap = dom
                .child_elements(parent)
                .find(|&child| dom.is_html(child, "figcaption"))?;
            return normalize_ws(&dom.text(cap));
        }
        cur = dom.parent_element(parent);
    }
    None
}

fn figure_alt_text(dom: &Dom, node: NodeId) -> Option<String> {
    let el = dom.element(node)?;
    if el.namespace == Namespace::Svg {
        if let Some(label) = non_empty_attr(dom, node, "aria-label")
            .or_else(|| non_empty_attr(dom, node, "alt"))
            .or_else(|| non_empty_attr(dom, node, "title"))
        {
            return Some(label);
        }
        for tag in ["title", "desc"] {
            if let Some(child) = dom
                .child_elements(node)
                .find(|&c| dom.name(c).is_some_and(|n| n.eq_ignore_ascii_case(tag)))
                && let Some(text) = normalize_ws(&dom.text(child))
            {
                return Some(text);
            }
        }
        let mut svg_texts = String::new();
        for desc in dom.descendants(node) {
            if dom
                .name(desc)
                .is_some_and(|n| n.eq_ignore_ascii_case("text"))
                && let Some(piece) = normalize_ws(&dom.text(desc))
            {
                if !svg_texts.is_empty() {
                    svg_texts.push(' ');
                }
                svg_texts.push_str(&piece);
            }
        }
        if !svg_texts.is_empty() {
            return Some(svg_texts);
        }
        return sibling_figcaption_text(dom, node);
    }
    non_empty_attr(dom, node, "alt")
        .or_else(|| non_empty_attr(dom, node, "aria-label"))
        .or_else(|| non_empty_attr(dom, node, "title"))
}

fn is_decorative_graphic(dom: &Dom, node: NodeId) -> bool {
    if is_aria_hidden(dom, node) || has_presentation_role(dom, node) {
        return true;
    }
    let Some(el) = dom.element(node) else {
        return false;
    };
    match (el.namespace, &*el.name) {
        (Namespace::Html, "img" | "image") => {
            let has_empty_alt = dom
                .attribute(node, "alt")
                .is_some_and(|v| v.trim().is_empty());
            let has_other_label = non_empty_attr(dom, node, "aria-label").is_some()
                || non_empty_attr(dom, node, "title").is_some();
            has_empty_alt && !has_other_label
        }
        (Namespace::Svg, "svg") => {
            !has_role_token(dom, node, "img") && figure_alt_text(dom, node).is_none()
        }
        _ => false,
    }
}

/// Derives a human-readable accessibility description for an HTML `<a href="...">` element:
/// explicit `title` -> `aria-label` -> visible link text -> inner image `alt` -> `href`.
pub(super) fn link_description(dom: &Dom, node: NodeId) -> Option<String> {
    non_empty_attr(dom, node, "title")
        .or_else(|| non_empty_attr(dom, node, "aria-label"))
        .or_else(|| normalize_ws(&dom.text(node)))
        .or_else(|| {
            dom.descendants(node).find_map(|child| {
                dom.element(child)
                    .filter(|el| {
                        matches!(
                            (el.namespace, &*el.name),
                            (Namespace::Html, "img" | "image") | (Namespace::Svg, "svg")
                        )
                    })
                    .and_then(|_| figure_alt_text(dom, child))
            })
        })
        .or_else(|| non_empty_attr(dom, node, "href"))
}

/// Finds the leading `<dt>` (or first `<dd>`) anchoring a synthetic `LI` inside `<dl>`.
fn def_item_lead(dom: &Dom, node: NodeId) -> NodeId {
    let mut cur = node;
    let mut seen_dt = dom.is_html(cur, "dt");
    while let Some(prev) = prev_element_sibling(dom, cur) {
        if dom.is_html(prev, "dt") {
            seen_dt = true;
            cur = prev;
        } else if dom.is_html(prev, "dd") && !seen_dt {
            cur = prev;
        } else {
            break;
        }
    }
    cur
}

fn prev_element_sibling(dom: &Dom, node: NodeId) -> Option<NodeId> {
    let mut cur = dom.previous_sibling(node);
    while let Some(sib) = cur {
        if dom.element(sib).is_some() {
            return Some(sib);
        }
        cur = dom.previous_sibling(sib);
    }
    None
}

fn resolve_th_scope(dom: &Dom, node: NodeId) -> TableScope {
    if let Some(scope) = dom.attribute(node, "scope").map(str::trim) {
        match scope.to_ascii_lowercase().as_str() {
            "row" | "rowgroup" => return TableScope::Row,
            "col" | "colgroup" => return TableScope::Column,
            "both" => return TableScope::Both,
            _ => {}
        }
    }
    if let Some(row) = dom.parent_element(node) {
        if let Some(section) = dom.parent_element(row)
            && (dom.is_html(section, "thead") || dom.is_html(section, "tfoot"))
        {
            return TableScope::Column;
        }
        let has_td_sibling = dom.child_elements(row).any(|c| dom.is_html(c, "td"));
        if has_td_sibling {
            return TableScope::Row;
        }
    }
    TableScope::Column
}

fn parse_span_attr(dom: &Dom, node: NodeId, name: &str) -> Option<u32> {
    dom.attribute(node, name)?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|&span| span > 1)
}

fn parse_headers_attr(dom: &Dom, node: NodeId) -> Vec<String> {
    dom.attribute(node, "headers").map_or_else(Vec::new, |val| {
        val.split_ascii_whitespace().map(str::to_owned).collect()
    })
}

fn counter_to_list_numbering(counter: CounterStyle) -> Option<ListNumbering> {
    Some(match counter {
        CounterStyle::None => ListNumbering::None,
        CounterStyle::Disc | CounterStyle::DisclosureOpen | CounterStyle::DisclosureClosed => {
            ListNumbering::Disc
        }
        CounterStyle::Circle => ListNumbering::Circle,
        CounterStyle::Square => ListNumbering::Square,
        CounterStyle::Decimal | CounterStyle::DecimalLeadingZero => ListNumbering::Decimal,
        CounterStyle::UpperRoman => ListNumbering::UpperRoman,
        CounterStyle::LowerRoman => ListNumbering::LowerRoman,
        CounterStyle::Alphabetic(chars) if chars.starts_with('A') => ListNumbering::UpperAlpha,
        CounterStyle::Alphabetic(chars) if chars.starts_with('a') => ListNumbering::LowerAlpha,
        _ => return None,
    })
}

fn parse_inline_list_style(inline_css: &str) -> Option<ListNumbering> {
    let mut result = None;
    for decl in inline_css.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        let prop = prop.trim();
        if !prop.eq_ignore_ascii_case("list-style-type") && !prop.eq_ignore_ascii_case("list-style")
        {
            continue;
        }
        for tok in val.split_ascii_whitespace() {
            let tok = tok.trim_end_matches("!important").trim();
            if let Some(counter) = CounterStyle::from_name(tok)
                && let Some(num) = counter_to_list_numbering(counter)
            {
                result = Some(num);
            }
        }
    }
    result
}

fn list_numbering_for(
    dom: &Dom,
    node: NodeId,
    leaf_style: Option<&Style>,
) -> Option<ListNumbering> {
    if dom.is_html(node, "dl") {
        return Some(ListNumbering::None);
    }
    if let Some(kind) = dom.attribute(node, "type").map(str::trim) {
        match kind {
            "1" => return Some(ListNumbering::Decimal),
            "A" => return Some(ListNumbering::UpperAlpha),
            "a" => return Some(ListNumbering::LowerAlpha),
            "I" => return Some(ListNumbering::UpperRoman),
            "i" => return Some(ListNumbering::LowerRoman),
            _ => match kind.to_ascii_lowercase().as_str() {
                "disc" => return Some(ListNumbering::Disc),
                "circle" => return Some(ListNumbering::Circle),
                "square" => return Some(ListNumbering::Square),
                "none" => return Some(ListNumbering::None),
                _ => {}
            },
        }
    }
    if let Some(style) = leaf_style {
        match &style.list_style {
            ListStyle::None => return Some(ListNumbering::None),
            ListStyle::Counter(counter) => {
                if let Some(num) = counter_to_list_numbering(*counter) {
                    return Some(num);
                }
            }
            ListStyle::Text(_) => return Some(ListNumbering::None),
        }
    }
    if let Some(inline_css) = dom.attribute(node, "style")
        && let Some(num) = parse_inline_list_style(inline_css)
    {
        return Some(num);
    }
    if dom.is_html(node, "ol") {
        Some(ListNumbering::Decimal)
    } else {
        let mut depth = 0usize;
        let mut cur = dom.parent_element(node);
        for _ in 0..MAX_ANCESTORS {
            let Some(parent) = cur else {
                break;
            };
            if dom.is_html(parent, "ul") || dom.is_html(parent, "menu") {
                depth += 1;
            }
            cur = dom.parent_element(parent);
        }
        Some(match depth {
            0 => ListNumbering::Disc,
            1 => ListNumbering::Circle,
            _ => ListNumbering::Square,
        })
    }
}

fn push_xml_escaped(out: &mut String, text: &str, is_attr: bool) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if is_attr => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

fn serialize_mathml(dom: &Dom, root: NodeId) -> String {
    let mut out = String::new();
    let mut visited = 0usize;
    serialize_mathml_node(dom, root, true, &mut out, &mut visited);
    out
}

fn serialize_mathml_node(
    dom: &Dom,
    node: NodeId,
    is_root: bool,
    out: &mut String,
    visited: &mut usize,
) {
    if *visited >= MAX_MATHML_NODES || out.len() >= MAX_MATHML_BYTES {
        return;
    }
    *visited += 1;
    if let Some(text) = dom.own_text(node) {
        push_xml_escaped(out, text, false);
        return;
    }
    let Some(el) = dom.element(node) else {
        return;
    };
    out.push('<');
    out.push_str(&el.name);
    let mut has_xmlns = false;
    for (key, value) in &el.attributes {
        if &**key == "xmlns" {
            has_xmlns = true;
        }
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        push_xml_escaped(out, value, true);
        out.push('"');
    }
    if is_root && !has_xmlns {
        out.push_str(" xmlns=\"http://www.w3.org/1998/Math/MathML\"");
    }
    if dom.first_child(node).is_none() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in dom.children(node) {
        serialize_mathml_node(dom, child, false, out, visited);
        if *visited >= MAX_MATHML_NODES || out.len() >= MAX_MATHML_BYTES {
            break;
        }
    }
    out.push_str("</");
    out.push_str(&el.name);
    out.push('>');
}

fn math_alt_text(dom: &Dom, root: NodeId) -> Option<String> {
    let mut visited = 0usize;
    let raw = math_alt_node(dom, root, &mut visited);
    normalize_ws(&raw)
}

fn math_alt_node(dom: &Dom, node: NodeId, visited: &mut usize) -> String {
    if *visited >= MAX_MATHML_NODES {
        return String::new();
    }
    *visited += 1;
    if let Some(text) = dom.own_text(node) {
        return text.trim().to_owned();
    }
    let Some(el) = dom.element(node) else {
        return String::new();
    };
    let child_elems: Vec<NodeId> = dom.child_elements(node).collect();
    match &*el.name {
        "mphantom" | "annotation" | "annotation-xml" => String::new(),
        "mfrac" if child_elems.len() >= 2 => {
            let num = math_alt_node(dom, child_elems[0], visited);
            let den = math_alt_node(dom, child_elems[1], visited);
            format!("{num} / {den}")
        }
        "msup" if child_elems.len() >= 2 => {
            let base = math_alt_node(dom, child_elems[0], visited);
            let sup = math_alt_node(dom, child_elems[1], visited);
            format!("{base}^{sup}")
        }
        "msub" if child_elems.len() >= 2 => {
            let base = math_alt_node(dom, child_elems[0], visited);
            let sub = math_alt_node(dom, child_elems[1], visited);
            format!("{base}_{sub}")
        }
        "msubsup" if child_elems.len() >= 3 => {
            let base = math_alt_node(dom, child_elems[0], visited);
            let sub = math_alt_node(dom, child_elems[1], visited);
            let sup = math_alt_node(dom, child_elems[2], visited);
            format!("{base}_{sub}^{sup}")
        }
        "msqrt" => {
            let inner = math_alt_children(dom, node, visited);
            format!("sqrt({inner})")
        }
        "mroot" if child_elems.len() >= 2 => {
            let base = math_alt_node(dom, child_elems[0], visited);
            let idx = math_alt_node(dom, child_elems[1], visited);
            format!("root({idx}, {base})")
        }
        _ => math_alt_children(dom, node, visited),
    }
}

fn math_alt_children(dom: &Dom, node: NodeId, visited: &mut usize) -> String {
    let mut out = String::new();
    for child in dom.children(node) {
        let piece = math_alt_node(dom, child, visited);
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(piece);
    }
    out
}

fn has_semantic_span_attr(dom: &Dom, node: NodeId) -> bool {
    non_empty_attr(dom, node, "lang").is_some()
        || non_empty_attr(dom, node, "xml:lang").is_some()
        || non_empty_attr(dom, node, "title").is_some()
        || non_empty_attr(dom, node, "id").is_some()
        || non_empty_attr(dom, node, "aria-label").is_some()
}

/// Returns what an element means for readers.
fn role(dom: &Dom, node: NodeId) -> Option<StructureRole> {
    let element = dom.element(node)?;
    if is_footnote_role(dom, node) {
        return Some(StructureRole::Note);
    }
    Some(match (&element.namespace, &*element.name) {
        (Namespace::MathMl, "math") => StructureRole::Formula,
        (Namespace::Svg, "svg") => {
            if is_decorative_graphic(dom, node) {
                return None;
            }
            StructureRole::Figure
        }
        (Namespace::Html, name) => match name {
            "p" | "pre" => StructureRole::Paragraph,
            "h1" => StructureRole::H1,
            "h2" => StructureRole::H2,
            "h3" => StructureRole::H3,
            "h4" => StructureRole::H4,
            "h5" => StructureRole::H5,
            "h6" => StructureRole::H6,
            "ul" | "ol" | "dl" | "menu" => StructureRole::List,
            "li" => StructureRole::ListItem,
            "dt" => StructureRole::Label,
            "dd" => StructureRole::ListBody,
            "table" => {
                if has_presentation_role(dom, node) {
                    StructureRole::Div
                } else {
                    StructureRole::Table
                }
            }
            "tr" => {
                if in_presentation_table(dom, node) {
                    return None;
                }
                StructureRole::TableRow
            }
            "th" => {
                if in_presentation_table(dom, node) {
                    return None;
                }
                StructureRole::TableHeader
            }
            "td" => {
                if in_presentation_table(dom, node) {
                    return None;
                }
                StructureRole::TableData
            }
            "thead" => {
                if in_presentation_table(dom, node) {
                    return None;
                }
                StructureRole::TableHead
            }
            "tbody" => {
                if in_presentation_table(dom, node) {
                    return None;
                }
                StructureRole::TableBody
            }
            "tfoot" => {
                if in_presentation_table(dom, node) {
                    return None;
                }
                StructureRole::TableFoot
            }
            "caption" | "figcaption" | "legend" => StructureRole::Caption,
            "blockquote" => StructureRole::BlockQuote,
            "q" => StructureRole::Quote,
            "code" | "kbd" | "samp" => StructureRole::Code,
            "a" if dom.attribute(node, "href").is_some() => StructureRole::Link,
            "em" | "i" => StructureRole::Em,
            "strong" | "b" => StructureRole::Strong,
            "img" | "image" => {
                if is_decorative_graphic(dom, node) {
                    return None;
                }
                StructureRole::Figure
            }
            "figure" => {
                if figure_has_inner_media(dom, node)
                    || (non_empty_attr(dom, node, "alt").is_none()
                        && non_empty_attr(dom, node, "aria-label").is_none()
                        && non_empty_attr(dom, node, "title").is_none())
                {
                    StructureRole::Div
                } else {
                    StructureRole::Figure
                }
            }
            "ruby" => StructureRole::Ruby,
            "rb" => StructureRole::RubyBase,
            "rt" => StructureRole::RubyText,
            "rp" => StructureRole::RubyPunctuation,
            "article" => StructureRole::Art,
            "section" | "nav" => StructureRole::Sect,
            "aside" => StructureRole::Aside,
            "div" => {
                if dom
                    .parent_element(node)
                    .is_some_and(|p| dom.is_html(p, "dl"))
                {
                    StructureRole::ListItem
                } else {
                    StructureRole::Div
                }
            }
            "main" | "header" | "footer" | "form" | "fieldset" => StructureRole::Div,
            "abbr" | "acronym" | "label" | "input" | "select" | "textarea" | "button"
            | "output" | "meter" | "progress" => StructureRole::Span,
            "span" | "sub" | "sup" | "mark" | "small" | "cite" | "dfn" | "var" | "time" | "u"
            | "del" | "s" | "ins"
                if has_semantic_span_attr(dom, node) =>
            {
                StructureRole::Span
            }
            _ => return None,
        },
        _ => return None,
    })
}
