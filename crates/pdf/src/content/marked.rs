//! Marked content (ISO 32000-2, 14.6 to 14.9): layers, structure, languages, and descriptions.

use std::collections::HashMap;
use std::sync::Arc;

use rupdf_display::{
    Event, ListNumbering, MetatextKind, StructureAttributes, StructureRole, TableScope,
};

use super::interpret::Interpreter;
use super::operation::Properties;
use super::read::{self, lookup};
use crate::syntax::{Dict, File, Name, ObjRef, Object, find_in_number_tree};

/// Levels of the structure tree above one piece of content.
const MAX_LEVELS: usize = 64;

/// Steps from a custom structure type to a standard one.
const MAX_ROLES: usize = 16;

/// Marked content open at the same time.
const MAX_MARKS: usize = 1024;

/// A structure element that content belongs to.
#[derive(Debug)]
struct Element {
    role: Option<StructureRole>,
    name: Arc<str>,
    index: u32,
    /// Descriptions that hold for the whole element.
    texts: Vec<(MetatextKind, Arc<str>)>,
    language: Option<Arc<str>>,
    attrs: Option<Box<StructureAttributes>>,
}

/// The elements from the root of the structure tree to one element.
type ElementPath = Arc<[Arc<Element>]>;

/// Open marked content.
#[derive(Debug, Clone, Default)]
struct Mark {
    path: ElementPath,
    language: Option<Arc<str>>,
    is_hidden: bool,
    has_layer: bool,
    /// Descriptions that end with the marked content.
    texts: usize,
}

/// The marked content of a page.
pub(super) struct Tags {
    marks: Vec<Mark>,
    /// Marked content past the limit, which has no effect.
    pub(super) ignored: usize,
    /// Structure elements that were begun and not ended.
    open: ElementPath,
    /// Above 0 while patterns, masks, and glyphs are drawn, which belong to no structure.
    pub(super) muted: usize,
    /// Language of the document.
    language: Option<Arc<str>>,
    root: Object,
    /// Entries of the parent tree.
    parents: HashMap<i64, Object>,
    paths: HashMap<u32, ElementPath>,
    /// Position of each child, by the object number of the parent.
    positions: HashMap<u32, HashMap<u32, u32>>,
}

fn shared(text: &str) -> Arc<str> {
    Arc::from(text)
}

/// Strips any `;RowSpan=...` or `;ColSpan=...` substrings from raw PDF structure tag names so
/// untrusted tag names cannot inject span hints into downstream table extraction.
fn sanitize_structure_name(raw: &str) -> String {
    if !raw.contains(';') {
        return raw.to_owned();
    }
    raw.split(';')
        .filter(|part| {
            let trimmed = part.trim();
            let lower = trimmed.to_ascii_lowercase();
            !lower.starts_with("rowspan=") && !lower.starts_with("colspan=")
        })
        .collect::<Vec<_>>()
        .join(";")
}

impl Tags {
    pub(super) fn new(file: &File) -> Self {
        let catalog = file.root();
        Self {
            marks: Vec::new(),
            ignored: 0,
            open: ElementPath::default(),
            muted: 0,
            language: read::text(file, &catalog, "Lang")
                .filter(|language| !language.is_empty())
                .map(Arc::from),
            root: file.get(&catalog, "StructTreeRoot"),
            parents: HashMap::new(),
            paths: HashMap::new(),
            positions: HashMap::new(),
        }
    }

    pub(super) const fn depth(&self) -> usize {
        self.marks.len()
    }

    /// Returns the language of the content being drawn.
    pub(super) fn language(&self) -> Option<Arc<str>> {
        let own = self.marks.last().and_then(|mark| mark.language.clone());
        own.or_else(|| self.language.clone())
    }

    /// Returns new marked content that is like the one around it.
    fn inner(&self) -> Mark {
        self.marks
            .last()
            .map(|outer| Mark {
                path: Arc::clone(&outer.path),
                language: outer.language.clone(),
                ..Mark::default()
            })
            .unwrap_or_default()
    }

    /// Returns an entry of the parent tree, which leads from content to its elements.
    fn parent_entry(&mut self, file: &File, key: i64) -> Object {
        if let Some(known) = self.parents.get(&key) {
            return known.clone();
        }
        let entry = self
            .root
            .as_dict()
            .and_then(|root| root.get("ParentTree"))
            .and_then(|tree| find_in_number_tree(file, tree, key))
            .unwrap_or_default();
        self.parents.insert(key, entry.clone());
        entry
    }

