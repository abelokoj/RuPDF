//! A PDF document as every program sees it: pages to draw, links, and an outline.

use std::fmt;
use std::sync::{Arc, OnceLock};

use rupdf_color::DefaultColorSpaces;
use rupdf_core::{CancelToken, DocumentFormat, Matrix, Rect};
use rupdf_display::{
    BlendMode, Destination, Device, DeviceError, DisplayList, Event, Group, Link, MetadataKey,
    OutlineItem, PageError, PageOptions, PageParts, PagedDocument,
};

use super::action::{Action, Navigator, find_named_text};
use super::annotation::AppearanceBuilder;
use super::diff::{self, PageChange};
use super::error::page_error;
use super::info::{self, Presentation};
use super::interpret::{Frame, InterpretBudgets, Interpreter, Stop};
use super::layers::{LayerAudience, LayerState, Layers};
use super::read;
use super::state::GraphicsState;
use super::type3::Programs;
use crate::resource::{JxlFilterPolicy, Loader, LoaderOptions};
use crate::syntax::{
    Dict, File, LabelRange, Object, OpenOptions, Page, PdfVersion, SyntaxError, label_from,
};

/// An opened PDF document. Cloning is cheap, and all methods may be called from many threads.
///
/// # Examples
///
/// ```no_run
/// use rupdf_display::{PageOptions, PagedDocument};
/// use rupdf_pdf::PdfDocument;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let document = PdfDocument::from_bytes(&std::fs::read("paper.pdf")?)?;
/// let page = document.display_list(0, &PageOptions::default())?;
/// println!("{} events", page.len());
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct PdfDocument {
    loader: Loader,
    layers: LayerState,
    appearances: Option<Arc<dyn AppearanceBuilder>>,
    programs: Programs,
    navigation: Arc<Navigation>,
}

/// What is read once, when it is first needed.
#[derive(Default)]
struct Navigation {
    navigator: OnceLock<Navigator>,
    labels: OnceLock<Vec<LabelRange>>,
}

impl fmt::Debug for PdfDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfDocument")
            .field("loader", &self.loader)
            .field("layers", &self.layers)
            .finish_non_exhaustive()
    }
}

