//! Runs content streams and records what they draw.

use std::collections::{HashMap, HashSet};
use std::mem;
use std::sync::Arc;

use rupdf_color::{ColorSpace, DefaultColorSpaces};
use rupdf_core::{CancelToken, Matrix, Path, Point, Rect};
use rupdf_display::{BlendMode, Device, DeviceError, Event, FillRule, Group, PageOptions};

use super::layers::ActiveLayers;
use super::marked::Tags;
use super::operation::{Operation, OperationParser, PathPainting};
use super::paint::{GlyphColors, RecordedCell, RecordedMask, Shape};
use super::read::{self, lookup};
use super::state::{ColorAccess, Env, GraphicsState, SoftMask, StateStack};
use super::text::{Run, TextClip, TextGroup};
use super::type3::Programs;
use crate::resource::Loader;
use crate::syntax::{Dict, File, Name, Object, Stream};

/// Forms, patterns, masks, and glyphs inside one another. Real pages need fewer than 10.
pub(super) const MAX_NESTING: usize = 32;

/// Operations carried out for one page, including those of repeated forms.
pub(super) const MAX_STEPS: usize = 40_000_000;

/// Hard ceiling on recorded events when [`PageOptions::max_events`] is `None`.
const MAX_EVENTS: usize = 20_000_000;

/// Default upper bound on amplified Form `XObject` expansions (a Form invoked while an ancestor
/// Form on the call stack has already been entered two or more times on this page).
///
/// Stops exponential (`F0 -> 2x F1 -> ...`) and multiplicative (`200x F1 -> 200x F2`) bombs in
/// milliseconds without blocking 1M-point scatter plots wrapped inside `LaTeX` or Typst outer Form
/// `XObject`s (whose outer wrappers execute once and invoke leaf markers).
const DEFAULT_MAX_AMPLIFIED_FORM_EXPANSIONS: usize = 4_096;

/// Maximum distinct Form `XObject` metadata entries cached per page.
const MAX_CACHED_FORM_META: usize = 8_192;

/// Flat transparency groups permitted on one page before treating it as a resource bomb.
/// Kept well above nested Form `XObject` expansion limits so legitimate multi-group pages
/// (such as `perf_transparency_alpha.pdf`) render cleanly via dirty-rect layers.
const MAX_TRANSPARENCY_GROUPS: usize = 250_000;

/// Cumulative full-page-equivalent transparency group area allowed on one page before aborting.
/// Small scattered transparent shapes accumulate tiny fractions (`< 5` page-areas for thousands
/// of shapes), whereas pathological 10,000-layer full-page transparency bombs trip this cap after
/// 512 full-page passes instead of burning tens of seconds compositing full-page layers.
const MAX_TRANSPARENCY_PAGE_AREAS: f64 = 512.0;

/// Operations of forms kept for the next time the form is drawn.
const MAX_KEPT_OPERATIONS: usize = 500_000;

/// How often a cancelled token is noticed, in operations.
const CANCEL_INTERVAL: usize = 64;

/// Why drawing ended early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    Cancelled,
    LimitExceeded,
    BudgetExceeded(&'static str),
    Device,
}

/// Interpretation-time budgets derived from [`PageOptions`].
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct InterpretBudgets {
    pub(super) max_form_expansions: Option<usize>,
    pub(super) max_nested_form_expansions: Option<usize>,
    pub(super) max_amplified_form_expansions: Option<usize>,
    pub(super) max_events: Option<usize>,
    pub(super) max_chars: Option<usize>,
    pub(super) skip_images_and_clips: bool,
}

impl InterpretBudgets {
    pub(super) const fn from_options(options: &PageOptions) -> Self {
        let max_amplified_form_expansions = match options.max_nested_form_expansions {
            None => None,
            Some(limit) if limit > rupdf_display::DEFAULT_MAX_NESTED_FORM_EXPANSIONS => Some(limit),
            Some(limit) if limit < DEFAULT_MAX_AMPLIFIED_FORM_EXPANSIONS => Some(limit),
            Some(_) => Some(DEFAULT_MAX_AMPLIFIED_FORM_EXPANSIONS),
        };
        Self {
            max_form_expansions: options.max_form_expansions,
            max_nested_form_expansions: options.max_nested_form_expansions,
            max_amplified_form_expansions,
            max_events: options.max_events,
            max_chars: options.max_chars,
            skip_images_and_clips: options.skip_images_and_clips,
        }
    }
}

/// Cached per-page metadata for a Form `XObject` stream to keep repeated leaf marker invocations
/// allocation-free in the hot loop.
#[derive(Clone)]
struct FormMeta {
    matrix: Option<Matrix>,
    own_resources: Option<Arc<Dict>>,
    struct_parents: Option<i64>,
    bbox: Option<Rect>,
    bbox_path: Option<Arc<Path>>,
    group: Option<Arc<Dict>>,
    /// True when the Form has no own resources, no transparency group, no `/StructParents`, and
    /// only safe leaf geometry/state ops (no child streams, text, marks, clips, or `q`/`Q`).
    is_fast_leaf: bool,
    /// True when every op is a fill-only path whose control points all lie inside `bbox`, making
    /// the Form's `BBox` clip provably redundant.
    bbox_clip_redundant: bool,
    /// Pre-built single path when an `is_fast_leaf` Form has zero state changes and ends with one
    /// `PaintPath` operator (the standard matplotlib, Typst, and `LaTeX` scatter marker shape).
    single_shape: Option<(Arc<Path>, PathPainting)>,
    ops_len: usize,
}