    /// Returns the path to the element of marked content `mcid` in the stream with `key`.
    fn content_path(&mut self, file: &File, key: i64, mcid: i64) -> Option<ElementPath> {
        let entry = self.parent_entry(file, key);
        let elements = file.resolve(&entry);
        let element = elements.as_array()?.get(usize::try_from(mcid).ok()?)?;
        self.path(file, element)
    }

    /// Returns the path to the element of a whole annotation or external object.
    fn object_path(&mut self, file: &File, key: i64) -> Option<ElementPath> {
        let entry = self.parent_entry(file, key);
        self.path(file, &entry)
    }

    fn path(&mut self, file: &File, element: &Object) -> Option<ElementPath> {
        // Climb until a known element or the root.
        let mut chain = Vec::new();
        let mut path = ElementPath::default();
        let mut current = element.as_reference();
        while let Some(id) = current {
            if let Some(known) = self.paths.get(&id.number) {
                path = Arc::clone(known);
                break;
            }
            let object = file.object(id);
            let Some(dict) = object.as_dict().filter(|dict| dict.contains_key("S")) else {
                break;
            };
            if chain.len() == MAX_LEVELS {
                break;
            }
            let parent = dict.get("P").and_then(Object::as_reference);
            chain.push((id, parent, object.clone()));
            current = parent;
        }
        for (id, parent, object) in chain.into_iter().rev() {
            let dict = object.as_dict()?;
            let index = parent.map_or(0, |parent| self.position(file, parent.number, id.number));
            let element = self.read_element(file, dict, index);
            path = path
                .iter()
                .cloned()
                .chain(std::iter::once(Arc::new(element)))
                .collect();
            self.paths.insert(id.number, Arc::clone(&path));
        }
        (!path.is_empty()).then_some(path)
    }

    /// Returns the position of an element among its siblings.
    fn position(&mut self, file: &File, parent: u32, child: u32) -> u32 {
        let positions = self.positions.entry(parent).or_insert_with(|| {
            let object = file.object(ObjRef::new(parent, 0));
            let Some(dict) = object.as_dict() else {
                return HashMap::new();
            };
            let Object::Array(kids) = file.get(dict, "K") else {
                return HashMap::new();
            };
            let kids = kids.iter().zip(0..);
            kids.filter_map(|(kid, at)| Some((kid.as_reference()?.number, at)))
                .collect()
        });
        positions.get(&child).copied().unwrap_or(0)
    }

    fn read_element(&self, file: &File, dict: &Dict, index: u32) -> Element {
        let raw_name = read::name(file, dict, "S").unwrap_or_else(|| Name::new(""));
        let role = self.role(file, dict, &raw_name);
        let mut clean_name = sanitize_structure_name(&raw_name.to_text());
        let is_table_cell = matches!(
            role,
            Some(StructureRole::TableHeader | StructureRole::TableData)
        ) || matches!(clean_name.as_str(), "TH" | "TD");
        if is_table_cell {
            let (row_span, col_span) = self.table_cell_spans(file, dict);
            if row_span > 1 || col_span > 1 {
                clean_name.push_str(&format!(";RowSpan={row_span};ColSpan={col_span}"));
            }
        }
        let language = read::text(file, dict, "Lang");
        let texts = descriptions(file, dict);
        let attrs = self.read_structure_attributes(file, dict, &texts, language.as_deref());
        Element {
            role,
            name: shared(&clean_name),
            index,
            texts,
            language: language.map(Arc::from),
            attrs,
        }
    }