impl PdfDocument {
    /// Opens a document that needs no password, repairing it when it is damaged.
    ///
    /// # Errors
    ///
    /// Returns [`SyntaxError`] if no document can be found in `bytes`, or if it needs a password.
    /// Use [`File::open`] to give one, then [`PdfDocument::from`] or [`PdfDocument::new`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SyntaxError> {
        File::open(Arc::from(bytes), &OpenOptions::default()).map(Self::from)
    }

    /// Creates a document that uses the fonts and character maps of `options`.
    #[must_use]
    pub fn new(file: File, options: LoaderOptions) -> Self {
        let layers = LayerState::new(Arc::new(Layers::read(&file)));
        Self {
            loader: Loader::new(file, options),
            layers,
            appearances: None,
            programs: Programs::default(),
            navigation: Arc::default(),
        }
    }

    /// Returns the document as it is in another snapshot of its file, after an edit or an undo.
    ///
    /// Fonts and images that did not change stay loaded, and layers stay as they were switched
    /// unless the edit changed the layers themselves.
    #[must_use]
    pub fn with_file(&self, file: File) -> Self {
        let layers = Layers::read(&file);
        let layers = if layers == *self.layers.layers() {
            self.layers.clone()
        } else {
            LayerState::new(Arc::new(layers))
        };
        Self {
            loader: self.loader.with_file(file),
            layers,
            appearances: self.appearances.clone(),
            programs: Programs::default(),
            navigation: Arc::default(),
        }
    }

    /// Returns the document with other layers on.
    #[must_use]
    pub fn with_layers(&self, layers: LayerState) -> Self {
        Self {
            layers,
            ..self.clone()
        }
    }

    /// Returns the document configured for magnification `zoom` (`1.0` = `100%`) when evaluating
    /// optional-content `/Usage` `/Zoom` rules.
    #[must_use]
    pub fn with_zoom(&self, zoom: f32) -> Self {
        let mut layers = self.layers.clone();
        layers.set_zoom(Some(zoom));
        self.with_layers(layers)
    }

    /// Returns the document configured with `audience` (zoom, reader BCP 47 languages, and user)
    /// when evaluating optional-content `/Usage` rules.
    #[must_use]
    pub fn with_audience(&self, audience: LayerAudience) -> Self {
        let mut layers = self.layers.clone();
        layers.set_audience(audience);
        self.with_layers(layers)
    }

    /// Returns the document with a maker of appearances for annotations that lack one.
    #[must_use]
    pub fn with_appearance_builder(&self, builder: Arc<dyn AppearanceBuilder>) -> Self {
        Self {
            appearances: Some(builder),
            ..self.clone()
        }
    }

    /// Returns the document with the given opt-in `/JXLDecode` image filter policy.
    #[must_use]
    pub fn with_jxl_filter(&self, policy: JxlFilterPolicy) -> Self {
        Self {
            loader: self.loader.with_jxl_filter(policy),
            ..self.clone()
        }
    }

    /// Returns the file behind the document.
    #[must_use]
    pub const fn file(&self) -> &File {
        self.loader.file()
    }

    /// Returns the loader of fonts, images, and other resources.
    #[must_use]
    pub const fn loader(&self) -> &Loader {
        &self.loader
    }

    /// Returns which layers are on.
    #[must_use]
    pub const fn layers(&self) -> &LayerState {
        &self.layers
    }

    /// Returns the PDF version, from the header or the catalog, whichever is newer.
    #[must_use]
    pub fn version(&self) -> PdfVersion {
        self.file().version()
    }

    /// Returns the number of pages.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.file().page_count()
    }

    /// Returns the display list of a page, counted from 0, or `None` if it cannot be drawn.
    ///
    /// [`PagedDocument::display_list`] offers more choices and tells what went wrong.
    #[must_use]
    pub fn build_display_list(&self, page_index: usize) -> Option<DisplayList> {
        self.draw(page_index, &PageOptions::default()).ok()
    }

    /// Returns how a page appears in a presentation.
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] when there is no such page.
    pub fn presentation(&self, page: usize) -> Result<Presentation, PageError> {
        let page = self.file().page(page).map_err(page_error)?;
        Ok(Presentation::read(self.file(), &page))
    }

    /// Reads an action dictionary and the actions chained to it, in the order to run them.
    #[must_use]
    pub fn actions(&self, action: &Object) -> Vec<Action> {
        self.navigator().actions(self.file(), action)
    }

    /// Finds the place that a destination in the file means: an array, or a name for one.
    #[must_use]
    pub fn destination(&self, destination: &Object) -> Option<Destination> {
        self.navigator().destination(self.file(), destination)
    }

    /// Returns which parts of a page look different in `newer`, another snapshot of this file.
    ///
    /// Both documents should show the same layers.
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] if either page cannot be drawn.
    pub fn page_change(
        &self,
        newer: &Self,
        page: usize,
        options: &PageOptions,
    ) -> Result<PageChange, PageError> {
        diff::page_change(self, newer, page, options)
    }

    fn navigator(&self) -> &Navigator {
        self.navigation
            .navigator
            .get_or_init(|| Navigator::new(self.file()))
    }

    /// Streams the drawing events of page `page` directly into `device`, avoiding [`DisplayList`]
    /// materialization when the page has no transparency group requiring buffered blending.
    ///
    /// Does not call [`Device::finish`].
    ///
    /// # Errors
    ///
    /// Returns [`PageError`] if the page cannot be read, the operation is cancelled, or `device`
    /// returns an error.
    pub fn interpret_into(
        &self,
        page: usize,
        options: &PageOptions,
        device: &mut dyn Device,
    ) -> Result<(), PageError> {
        let file = self.file();
        options.cancel.check()?;
        let page = file.page(page).map_err(page_error)?;
        let geometry = page.geometry(file);
        let to_page = geometry.to_page();
        let bounds = geometry.bounds();
        let resources = page_resources(file, &page).map_err(page_error)?;
        let content = if options.parts == PageParts::Annotations {
            Vec::new()
        } else {
            page_content(file, &page).map_err(page_error)?
        };
        let layers = self.layers.for_usage(file, options.usage);
        let loader = self
            .loader
            .with_skip_system_fonts(options.skip_system_fonts);
        let budgets = InterpretBudgets::from_options(options);
        let defaults = loader.page_color_spaces(page.dict(), &resources);

        if options.parts != PageParts::Annotations && page_has_transparency_group(file, &page) {
            let mut interpreter = Interpreter::new(
                &loader,
                &self.programs,
                layers,
                &options.cancel,
                bounds,
                budgets,
            );
            if defaults != DefaultColorSpaces::default() {
                interpreter.set_defaults(defaults);
            }
            let start = interpreter.buffered_len();
            let mut frame = Frame::new(GraphicsState::new(to_page), Arc::clone(&resources));
            frame.struct_parents = file.get(page.dict(), "StructParents").as_int();
            interpreter.run_page(&content, frame);
            if interpreter.stopped.is_none() {
                blend_page(&mut interpreter, start, &page, &resources, bounds);
            }
            if options.parts != PageParts::Contents && interpreter.stopped.is_none() {
                let builder = self.appearances.as_deref();
                interpreter.draw_annotations(&page, to_page, &resources, options.usage, builder);
            }
            match interpreter.stopped {
                Some(Stop::Cancelled) => return Err(PageError::Cancelled),
                Some(Stop::BudgetExceeded(what)) => return Err(PageError::LimitExceeded(what)),
                _ => {}
            }
            for event in interpreter.into_events() {
                options.cancel.check()?;
                match device.event(&event) {
                    Ok(()) => {}
                    Err(DeviceError::Cancelled) => return Err(PageError::Cancelled),
                    Err(err) => return Err(PageError::Document(Box::new(err))),
                }
            }
            return Ok(());
        }

        let mut interpreter = Interpreter::new_direct(
            &loader,
            &self.programs,
            layers,
            &options.cancel,
            bounds,
            budgets,
            device,
        );
        if defaults != DefaultColorSpaces::default() {
            interpreter.set_defaults(defaults);
        }
        if options.parts != PageParts::Annotations {
            let mut frame = Frame::new(GraphicsState::new(to_page), Arc::clone(&resources));
            frame.struct_parents = file.get(page.dict(), "StructParents").as_int();
            interpreter.run_page(&content, frame);
        }
        if options.parts != PageParts::Contents && interpreter.stopped.is_none() {
            let builder = self.appearances.as_deref();
            interpreter.draw_annotations(&page, to_page, &resources, options.usage, builder);
        }
        match interpreter.stopped {
            Some(Stop::Cancelled) => return Err(PageError::Cancelled),
            Some(Stop::BudgetExceeded(what)) => return Err(PageError::LimitExceeded(what)),
            _ => {}
        }
        if let Some(err) = interpreter.take_device_error() {
            return Err(PageError::Document(Box::new(err)));
        }
        Ok(())
    }

    fn draw(&self, index: usize, options: &PageOptions) -> Result<DisplayList, PageError> {
        let file = self.file();
        options.cancel.check()?;
        let page = file.page(index).map_err(page_error)?;
        let geometry = page.geometry(file);
        let to_page = geometry.to_page();
        let bounds = geometry.bounds();
        let resources = page_resources(file, &page).map_err(page_error)?;
        let content = if options.parts == PageParts::Annotations {
            Vec::new()
        } else {
            page_content(file, &page).map_err(page_error)?
        };

        let layers = self.layers.for_usage(file, options.usage);
        let loader = self
            .loader
            .with_skip_system_fonts(options.skip_system_fonts);
        let budgets = InterpretBudgets::from_options(options);
        let mut interpreter = Interpreter::new(
            &loader,
            &self.programs,
            layers,
            &options.cancel,
            bounds,
            budgets,
        );
        let defaults = loader.page_color_spaces(page.dict(), &resources);
        if defaults != DefaultColorSpaces::default() {
            interpreter.set_defaults(defaults);
        }
        if options.parts != PageParts::Annotations {
            let start = interpreter.buffered_len();
            let mut frame = Frame::new(GraphicsState::new(to_page), Arc::clone(&resources));
            frame.struct_parents = file.get(page.dict(), "StructParents").as_int();
            interpreter.run_page(&content, frame);
            if interpreter.stopped.is_none() {
                blend_page(&mut interpreter, start, &page, &resources, bounds);
            }
        }
        if options.parts != PageParts::Contents && interpreter.stopped.is_none() {
            let builder = self.appearances.as_deref();
            interpreter.draw_annotations(&page, to_page, &resources, options.usage, builder);
        }
        match interpreter.stopped {
            Some(Stop::Cancelled) => return Err(PageError::Cancelled),
            Some(Stop::BudgetExceeded(what)) => return Err(PageError::LimitExceeded(what)),
            _ => {}
        }
        let events = interpreter.into_events();
        let mut list = DisplayList::builder_with_capacity(bounds, events.len());
        for event in events {
            list.push(event);
        }
        Ok(list.finish())
    }
}

