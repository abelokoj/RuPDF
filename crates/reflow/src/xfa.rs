//! `XFA` (`XML Forms Architecture`) form template parsing, data binding, filling, and layout.
//!
//! [`XfaDocument::from_packets`] parses an `XFA` `<template>` packet together with an optional
//! `<xfa:datasets>` packet, builds a typed field tree ([`XfaField`]), supports programmatic
//! filling through [`XfaDocument::set_value`], exports updated `<xfa:datasets>` XML via
//! [`XfaDocument::export_datasets_xml`], and renders a styled visual form into [`Book`] pages via
//! [`XfaDocument::to_html`] and [`XfaDocument::to_book`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rupdf_core::DocumentFormat;
use rupdf_core::xml::{Document, Node, escape_attribute, escape_text};

use crate::html::{Book, Chapter, HtmlSource};
use crate::{OpenOptions, ReflowError};

/// Deepest `<subform>` / `<area>` nesting tolerated in an `XFA` template.
const MAX_XFA_DEPTH: usize = 64;
/// Maximum total fields/subforms accepted in one `XFA` template.
const MAX_XFA_FIELDS: usize = 32_768;
/// Maximum XML input size accepted per `XFA` packet (64 MiB).
const MAX_PACKET_BYTES: usize = 64 << 20;