    fn read_structure_attributes(
        &self,
        file: &File,
        dict: &Dict,
        texts: &[(MetatextKind, Arc<str>)],
        language: Option<&str>,
    ) -> Option<Box<StructureAttributes>> {
        let mut attrs = StructureAttributes::default();
        for (kind, text) in texts {
            match kind {
                MetatextKind::Alternate => attrs.alt = Some(text.to_string()),
                MetatextKind::ActualText => attrs.actual_text = Some(text.to_string()),
                MetatextKind::Expansion => attrs.expansion = Some(text.to_string()),
                MetatextKind::Title => attrs.title = Some(text.to_string()),
            }
        }
        if let Some(lang) = language {
            attrs.language = Some(lang.to_owned());
        }
        if let Some(id_bytes) = file.get(dict, "ID").as_string() {
            let id_str = String::from_utf8_lossy(id_bytes.as_bytes()).into_owned();
            if !id_str.is_empty() {
                attrs.id = Some(id_str);
            }
        }
        let apply_attr_dict = |attr: &Dict, attrs: &mut StructureAttributes| {
            let owner = read::name(file, attr, "O");
            match owner.as_ref().map(Name::as_bytes) {
                Some(b"Table") => {
                    if let Some(scope) = read::name(file, attr, "Scope") {
                        attrs.table_scope = match scope.as_bytes() {
                            b"Row" => Some(TableScope::Row),
                            b"Column" => Some(TableScope::Column),
                            b"Both" => Some(TableScope::Both),
                            _ => attrs.table_scope,
                        };
                    }
                    if let Some(r) = file.get(attr, "RowSpan").as_int()
                        && r > 1
                    {
                        attrs.row_span = u32::try_from(r).ok().map(|v| v.min(256));
                    }
                    if let Some(c) = file.get(attr, "ColSpan").as_int()
                        && c > 1
                    {
                        attrs.col_span = u32::try_from(c).ok().map(|v| v.min(256));
                    }
                    if let Object::Array(hdrs) = file.get(attr, "Headers") {
                        for item in hdrs.iter() {
                            if let Some(bytes) = file.resolve(item).as_string() {
                                let s = String::from_utf8_lossy(bytes.as_bytes()).into_owned();
                                if !s.is_empty() {
                                    attrs.headers.push(s);
                                }
                            }
                        }
                    }
                    if let Some(summary) = read::text(file, attr, "Summary") {
                        attrs.table_summary = Some(summary);
                    }
                }
                Some(b"List") => {
                    if let Some(num) = read::name(file, attr, "ListNumbering") {
                        attrs.list_numbering = match num.as_bytes() {
                            b"None" => Some(ListNumbering::None),
                            b"Disc" => Some(ListNumbering::Disc),
                            b"Circle" => Some(ListNumbering::Circle),
                            b"Square" => Some(ListNumbering::Square),
                            b"Decimal" => Some(ListNumbering::Decimal),
                            b"UpperRoman" => Some(ListNumbering::UpperRoman),
                            b"LowerRoman" => Some(ListNumbering::LowerRoman),
                            b"UpperAlpha" => Some(ListNumbering::UpperAlpha),
                            b"LowerAlpha" => Some(ListNumbering::LowerAlpha),
                            _ => attrs.list_numbering,
                        };
                    }
                }
                _ => {}
            }
        };
        let apply_attr_obj = |obj: &Object, attrs: &mut StructureAttributes| match file.resolve(obj)
        {
            Object::Dict(d) => apply_attr_dict(&d, attrs),
            Object::Array(items) => {
                for item in items.iter() {
                    if let Object::Dict(d) = file.resolve(item) {
                        apply_attr_dict(&d, attrs);
                    }
                }
            }
            _ => {}
        };
        if let Some(root) = self.root.as_dict()
            && let Object::Dict(class_map) = file.get(root, "ClassMap")
            && let Some(c_obj) = dict.get("C")
        {
            match file.resolve(c_obj) {
                Object::Name(class_name) => {
                    if let Some(mapped) = class_map.get_bytes(class_name.as_bytes()) {
                        apply_attr_obj(mapped, &mut attrs);
                    }
                }
                Object::Array(items) => {
                    for item in items.iter() {
                        if let Object::Name(class_name) = file.resolve(item)
                            && let Some(mapped) = class_map.get_bytes(class_name.as_bytes())
                        {
                            apply_attr_obj(mapped, &mut attrs);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(a_obj) = dict.get("A") {
            apply_attr_obj(a_obj, &mut attrs);
        }
        (attrs != StructureAttributes::default()).then(|| Box::new(attrs))
    }

    /// Reads `/O /Table` `/RowSpan` and `/ColSpan` attributes from `/ClassMap` (`/C`) and direct
    /// `/A` attributes on a `TH`/`TD` structure element, clamped to `1..=256`.
    fn table_cell_spans(&self, file: &File, element: &Dict) -> (usize, usize) {
        const MAX_TABLE_SPAN: usize = 256;
        let mut row_span = 1_usize;
        let mut col_span = 1_usize;

        let apply_attr_dict = |attr: &Dict, row_span: &mut usize, col_span: &mut usize| {
            if read::name(file, attr, "O").as_ref().map(Name::as_bytes) != Some(b"Table") {
                return;
            }
            if let Some(r) = file.get(attr, "RowSpan").as_int()
                && r >= 1
            {
                *row_span = usize::try_from(r)
                    .unwrap_or(MAX_TABLE_SPAN)
                    .clamp(1, MAX_TABLE_SPAN);
            }
            if let Some(c) = file.get(attr, "ColSpan").as_int()
                && c >= 1
            {
                *col_span = usize::try_from(c)
                    .unwrap_or(MAX_TABLE_SPAN)
                    .clamp(1, MAX_TABLE_SPAN);
            }
        };

        let apply_attr_obj =
            |obj: &Object, row_span: &mut usize, col_span: &mut usize| match file.resolve(obj) {
                Object::Dict(d) => apply_attr_dict(&d, row_span, col_span),
                Object::Array(items) => {
                    for item in items.iter() {
                        if let Object::Dict(d) = file.resolve(item) {
                            apply_attr_dict(&d, row_span, col_span);
                        }
                    }
                }
                _ => {}
            };

        // 1. `/C` class references resolved via `/StructTreeRoot /ClassMap`.
        if let Some(root) = self.root.as_dict()
            && let Object::Dict(class_map) = file.get(root, "ClassMap")
            && let Some(c_obj) = element.get("C")
        {
            match file.resolve(c_obj) {
                Object::Name(class_name) => {
                    if let Some(mapped) = class_map.get_bytes(class_name.as_bytes()) {
                        apply_attr_obj(mapped, &mut row_span, &mut col_span);
                    }
                }
                Object::Array(items) => {
                    for item in items.iter() {
                        if let Object::Name(class_name) = file.resolve(item)
                            && let Some(mapped) = class_map.get_bytes(class_name.as_bytes())
                        {
                            apply_attr_obj(mapped, &mut row_span, &mut col_span);
                        }
                    }
                }
                _ => {}
            }
        }

        // 2. Direct `/A` attributes override `/C` class attributes.
        if let Some(a_obj) = element.get("A") {
            apply_attr_obj(a_obj, &mut row_span, &mut col_span);
        }

        (row_span, col_span)
    }

    /// Finds the standard role of a structure type through the role maps.
    fn role(&self, file: &File, element: &Dict, name: &Name) -> Option<StructureRole> {
        let root = self.root.as_dict()?;
        let general = file.get(root, "RoleMap");
        let mut space = file.get(element, "NS");
        let mut name = name.clone();
        for _ in 0..MAX_ROLES {
            if let Some(role) = StructureRole::from_name(&name.to_text()) {
                return Some(role);
            }
            let own = space.as_dict().map(|space| file.get(space, "RoleMapNS"));
            let own = own.as_ref().and_then(Object::as_dict);
            let mapped = own
                .and_then(|map| map.get_bytes(name.as_bytes()))
                .or_else(|| general.as_dict()?.get_bytes(name.as_bytes()));
            match file.resolve(mapped?) {
                Object::Name(next) => name = next,
                // A name with the namespace it belongs to.
                Object::Array(pair) => {
                    name = file.resolve(pair.first()?).as_name()?.clone();
                    space = pair
                        .get(1)
                        .map_or(Object::Null, |space| file.resolve(space));
                }
                _ => return None,
            }
        }
        None
    }
}

/// Reads the texts that a property list or structure element offers instead of its content.
fn descriptions(file: &File, dict: &Dict) -> Vec<(MetatextKind, Arc<str>)> {
    [
        ("ActualText", MetatextKind::ActualText),
        ("Alt", MetatextKind::Alternate),
        ("E", MetatextKind::Expansion),
        ("T", MetatextKind::Title),
    ]
    .into_iter()
    .filter_map(|(key, kind)| Some((kind, Arc::from(read::text(file, dict, key)?))))
    .collect()
}

impl Interpreter<'_, '_> {
    /// `BMC` and `BDC`
    pub(super) fn begin_marked(&mut self, tag: &Name, properties: Option<&Properties>) {
        if self.tags.depth() >= MAX_MARKS {
            self.tags.ignored += 1;
            return;
        }
        let file = self.file();
        let properties = match properties {
            None => Object::Null,
            Some(Properties::Inline(dict)) => Object::Dict(Arc::clone(dict)),
            Some(Properties::Named(name)) => {
                lookup(file, &self.frame.resources, "Properties", name).unwrap_or_default()
            }
        };
        let mut mark = self.tags.inner();
        if *tag == "OC" {
            self.enter_layer(&mut mark, &properties);
        } else if self.tags.muted == 0 {
            let properties = file.resolve(&properties);
            let empty = Dict::new();
            let properties = properties.as_dict().unwrap_or(&empty);
            if *tag == "Artifact" {
                mark.path = Arc::new([Arc::new(Element {
                    role: Some(StructureRole::Artifact),
                    name: shared("Artifact"),
                    index: 0,
                    texts: Vec::new(),
                    language: None,
                    attrs: None,
                })]);
            } else if let (Some(key), Some(mcid)) = (
                self.frame.struct_parents,
                file.get(properties, "MCID").as_int(),
            ) && let Some(path) = self.tags.content_path(file, key, mcid)
            {
                enter_path(&mut mark, path);
            }
            if let Some(language) = read::text(file, properties, "Lang") {
                mark.language = Some(Arc::from(language));
            }
            let texts = descriptions(file, properties);
            if !texts.is_empty() && self.hidden == 0 {
                mark.texts = texts.len();
                self.sync_path(&mark.path);
                for (kind, text) in texts {
                    self.emit(Event::BeginMetatext { kind, text });
                }
            }
        }
        self.tags.marks.push(mark);
    }

    /// Marks an external object or annotation as a whole, as its dictionary says.
    pub(super) fn begin_object(&mut self, dict: &Dict) {
        let file = self.file();
        if let Some(membership) = dict.get("OC") {
            let mut mark = self.tags.inner();
            self.enter_layer(&mut mark, membership);
            self.tags.marks.push(mark);
        }
        if self.tags.muted == 0
            && let Some(key) = file.get(dict, "StructParent").as_int()
            && let Some(path) = self.tags.object_path(file, key)
        {
            let mut mark = self.tags.inner();
            enter_path(&mut mark, path);
            self.tags.marks.push(mark);
        }
    }

    fn enter_layer(&mut self, mark: &mut Mark, membership: &Object) {
        if !self.layers.is_visible(self.file(), membership) {
            mark.is_hidden = true;
            self.hidden += 1;
        } else if self.tags.muted == 0
            && self.hidden == 0
            && let Some(name) = self.layers.name(self.file(), membership)
        {
            mark.has_layer = true;
            self.emit(Event::BeginLayer(name));
        }
    }

    /// Ends marked content until only `depth` levels are open.
    pub(super) fn end_marks(&mut self, depth: usize) {
        while self.tags.depth() > depth {
            let Some(mark) = self.tags.marks.pop() else {
                return;
            };
            if mark.texts > 0 {
                // Elements begun inside the description end before it does.
                self.sync_path(&mark.path);
            }
            for _ in 0..mark.texts {
                self.emit(Event::EndMetatext);
            }
            if mark.has_layer {
                self.emit(Event::EndLayer);
            }
            if mark.is_hidden {
                self.hidden = self.hidden.saturating_sub(1);
            }
        }
    }

    /// Begins and ends structure elements so that what is painted next lands in its own.
    pub(super) fn sync_tags(&mut self) {
        if self.tags.muted > 0 {
            return;
        }
        let path = match self.tags.marks.last() {
            Some(mark) => Arc::clone(&mark.path),
            None => ElementPath::default(),
        };
        self.sync_path(&path);
    }

    fn sync_path(&mut self, wanted: &ElementPath) {
        if Arc::ptr_eq(wanted, &self.tags.open) {
            return;
        }
        let open = std::mem::replace(&mut self.tags.open, Arc::clone(wanted));
        let common = open
            .iter()
            .zip(wanted.iter())
            .take_while(|(open, wanted)| Arc::ptr_eq(open, wanted))
            .count();
        for element in open.iter().skip(common).rev() {
            for _ in &element.texts {
                self.emit(Event::EndMetatext);
            }
            self.emit(Event::EndStructure);
        }
        for element in wanted.iter().skip(common) {
            self.emit(Event::BeginStructure {
                role: element.role,
                name: Arc::clone(&element.name),
                index: element.index,
                attrs: element.attrs.clone(),
            });
            for (kind, text) in &element.texts {
                self.emit(Event::BeginMetatext {
                    kind: *kind,
                    text: Arc::clone(text),
                });
            }
        }
    }
}

/// Moves marked content into a structure element, whose language applies as well.
fn enter_path(mark: &mut Mark, path: ElementPath) {
    let language = path
        .iter()
        .rev()
        .find_map(|element| element.language.clone());
    if language.is_some() {
        mark.language = language;
    }
    mark.path = path;
}