/// Returns whether the page declares a transparency group with a blending color space.
fn page_has_transparency_group(file: &File, page: &Page) -> bool {
    let group = file.get(page.dict(), "Group");
    group.as_dict().is_some_and(|group| {
        read::name(file, group, "S").is_some_and(|kind| kind == "Transparency")
            && !file.get(group, "CS").is_null()
    })
}

/// Puts the page content into its transparency group, if that has a color space to blend in.
fn blend_page(
    interpreter: &mut Interpreter<'_, '_>,
    start: usize,
    page: &Page,
    resources: &Dict,
    bounds: Rect,
) {
    if !interpreter.uses_transparency {
        return;
    }
    let file = interpreter.file();
    let group = file.get(page.dict(), "Group");
    let Some(group) = group
        .as_dict()
        .filter(|group| read::name(file, group, "S").is_some_and(|kind| kind == "Transparency"))
    else {
        return;
    };
    let Some(space) = interpreter.group_space(group, resources) else {
        return;
    };
    let begin = Event::BeginGroup(Arc::new(Group {
        area: bounds,
        transform: Matrix::IDENTITY,
        space: Some(space),
        isolated: true,
        knockout: file.get(group, "K").as_bool() == Some(true),
        blend_mode: BlendMode::Normal,
        alpha: 1.0,
    }));
    interpreter.insert_buffered_event(start, begin);
    interpreter.emit(Event::EndGroup);
}

/// Returns the resources of a page, which may be inherited.
pub(super) fn page_resources(file: &File, page: &Page) -> Result<Arc<Dict>, SyntaxError> {
    let resources = page.attribute("Resources");
    let resources = resources.map(|resources| file.try_resolve(resources));
    Ok(match resources.transpose()? {
        Some(Object::Dict(resources)) => resources,
        _ => Arc::default(),
    })
}

/// Lexical state tracked across concatenated `/Contents` streams so trailing comments terminate
/// with a line break, inline-image binary payloads stay intact across stream boundaries, and
/// adjacent streams separate with a space byte per ISO 32000-2 7.7.3.3.
#[derive(Debug, Default)]
struct ContentJoinState {
    paren_depth: usize,
    escaped: bool,
    in_hex: bool,
    in_comment: bool,
    in_inline_dict: bool,
    in_inline_image: bool,
    /// Pending `ID` operator waiting for its single trailing white-space byte.
    expect_id_ws: bool,
    /// Last two bytes of the current regular keyword (when length <= 2).
    word: [u8; 2],
    word_len: u8,
}

impl ContentJoinState {
    /// Returns the separator byte to insert before appending `next` to `content`, if any.
    fn separator(&self, content: &[u8], next: &[u8]) -> Option<u8> {
        let (&last, &first) = (content.last()?, next.first()?);
        if self.in_comment {
            return Some(b'\n');
        }
        if self.in_inline_image || self.expect_id_ws {
            return None;
        }
        if self.paren_depth > 0
            || (crate::syntax::is_regular(last) && crate::syntax::is_regular(first))
        {
            return Some(b' ');
        }
        None
    }

    fn flush_word(&mut self) {
        if self.word_len == 2 {
            match &self.word {
                b"BI" => self.in_inline_dict = true,
                b"ID" if self.in_inline_dict => {
                    self.in_inline_dict = false;
                    self.expect_id_ws = true;
                }
                _ => {}
            }
        }
        self.word_len = 0;
    }