/// Default CSS stylesheet applied when laying out an `XFA` form as a [`Book`].
const XFA_STYLE: &str = "body { font-family: sans-serif; font-size: 10pt; line-height: 1.4; color: #1b1f23; }
h1.xfa-title { font-size: 15pt; margin: 0 0 10pt 0; border-bottom: 1pt solid #4a5568; padding-bottom: 4pt; }
div.xfa-subform { margin: 8pt 0 10pt 0; padding: 6pt 8pt; border: 0.75pt solid #cbd5e0; }
h2.xfa-subform-title { font-size: 11pt; margin: 0 0 6pt 0; color: #2d3748; }
div.xfa-field { margin: 4pt 0 6pt 0; }
span.xfa-caption { font-weight: bold; margin-right: 6pt; }
span.xfa-required { color: #c53030; }
span.xfa-value { display: inline-block; min-width: 80pt; padding: 2pt 5pt; border: 0.75pt solid #718096; background-color: #f7fafc; }
span.xfa-readonly { background-color: #edf2f7; color: #4a5568; }
span.xfa-check { font-family: monospace; font-weight: bold; margin-right: 4pt; }
div.xfa-choices { margin-top: 2pt; font-size: 8.5pt; color: #4a5568; }
div.xfa-signature { border: 1pt dashed #4a5568; padding: 8pt; min-height: 24pt; color: #4a5568; font-style: italic; }";

/// Control type of an [`XfaField`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum XfaFieldKind {
    /// Free-form text entry (`<textEdit>`).
    Text,
    /// Numeric value entry (`<numericEdit>`).
    Numeric,
    /// Date or date-time picker (`<dateTimeEdit>`).
    Date,
    /// Boolean check box or radio button (`<checkButton>`).
    CheckButton,
    /// Drop-down or list selection (`<choiceList>`).
    ChoiceList,
    /// Mutually exclusive radio button group (`<exclGroup>`).
    RadioGroup,
    /// Digital or hand-drawn signature field (`<signature>`).
    Signature,
    /// Structural container grouping child fields (`<subform>`).
    Subform,
}

/// One field or subform node within an [`XfaDocument`].
#[derive(Debug, Clone, PartialEq)]
pub struct XfaField {
    /// Local `name` attribute of the field or subform.
    pub name: String,
    /// Dot-separated hierarchical path (for example `"form1.page1.total"`).
    pub path: String,
    /// Control kind.
    pub kind: XfaFieldKind,
    /// Optional human-readable label extracted from `<caption>`.
    pub caption: Option<String>,
    /// Current bound or user-filled value.
    pub value: Option<String>,
    /// Default value declared in the template `<value>` element.
    pub default_value: Option<String>,
    /// Selectable choices declared in `<items>` (for [`XfaFieldKind::ChoiceList`]).
    pub choices: Vec<String>,
    /// Whether the field is read-only (`access="readOnly"` or `"protected"`).
    pub read_only: bool,
    /// Whether the template requires a non-empty value (`nullTest="error"`).
    pub required: bool,
    /// Optional declared width in points.
    pub width_pt: Option<f32>,
    /// Optional declared height in points.
    pub height_pt: Option<f32>,
    /// Nested fields inside a [`XfaFieldKind::Subform`].
    pub children: Vec<Self>,
}

/// Parsed, fillable `XFA` form built from `<template>` and optional `<xfa:datasets>` XML packets.
#[derive(Debug, Clone, PartialEq)]
pub struct XfaDocument {
    title: Option<String>,
    fields: Vec<XfaField>,
    extra_data: BTreeMap<String, String>,
}

impl XfaDocument {
    /// Parses an `XFA` form from its `<template>` XML packet and optional `<xfa:datasets>` packet.
    ///
    /// Both standalone `<template>` / `<datasets>` fragments and full `<xdp:xdp>` envelopes are
    /// accepted.
    ///
    /// # Errors
    ///
    /// - Returns [`ReflowError::LimitExceeded`] if either packet exceeds internal size or field
    ///   count limits.
    /// - Returns [`ReflowError::Corrupt`] if `template_xml` does not contain a readable `XFA`
    ///   `<template>` or `<subform>` root.
    pub fn from_packets(
        template_xml: &[u8],
        datasets_xml: Option<&[u8]>,
    ) -> Result<Self, ReflowError> {
        if template_xml.len() > MAX_PACKET_BYTES {
            return Err(ReflowError::LimitExceeded("XFA template packet"));
        }
        if let Some(ds) = datasets_xml
            && ds.len() > MAX_PACKET_BYTES
        {
            return Err(ReflowError::LimitExceeded("XFA datasets packet"));
        }

        let template_doc = Document::parse_lenient(template_xml);
        let root = template_doc
            .root()
            .ok_or(ReflowError::Corrupt("empty XFA template XML"))?;
        let template_node = if root.local_name() == "template" {
            root
        } else if let Some(found) = root.find("template") {
            found
        } else if root.local_name() == "subform" {
            root
        } else {
            return Err(ReflowError::Corrupt(
                "XFA template packet missing <template> element",
            ));
        };

        let mut field_count = 0_usize;
        let mut fields = Vec::new();
        let mut title = None;

        if template_node.local_name() == "subform" {
            let mut node_fields = Vec::new();
            collect_node(
                template_node,
                "",
                0,
                &mut field_count,
                &mut title,
                &mut node_fields,
            )?;
            fields = node_fields;
        } else {
            for child in template_node.elements() {
                collect_node(child, "", 0, &mut field_count, &mut title, &mut fields)?;
            }
        }
        disambiguate_sibling_paths(&mut fields, "");

        let mut extra_data = BTreeMap::new();
        if let Some(ds_bytes) = datasets_xml {
            let ds_entries = parse_datasets(ds_bytes);
            let mut used_keys = Vec::new();
            bind_dataset_values(&mut fields, &ds_entries, &mut used_keys);
            for (k, v) in ds_entries {
                if !used_keys.iter().any(|used| used == &k) {
                    extra_data.insert(k, v);
                }
            }
        }

        Ok(Self {
            title,
            fields,
            extra_data,
        })
    }

    /// Returns the inferred form title, if any `<draw>` heading or root subform title was found.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Returns the top-level subforms and fields.
    #[must_use]
    pub fn fields(&self) -> &[XfaField] {
        &self.fields
    }

    /// Returns all fields in depth-first document order, excluding structural subforms.
    #[must_use]
    pub fn all_fields(&self) -> Vec<&XfaField> {
        let mut out = Vec::new();
        collect_leaf_refs(&self.fields, &mut out);
        out
    }

    /// Looks up a field by exact dot path (or unique local name fallback).
    #[must_use]
    pub fn field(&self, field_path: &str) -> Option<&XfaField> {
        find_field_by_path(&self.fields, field_path)
            .or_else(|| find_unique_field_by_name(&self.fields, field_path))
    }

    /// Returns the current value of `field_path`, if present.
    #[must_use]
    pub fn value(&self, field_path: &str) -> Option<&str> {
        self.field(field_path).and_then(|f| f.value.as_deref())
    }

    /// Sets the value of the field at `field_path` (exact dot path or unique local name).
    ///
    /// # Errors
    ///
    /// - Returns [`ReflowError::Corrupt`] if no matching field exists.
    /// - Returns [`ReflowError::Unsupported`] if the target field is a structural subform or is
    ///   marked read-only.
    pub fn set_value(
        &mut self,
        field_path: &str,
        value: impl Into<String>,
    ) -> Result<(), ReflowError> {
        let new_val = value.into();
        let target = if let Some(field) = find_field_mut_by_path(&mut self.fields, field_path) {
            field
        } else if let Some(field) = find_unique_field_mut_by_name(&mut self.fields, field_path) {
            field
        } else {
            return Err(ReflowError::Corrupt("unknown XFA field path"));
        };
        if target.kind == XfaFieldKind::Subform {
            return Err(ReflowError::Unsupported(
                "cannot assign a scalar value to an XFA subform",
            ));
        }
        if target.read_only {
            return Err(ReflowError::Unsupported("XFA field is read-only"));
        }
        target.value = Some(new_val);
        Ok(())
    }

    /// Serializes all current field values into a well-formed `<xfa:datasets>` XML packet.
    #[must_use]
    pub fn export_datasets_xml(&self) -> String {
        let mut out = String::with_capacity(512);
        out.push_str(
            "<xfa:datasets xmlns:xfa=\"http://www.xfa.org/schema/xfa-data/1.0/\"><xfa:data>",
        );
        for field in &self.fields {
            write_dataset_node(field, &mut out);
        }
        write_extra_data_tree(&self.extra_data, &mut out);
        out.push_str("</xfa:data></xfa:datasets>");
        out
    }

    /// Renders the `XFA` form and its bound values into a complete `XHTML` document string.
    #[must_use]
    pub fn to_html(&self) -> String {
        let mut body = String::with_capacity(1024);
        let doc_title = self.title.as_deref().unwrap_or("XFA Form");
        let _ = write!(
            body,
            "<h1 class=\"xfa-title\">{}</h1>",
            escape_text(doc_title)
        );
        for field in &self.fields {
            render_field_html(field, &mut body);
        }
        format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{}</title></head><body>{body}</body></html>",
            escape_text(doc_title)
        )
    }

    /// Lays out the `XFA` form as a paginated [`Book`] via `rupdf_reflow::html`.
    #[must_use]
    pub fn to_book(&self, options: &OpenOptions) -> Book {
        let mut source = HtmlSource::xhtml(self.to_html(), "xfa/form.xhtml");
        source.css.push(XFA_STYLE.to_owned());
        let mut builder = Book::builder(DocumentFormat::Xhtml).chapter(Chapter::new(source));
        if let Some(title) = &self.title {
            builder = builder.metadata(rupdf_display::MetadataKey::Title, title.clone());
        }
        builder.build(options)
    }
}

fn collect_node(
    node: Node<'_>,
    parent_path: &str,
    depth: usize,
    field_count: &mut usize,
    title: &mut Option<String>,
    out: &mut Vec<XfaField>,
) -> Result<(), ReflowError> {
    if depth >= MAX_XFA_DEPTH {
        return Err(ReflowError::LimitExceeded("XFA nesting depth"));
    }
    match node.local_name() {
        "area" => {
            // `<area>` is a transparent positional layout container in XFA 3.3; flatten children
            // into the enclosing scope without introducing a data-binding path segment.
            for child in node.elements() {
                collect_node(child, parent_path, depth + 1, field_count, title, out)?;
            }
        }
        "subform" | "subformSet" => {
            *field_count += 1;
            if *field_count > MAX_XFA_FIELDS {
                return Err(ReflowError::LimitExceeded("XFA field count"));
            }
            let name = node
                .attr("name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("subform")
                .to_owned();
            let path = join_path(parent_path, &name);
            let mut children = Vec::new();
            for child in node.elements() {
                collect_node(child, &path, depth + 1, field_count, title, &mut children)?;
            }
            let caption = extract_caption(node);
            if title.is_none()
                && let Some(cap) = &caption
            {
                *title = Some(cap.clone());
            }
            out.push(XfaField {
                name,
                path,
                kind: XfaFieldKind::Subform,
                caption,
                value: None,
                default_value: None,
                choices: Vec::new(),
                read_only: is_read_only(node),
                required: false,
                width_pt: node.attr("w").and_then(parse_xfa_length),
                height_pt: node.attr("h").and_then(parse_xfa_length),
                children,
            });
        }
        "exclGroup" => {
            *field_count += 1;
            if *field_count > MAX_XFA_FIELDS {
                return Err(ReflowError::LimitExceeded("XFA field count"));
            }
            let name = node
                .attr("name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("exclGroup")
                .to_owned();
            let path = join_path(parent_path, &name);
            let caption = extract_caption(node);
            let mut choices = Vec::new();
            let mut default_value = extract_value(node);
            for child in node.elements().filter(|e| e.local_name() == "field") {
                let item_choices = extract_choices(child);
                let opt_val = item_choices.first().cloned().or_else(|| {
                    child
                        .attr("name")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                });
                if let Some(opt) = opt_val {
                    if default_value.is_none()
                        && let Some(child_val) = extract_value(child)
                        && child_val == opt
                    {
                        default_value = Some(child_val);
                    }
                    choices.push(opt);
                }
            }
            let required = node
                .child("validate")
                .and_then(|v| v.attr("nullTest"))
                .is_some_and(|nt| nt.eq_ignore_ascii_case("error"));
            out.push(XfaField {
                name,
                path,
                kind: XfaFieldKind::RadioGroup,
                caption,
                value: default_value.clone(),
                default_value,
                choices,
                read_only: is_read_only(node),
                required,
                width_pt: node.attr("w").and_then(parse_xfa_length),
                height_pt: node.attr("h").and_then(parse_xfa_length),
                children: Vec::new(),
            });
        }
        "field" => {
            *field_count += 1;
            if *field_count > MAX_XFA_FIELDS {
                return Err(ReflowError::LimitExceeded("XFA field count"));
            }
            let name = node
                .attr("name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("field")
                .to_owned();
            let path = join_path(parent_path, &name);
            let kind = detect_field_kind(node);
            let caption = extract_caption(node);
            let default_value = extract_value(node);
            let choices = extract_choices(node);
            let required = node
                .child("validate")
                .and_then(|v| v.attr("nullTest"))
                .is_some_and(|nt| nt.eq_ignore_ascii_case("error"));
            out.push(XfaField {
                name,
                path,
                kind,
                caption,
                value: default_value.clone(),
                default_value,
                choices,
                read_only: is_read_only(node),
                required,
                width_pt: node.attr("w").and_then(parse_xfa_length),
                height_pt: node.attr("h").and_then(parse_xfa_length),
                children: Vec::new(),
            });
        }
        "draw" => {
            if title.is_none()
                && let Some(text) = extract_value(node)
            {
                let trimmed = text.trim();
                if !trimmed.is_empty() && trimmed.len() <= 120 {
                    *title = Some(trimmed.to_owned());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn disambiguate_sibling_paths(fields: &mut [XfaField], parent_path: &str) {
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    for field in fields.iter() {
        *totals.entry(field.name.clone()).or_insert(0) += 1;
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for field in fields.iter_mut() {
        let total = totals.get(&field.name).copied().unwrap_or(1);
        let segment = if total > 1 {
            let idx = seen.entry(field.name.clone()).or_insert(0);
            let seg = format!("{}[{}]", field.name, *idx);
            *idx += 1;
            seg
        } else {
            field.name.clone()
        };
        field.path = join_path(parent_path, &segment);
        disambiguate_sibling_paths(&mut field.children, &field.path);
    }
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}.{name}")
    }
}

fn detect_field_kind(field: Node<'_>) -> XfaFieldKind {
    if let Some(ui) = field.child("ui") {
        for child in ui.elements() {
            match child.local_name() {
                "numericEdit" => return XfaFieldKind::Numeric,
                "dateTimeEdit" => return XfaFieldKind::Date,
                "checkButton" => return XfaFieldKind::CheckButton,
                "choiceList" => return XfaFieldKind::ChoiceList,
                "signature" => return XfaFieldKind::Signature,
                "textEdit" => return XfaFieldKind::Text,
                _ => {}
            }
        }
    }
    XfaFieldKind::Text
}

fn extract_caption(node: Node<'_>) -> Option<String> {
    let cap = node.child("caption")?;
    let val = cap.child("value").unwrap_or(cap);
    let text = val.text();
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn extract_value(node: Node<'_>) -> Option<String> {
    let val = node.child("value")?;
    for child in val.elements() {
        if matches!(
            child.local_name(),
            "text"
                | "integer"
                | "float"
                | "decimal"
                | "date"
                | "time"
                | "dateTime"
                | "boolean"
                | "exData"
        ) {
            let text = child.text();
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    let fallback = val.text();
    let trimmed = fallback.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn extract_choices(node: Node<'_>) -> Vec<String> {
    let mut display_choices = Vec::new();
    let mut save_choices = Vec::new();
    for items in node.elements().filter(|e| e.local_name() == "items") {
        let mut batch = Vec::new();
        for entry in items.elements() {
            let text = entry.text();
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                batch.push(trimmed.to_owned());
            }
        }
        if batch.is_empty() {
            continue;
        }
        if items.attr("save") == Some("1") {
            if save_choices.is_empty() {
                save_choices = batch;
            }
        } else if display_choices.is_empty() {
            display_choices = batch;
        }
    }
    if !display_choices.is_empty() {
        display_choices
    } else {
        save_choices
    }
}

fn is_read_only(node: Node<'_>) -> bool {
    node.attr("access").is_some_and(|a| {
        a.eq_ignore_ascii_case("readOnly")
            || a.eq_ignore_ascii_case("protected")
            || a.eq_ignore_ascii_case("nonInteractive")
    })
}

fn parse_xfa_length(raw: &str) -> Option<f32> {
    let text = raw.trim();
    let num_end = text
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+'))
        .unwrap_or(text.len());
    let value: f32 = text.get(..num_end)?.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    let factor = match text.get(num_end..).unwrap_or("").trim() {
        "pt" | "" => 1.0,
        "in" => 72.0,
        "mm" => 72.0 / 25.4,
        "cm" => 72.0 / 2.54,
        "px" => 0.75,
        _ => return None,
    };
    Some(value * factor)
}

fn parse_datasets(bytes: &[u8]) -> BTreeMap<String, String> {
    let doc = Document::parse_lenient(bytes);
    let mut map = BTreeMap::new();
    let Some(root) = doc.root() else {
        return map;
    };
    let data_root = root
        .find("data")
        .or_else(|| (root.local_name() == "data").then_some(root))
        .unwrap_or(root);
    collect_dataset_children(data_root, "", 0, &mut map);
    map
}

fn collect_dataset_children(
    parent: Node<'_>,
    prefix: &str,
    depth: usize,
    out: &mut BTreeMap<String, String>,
) {
    if depth >= MAX_XFA_DEPTH {
        return;
    }
    let children: Vec<Node<'_>> = parent.elements().collect();
    let mut totals: BTreeMap<&str, usize> = BTreeMap::new();
    for &child in &children {
        *totals.entry(child.local_name()).or_insert(0) += 1;
    }
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for child in children {
        let name = child.local_name();
        let total = totals.get(name).copied().unwrap_or(1);
        let segment = if total > 1 {
            let idx = seen.entry(name).or_insert(0);
            let seg = format!("{name}[{}]", *idx);
            *idx += 1;
            seg
        } else {
            name.to_owned()
        };
        let path = join_path(prefix, &segment);
        if child.elements().next().is_some() {
            collect_dataset_children(child, &path, depth + 1, out);
        } else {
            let text = child.text();
            out.insert(path, text.trim().to_owned());
        }
    }
}

fn bind_dataset_values(
    fields: &mut [XfaField],
    datasets: &BTreeMap<String, String>,
    used_keys: &mut Vec<String>,
) {
    for field in fields {
        if field.kind == XfaFieldKind::Subform {
            bind_dataset_values(&mut field.children, datasets, used_keys);
            continue;
        }
        if let Some((k, v)) = datasets.get_key_value(&field.path) {
            field.value = Some(v.clone());
            used_keys.push(k.clone());
            continue;
        }
        // Fallback: match by suffix `.fieldName` when intermediate anonymous/layout subforms
        // are omitted from `<xfa:data>`.
        let suffix = format!(".{}", field.name);
        let mut suffix_matches = datasets
            .iter()
            .filter(|(k, _)| k.as_str() == field.name || k.ends_with(&suffix));
        if let Some((k, v)) = suffix_matches.next()
            && suffix_matches.next().is_none()
        {
            field.value = Some(v.clone());
            used_keys.push(k.clone());
        }
    }
}

fn collect_leaf_refs<'a>(fields: &'a [XfaField], out: &mut Vec<&'a XfaField>) {
    for field in fields {
        if field.kind == XfaFieldKind::Subform {
            collect_leaf_refs(&field.children, out);
        } else {
            out.push(field);
        }
    }
}

fn find_field_by_path<'a>(fields: &'a [XfaField], path: &str) -> Option<&'a XfaField> {
    for field in fields {
        if field.path == path {
            return Some(field);
        }
        if let Some(found) = find_field_by_path(&field.children, path) {
            return Some(found);
        }
    }
    None
}

fn find_unique_field_by_name<'a>(fields: &'a [XfaField], name: &str) -> Option<&'a XfaField> {
    let mut matches = Vec::new();
    collect_name_matches(fields, name, &mut matches);
    (matches.len() == 1).then(|| matches[0])
}

fn collect_name_matches<'a>(fields: &'a [XfaField], name: &str, out: &mut Vec<&'a XfaField>) {
    for field in fields {
        if field.name == name && field.kind != XfaFieldKind::Subform {
            out.push(field);
        }
        collect_name_matches(&field.children, name, out);
    }
}

fn find_field_mut_by_path<'a>(fields: &'a mut [XfaField], path: &str) -> Option<&'a mut XfaField> {
    for field in fields {
        if field.path == path {
            return Some(field);
        }
        if let Some(found) = find_field_mut_by_path(&mut field.children, path) {
            return Some(found);
        }
    }
    None
}

fn find_unique_field_mut_by_name<'a>(
    fields: &'a mut [XfaField],
    name: &str,
) -> Option<&'a mut XfaField> {
    let count = count_name_matches(fields, name);
    if count != 1 {
        return None;
    }
    find_first_name_mut(fields, name)
}

fn count_name_matches(fields: &[XfaField], name: &str) -> usize {
    let mut count = 0;
    for field in fields {
        if field.name == name && field.kind != XfaFieldKind::Subform {
            count += 1;
        }
        count += count_name_matches(&field.children, name);
    }
    count
}

fn find_first_name_mut<'a>(fields: &'a mut [XfaField], name: &str) -> Option<&'a mut XfaField> {
    for field in fields {
        if field.name == name && field.kind != XfaFieldKind::Subform {
            return Some(field);
        }
        if let Some(found) = find_first_name_mut(&mut field.children, name) {
            return Some(found);
        }
    }
    None
}

fn write_dataset_node(field: &XfaField, out: &mut String) {
    let tag = sanitize_xml_name(&field.name);
    if field.kind == XfaFieldKind::Subform {
        let _ = write!(out, "<{tag}>");
        for child in &field.children {
            write_dataset_node(child, out);
        }
        let _ = write!(out, "</{tag}>");
    } else {
        let val = field.value.as_deref().unwrap_or("");
        let _ = write!(out, "<{tag}>{}</{tag}>", escape_text(val));
    }
}

#[derive(Default)]
struct ExtraXmlNode<'a> {
    value: Option<&'a str>,
    children: Vec<(String, Self)>,
}

impl<'a> ExtraXmlNode<'a> {
    fn insert(&mut self, segments: &[&str], value: &'a str) {
        let Some((&first, rest)) = segments.split_first() else {
            self.value = Some(value);
            return;
        };
        let child = if let Some(idx) = self.children.iter().position(|(k, _)| k == first) {
            &mut self.children[idx].1
        } else {
            self.children.push((first.to_owned(), Self::default()));
            let last = self.children.len() - 1;
            &mut self.children[last].1
        };
        child.insert(rest, value);
    }

    fn write_xml(&self, out: &mut String) {
        for (segment, child) in &self.children {
            let tag = sanitize_xml_name(strip_index_suffix(segment));
            let _ = write!(out, "<{tag}>");
            if child.children.is_empty() {
                if let Some(val) = child.value {
                    out.push_str(&escape_text(val));
                }
            } else {
                child.write_xml(out);
            }
            let _ = write!(out, "</{tag}>");
        }
    }
}

fn strip_index_suffix(segment: &str) -> &str {
    if let Some(open) = segment.rfind('[')
        && segment.ends_with(']')
        && open + 1 < segment.len() - 1
        && segment[open + 1..segment.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_digit())
    {
        return &segment[..open];
    }
    segment
}

fn write_extra_data_tree(extra: &BTreeMap<String, String>, out: &mut String) {
    if extra.is_empty() {
        return;
    }
    let mut root = ExtraXmlNode::default();
    for (key, value) in extra {
        let segments: Vec<&str> = key.split('.').filter(|s| !s.is_empty()).collect();
        if !segments.is_empty() {
            root.insert(&segments, value.as_str());
        }
    }
    root.write_xml(out);
}

fn sanitize_xml_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len().max(1));
    for (idx, ch) in name.chars().enumerate() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')
        };
        out.push(if valid { ch } else { '_' });
    }
    if out.is_empty() {
        out.push_str("field");
    }
    out
}