/// Destination for emitted events: either an in-memory buffer or a live streaming [`Device`].
enum EventSink<'a> {
    Buffer(Vec<Event>),
    Direct {
        device: &'a mut dyn Device,
        scratch: Vec<Event>,
        /// Non-zero while inside a recorded mask/pattern cell or a knockout text group.
        buffering: usize,
        error: Option<DeviceError>,
    },
}

impl EventSink<'_> {
    fn push(&mut self, event: Event) -> Option<Stop> {
        match self {
            Self::Buffer(events) => {
                events.push(event);
                None
            }
            Self::Direct {
                device,
                scratch,
                buffering,
                error,
            } => {
                if *buffering > 0 {
                    scratch.push(event);
                    return None;
                }
                if error.is_some() {
                    return Some(Stop::Device);
                }
                match device.event(&event) {
                    Ok(()) => None,
                    Err(DeviceError::Cancelled) => Some(Stop::Cancelled),
                    Err(err) => {
                        *error = Some(err);
                        Some(Stop::Device)
                    }
                }
            }
        }
    }

    fn flush_direct(&mut self) -> Option<Stop> {
        let Self::Direct {
            device,
            scratch,
            buffering,
            error,
        } = self
        else {
            return None;
        };
        if *buffering > 0 {
            return None;
        }
        for event in scratch.drain(..) {
            if error.is_some() {
                return Some(Stop::Device);
            }
            match device.event(&event) {
                Ok(()) => {}
                Err(DeviceError::Cancelled) => return Some(Stop::Cancelled),
                Err(err) => {
                    *error = Some(err);
                    return Some(Stop::Device);
                }
            }
        }
        None
    }
}

/// Identifies the data of a stream while the file it belongs to is open.
pub(super) type StreamKey = (usize, usize);

pub(super) fn stream_key(stream: &Stream) -> StreamKey {
    let data = stream.data.stored();
    (data.as_ptr() as usize, data.len())
}

/// The state of one content stream while it is drawn.
#[derive(Default)]
pub(super) struct Frame {
    pub(super) states: StateStack,
    pub(super) resources: Arc<Dict>,
    /// Maps the initial space of the stream to page space.
    pub(super) base: Matrix,
    pub(super) colors: ColorAccess,
    /// The current path, in the user space given by `path_ctm`.
    path: Path,
    path_ctm: Matrix,
    /// Set by `W`; the next painting operator clips to its path.
    clip_rule: Option<FillRule>,
    /// Glyphs shown but not yet recorded.
    pub(super) run: Option<Run>,
    pub(super) text_clips: Vec<TextClip>,
    pub(super) text_group: Option<TextGroup>,
    /// The soft mask in force as the innermost clip.
    pub(super) open_mask: Option<Arc<SoftMask>>,
    /// Marked content that began outside this stream.
    outer_marks: usize,
    /// Key of the stream in the parent tree of the structure.
    pub(super) struct_parents: Option<i64>,
    /// Open `BX` operators.
    compatibility: usize,
}

impl Frame {
    pub(super) fn new(state: GraphicsState, resources: Arc<Dict>) -> Self {
        Self {
            base: state.ctm,
            states: StateStack::new(state),
            resources,
            ..Self::default()
        }
    }
}

/// Draws the content of one page.
pub(super) struct Interpreter<'a, 'd> {
    pub(super) loader: &'a Loader,
    pub(super) programs: &'a Programs,
    cancel: &'a CancelToken,
    pub(super) layers: ActiveLayers,
    /// Area that is seen, in page space.
    pub(super) visible: Rect,
    sink: EventSink<'d>,
    pub(super) frame: Frame,
    /// Open marked content that belongs to hidden layers.
    pub(super) hidden: usize,
    pub(super) tags: Tags,
    pub(super) glyph_colors: GlyphColors,
    defaults: DefaultColorSpaces,
    pub(super) masks: Vec<RecordedMask>,
    pub(super) cells: Vec<RecordedCell>,
    /// Whether anything needs compositing in the color space of the page group.
    pub(super) uses_transparency: bool,
    pub(super) stopped: Option<Stop>,
    /// The streams being drawn, outermost first.
    active: Vec<StreamKey>,
    contents: HashMap<StreamKey, Arc<[Operation]>>,
    form_meta: HashMap<StreamKey, FormMeta>,
    /// Streams from outside the file, kept because their addresses serve as keys.
    kept_streams: Vec<Arc<Stream>>,
    kept_operations: usize,
    unknown: HashSet<Name>,
    steps: usize,
    recorded: usize,
    pub(super) budgets: InterpretBudgets,
    form_expansions: usize,
    nested_form_expansions: usize,
    amplified_form_expansions: usize,
    form_depth: usize,
    form_entry_counts: HashMap<StreamKey, usize>,
    active_repeated_ancestors: usize,
    transparency_groups: usize,
    transparency_group_page_areas: f64,
    pub(super) chars: usize,
    path_ops: usize,
}

impl<'a> Interpreter<'a, 'static> {
    pub(super) fn new(
        loader: &'a Loader,
        programs: &'a Programs,
        layers: ActiveLayers,
        cancel: &'a CancelToken,
        visible: Rect,
        budgets: InterpretBudgets,
    ) -> Self {
        Self::with_sink(
            loader,
            programs,
            layers,
            cancel,
            visible,
            budgets,
            EventSink::Buffer(Vec::new()),
        )
    }
}

impl<'a, 'd> Interpreter<'a, 'd> {
    pub(super) fn new_direct(
        loader: &'a Loader,
        programs: &'a Programs,
        layers: ActiveLayers,
        cancel: &'a CancelToken,
        visible: Rect,
        budgets: InterpretBudgets,
        device: &'d mut dyn Device,
    ) -> Self {
        Self::with_sink(
            loader,
            programs,
            layers,
            cancel,
            visible,
            budgets,
            EventSink::Direct {
                device,
                scratch: Vec::new(),
                buffering: 0,
                error: None,
            },
        )
    }