    /// Advances the lexical state across a newly appended content stream slice.
    fn feed(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            let byte = bytes[i];
            if self.in_inline_image {
                if crate::syntax::is_whitespace(byte)
                    && bytes.get(i + 1..i + 3) == Some(b"EI")
                    && bytes.get(i + 3).is_none_or(|&b| {
                        crate::syntax::is_whitespace(b) || crate::syntax::is_delimiter(b)
                    })
                {
                    self.in_inline_image = false;
                    i += 3;
                    continue;
                }
                i += 1;
                continue;
            }
            if self.expect_id_ws {
                self.expect_id_ws = false;
                if crate::syntax::is_whitespace(byte) {
                    self.in_inline_image = true;
                    i += 1;
                    continue;
                }
            }
            if self.in_comment {
                if matches!(byte, b'\n' | b'\r') {
                    self.in_comment = false;
                }
                i += 1;
                continue;
            }
            if self.paren_depth > 0 {
                if self.escaped {
                    self.escaped = false;
                } else {
                    match byte {
                        b'\\' => self.escaped = true,
                        b'(' => self.paren_depth += 1,
                        b')' => self.paren_depth -= 1,
                        _ => {}
                    }
                }
                i += 1;
                continue;
            }
            if self.in_hex {
                if byte == b'>' {
                    self.in_hex = false;
                }
                i += 1;
                continue;
            }
            if crate::syntax::is_regular(byte) {
                if (self.word_len as usize) < self.word.len() {
                    self.word[self.word_len as usize] = byte;
                    self.word_len += 1;
                } else {
                    self.word_len = u8::MAX;
                }
                i += 1;
                continue;
            }
            self.flush_word();
            if self.expect_id_ws {
                self.expect_id_ws = false;
                if crate::syntax::is_whitespace(byte) {
                    self.in_inline_image = true;
                    i += 1;
                    continue;
                }
            }
            if byte == b'%' {
                self.in_comment = true;
                i += 1;
            } else if byte == b'(' {
                self.paren_depth = 1;
                i += 1;
            } else if byte == b'<' {
                if bytes.get(i + 1) == Some(&b'<') {
                    i += 2;
                } else {
                    self.in_hex = true;
                    i += 1;
                }
            } else if byte == b'>' && bytes.get(i + 1) == Some(&b'>') {
                i += 2;
            } else {
                i += 1;
            }
        }
    }
}

/// Returns the decoded content of a page, joining stream arrays with standard separators.
pub(super) fn page_content(file: &File, page: &Page) -> Result<Vec<u8>, SyntaxError> {
    let contents = match page.dict().get("Contents") {
        Some(contents) => file.try_resolve(contents)?,
        None => return Ok(Vec::new()),
    };
    let parts = match &contents {
        Object::Array(parts) => parts.as_slice(),
        single => std::slice::from_ref(single),
    };
    let limit = file.limits().max_decoded_stream;
    let mut content = Vec::new();
    let mut join_state = ContentJoinState::default();
    for part in parts {
        let Object::Stream(stream) = file.try_resolve(part)? else {
            file.diagnostics()
                .warn("a part of the page content is not a stream");
            continue;
        };
        let decoded = file.stream_bytes(&stream);
        if let Some(error) = decoded.error {
            file.diagnostics().warn(format!("page content: {error}"));
        }
        if parts.len() == 1 {
            if decoded.data.len() > limit {
                return Err(SyntaxError::LimitExceeded("page content"));
            }
            return Ok(decoded.data);
        }
        let sep = join_state.separator(&content, &decoded.data);
        let extra = usize::from(sep.is_some());
        if content
            .len()
            .saturating_add(extra)
            .saturating_add(decoded.data.len())
            > limit
        {
            return Err(SyntaxError::LimitExceeded("page content"));
        }
        if let Some(byte) = sep {
            content.push(byte);
            join_state.feed(&[byte]);
        }
        content.extend_from_slice(&decoded.data);
        join_state.feed(&decoded.data);
    }
    Ok(content)
}

impl From<File> for PdfDocument {
    fn from(file: File) -> Self {
        Self::new(file, LoaderOptions::default())
    }
}

impl PagedDocument for PdfDocument {
    fn format(&self) -> DocumentFormat {
        DocumentFormat::Pdf
    }

    fn page_count(&self, cancel: &CancelToken) -> Result<usize, PageError> {
        cancel.check()?;
        match self.file().page_index() {
            Ok(index) => Ok(index.entries.len()),
            // A linearized file states the number before all pages have arrived.
            Err(error) => match self.file().page_count() {
                0 => Err(page_error(error)),
                count => Ok(count),
            },
        }
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32), PageError> {
        let page = self.file().page(page).map_err(page_error)?;
        Ok(page.geometry(self.file()).size())
    }

    fn display_list(
        &self,
        page: usize,
        options: &PageOptions,
    ) -> Result<Arc<DisplayList>, PageError> {
        self.draw(page, options).map(Arc::new)
    }

    fn links(&self, page: usize) -> Result<Vec<Link>, PageError> {
        let page = self.file().page(page).map_err(page_error)?;
        Ok(self.navigator().links(self.file(), &page))
    }

    fn outline(&self) -> Vec<OutlineItem> {
        self.navigator().outline(self.file())
    }