fn render_field_html(field: &XfaField, out: &mut String) {
    if field.kind == XfaFieldKind::Subform {
        out.push_str("<div class=\"xfa-subform\">");
        let heading = field.caption.as_deref().unwrap_or(&field.name);
        if !heading.is_empty() {
            let _ = write!(
                out,
                "<h2 class=\"xfa-subform-title\">{}</h2>",
                escape_text(heading)
            );
        }
        for child in &field.children {
            render_field_html(child, out);
        }
        out.push_str("</div>");
        return;
    }

    let _ = write!(
        out,
        "<div class=\"xfa-field\" data-path=\"{}\">",
        escape_attribute(&field.path)
    );
    let label = field.caption.as_deref().unwrap_or(&field.name);
    let val = field.value.as_deref().unwrap_or("");
    let ro_class = if field.read_only { " xfa-readonly" } else { "" };

    match field.kind {
        XfaFieldKind::CheckButton => {
            let checked = if let Some(on_val) = field.choices.first() {
                !val.is_empty() && val == on_val
            } else {
                matches!(
                    val.to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            };
            let mark = if checked { "[x]" } else { "[ ]" };
            let _ = write!(
                out,
                "<span class=\"xfa-check\">{mark}</span><span class=\"xfa-caption\">{}</span>",
                escape_text(label)
            );
        }
        XfaFieldKind::Signature => {
            let _ = write!(
                out,
                "<span class=\"xfa-caption\">{}</span><div class=\"xfa-signature\">{}</div>",
                escape_text(label),
                if val.is_empty() {
                    "Signature".to_owned()
                } else {
                    escape_text(val)
                }
            );
        }
        XfaFieldKind::ChoiceList => {
            write_caption(out, label, field.required);
            let _ = write!(
                out,
                "<span class=\"xfa-value{ro_class}\">{}</span>",
                escape_text(val)
            );
            if !field.choices.is_empty() {
                let options: Vec<String> = field.choices.iter().map(|c| escape_text(c)).collect();
                let _ = write!(
                    out,
                    "<div class=\"xfa-choices\">Options: {}</div>",
                    options.join(", ")
                );
            }
        }
        XfaFieldKind::RadioGroup => {
            write_caption(out, label, field.required);
            let _ = write!(
                out,
                "<span class=\"xfa-value{ro_class}\">{}</span>",
                escape_text(val)
            );
            if !field.choices.is_empty() {
                let options: Vec<String> = field
                    .choices
                    .iter()
                    .map(|c| {
                        let mark = if c == val { "(x)" } else { "( )" };
                        format!("{mark} {}", escape_text(c))
                    })
                    .collect();
                let _ = write!(
                    out,
                    "<div class=\"xfa-choices\">{}</div>",
                    options.join(" ")
                );
            }
        }
        XfaFieldKind::Text | XfaFieldKind::Numeric | XfaFieldKind::Date => {
            write_caption(out, label, field.required);
            let _ = write!(
                out,
                "<span class=\"xfa-value{ro_class}\">{}</span>",
                escape_text(val)
            );
        }
        XfaFieldKind::Subform => {}
    }
    out.push_str("</div>");
}

fn write_caption(out: &mut String, label: &str, required: bool) {
    let _ = write!(out, "<span class=\"xfa-caption\">{}", escape_text(label));
    if required {
        out.push_str("<span class=\"xfa-required\"> *</span>");
    }
    out.push_str("</span>");
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<XfaFieldKind>();
    assert_shared::<XfaField>();
    assert_shared::<XfaDocument>();
};

#[cfg(test)]
mod tests {
    use rupdf_core::CancelToken;
    use rupdf_display::{PageOptions, PagedDocument};

    use super::*;

    const SAMPLE_TEMPLATE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<template xmlns="http://www.xfa.org/schema/xfa-template/3.3/">
  <subform name="form1">
    <draw name="header"><value><text>Expense Claim Form</text></value></draw>
    <subform name="applicant">
      <field name="fullName" w="80mm" h="8mm">
        <caption><value><text>Full Name</text></value></caption>
        <ui><textEdit/></ui>
        <validate nullTest="error"/>
      </field>
      <field name="amount" w="40mm" h="8mm">
        <caption><value><text>Amount</text></value></caption>
        <ui><numericEdit/></ui>
        <value><float>0.00</float></value>
      </field>
      <field name="claimDate">
        <caption><value><text>Claim Date</text></value></caption>
        <ui><dateTimeEdit/></ui>
      </field>
      <field name="reimbursable">
        <caption><value><text>Reimbursable</text></value></caption>
        <ui><checkButton/></ui>
      </field>
      <field name="department">
        <caption><value><text>Department</text></value></caption>
        <ui><choiceList/></ui>
        <items>
          <text>Engineering</text>
          <text>Research</text>
          <text>Finance</text>
        </items>
      </field>
      <field name="formCode" access="readOnly">
        <caption><value><text>Form Code</text></value></caption>
        <ui><textEdit/></ui>
        <value><text>EXP-2026</text></value>
      </field>
      <field name="approvalSig">
        <caption><value><text>Approver Signature</text></value></caption>
        <ui><signature/></ui>
      </field>
    </subform>
  </subform>
</template>"#;

    const SAMPLE_DATASETS: &[u8] =
        br#"<xfa:datasets xmlns:xfa="http://www.xfa.org/schema/xfa-data/1.0/">
  <xfa:data>
    <form1>
      <applicant>
        <fullName>Ada Lovelace</fullName>
        <amount>425.50</amount>
        <claimDate>2026-12-26</claimDate>
        <reimbursable>1</reimbursable>
        <department>Research</department>
      </applicant>
    </form1>
  </xfa:data>
</xfa:datasets>"#;

    #[test]
    fn parses_xfa_template_binds_datasets_and_supports_filling() {
        let mut doc = XfaDocument::from_packets(SAMPLE_TEMPLATE, Some(SAMPLE_DATASETS))
            .expect("valid XFA packets");
        assert_eq!(doc.title(), Some("Expense Claim Form"));
        assert_eq!(doc.all_fields().len(), 7);
        assert_eq!(doc.value("form1.applicant.fullName"), Some("Ada Lovelace"));
        assert_eq!(doc.value("amount"), Some("425.50"));
        assert_eq!(doc.value("formCode"), Some("EXP-2026"));

        let dept = doc
            .field("form1.applicant.department")
            .expect("department field");
        assert_eq!(dept.kind, XfaFieldKind::ChoiceList);
        assert_eq!(dept.choices, ["Engineering", "Research", "Finance"]);
        assert!(
            doc.field("form1.applicant.fullName")
                .expect("fullName")
                .required
        );

        doc.set_value("form1.applicant.amount", "512.75")
            .expect("writable field updates");
        assert_eq!(doc.value("form1.applicant.amount"), Some("512.75"));

        let ro_err = doc
            .set_value("form1.applicant.formCode", "TAMPER")
            .expect_err("read-only field must fail");
        assert!(matches!(ro_err, ReflowError::Unsupported(_)));

        let exported = doc.export_datasets_xml();
        let reparsed = XfaDocument::from_packets(SAMPLE_TEMPLATE, Some(exported.as_bytes()))
            .expect("exported datasets XML round-trips");
        assert_eq!(reparsed.value("form1.applicant.amount"), Some("512.75"));
        assert_eq!(
            reparsed.value("form1.applicant.fullName"),
            Some("Ada Lovelace")
        );
        assert_eq!(reparsed.value("form1.applicant.reimbursable"), Some("1"));
    }

    #[test]
    fn renders_xfa_form_to_html_and_paginated_book() {
        let doc = XfaDocument::from_packets(SAMPLE_TEMPLATE, Some(SAMPLE_DATASETS))
            .expect("valid XFA packets");
        let html = doc.to_html();
        assert!(html.contains("Expense Claim Form"));
        assert!(html.contains("Ada Lovelace"));
        assert!(html.contains("[x]"));
        assert!(html.contains("Engineering, Research, Finance"));

        let book = doc.to_book(&OpenOptions::default());
        let pages = book
            .page_count(&CancelToken::new())
            .expect("XFA book paginates");
        assert!(pages >= 1);
        let list = book
            .display_list(0, &PageOptions::default())
            .expect("first page renders");
        assert!(!list.is_empty());
    }

    #[test]
    fn xfa_handles_area_excl_group_items_precedence_checkbutton_and_nested_extra_data() {
        let tpl = br#"<?xml version="1.0" encoding="UTF-8"?>
<template xmlns="http://www.xfa.org/schema/xfa-template/3.3/">
  <subform name="form1">
    <area name="layoutBox">
      <field name="agree">
        <caption><value><text>Agree</text></value></caption>
        <ui><checkButton/></ui>
        <items><text>X</text><text>0</text></items>
      </field>
      <field name="tier">
        <ui><choiceList/></ui>
        <items save="1"><text>S1</text><text>S2</text></items>
        <items><text>Standard</text><text>Priority</text></items>
      </field>
      <exclGroup name="payment">
        <caption><value><text>Payment</text></value></caption>
        <field name="optCard"><items><text>CARD</text></items></field>
        <field name="optWire"><items><text>WIRE</text></items></field>
      </exclGroup>
    </area>
    <subform name="row"><field name="item"><ui><textEdit/></ui></field></subform>
    <subform name="row"><field name="item"><ui><textEdit/></ui></field></subform>
  </subform>
</template>"#;

        let ds = br#"<xfa:datasets xmlns:xfa="http://www.xfa.org/schema/xfa-data/1.0/">
  <xfa:data>
    <form1>
      <agree>X</agree>
      <tier>Priority</tier>
      <payment>CARD</payment>
      <row><item>Alpha</item></row>
      <row><item>Beta</item></row>
    </form1>
    <meta>
      <audit><user>Alice</user><tag>t1</tag><tag>t2</tag></audit>
    </meta>
  </xfa:data>
</xfa:datasets>"#;

        let mut doc = XfaDocument::from_packets(tpl, Some(ds)).expect("parses XFA");
        // `<area>` is transparent: `agree` sits directly at `form1.agree`.
        assert_eq!(doc.value("form1.agree"), Some("X"));
        // Display `<items>` wins even when `<items save="1">` appears first.
        assert_eq!(
            doc.field("form1.tier").expect("tier").choices,
            ["Standard", "Priority"]
        );
        // `<exclGroup>` is editable `RadioGroup`.
        let pay = doc.field("form1.payment").expect("payment");
        assert_eq!(pay.kind, XfaFieldKind::RadioGroup);
        assert_eq!(pay.choices, ["CARD", "WIRE"]);
        assert_eq!(pay.value.as_deref(), Some("CARD"));
        doc.set_value("form1.payment", "WIRE")
            .expect("RadioGroup is editable");
        assert_eq!(doc.value("form1.payment"), Some("WIRE"));

        // Repeated siblings preserved without overwriting.
        assert_eq!(doc.value("form1.row[0].item"), Some("Alpha"));
        assert_eq!(doc.value("form1.row[1].item"), Some("Beta"));

        // CheckButton matches custom `choices.first()` ("X").
        let html = doc.to_html();
        assert!(
            html.contains("[x]"),
            "custom CheckButton on-value 'X': {html}"
        );
        assert!(html.contains("(x) WIRE"), "selected radio option: {html}");

        // Exported XML omits `<layoutBox>` and preserves nested `<meta><audit>...` + repeated tags.
        let exported = doc.export_datasets_xml();
        assert!(
            !exported.contains("layoutBox"),
            "area wrapper leaked: {exported}"
        );
        assert!(
            exported.contains(
                "<meta><audit><tag>t1</tag><tag>t2</tag><user>Alice</user></audit></meta>"
            ),
            "nested extra_data lost hierarchy: {exported}"
        );
        let roundtrip =
            XfaDocument::from_packets(tpl, Some(exported.as_bytes())).expect("round-trip XFA");
        assert_eq!(roundtrip.value("form1.payment"), Some("WIRE"));
        assert_eq!(roundtrip.value("form1.row[0].item"), Some("Alpha"));
        assert_eq!(roundtrip.value("form1.row[1].item"), Some("Beta"));
    }
}