    fn with_sink(
        loader: &'a Loader,
        programs: &'a Programs,
        layers: ActiveLayers,
        cancel: &'a CancelToken,
        visible: Rect,
        budgets: InterpretBudgets,
        sink: EventSink<'d>,
    ) -> Self {
        Self {
            loader,
            programs,
            cancel,
            layers,
            visible,
            sink,
            frame: Frame::default(),
            hidden: 0,
            tags: Tags::new(loader.file()),
            glyph_colors: GlyphColors::default(),
            defaults: DefaultColorSpaces::default(),
            masks: Vec::new(),
            cells: Vec::new(),
            uses_transparency: false,
            stopped: None,
            active: Vec::new(),
            contents: HashMap::new(),
            form_meta: HashMap::new(),
            kept_streams: Vec::new(),
            kept_operations: 0,
            unknown: HashSet::new(),
            steps: 0,
            recorded: 0,
            budgets,
            form_expansions: 0,
            nested_form_expansions: 0,
            amplified_form_expansions: 0,
            form_depth: 0,
            form_entry_counts: HashMap::new(),
            active_repeated_ancestors: 0,
            transparency_groups: 0,
            transparency_group_page_areas: 0.0,
            chars: 0,
            path_ops: 0,
        }
    }

    pub(super) fn buffered_len(&self) -> usize {
        match &self.sink {
            EventSink::Buffer(events) => events.len(),
            EventSink::Direct { scratch, .. } => scratch.len(),
        }
    }

    pub(super) fn begin_group_buffer(&mut self) -> usize {
        match &mut self.sink {
            EventSink::Buffer(events) => events.len(),
            EventSink::Direct {
                scratch, buffering, ..
            } => {
                *buffering += 1;
                scratch.len()
            }
        }
    }

    pub(super) fn buffered_events_from(&self, start: usize) -> &[Event] {
        let slice = match &self.sink {
            EventSink::Buffer(events) => events.as_slice(),
            EventSink::Direct { scratch, .. } => scratch.as_slice(),
        };
        slice.get(start..).unwrap_or_default()
    }

    pub(super) fn insert_buffered_event(&mut self, index: usize, event: Event) {
        let buf = match &mut self.sink {
            EventSink::Buffer(events) => events,
            EventSink::Direct { scratch, .. } => scratch,
        };
        buf.insert(index.min(buf.len()), event);
    }

    pub(super) fn end_group_buffer(&mut self) {
        if let EventSink::Direct { buffering, .. } = &mut self.sink {
            *buffering = buffering.saturating_sub(1);
        }
        if let Some(reason) = self.sink.flush_direct() {
            self.stop(reason);
        }
    }

    pub(super) fn into_events(self) -> Vec<Event> {
        match self.sink {
            EventSink::Buffer(events) => events,
            EventSink::Direct { scratch, .. } => scratch,
        }
    }

    pub(super) fn take_device_error(&mut self) -> Option<DeviceError> {
        match &mut self.sink {
            EventSink::Buffer(_) => None,
            EventSink::Direct { error, .. } => error.take(),
        }
    }