    fn page_label(&self, page: usize) -> Option<String> {
        let labels = self
            .navigation
            .labels
            .get_or_init(|| self.file().page_labels());
        let label = label_from(labels, page);
        (label != (page.saturating_add(1)).to_string()).then_some(label)
    }

    fn named_destination(&self, name: &str) -> Option<Destination> {
        let found = find_named_text(self.file(), name)?;
        self.destination(&found)
    }

    fn metadata(&self, key: MetadataKey) -> Option<String> {
        info::metadata(self.file(), key)
    }

    fn take_warnings(&self) -> Vec<String> {
        self.file().diagnostics().take()
    }
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<PdfDocument>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::{Edit, Stream};

    struct CountingDevice(usize);

    impl Device for CountingDevice {
        fn event(&mut self, _event: &Event) -> Result<(), DeviceError> {
            self.0 += 1;
            Ok(())
        }
    }

    fn build_exponential_nested_form_bomb(levels: usize) -> PdfDocument {
        let mut edit = Edit::new(&File::empty());
        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("Type1"));
        font.set("BaseFont", Object::name("Helvetica"));
        font.set("Encoding", Object::name("WinAnsiEncoding"));
        let font_ref = edit.add(font);

        // Leaf form draws one text glyph.
        let mut leaf_res = Dict::new();
        let mut leaf_fonts = Dict::new();
        leaf_fonts.set("F1", font_ref);
        leaf_res.set("Font", leaf_fonts);
        let mut leaf_dict = Dict::new();
        leaf_dict.set("Type", Object::name("XObject"));
        leaf_dict.set("Subtype", Object::name("Form"));
        leaf_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(100),
            ],
        );
        leaf_dict.set("Resources", leaf_res);
        let mut child_ref = edit.add(Stream::new(
            leaf_dict,
            b"BT /F1 12 Tf 0 0 Td (A) Tj ET".to_vec(),
        ));

        // Each level invokes the next level twice -> 2^levels total form expansions.
        for _ in 0..levels {
            let mut xobjs = Dict::new();
            xobjs.set("X", child_ref);
            let mut res = Dict::new();
            res.set("XObject", xobjs);
            let mut form_dict = Dict::new();
            form_dict.set("Type", Object::name("XObject"));
            form_dict.set("Subtype", Object::name("Form"));
            form_dict.set(
                "BBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(100),
                    Object::Int(100),
                ],
            );
            form_dict.set("Resources", res);
            child_ref = edit.add(Stream::new(form_dict, b"/X Do /X Do".to_vec()));
        }

        let mut page_xobjs = Dict::new();
        page_xobjs.set("X", child_ref);
        let mut page_res = Dict::new();
        page_res.set("XObject", page_xobjs);
        let content_ref = edit.add(Stream::new(Dict::new(), b"/X Do".to_vec()));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page.set("Resources", page_res);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("inserts page");
        PdfDocument::from(edit.commit())
    }

    #[test]
    fn exponential_nested_form_bomb_aborts_immediately_with_limit_exceeded() {
        // 20 nested levels = 2^20 (> 1,000,000) form expansions in ~2 KB of PDF.
        let doc = build_exponential_nested_form_bomb(20);
        let opts = PageOptions::default();

        let err = doc
            .display_list(0, &opts)
            .expect_err("form bomb must fail in display_list");
        assert!(
            matches!(err, PageError::LimitExceeded(msg) if msg.contains("form")),
            "expected LimitExceeded for form expansions in display_list, got {err:?}"
        );

        let mut dev = CountingDevice(0);
        let stream_err = doc
            .interpret_into(0, &opts, &mut dev)
            .expect_err("form bomb must fail in interpret_into");
        assert!(
            matches!(stream_err, PageError::LimitExceeded(msg) if msg.contains("nested form")),
            "expected LimitExceeded for nested form expansions in interpret_into, got {stream_err:?}"
        );
    }

    #[test]
    fn flat_hundred_thousand_repeated_form_xobjects_succeed() {
        let mut edit = Edit::new(&File::empty());
        let mut marker_dict = Dict::new();
        marker_dict.set("Type", Object::name("XObject"));
        marker_dict.set("Subtype", Object::name("Form"));
        marker_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(4),
                Object::Int(4),
            ],
        );
        let marker_ref = edit.add(Stream::new(marker_dict, b"0 0 2 2 re f".to_vec()));

        let mut xobjs = Dict::new();
        xobjs.set("M", marker_ref);
        let mut res = Dict::new();
        res.set("XObject", xobjs);

        // 100,000 flat top-level repeated symbol invocations (scatter-plot pattern).
        let content_bytes = b"/M Do\n".repeat(100_000);
        let content_ref = edit.add(Stream::new(Dict::new(), content_bytes));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page.set("Resources", res);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("inserts page");
        let doc = PdfDocument::from(edit.commit());

        let opts = PageOptions::default();
        let mut dev = CountingDevice(0);
        doc.interpret_into(0, &opts, &mut dev)
            .expect("100,000 flat repeated Form XObjects must succeed");
        assert!(
            dev.0 >= 100_000,
            "expected at least 100,000 events, got {}",
            dev.0
        );
    }

    #[test]
    fn stacked_full_page_transparency_bomb_aborts_while_small_groups_pass() {
        let build_groups_doc = |count: usize, bbox_side: i64| -> PdfDocument {
            let mut edit = Edit::new(&File::empty());
            let mut group = Dict::new();
            group.set("Type", Object::name("Group"));
            group.set("S", Object::name("Transparency"));
            group.set("I", true);

            let mut form_dict = Dict::new();
            form_dict.set("Type", Object::name("XObject"));
            form_dict.set("Subtype", Object::name("Form"));
            form_dict.set(
                "BBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(bbox_side),
                    Object::Int(bbox_side),
                ],
            );
            form_dict.set("Group", group);
            let form_ref = edit.add(Stream::new(
                form_dict,
                format!("0 0 {bbox_side} {bbox_side} re f").into_bytes(),
            ));

            let mut gs = Dict::new();
            gs.set("Type", Object::name("ExtGState"));
            gs.set("ca", 0.5_f64);
            let gs_ref = edit.add(gs);

            let mut xobjs = Dict::new();
            xobjs.set("G", form_ref);
            let mut gstates = Dict::new();
            gstates.set("GS", gs_ref);
            let mut res = Dict::new();
            res.set("XObject", xobjs);
            res.set("ExtGState", gstates);

            let mut content = b"/GS gs\n".to_vec();
            content.extend_from_slice(&b"/G Do\n".repeat(count));
            let content_ref = edit.add(Stream::new(Dict::new(), content));

            let mut page = Dict::new();
            page.set(
                "MediaBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(200),
                    Object::Int(200),
                ],
            );
            page.set("Resources", res);
            page.set("Contents", content_ref);
            edit.insert_page(0, page).expect("inserts page");
            PdfDocument::from(edit.commit())
        };

        // 1,000 tiny 2x2 transparent groups total ~0.1 page-areas -> passes cleanly.
        let small = build_groups_doc(1_000, 2);
        let mut dev = CountingDevice(0);
        small
            .interpret_into(0, &PageOptions::default(), &mut dev)
            .expect("small scattered transparency groups must pass");

        // 1,000 full-page 200x200 stacked transparency groups exceed 512 page-areas -> aborts fast.
        let bomb = build_groups_doc(1_000, 200);
        let mut bomb_dev = CountingDevice(0);
        let err = bomb
            .interpret_into(0, &PageOptions::default(), &mut bomb_dev)
            .expect_err("stacked full-page transparency bomb must abort");
        assert!(
            matches!(err, PageError::LimitExceeded(msg) if msg.contains("transparency")),
            "expected transparency LimitExceeded, got {err:?}"
        );
    }

    #[test]
    fn char_and_event_budgets_abort_during_interpretation() {
        let mut edit = Edit::new(&File::empty());
        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("Type1"));
        font.set("BaseFont", Object::name("Helvetica"));
        font.set("Encoding", Object::name("WinAnsiEncoding"));
        let font_ref = edit.add(font);
        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);

        let content = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 10 100 Td (Hello World 1234567890) Tj ET \
              0 0 10 10 re f 20 20 10 10 re f 40 40 10 10 re f"
                .to_vec(),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page.set("Resources", res);
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");
        let doc = PdfDocument::from(edit.commit());

        let mut char_opts = PageOptions::default();
        char_opts.max_chars = Some(5);
        assert!(matches!(
            doc.display_list(0, &char_opts),
            Err(PageError::LimitExceeded(msg)) if msg.contains("character")
        ));

        let mut event_opts = PageOptions::default();
        event_opts.max_events = Some(2);
        assert!(matches!(
            doc.display_list(0, &event_opts),
            Err(PageError::LimitExceeded(msg)) if msg.contains("event")
        ));

        let mut skip_opts = PageOptions::default();
        skip_opts.skip_system_fonts = true;
        let list = doc
            .display_list(0, &skip_opts)
            .expect("skip_system_fonts decodes normally");
        assert!(!list.is_empty());
    }

    /// Builds a scatter plot with `points` leaf markers wrapped inside `wrapper_depth` outer Form
    /// `XObject`s (`0` = standalone, `1` = `LaTeX` `\includegraphics` / Typst figure, `2` = subfigure).
    fn build_nested_scatter_plot_doc(points: usize, wrapper_depth: usize) -> PdfDocument {
        let mut edit = Edit::new(&File::empty());
        let mut marker_dict = Dict::new();
        marker_dict.set("Type", Object::name("XObject"));
        marker_dict.set("Subtype", Object::name("Form"));
        marker_dict.set(
            "BBox",
            vec![
                Object::Int(-3),
                Object::Int(-3),
                Object::Int(3),
                Object::Int(3),
            ],
        );
        // Include an empty `/Resources << >>` as matplotlib/LaTeX/Typst commonly emit.
        marker_dict.set("Resources", Dict::new());
        let marker_ref = edit.add(Stream::new(marker_dict, b"-2 -2 4 4 re f".to_vec()));

        use std::io::Write as _;
        let mut plot_bytes = Vec::with_capacity(points * 24);
        for i in 0..points {
            let x = (i % 200) as f32;
            let y = ((i / 200) % 200) as f32;
            let _ = writeln!(plot_bytes, "q 1 0 0 1 {x} {y} cm /M Do Q");
        }

        let mut plot_xobjs = Dict::new();
        plot_xobjs.set("M", marker_ref);
        let mut plot_res = Dict::new();
        plot_res.set("XObject", plot_xobjs);

        if wrapper_depth == 0 {
            let content_ref = edit.add(Stream::new(Dict::new(), plot_bytes));
            let mut page = Dict::new();
            page.set(
                "MediaBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(300),
                    Object::Int(300),
                ],
            );
            page.set("Resources", plot_res);
            page.set("Contents", content_ref);
            edit.insert_page(0, page).expect("inserts page");
            return PdfDocument::from(edit.commit());
        }

        let mut inner_form = Dict::new();
        inner_form.set("Type", Object::name("XObject"));
        inner_form.set("Subtype", Object::name("Form"));
        inner_form.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(300),
                Object::Int(300),
            ],
        );
        inner_form.set("Resources", plot_res);
        let mut current_ref = edit.add(Stream::new(inner_form, plot_bytes));

        for _ in 1..wrapper_depth {
            let mut xobjs = Dict::new();
            xobjs.set("Sub", current_ref);
            let mut res = Dict::new();
            res.set("XObject", xobjs);
            let mut outer_form = Dict::new();
            outer_form.set("Type", Object::name("XObject"));
            outer_form.set("Subtype", Object::name("Form"));
            outer_form.set(
                "BBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(300),
                    Object::Int(300),
                ],
            );
            outer_form.set("Resources", res);
            current_ref = edit.add(Stream::new(outer_form, b"/Sub Do".to_vec()));
        }

        let mut page_xobjs = Dict::new();
        page_xobjs.set("Fig", current_ref);
        let mut page_res = Dict::new();
        page_res.set("XObject", page_xobjs);
        let content_ref = edit.add(Stream::new(Dict::new(), b"/Fig Do".to_vec()));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(300),
                Object::Int(300),
            ],
        );
        page.set("Resources", page_res);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("inserts page");
        PdfDocument::from(edit.commit())
    }

    #[test]
    fn plots_inside_latex_and_typst_outer_forms_render_cleanly() {
        let opts = PageOptions::default();
        for &(points, depth) in &[(5_000, 0), (5_000, 1), (5_000, 2), (20_000, 1), (20_000, 2)] {
            let doc = build_nested_scatter_plot_doc(points, depth);
            let mut dev = CountingDevice(0);
            doc.interpret_into(0, &opts, &mut dev)
                .unwrap_or_else(|err| {
                    panic!("scatter plot ({points} points, depth {depth}) failed: {err:?}")
                });
            assert!(
                dev.0 >= points,
                "expected at least {points} events for depth {depth}, got {}",
                dev.0
            );
        }
    }

    #[test]
    fn exponential_and_two_level_multiplicative_form_bombs_abort_fast() {
        // 1. 4^10 (> 1,000,000) exponential bomb in ~2 KB.
        let mut edit = Edit::new(&File::empty());
        let mut leaf_dict = Dict::new();
        leaf_dict.set("Type", Object::name("XObject"));
        leaf_dict.set("Subtype", Object::name("Form"));
        leaf_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(10),
                Object::Int(10),
            ],
        );
        let mut child_ref = edit.add(Stream::new(leaf_dict, b"0 0 1 1 re f".to_vec()));
        for _ in 0..10 {
            let mut xobjs = Dict::new();
            xobjs.set("X", child_ref);
            let mut res = Dict::new();
            res.set("XObject", xobjs);
            let mut form = Dict::new();
            form.set("Type", Object::name("XObject"));
            form.set("Subtype", Object::name("Form"));
            form.set(
                "BBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(100),
                    Object::Int(100),
                ],
            );
            form.set("Resources", res);
            child_ref = edit.add(Stream::new(form, b"/X Do /X Do /X Do /X Do".to_vec()));
        }
        let mut page_xobjs = Dict::new();
        page_xobjs.set("X", child_ref);
        let mut page_res = Dict::new();
        page_res.set("XObject", page_xobjs);
        let content_ref = edit.add(Stream::new(Dict::new(), b"/X Do".to_vec()));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page.set("Resources", page_res);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("inserts page");
        let exp_doc = PdfDocument::from(edit.commit());

        let err = exp_doc
            .display_list(0, &PageOptions::default())
            .expect_err("4^10 exponential form bomb must abort");
        assert!(
            matches!(err, PageError::LimitExceeded(msg) if msg.contains("nested form")),
            "expected nested form limit error, got {err:?}"
        );

        // 2. 2-level multiplicative bomb: Page -> 200x F1 -> 200x F2 = 40,000 amplified expansions.
        let mut edit2 = Edit::new(&File::empty());
        let mut f2_dict = Dict::new();
        f2_dict.set("Type", Object::name("XObject"));
        f2_dict.set("Subtype", Object::name("Form"));
        f2_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(10),
                Object::Int(10),
            ],
        );
        let f2_ref = edit2.add(Stream::new(f2_dict, b"0 0 1 1 re f".to_vec()));

        let mut f1_xobjs = Dict::new();
        f1_xobjs.set("F2", f2_ref);
        let mut f1_res = Dict::new();
        f1_res.set("XObject", f1_xobjs);
        let mut f1_dict = Dict::new();
        f1_dict.set("Type", Object::name("XObject"));
        f1_dict.set("Subtype", Object::name("Form"));
        f1_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(100),
            ],
        );
        f1_dict.set("Resources", f1_res);
        let f1_ref = edit2.add(Stream::new(f1_dict, b"/F2 Do\n".repeat(200)));

        let mut p2_xobjs = Dict::new();
        p2_xobjs.set("F1", f1_ref);
        let mut p2_res = Dict::new();
        p2_res.set("XObject", p2_xobjs);
        let p2_content = edit2.add(Stream::new(Dict::new(), b"/F1 Do\n".repeat(200)));
        let mut page2 = Dict::new();
        page2.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page2.set("Resources", p2_res);
        page2.set("Contents", p2_content);
        edit2.insert_page(0, page2).expect("inserts page");
        let mult_doc = PdfDocument::from(edit2.commit());

        let err2 = mult_doc
            .display_list(0, &PageOptions::default())
            .expect_err("200x200 multiplicative form bomb must abort");
        assert!(
            matches!(err2, PageError::LimitExceeded(msg) if msg.contains("nested form")),
            "expected nested form limit error, got {err2:?}"
        );
    }

    #[test]
    fn leaf_form_bbox_clip_elision_preserves_clipping_when_needed() {
        let build_marker = |ops: &[u8]| -> Arc<DisplayList> {
            let mut edit = Edit::new(&File::empty());
            let mut form = Dict::new();
            form.set("Type", Object::name("XObject"));
            form.set("Subtype", Object::name("Form"));
            form.set(
                "BBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(10),
                    Object::Int(10),
                ],
            );
            let form_ref = edit.add(Stream::new(form, ops.to_vec()));
            let mut xobjs = Dict::new();
            xobjs.set("M", form_ref);
            let mut res = Dict::new();
            res.set("XObject", xobjs);
            let content = edit.add(Stream::new(Dict::new(), b"/M Do".to_vec()));
            let mut page = Dict::new();
            page.set(
                "MediaBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(100),
                    Object::Int(100),
                ],
            );
            page.set("Resources", res);
            page.set("Contents", content);
            edit.insert_page(0, page).expect("page");
            PdfDocument::from(edit.commit())
                .display_list(0, &PageOptions::default())
                .expect("display list")
        };

        // Fill strictly inside BBox [0 0 10 10]: redundant clip elided.
        let inside_fill = build_marker(b"1 1 8 8 re f");
        assert!(
            !inside_fill
                .events()
                .any(|e| matches!(e, Event::ClipPath { .. })),
            "fill strictly inside BBox should elide redundant ClipPath"
        );
        assert!(
            inside_fill
                .events()
                .any(|e| matches!(e, Event::FillPath { .. })),
            "fill must still be emitted"
        );

        // Fill extending outside BBox [0 0 10 10]: clip MUST be preserved.
        let outside_fill = build_marker(b"-5 -5 20 20 re f");
        assert!(
            outside_fill
                .events()
                .any(|e| matches!(e, Event::ClipPath { .. })),
            "fill extending outside BBox must preserve ClipPath"
        );

        // Stroke inside BBox [0 0 10 10]: stroke width can exceed BBox, so clip MUST be preserved.
        let inside_stroke = build_marker(b"0 0 10 10 re S");
        assert!(
            inside_stroke
                .events()
                .any(|e| matches!(e, Event::ClipPath { .. })),
            "stroked path must preserve BBox ClipPath"
        );
    }

    #[test]
    fn skip_images_and_clips_omits_non_text_events_while_preserving_form_text() {
        let mut edit = Edit::new(&File::empty());
        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("Type1"));
        font.set("BaseFont", Object::name("Helvetica"));
        font.set("Encoding", Object::name("WinAnsiEncoding"));
        let font_ref = edit.add(font);

        let mut img_dict = Dict::new();
        img_dict.set("Type", Object::name("XObject"));
        img_dict.set("Subtype", Object::name("Image"));
        img_dict.set("Width", 2);
        img_dict.set("Height", 2);
        img_dict.set("BitsPerComponent", 8);
        img_dict.set("ColorSpace", Object::name("DeviceGray"));
        let img_ref = edit.add(Stream::new(img_dict, vec![0, 255, 255, 0]));

        let mut form_fonts = Dict::new();
        form_fonts.set("F1", font_ref);
        let mut form_res = Dict::new();
        form_res.set("Font", form_fonts);
        let mut form_dict = Dict::new();
        form_dict.set("Type", Object::name("XObject"));
        form_dict.set("Subtype", Object::name("Form"));
        form_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(100),
            ],
        );
        form_dict.set("Resources", form_res);
        let form_ref = edit.add(Stream::new(
            form_dict,
            b"0 0 50 50 re f BT /F1 12 Tf 5 5 Td (FormText) Tj ET".to_vec(),
        ));

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut xobjs = Dict::new();
        xobjs.set("Im0", img_ref);
        xobjs.set("Fm0", form_ref);
        let mut res = Dict::new();
        res.set("Font", fonts);
        res.set("XObject", xobjs);

        let content = edit.add(Stream::new(
            Dict::new(),
            b"0 0 100 100 re W n 10 10 20 20 re f /Im0 Do /Fm0 Do \
              BT /F1 12 Tf 10 50 Td (PageText) Tj ET"
                .to_vec(),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page.set("Resources", res);
        page.set("Contents", content);
        edit.insert_page(0, page).expect("page");
        let doc = PdfDocument::from(edit.commit());

        let mut opts = PageOptions::default();
        opts.skip_images_and_clips = true;
        opts.skip_system_fonts = true;
        let list = doc
            .display_list(0, &opts)
            .expect("display list with skip_images_and_clips");

        let text_events = list
            .events()
            .filter(|e| matches!(e, Event::FillText { .. }))
            .count();
        assert_eq!(
            text_events, 2,
            "both FormText and PageText must be preserved under skip_images_and_clips"
        );
        assert!(
            !list.events().any(|e| matches!(
                e,
                Event::FillImage { .. }
                    | Event::FillStencil { .. }
                    | Event::FillPath { .. }
                    | Event::StrokePath { .. }
                    | Event::ClipPath { .. }
                    | Event::FillShading { .. }
            )),
            "images, vector paths, and clips must be omitted under skip_images_and_clips"
        );
    }
}