    pub(super) const fn file(&self) -> &'a File {
        self.loader.file()
    }

    pub(super) fn warn(&self, message: impl Into<String>) {
        self.loader.diagnostics().warn(message);
    }

    pub(super) const fn state(&self) -> &GraphicsState {
        &self.frame.states.current
    }

    pub(super) const fn state_mut(&mut self) -> &mut GraphicsState {
        &mut self.frame.states.current
    }

    pub(super) fn emit(&mut self, event: Event) {
        if self.stopped.is_some() {
            return;
        }
        self.recorded += 1;
        if let Some(max) = self.budgets.max_events {
            if self.recorded > max {
                self.stop(Stop::BudgetExceeded("page display-list events"));
                return;
            }
        } else if self.recorded > MAX_EVENTS {
            self.stop(Stop::LimitExceeded);
            return;
        }
        if let Some(reason) = self.sink.push(event) {
            self.stop(reason);
        }
    }

    /// Repeats recorded events.
    pub(super) fn emit_all(&mut self, events: &[Event]) {
        for event in events {
            if self.stopped.is_some() {
                return;
            }
            self.emit(event.clone());
        }
    }

    /// Keeps a stream that is not in the file until the page is done.
    pub(super) fn keep(&mut self, stream: Arc<Stream>) {
        self.kept_streams.push(stream);
    }

    pub(super) fn stop(&mut self, reason: Stop) {
        if self.stopped.is_none() {
            if matches!(reason, Stop::LimitExceeded | Stop::BudgetExceeded(_)) {
                self.warn("the page draws too much; the rest is left out");
            }
            self.stopped = Some(reason);
        }
    }

    /// Runs the content of a page, which is decoded already.
    pub(super) fn run_page(&mut self, content: &[u8], frame: Frame) {
        self.frame = frame;
        self.frame.outer_marks = self.tags.depth();
        let max_depth = self.loader.limits().max_depth;
        for operation in OperationParser::new(content, max_depth) {
            if !self.proceed() {
                break;
            }
            self.step(&operation);
        }
        self.end_frame();
        self.sync_tags();
    }

    /// Counts one operation. Returns `false` when drawing has to end.
    fn proceed(&mut self) -> bool {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            self.stop(Stop::LimitExceeded);
        }
        if self.steps.is_multiple_of(CANCEL_INTERVAL) && self.cancel.is_cancelled() {
            self.stop(Stop::Cancelled);
        }
        self.stopped.is_none()
    }

    /// Counts `count` pre-analyzed leaf operations in one step.
    fn advance_steps(&mut self, count: usize) -> bool {
        let prev = self.steps;
        self.steps = self.steps.saturating_add(count.max(1));
        if self.steps > MAX_STEPS {
            self.stop(Stop::LimitExceeded);
        }
        if (prev / CANCEL_INTERVAL != self.steps / CANCEL_INTERVAL) && self.cancel.is_cancelled() {
            self.stop(Stop::Cancelled);
        }
        self.stopped.is_none()
    }

    /// Returns the operations of a form, pattern, or glyph.
    fn operations(&mut self, key: StreamKey, stream: &Stream) -> Arc<[Operation]> {
        if let Some(known) = self.contents.get(&key) {
            return Arc::clone(known);
        }
        let decoded = self.file().stream_bytes(stream);
        if let Some(error) = decoded.error {
            self.warn(format!("content of a form: {error}"));
        }
        let max_depth = self.loader.limits().max_depth;
        let operations: Arc<[Operation]> = OperationParser::new(&decoded.data, max_depth)
            .take(MAX_STEPS.saturating_sub(self.steps))
            .collect();
        if self.kept_operations + operations.len() <= MAX_KEPT_OPERATIONS {
            self.kept_operations += operations.len();
            self.contents.insert(key, Arc::clone(&operations));
        }
        operations
    }

    /// Draws a stream in a frame of its own, clipped to `bbox`.
    pub(super) fn draw_stream(&mut self, stream: &Stream, frame: Frame, bbox: Option<Rect>) {
        let bbox_path = bbox.map(rect_path);
        self.draw_stream_with_clip(stream, frame, bbox_path);
    }

    fn draw_stream_with_clip(
        &mut self,
        stream: &Stream,
        frame: Frame,
        bbox_path: Option<Arc<Path>>,
    ) {
        if self.stopped.is_some() {
            return;
        }
        let key = stream_key(stream);
        let limit = MAX_NESTING.min(self.loader.limits().max_depth);
        if self.active.contains(&key) || self.active.len() >= limit {
            self.warn("a form, pattern, mask, or glyph contains itself or is nested too deeply");
            return;
        }
        let operations = self.operations(key, stream);
        self.active.push(key);
        let outer = mem::replace(&mut self.frame, frame);
        let ignored = mem::take(&mut self.tags.ignored);
        self.frame.outer_marks = self.tags.depth();
        if !self.budgets.skip_images_and_clips
            && let Some(path) = bbox_path
        {
            let transform = self.state().ctm;
            self.push_clip(Event::ClipPath {
                path,
                rule: FillRule::NonZero,
                transform,
            });
        }
        for operation in operations.iter() {
            if !self.proceed() {
                break;
            }
            self.step(operation);
        }
        self.end_frame();
        self.tags.ignored = ignored;
        self.frame = outer;
        self.active.pop();
    }

    /// Closes everything the stream left open.
    fn end_frame(&mut self) {
        self.flush_text();
        self.end_text_group();
        self.close_mask();
        for _ in 0..self.state().clips {
            self.emit(Event::PopClip);
        }
        self.end_marks(self.frame.outer_marks);
    }

    /// Records what a stream draws instead of drawing it, as far as `visible` shows it.
    pub(super) fn record(
        &mut self,
        stream: &Stream,
        frame: Frame,
        bbox: Option<Rect>,
        visible: Rect,
    ) -> Arc<[Event]> {
        let saved = match &mut self.sink {
            EventSink::Buffer(events) => mem::take(events),
            EventSink::Direct {
                scratch, buffering, ..
            } => {
                *buffering += 1;
                mem::take(scratch)
            }
        };
        let outer_visible = mem::replace(&mut self.visible, visible);
        let hidden = mem::take(&mut self.hidden);
        self.tags.muted += 1;
        self.draw_stream(stream, frame, bbox);
        self.tags.muted -= 1;
        self.hidden = hidden;
        self.visible = outer_visible;
        match &mut self.sink {
            EventSink::Buffer(events) => mem::replace(events, saved).into(),
            EventSink::Direct {
                scratch, buffering, ..
            } => {
                *buffering = buffering.saturating_sub(1);
                mem::replace(scratch, saved).into()
            }
        }
    }

    pub(super) fn push_clip(&mut self, clip: Event) {
        self.end_text_group();
        self.close_mask();
        self.emit(clip);
        self.state_mut().clips += 1;
    }

    pub(super) fn close_mask(&mut self) {
        if self.frame.open_mask.take().is_some() {
            self.emit(Event::PopClip);
        }
    }

    fn step(&mut self, operation: &Operation) {
        if !continues_text(operation) {
            self.flush_text();
        }
        match operation {
            Operation::Save => {
                self.end_text_group();
                self.frame.states.save();
            }
            Operation::Restore => self.restore(),
            Operation::PaintPath(painting) => self.paint_path(*painting),
            Operation::Clip(rule) => {
                if !self.budgets.skip_images_and_clips {
                    self.frame.clip_rule = Some(*rule);
                }
            }
            _ if operation.builds_path() => {
                if !self.budgets.skip_images_and_clips {
                    self.build_path(operation);
                }
            }
            _ if operation.shows_text() => self.show_text(operation),
            Operation::BeginText => {
                // The last text object may lack its end.
                self.end_text();
                self.apply(operation);
            }
            Operation::EndText => self.end_text(),
            Operation::Shading(name) => {
                if !self.budgets.skip_images_and_clips {
                    self.paint_shading(name);
                }
            }
            Operation::InlineImage(image) => {
                if !self.budgets.skip_images_and_clips {
                    self.draw_image(image);
                }
            }
            Operation::XObject(name) => self.draw_object(name),
            Operation::BeginMarked { tag, properties } => {
                self.begin_marked(tag, properties.as_ref());
            }
            Operation::EndMarked => {
                let depth = self.tags.depth();
                if self.tags.ignored > 0 {
                    self.tags.ignored -= 1;
                } else if depth > self.frame.outer_marks {
                    self.end_marks(depth - 1);
                }
            }
            Operation::GlyphShape { .. } => self.frame.colors = ColorAccess::Locked,
            Operation::GlyphWidth(_) | Operation::MarkPoint { .. } => {}
            Operation::BeginCompatibility => self.frame.compatibility += 1,
            Operation::EndCompatibility => {
                self.frame.compatibility = self.frame.compatibility.saturating_sub(1);
            }
            Operation::Other { operator, .. } => {
                if self.frame.compatibility == 0 && self.unknown.insert(operator.clone()) {
                    self.warn(format!("operator {operator} is unknown or lacks operands"));
                }
            }
            _ => self.apply(operation),
        }
    }

    fn apply(&mut self, operation: &Operation) {
        let frame = &mut self.frame;
        let env = Env {
            loader: self.loader,
            resources: &frame.resources,
            colors: frame.colors,
            base: frame.base,
        };
        frame.states.current.apply(operation, &env);
    }

    fn restore(&mut self) {
        self.end_text_group();
        self.close_mask();
        let before = self.state().clips;
        if !self.frame.states.restore() {
            self.warn("Q without q");
        }
        for _ in self.state().clips..before {
            self.emit(Event::PopClip);
        }
    }

    /// Expresses the current path in the current user space, if that changed meanwhile.
    fn rebase_path(&mut self) {
        let ctm = self.state().ctm;
        let frame = &mut self.frame;
        if frame.path_ctm == ctm {
            return;
        }
        if !frame.path.is_empty()
            && let Some(inverse) = ctm.invert()
        {
            frame.path = frame.path.transformed(frame.path_ctm.concat(inverse));
        }
        frame.path_ctm = ctm;
    }

    fn build_path(&mut self, operation: &Operation) {
        self.path_ops += 1;
        if self
            .budgets
            .max_events
            .is_some_and(|max| self.path_ops > max.saturating_mul(2))
        {
            self.stop(Stop::BudgetExceeded("path construction operators"));
            return;
        }
        self.rebase_path();
        extend_path(&mut self.frame.path, operation);
    }

    fn paint_path(&mut self, painting: PathPainting) {
        self.end_text_group();
        if self.budgets.skip_images_and_clips {
            self.frame.clip_rule = None;
            return;
        }
        self.rebase_path();
        let mut path = mem::take(&mut self.frame.path);
        let clip = self.frame.clip_rule.take();
        if path.is_empty() {
            return;
        }
        if painting.closes() {
            path.close();
        }
        let path = Arc::new(path);
        let transform = self.state().ctm;
        let fill = painting.fill().map(|rule| Shape::Path {
            path: Arc::clone(&path),
            rule,
        });
        let stroke = painting.strokes().then(|| Shape::Stroke {
            path: Arc::clone(&path),
            style: Arc::clone(&self.state().line),
        });
        self.paint_shapes(fill.as_ref(), stroke.as_ref(), transform);
        if let Some(rule) = clip {
            self.push_clip(Event::ClipPath {
                path,
                rule,
                transform,
            });
        }
    }

    fn draw_object(&mut self, name: &Name) {
        self.end_text_group();
        let object = lookup(self.file(), &self.frame.resources, "XObject", name);
        let resolved = object.map(|object| self.file().resolve(&object));
        let Some(Object::Stream(stream)) = resolved else {
            self.warn(format!("there is no external object {name}"));
            return;
        };
        let depth = self.tags.depth();
        self.begin_object(&stream.dict);
        match read::name(self.file(), &stream.dict, "Subtype") {
            Some(kind) if kind == "Image" => {
                if !self.budgets.skip_images_and_clips {
                    self.draw_image(&stream);
                }
            }
            Some(kind) if kind == "PS" => {}
            // Some writers leave the subtype out.
            _ => self.draw_form(&stream),
        }
        self.end_marks(depth);
    }

    /// Returns the frame of a form: `state` moved into its space, and its own resources.
    pub(super) fn form_frame(&self, stream: &Stream, mut state: GraphicsState) -> Frame {
        let file = self.file();
        if let Some(matrix) = read::matrix(file, &stream.dict, "Matrix") {
            state.ctm = matrix.concat(state.ctm);
        }
        state.clips = 0;
        let resources = match file.get(&stream.dict, "Resources") {
            Object::Dict(own) => own,
            _ => Arc::clone(&self.frame.resources),
        };
        Frame {
            colors: self.frame.colors,
            struct_parents: file.get(&stream.dict, "StructParents").as_int(),
            ..Frame::new(state, resources)
        }
    }

    /// Returns cached metadata (and parsed operations when needed) for a Form `XObject`.
    fn get_or_build_form_meta(&mut self, key: StreamKey, stream: &Stream) -> FormMeta {
        if let Some(meta) = self.form_meta.get(&key) {
            return meta.clone();
        }
        let file = self.file();
        let matrix = read::matrix(file, &stream.dict, "Matrix");
        let own_resources = match file.get(&stream.dict, "Resources") {
            Object::Dict(own) => Some(own),
            _ => None,
        };
        let struct_parents = file.get(&stream.dict, "StructParents").as_int();
        let bbox = read::rect(file, &stream.dict, "BBox");
        let bbox_path = bbox.map(rect_path);
        let group = transparency_group(file, stream);

        let can_be_leaf = group.is_none()
            && struct_parents.is_none()
            && own_resources
                .as_ref()
                .is_none_or(|res| !res.contains_key("ColorSpace"));
        let (is_fast_leaf, bbox_clip_redundant, single_shape, ops_len) = if can_be_leaf {
            let ops = self.operations(key, stream);
            let analyzed = analyze_leaf_form(&ops, bbox);
            (
                analyzed.is_fast_leaf,
                analyzed.bbox_clip_redundant,
                analyzed.single_shape,
                ops.len(),
            )
        } else {
            (false, false, None, 0)
        };

        let meta = FormMeta {
            matrix,
            own_resources,
            struct_parents,
            bbox,
            bbox_path,
            group,
            is_fast_leaf,
            bbox_clip_redundant,
            single_shape,
            ops_len,
        };
        if self.form_meta.len() < MAX_CACHED_FORM_META {
            self.form_meta.insert(key, meta.clone());
        }
        meta
    }

    /// Draws a form in the current user space.
    pub(super) fn draw_form(&mut self, stream: &Stream) {
        if self.stopped.is_some() || self.hidden > 0 {
            return;
        }
        self.form_expansions += 1;
        if self
            .budgets
            .max_form_expansions
            .is_some_and(|max| self.form_expansions > max)
        {
            self.stop(Stop::BudgetExceeded("form XObject expansions"));
            return;
        }
        if self.form_depth > 0 {
            self.nested_form_expansions += 1;
            if self
                .budgets
                .max_nested_form_expansions
                .is_some_and(|max| self.nested_form_expansions > max)
            {
                self.stop(Stop::BudgetExceeded("nested form XObject expansions"));
                return;
            }
        }
        if self.active_repeated_ancestors > 0 {
            self.amplified_form_expansions += 1;
            if self
                .budgets
                .max_amplified_form_expansions
                .is_some_and(|max| self.amplified_form_expansions > max)
            {
                self.stop(Stop::BudgetExceeded("nested form XObject expansions"));
                return;
            }
        }

        let key = stream_key(stream);
        let entry_count = self.form_entry_counts.entry(key).or_insert(0);
        *entry_count += 1;
        let is_repeated = *entry_count >= 2;

        let meta = self.get_or_build_form_meta(key, stream);
        let default_cs_unchanged = meta.own_resources.is_none()
            || (self.defaults.gray.is_none()
                && self.defaults.rgb.is_none()
                && self.defaults.cmyk.is_none());

        // Ultra-fast path for repeated leaf marker Forms (e.g. matplotlib/Typst/LaTeX scatter
        // markers): no transparency group, no child Forms, no default-color-space change, and a
        // single fixed path with zero state mutations -> zero Frame/StateStack/Path allocations.
        if default_cs_unchanged && let Some((path, painting)) = &meta.single_shape {
            let limit = MAX_NESTING.min(self.loader.limits().max_depth);
            if self.active.contains(&key) || self.active.len() >= limit {
                self.warn(
                    "a form, pattern, mask, or glyph contains itself or is nested too deeply",
                );
                return;
            }
            if !self.advance_steps(meta.ops_len) || self.budgets.skip_images_and_clips {
                return;
            }
            if path.is_empty() {
                return;
            }
            let transform = meta
                .matrix
                .map_or(self.state().ctm, |m| m.concat(self.state().ctm));
            let need_clip = !meta.bbox_clip_redundant && meta.bbox_path.is_some();
            self.close_mask();
            if need_clip && let Some(bbox_path) = &meta.bbox_path {
                self.end_text_group();
                self.emit(Event::ClipPath {
                    path: Arc::clone(bbox_path),
                    rule: FillRule::NonZero,
                    transform,
                });
            }
            let fill = painting.fill().map(|rule| Shape::Path {
                path: Arc::clone(path),
                rule,
            });
            let stroke = painting.strokes().then(|| Shape::Stroke {
                path: Arc::clone(path),
                style: Arc::clone(&self.state().line),
            });
            self.paint_shapes(fill.as_ref(), stroke.as_ref(), transform);
            self.close_mask();
            if need_clip {
                self.emit(Event::PopClip);
            }
            return;
        }

        // Fast path for state-changing leaf Forms (no own resources/default-CS change, group,
        // text, marks, or child streams): reuse the existing Frame and StateStack capacity.
        if default_cs_unchanged && meta.is_fast_leaf && self.frame.states.can_save() {
            let limit = MAX_NESTING.min(self.loader.limits().max_depth);
            if self.active.contains(&key) || self.active.len() >= limit {
                self.warn(
                    "a form, pattern, mask, or glyph contains itself or is nested too deeply",
                );
                return;
            }
            if self.budgets.skip_images_and_clips {
                let _ = self.advance_steps(meta.ops_len);
                return;
            }
            let operations = self.operations(key, stream);
            self.close_mask();
            self.frame.states.save();
            if let Some(matrix) = meta.matrix {
                self.frame.states.current.ctm = matrix.concat(self.frame.states.current.ctm);
            }
            let saved_path = mem::take(&mut self.frame.path);
            let saved_path_ctm = self.frame.path_ctm;
            let saved_clip_rule = self.frame.clip_rule.take();
            let saved_base = self.frame.base;
            self.frame.base = self.frame.states.current.ctm;
            self.frame.path_ctm = self.frame.base;

            if !meta.bbox_clip_redundant
                && let Some(bbox_path) = &meta.bbox_path
            {
                let transform = self.state().ctm;
                self.push_clip(Event::ClipPath {
                    path: Arc::clone(bbox_path),
                    rule: FillRule::NonZero,
                    transform,
                });
            }
            for operation in operations.iter() {
                if !self.proceed() {
                    break;
                }
                self.step(operation);
            }
            self.frame.path = saved_path;
            self.frame.path_ctm = saved_path_ctm;
            self.frame.clip_rule = saved_clip_rule;
            self.frame.base = saved_base;
            self.restore();
            return;
        }

        let file = self.file();
        let mut state = self.state().clone();
        if let Some(matrix) = meta.matrix {
            state.ctm = matrix.concat(state.ctm);
        }
        state.clips = 0;
        let resources = meta
            .own_resources
            .clone()
            .unwrap_or_else(|| Arc::clone(&self.frame.resources));
        let mut frame = Frame {
            colors: self.frame.colors,
            struct_parents: meta.struct_parents,
            ..Frame::new(state, resources)
        };
        let defaults = self.enter_resources(&frame.resources);

        let cur_state = self.state();
        let (alpha, blend_mode) = (cur_state.fill_alpha, cur_state.blend_mode);
        let is_plain =
            alpha >= 1.0 && blend_mode == BlendMode::Normal && cur_state.soft_mask.is_none();
        let flag = |key: &str| {
            let value = meta.group.as_ref().map(|group| file.get(group, key));
            value.and_then(|value| value.as_bool()) == Some(true)
        };
        let (isolated, knockout) = (flag("I"), flag("K"));
        let clip_path = (!meta.bbox_clip_redundant)
            .then(|| meta.bbox_path.clone())
            .flatten();

        self.form_depth += 1;
        if is_repeated {
            self.active_repeated_ancestors += 1;
        }
        if let Some(group) = &meta.group
            && !(is_plain && !isolated && !knockout)
        {
            let space = if isolated {
                self.group_space(group, &frame.resources)
            } else {
                None
            };
            let transform = frame.states.current.ctm;
            frame.states.current.reset_transparency();
            self.sync_tags();
            self.sync_mask();
            self.begin_group(Group {
                area: meta.bbox.unwrap_or(Rect::INFINITE),
                transform,
                space,
                isolated,
                knockout,
                blend_mode,
                alpha,
            });
            if self.stopped.is_none() {
                self.draw_stream_with_clip(stream, frame, clip_path);
                self.emit(Event::EndGroup);
            }
        } else {
            // Each object of the form gets the mask by itself.
            self.close_mask();
            self.draw_stream_with_clip(stream, frame, clip_path);
        }
        if is_repeated {
            self.active_repeated_ancestors = self.active_repeated_ancestors.saturating_sub(1);
        }
        self.form_depth = self.form_depth.saturating_sub(1);
        if let Some(defaults) = defaults {
            self.set_defaults(defaults);
        }
    }

    /// Returns the color space in which a group blends.
    pub(super) fn group_space(&self, group: &Dict, resources: &Dict) -> Option<ColorSpace> {
        self.loader
            .color_space(group.get("CS")?, resources)
            .inspect_err(|error| self.warn(format!("color space of a group: {error}")))
            .ok()
    }

    pub(super) fn begin_group(&mut self, group: Group) {
        self.transparency_groups += 1;
        if self.transparency_groups > MAX_TRANSPARENCY_GROUPS {
            self.stop(Stop::BudgetExceeded("page transparency groups"));
            return;
        }
        let page_bounds = self.visible;
        let page_area =
            f64::from(page_bounds.width()).max(1.0) * f64::from(page_bounds.height()).max(1.0);
        let group_rect = if group.area.is_infinite() {
            page_bounds
        } else {
            group.transform.transform_rect(group.area)
        };
        let clipped = group_rect.intersect(page_bounds);
        if !clipped.is_empty() {
            let frac = ((f64::from(clipped.width()) * f64::from(clipped.height())) / page_area)
                .clamp(0.0, 1.0);
            self.transparency_group_page_areas += frac;
            if self.transparency_group_page_areas > MAX_TRANSPARENCY_PAGE_AREAS {
                self.stop(Stop::BudgetExceeded("page transparency groups"));
                return;
            }
        }
        self.uses_transparency = true;
        self.emit(Event::BeginGroup(Arc::new(group)));
    }

    /// Switches to the default color spaces of a form. Returns the ones to go back to, if they
    /// differ.
    fn enter_resources(&mut self, resources: &Arc<Dict>) -> Option<DefaultColorSpaces> {
        if Arc::ptr_eq(resources, &self.frame.resources) {
            return None;
        }
        let own = DefaultColorSpaces {
            // The output intent may be that of the page.
            output_intent: self.defaults.output_intent.clone(),
            ..self.loader.default_color_spaces(resources)
        };
        (own != self.defaults).then(|| self.set_defaults(own))
    }

    /// Replaces the default color spaces and returns the ones before.
    pub(super) fn set_defaults(&mut self, defaults: DefaultColorSpaces) -> DefaultColorSpaces {
        self.emit(Event::SetDefaultColorSpaces(Arc::new(defaults.clone())));
        mem::replace(&mut self.defaults, defaults)
    }
}

/// Returns the group dictionary of a form that is a transparency group.
pub(super) fn transparency_group(file: &File, form: &Stream) -> Option<Arc<Dict>> {
    match file.get(&form.dict, "Group") {
        Object::Dict(group)
            if read::name(file, &group, "S").is_some_and(|kind| kind == "Transparency") =>
        {
            Some(group)
        }
        _ => None,
    }
}

struct LeafFormAnalysis {
    is_fast_leaf: bool,
    bbox_clip_redundant: bool,
    single_shape: Option<(Arc<Path>, PathPainting)>,
}

/// Classifies a resource-free, non-group Form `XObject`'s operations to enable allocation-free
/// execution and provably-redundant `BBox` clip elision on repeated scatter-plot markers.
fn analyze_leaf_form(ops: &[Operation], bbox: Option<Rect>) -> LeafFormAnalysis {
    let valid_bbox = bbox.filter(|b| b.is_valid());
    let mut is_fast_leaf = true;
    let mut bbox_clip_redundant = valid_bbox.is_some();
    let mut has_state_change = false;
    let mut paint_count = 0_usize;
    let mut single_painting: Option<PathPainting> = None;
    let mut single_path = Path::new();
    let mut single_path_ok = true;

    let point_in_bbox = |p: Point| -> bool {
        valid_bbox.is_some_and(|b| {
            p.x.is_finite()
                && p.y.is_finite()
                && p.x >= b.x0
                && p.x <= b.x1
                && p.y >= b.y0
                && p.y <= b.y1
        })
    };

    for op in ops {
        match op {
            Operation::MoveTo(p) | Operation::LineTo(p) => {
                if bbox_clip_redundant && !point_in_bbox(*p) {
                    bbox_clip_redundant = false;
                }
                if single_path_ok && paint_count == 0 {
                    extend_path(&mut single_path, op);
                } else {
                    single_path_ok = false;
                }
            }
            Operation::CurveTo(p1, p2, p3) => {
                if bbox_clip_redundant
                    && !(point_in_bbox(*p1) && point_in_bbox(*p2) && point_in_bbox(*p3))
                {
                    bbox_clip_redundant = false;
                }
                if single_path_ok && paint_count == 0 {
                    extend_path(&mut single_path, op);
                } else {
                    single_path_ok = false;
                }
            }
            Operation::CurveFromCurrent(p1, p2) | Operation::CurveToFinal(p1, p2) => {
                if bbox_clip_redundant && !(point_in_bbox(*p1) && point_in_bbox(*p2)) {
                    bbox_clip_redundant = false;
                }
                if single_path_ok && paint_count == 0 {
                    extend_path(&mut single_path, op);
                } else {
                    single_path_ok = false;
                }
            }
            Operation::ClosePath => {
                if single_path_ok && paint_count == 0 {
                    single_path.close();
                } else {
                    single_path_ok = false;
                }
            }
            Operation::Rectangle {
                origin,
                width,
                height,
            } => {
                let opposite = Point::new(origin.x + width, origin.y + height);
                if bbox_clip_redundant && !(point_in_bbox(*origin) && point_in_bbox(opposite)) {
                    bbox_clip_redundant = false;
                }
                if single_path_ok && paint_count == 0 {
                    extend_path(&mut single_path, op);
                } else {
                    single_path_ok = false;
                }
            }
            Operation::PaintPath(painting) => {
                if painting.strokes() {
                    bbox_clip_redundant = false;
                }
                paint_count += 1;
                if paint_count == 1 && single_path_ok {
                    if painting.closes() {
                        single_path.close();
                    }
                    single_painting = Some(*painting);
                } else {
                    single_path_ok = false;
                }
            }
            Operation::Gray(_, _) | Operation::Rgb(_, _) | Operation::Cmyk(_, _) => {
                has_state_change = true;
                single_path_ok = false;
            }
            Operation::LineWidth(_)
            | Operation::LineCap(_)
            | Operation::LineJoin(_)
            | Operation::MiterLimit(_)
            | Operation::Dash { .. }
            | Operation::Flatness(_)
            | Operation::Concat(_) => {
                has_state_change = true;
                bbox_clip_redundant = false;
                single_path_ok = false;
            }
            _ => {
                is_fast_leaf = false;
                bbox_clip_redundant = false;
                single_path_ok = false;
                break;
            }
        }
    }

    let single_shape = if is_fast_leaf && !has_state_change && single_path_ok && paint_count == 1 {
        single_painting.map(|painting| (Arc::new(single_path), painting))
    } else {
        None
    };

    LeafFormAnalysis {
        is_fast_leaf,
        bbox_clip_redundant,
        single_shape,
    }
}

fn rect_path(area: Rect) -> Arc<Path> {
    let mut path = Path::new();
    path.rect(area);
    Arc::new(path)
}

pub(super) fn rect_clip(area: Rect, transform: Matrix) -> Event {
    Event::ClipPath {
        path: rect_path(area),
        rule: FillRule::NonZero,
        transform,
    }
}

/// Adds what an operator that builds paths describes. Others do nothing.
pub(super) fn extend_path(path: &mut Path, operation: &Operation) {
    match operation {
        Operation::MoveTo(to) => {
            path.move_to(*to);
        }
        Operation::LineTo(to) => {
            path.line_to(*to);
        }
        Operation::CurveTo(first, second, to) => {
            path.curve_to(*first, *second, *to);
        }
        Operation::CurveFromCurrent(second, to) => {
            let current = path.current_point().unwrap_or(*second);
            path.curve_to(current, *second, *to);
        }
        Operation::CurveToFinal(first, to) => {
            path.curve_to(*first, *to, *to);
        }
        Operation::ClosePath => {
            path.close();
        }
        Operation::Rectangle {
            origin,
            width,
            height,
        } => {
            // Unlike `Path::rect`, this keeps the direction, which matters for winding.
            let (right, top) = (origin.x + width, origin.y + height);
            if right.is_finite() && top.is_finite() {
                path.move_to(*origin)
                    .line_to(Point::new(right, origin.y))
                    .line_to(Point::new(right, top))
                    .line_to(Point::new(origin.x, top))
                    .close();
            }
        }
        _ => {}
    }
}

/// Returns whether shown glyphs can wait for more after this operation.
const fn continues_text(operation: &Operation) -> bool {
    operation.shows_text()
        || matches!(
            operation,
            Operation::MoveText(_)
                | Operation::MoveTextSetLeading(_)
                | Operation::TextMatrix(_)
                | Operation::NextLine
                | Operation::Font { .. }
                | Operation::CharSpacing(_)
                | Operation::WordSpacing(_)
                | Operation::HorizontalScale(_)
                | Operation::Leading(_)
                | Operation::Rise(_)
                | Operation::MarkPoint { .. }
        )
}
