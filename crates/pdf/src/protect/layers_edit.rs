//! Optional content (`OCG`) layer lifecycle editing and missing-font embedding / replacement
//! (ISO 32000-2, clauses 8.11 and 9.6 to 9.9).
//!
//! - Layer editing: [`create_layer`], [`rename_layer`], [`set_layer_default_visibility`],
//!   [`assign_page_content_to_layer`], and [`delete_layer`].
//! - Font embedding & replacement: [`embed_missing_fonts`] and [`replace_font`].

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use rupdf_codec::encode_flate;
use rupdf_core::Rect;
use rupdf_font::encoding::{BaseEncoding, Encoding};
use rupdf_font::{
    FallbackQuery, Font, FontFormat, FontLibrary, GlyphId, WritingMode, standard_font_name,
};

use super::{ProtectError, read};
use crate::content::{Operation, OperationParser, Properties, write_operations};
use crate::syntax::{Dict, Edit, File, Name, ObjRef, Object, PdfString, Stream};

const FLATE_LEVEL: u8 = 6;
const MAX_XOBJECT_DEPTH: usize = 16;

/// Initial visibility state of an optional content group (`OCG`) in the default `/D`
/// configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LayerDefaultVisibility {
    /// Layer starts visible (`/D /ON`).
    #[default]
    On,
    /// Layer starts hidden (`/D /OFF`).
    Off,
}

/// Whether users are permitted to toggle a layer in viewer UIs (`/D /Locked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum LayerLockPolicy {
    /// Users may toggle the layer freely.
    #[default]
    Unlocked,
    /// Layer is listed in `/D /Locked`.
    Locked,
}

/// Specification for creating a new optional content group (`OCG`) via [`create_layer`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LayerSpec {
    /// User-visible layer name (`/Name`).
    pub name: String,
    /// Initial visibility in the default configuration (`/D /ON` or `/D /OFF`).
    pub default_visibility: LayerDefaultVisibility,
    /// Optional `/Intent` names (for example `["View", "Design"]`). Empty defaults to `View`.
    pub intents: Vec<String>,
    /// Whether the layer is locked against user toggling in `/D /Locked`.
    pub lock: LayerLockPolicy,
}

impl LayerSpec {
    /// Creates a visible, unlocked layer specification named `name`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            default_visibility: LayerDefaultVisibility::On,
            intents: Vec::new(),
            lock: LayerLockPolicy::Unlocked,
        }
    }

    /// Sets the initial visibility in the default configuration.
    #[must_use]
    pub const fn with_visibility(mut self, visibility: LayerDefaultVisibility) -> Self {
        self.default_visibility = visibility;
        self
    }

    /// Sets explicit `/Intent` names for this layer.
    #[must_use]
    pub fn with_intents(mut self, intents: impl IntoIterator<Item = String>) -> Self {
        self.intents = intents.into_iter().collect();
        self
    }

    /// Sets whether this layer is locked in `/D /Locked`.
    #[must_use]
    pub const fn with_lock(mut self, lock: LayerLockPolicy) -> Self {
        self.lock = lock;
        self
    }
}

/// How [`delete_layer`] handles page content marked with the deleted layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum DeleteLayerMode {
    /// Keep the painted content on the page and remove only the `/OC ... BDC` / `EMC` wrapper.
    #[default]
    KeepContent,
    /// Remove both the `/OC ... BDC` / `EMC` markers and all content painted inside them.
    RemoveContent,
}

/// Summary returned by [`embed_missing_fonts`] and [`replace_font`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct FontEmbedReport {
    /// Number of candidate font dictionaries inspected.
    pub fonts_inspected: usize,
    /// Number of previously unembedded fonts that were embedded.
    pub fonts_embedded: usize,
    /// Number of fonts whose face was replaced.
    pub fonts_replaced: usize,
    /// `/BaseFont` names successfully embedded or replaced.
    pub embedded_names: Vec<String>,
    /// Unembedded `/BaseFont` names that could not be resolved from the [`FontLibrary`].
    pub missing_names: Vec<String>,
}

/// Creates a new optional content group (`/Type /OCG`) and registers it in
/// `/Catalog /OCProperties /OCGs`, `/D /Order`, and `/D /ON` or `/D /OFF`.
///
/// # Errors
///
/// Returns [`ProtectError::InvalidInput`] if `spec.name` is empty or blank.
pub fn create_layer(file: &File, spec: &LayerSpec) -> Result<(File, ObjRef), ProtectError> {
    if spec.name.trim().is_empty() {
        return Err(ProtectError::InvalidInput("layer name cannot be empty"));
    }
    let mut edit = Edit::new(file);

    let mut ocg = Dict::new();
    ocg.set("Type", Object::name("OCG"));
    ocg.set("Name", PdfString::from_text(&spec.name));
    match spec.intents.as_slice() {
        [] => {}
        [single] => ocg.set("Intent", Object::name(single)),
        many => {
            let items: Vec<Object> = many.iter().map(Object::name).collect();
            ocg.set("Intent", items);
        }
    }
    let layer_ref = edit.add(ocg);

    update_oc_properties(&mut edit, |snap, oc_props, default_cfg| {
        let mut ocgs = read::array(snap, oc_props, "OCGs");
        if !contains_ref(&ocgs, layer_ref) {
            ocgs.push(Object::Reference(layer_ref));
        }
        oc_props.set("OCGs", ocgs);

        if !default_cfg.contains_key("BaseState") {
            default_cfg.set("BaseState", Object::name("ON"));
        }
        let mut order = read::array(snap, default_cfg, "Order");
        if !contains_ref(&order, layer_ref) {
            order.push(Object::Reference(layer_ref));
        }
        default_cfg.set("Order", order);

        set_visibility_in_config(snap, default_cfg, layer_ref, spec.default_visibility);

        if spec.lock == LayerLockPolicy::Locked {
            let mut locked = read::array(snap, default_cfg, "Locked");
            if !contains_ref(&locked, layer_ref) {
                locked.push(Object::Reference(layer_ref));
            }
            default_cfg.set("Locked", locked);
        }
    });

    Ok((edit.commit(), layer_ref))
}

/// Renames an existing optional content group (`OCG`).
///
/// # Errors
///
/// Returns [`ProtectError::InvalidInput`] if `new_name` is empty, or [`ProtectError::NotFound`]
/// if `layer_id` is not an `OCG` in `file`.
pub fn rename_layer(file: &File, layer_id: ObjRef, new_name: &str) -> Result<File, ProtectError> {
    if new_name.trim().is_empty() {
        return Err(ProtectError::InvalidInput("new layer name cannot be empty"));
    }
    ensure_ocg_exists(file, layer_id)?;
    let mut edit = Edit::new(file);
    edit.update_dict(layer_id, |dict| {
        dict.set("Name", PdfString::from_text(new_name));
    })?;
    Ok(edit.commit())
}

/// Sets the default visibility (`/D /ON` or `/D /OFF`) of an existing optional content group.
///
/// # Errors
///
/// Returns [`ProtectError::NotFound`] if `layer_id` is not an `OCG` in `file`.
pub fn set_layer_default_visibility(
    file: &File,
    layer_id: ObjRef,
    visibility: LayerDefaultVisibility,
) -> Result<File, ProtectError> {
    ensure_ocg_exists(file, layer_id)?;
    let mut edit = Edit::new(file);
    update_oc_properties(&mut edit, |snap, oc_props, default_cfg| {
        let mut ocgs = read::array(snap, oc_props, "OCGs");
        if !contains_ref(&ocgs, layer_id) {
            ocgs.push(Object::Reference(layer_id));
            oc_props.set("OCGs", ocgs);
        }
        if !default_cfg.contains_key("BaseState") {
            default_cfg.set("BaseState", Object::name("ON"));
        }
        set_visibility_in_config(snap, default_cfg, layer_id, visibility);
    });
    Ok(edit.commit())
}

/// Wraps the entire content stream of 0-based `page_index` in
/// `/OC /<oc_resource_name> BDC ... EMC` and registers `/<oc_resource_name>` -> `layer_id` in the
/// page's `/Resources /Properties` dictionary.
///
/// # Errors
///
/// Returns [`ProtectError::InvalidInput`] if `oc_resource_name` is empty,
/// [`ProtectError::NotFound`] if `layer_id` is not an `OCG`, or [`ProtectError::Syntax`] if
/// `page_index` is out of range.
pub fn assign_page_content_to_layer(
    file: &File,
    page_index: usize,
    layer_id: ObjRef,
    oc_resource_name: &str,
) -> Result<File, ProtectError> {
    if oc_resource_name.trim().is_empty() {
        return Err(ProtectError::InvalidInput(
            "OC resource name cannot be empty",
        ));
    }
    ensure_ocg_exists(file, layer_id)?;

    let page = file.page(page_index)?;
    let Some(page_id) = page.id() else {
        return Err(ProtectError::Unsupported(
            "assigning layer on a page stored inline in the page tree",
        ));
    };
    let existing_content = read::page_content(file, &page)?;

    let mut edit = Edit::new(file);
    let mut resources = Dict::clone(&read::page_resources(file, &page));
    let mut properties = read::dict(file, &resources, "Properties");
    let chosen_name = pick_free_property_name(&properties, oc_resource_name, layer_id);
    properties.set(&chosen_name, layer_id);
    resources.set("Properties", properties);

    let begin_op = Operation::BeginMarked {
        tag: Name::new("OC"),
        properties: Some(Properties::Named(Name::new(&chosen_name))),
    };
    let mut wrapped = Vec::with_capacity(existing_content.len() + chosen_name.len() + 24);
    begin_op.write(&mut wrapped);
    wrapped.extend_from_slice(&existing_content);
    if !wrapped.ends_with(b"\n") {
        wrapped.push(b'\n');
    }
    Operation::EndMarked.write(&mut wrapped);

    let content_ref = edit.add(pack_stream(Dict::new(), wrapped));

    edit.update_dict(page_id, |dict| {
        dict.set("Contents", content_ref);
        dict.set("Resources", resources);
    })?;

    Ok(edit.commit())
}

fn pick_free_property_name(properties: &Dict, requested: &str, layer_id: ObjRef) -> String {
    match properties.get(requested) {
        None => requested.to_owned(),
        Some(existing) if is_ref(existing, layer_id) => requested.to_owned(),
        Some(_) => {
            for suffix in 1_usize.. {
                let candidate = format!("{requested}_{suffix}");
                match properties.get(&candidate) {
                    None => return candidate,
                    Some(existing) if is_ref(existing, layer_id) => return candidate,
                    Some(_) => {}
                }
            }
            requested.to_owned()
        }
    }
}

/// Deletes an optional content group (`OCG`) from the document, either keeping or removing the
/// page content marked with that layer according to `mode`.
///
/// # Errors
///
/// Returns [`ProtectError::NotFound`] if `layer_id` does not exist in `file`.
pub fn delete_layer(
    file: &File,
    layer_id: ObjRef,
    mode: DeleteLayerMode,
) -> Result<File, ProtectError> {
    ensure_ocg_exists(file, layer_id)?;
    let mut edit = Edit::new(file);
    let max_depth = file.limits().max_depth;
    let mut visited_forms: HashSet<u32> = HashSet::new();

    for page_index in 0..file.page_count() {
        let snap = edit.file().clone();
        let page = snap.page(page_index)?;
        let Some(page_id) = page.id() else {
            continue;
        };
        let resources = read::page_resources(&snap, &page);
        let content = read::page_content(&snap, &page)?;

        let (new_content, updated_res) = clean_stream_and_resources_for_deleted_layer(
            &mut edit,
            &resources,
            &content,
            layer_id,
            mode,
            max_depth,
            &mut visited_forms,
            0,
        )?;
        let page_changed = new_content.is_some() || updated_res.is_some();
        let new_content_ref = new_content.map(|bytes| edit.add(pack_stream(Dict::new(), bytes)));

        // Clean `/OC` on page annotations directly referencing `layer_id` or multi-layer `/OCMD`,
        // and clean `/OC` inside every kept annotation's `/AP` appearance streams.
        let snap = edit.file().clone();
        let page = snap.page(page_index)?;
        let fallback_page_res = read::page_resources(&snap, &page);
        let annots = read::array(&snap, page.dict(), "Annots");
        let mut annots_changed = false;
        let mut kept_annots = Vec::with_capacity(annots.len());
        for item in annots {
            let resolved = snap.resolve(&item);
            let oc_action = resolved
                .as_dict()
                .and_then(|d| d.get("OC"))
                .map(|oc| classify_oc_for_delete(&snap, oc, layer_id, mode));
            let mut kept_item = match oc_action {
                Some(OcDeleteAction::RemoveContent) => {
                    annots_changed = true;
                    continue;
                }
                Some(OcDeleteAction::StripOc) => {
                    annots_changed = true;
                    if let Some(aref) = item.as_reference() {
                        edit.update_dict(aref, |d| {
                            d.remove("OC");
                        })?;
                        item
                    } else if let Some(mut d) = resolved.as_dict().cloned() {
                        d.remove("OC");
                        d.into()
                    } else {
                        item
                    }
                }
                Some(OcDeleteAction::RewriteOcmd(new_ocmd)) => {
                    annots_changed = true;
                    if let Some(aref) = item.as_reference() {
                        let oc_ref = resolved
                            .as_dict()
                            .and_then(|d| d.get("OC"))
                            .and_then(Object::as_reference);
                        match oc_ref {
                            Some(oid) => edit.set(oid, new_ocmd),
                            None => edit.update_dict(aref, |d| d.set("OC", new_ocmd))?,
                        }
                        item
                    } else if let Some(mut d) = resolved.as_dict().cloned() {
                        d.set("OC", new_ocmd);
                        d.into()
                    } else {
                        item
                    }
                }
                Some(OcDeleteAction::Unchanged) | None => item,
            };

            if let Some(adict) = resolved.as_dict()
                && let Some(ap_dict) = snap.get(adict, "AP").as_dict().cloned()
            {
                let ap_changed = clean_appearance_dict_for_deleted_layer(
                    &mut edit,
                    &ap_dict,
                    &fallback_page_res,
                    layer_id,
                    mode,
                    max_depth,
                    &mut visited_forms,
                )?;
                if let Some(updated_ap) = ap_changed {
                    if let Some(aref) = kept_item.as_reference() {
                        edit.update_dict(aref, |d| d.set("AP", updated_ap))?;
                    } else if let Object::Dict(mut d) = kept_item {
                        Arc::make_mut(&mut d).set("AP", updated_ap);
                        kept_item = Object::Dict(d);
                        annots_changed = true;
                    }
                }
            }
            kept_annots.push(kept_item);
        }

        if page_changed || annots_changed {
            edit.update_dict(page_id, |dict| {
                if let Some(cref) = new_content_ref {
                    dict.set("Contents", cref);
                }
                if let Some(res) = updated_res {
                    dict.set("Resources", res);
                }
                if annots_changed {
                    if kept_annots.is_empty() {
                        dict.remove("Annots");
                    } else {
                        dict.set("Annots", kept_annots);
                    }
                }
            })?;
        }
    }

    // Remove layer from `/Catalog /OCProperties`.
    let snap = edit.file().clone();
    let root = snap.root();
    if let Some(mut oc_props) = snap.get(&root, "OCProperties").as_dict().cloned() {
        let mut ocgs = read::array(&snap, &oc_props, "OCGs");
        ocgs.retain(|item| !is_ref(item, layer_id));
        if ocgs.is_empty() {
            edit.update_root(|catalog| {
                catalog.remove("OCProperties");
            });
        } else {
            oc_props.set("OCGs", ocgs);
            if let Some(mut d_cfg) = snap.get(&oc_props, "D").as_dict().cloned() {
                strip_layer_from_config(&snap, &mut d_cfg, layer_id);
                if let Some(d_ref) = oc_props.get("D").and_then(Object::as_reference)
                    && snap.object(d_ref).as_dict().is_some()
                {
                    edit.set(d_ref, d_cfg);
                } else {
                    oc_props.set("D", d_cfg);
                }
            }
            let configs = read::array(&snap, &oc_props, "Configs");
            if !configs.is_empty() {
                let mut new_configs = Vec::with_capacity(configs.len());
                for cfg_item in configs {
                    if let Some(cfg_ref) = cfg_item.as_reference()
                        && let Some(mut cfg_dict) = snap.object(cfg_ref).as_dict().cloned()
                    {
                        strip_layer_from_config(&snap, &mut cfg_dict, layer_id);
                        edit.set(cfg_ref, cfg_dict);
                        new_configs.push(cfg_item);
                    } else if let Some(mut cfg_dict) = snap.resolve(&cfg_item).as_dict().cloned() {
                        strip_layer_from_config(&snap, &mut cfg_dict, layer_id);
                        new_configs.push(cfg_dict.into());
                    }
                }
                oc_props.set("Configs", new_configs);
            }

            if let Some(ocp_ref) = root.get("OCProperties").and_then(Object::as_reference)
                && snap.object(ocp_ref).as_dict().is_some()
            {
                edit.set(ocp_ref, oc_props);
            } else {
                edit.update_root(|catalog| {
                    catalog.set("OCProperties", oc_props);
                });
            }
        }
    }

    edit.delete(layer_id);
    Ok(edit.commit())
}

/// Finds unembedded Simple and Standard 14 fonts across all pages (and form `XObject`s), resolves
/// matching `TrueType` / `OpenType` programs from `fonts`, and embeds them with complete
/// `/FontDescriptor` metrics and `/Widths`.
///
/// # Errors
///
/// Returns [`ProtectError`] if reading pages or writing embedded objects fails.
pub fn embed_missing_fonts(
    file: &File,
    fonts: &FontLibrary,
) -> Result<(File, FontEmbedReport), ProtectError> {
    let (candidates, skipped_cid_names) = collect_simple_fonts(file)?;
    let mut edit = Edit::new(file);
    let mut report = FontEmbedReport::default();
    for cid_name in skipped_cid_names {
        if !report.missing_names.contains(&cid_name) {
            report.missing_names.push(cid_name);
        }
    }
    let mut stream_cache: HashMap<u64, (ObjRef, FontFormat)> = HashMap::new();

    for target in candidates {
        let font_dict = target.resolve_dict(file);
        if is_font_embedded(file, &font_dict) {
            continue;
        }
        report.fonts_inspected += 1;
        let base_font = read::name(file, &font_dict, "BaseFont").unwrap_or_default();
        if base_font.is_empty() {
            continue;
        }
        let query = query_from_font_dict(file, &font_dict, &base_font);
        let resolved = fonts
            .find(&base_font, &query)
            .or_else(|| standard_font_name(&base_font).and_then(|std| fonts.standard14(std)))
            .filter(|font| font.to_bytes().is_some());

        let Some(font) = resolved else {
            if !report.missing_names.contains(&base_font) {
                report.missing_names.push(base_font);
            }
            continue;
        };

        let updated = build_embedded_simple_font(
            file,
            &mut edit,
            &font_dict,
            &font,
            &base_font,
            &mut stream_cache,
        )?;
        target.apply(&mut edit, updated)?;

        report.fonts_embedded += 1;
        report.embedded_names.push(base_font);
    }

    Ok((edit.commit(), report))
}

/// Replaces every font matching `target_font_name` across the document with the embedded
/// `replacement` font program, updating `/BaseFont`, `/FontDescriptor`, and `/Widths`.
///
/// Matches either the exact `/BaseFont` name or the name after stripping a 6-letter `ABCDEF+`
/// subset prefix.
///
/// # Errors
///
/// Returns [`ProtectError::InvalidInput`] if `target_font_name` is empty, or
/// [`ProtectError::Unsupported`] if `replacement` does not expose raw embeddable font bytes.
pub fn replace_font(
    file: &File,
    target_font_name: &str,
    replacement: &Font,
) -> Result<(File, FontEmbedReport), ProtectError> {
    if target_font_name.trim().is_empty() {
        return Err(ProtectError::InvalidInput(
            "target font name cannot be empty",
        ));
    }
    if replacement.to_bytes().is_none() {
        return Err(ProtectError::Unsupported(
            "replacement font format does not expose embeddable bytes",
        ));
    }

    let wanted = strip_subset_prefix(target_font_name);
    let (candidates, _) = collect_simple_fonts(file)?;
    let mut edit = Edit::new(file);
    let mut report = FontEmbedReport::default();
    let mut stream_cache: HashMap<u64, (ObjRef, FontFormat)> = HashMap::new();
    let new_base = sanitize_ps_name(replacement.name());

    for target in candidates {
        let font_dict = target.resolve_dict(file);
        let base_font = read::name(file, &font_dict, "BaseFont").unwrap_or_default();
        if base_font.is_empty() {
            continue;
        }
        report.fonts_inspected += 1;
        if base_font != target_font_name && strip_subset_prefix(&base_font) != wanted {
            continue;
        }
        let was_unembedded = !is_font_embedded(file, &font_dict);
        let updated = build_embedded_simple_font(
            file,
            &mut edit,
            &font_dict,
            replacement,
            &new_base,
            &mut stream_cache,
        )?;
        target.apply(&mut edit, updated)?;

        report.fonts_replaced += 1;
        if was_unembedded {
            report.fonts_embedded += 1;
        }
        report.embedded_names.push(new_base.clone());
    }

    Ok((edit.commit(), report))
}

fn ensure_ocg_exists(file: &File, layer_id: ObjRef) -> Result<(), ProtectError> {
    let obj = file.object(layer_id);
    if obj.as_dict().is_some_and(|d| d.is_type("OCG")) {
        return Ok(());
    }
    let root = file.root();
    if let Some(ocp) = file.get(&root, "OCProperties").as_dict() {
        let ocgs = read::array(file, ocp, "OCGs");
        if contains_ref(&ocgs, layer_id) && obj.as_dict().is_some() {
            return Ok(());
        }
    }
    Err(ProtectError::NotFound(format!("OCG layer {layer_id}")))
}

fn is_ref(obj: &Object, target: ObjRef) -> bool {
    obj.as_reference()
        .is_some_and(|r| r.number == target.number)
}

fn contains_ref(items: &[Object], target: ObjRef) -> bool {
    items.iter().any(|item| is_ref(item, target))
}

fn update_oc_properties(edit: &mut Edit, mutate: impl FnOnce(&File, &mut Dict, &mut Dict)) {
    let snap = edit.file().clone();
    let root = snap.root();
    let ocp_ref = root.get("OCProperties").and_then(Object::as_reference);
    let mut oc_props = snap
        .get(&root, "OCProperties")
        .as_dict()
        .cloned()
        .unwrap_or_default();
    let d_ref = oc_props.get("D").and_then(Object::as_reference);
    let mut default_cfg = snap
        .get(&oc_props, "D")
        .as_dict()
        .cloned()
        .unwrap_or_default();

    mutate(&snap, &mut oc_props, &mut default_cfg);

    if let Some(d_id) = d_ref
        && snap.object(d_id).as_dict().is_some()
    {
        edit.set(d_id, default_cfg);
    } else {
        oc_props.set("D", default_cfg);
    }

    if let Some(ocp_id) = ocp_ref
        && snap.object(ocp_id).as_dict().is_some()
    {
        edit.set(ocp_id, oc_props);
    } else {
        edit.update_root(|catalog| {
            catalog.set("OCProperties", oc_props);
        });
    }
}

fn set_visibility_in_config(
    snap: &File,
    cfg: &mut Dict,
    layer_id: ObjRef,
    visibility: LayerDefaultVisibility,
) {
    let mut on_list = read::array(snap, cfg, "ON");
    let mut off_list = read::array(snap, cfg, "OFF");
    on_list.retain(|item| !is_ref(item, layer_id));
    off_list.retain(|item| !is_ref(item, layer_id));
    match visibility {
        LayerDefaultVisibility::On => on_list.push(Object::Reference(layer_id)),
        LayerDefaultVisibility::Off => off_list.push(Object::Reference(layer_id)),
    }
    if on_list.is_empty() {
        cfg.remove("ON");
    } else {
        cfg.set("ON", on_list);
    }
    if off_list.is_empty() {
        cfg.remove("OFF");
    } else {
        cfg.set("OFF", off_list);
    }
}

fn strip_layer_from_config(snap: &File, cfg: &mut Dict, layer_id: ObjRef) {
    for key in ["ON", "OFF", "Locked"] {
        let mut items = read::array(snap, cfg, key);
        if !items.is_empty() {
            items.retain(|item| !is_ref(item, layer_id));
            if items.is_empty() {
                cfg.remove(key);
            } else {
                cfg.set(key, items);
            }
        }
    }

    let order = read::array(snap, cfg, "Order");
    if !order.is_empty() {
        let cleaned = filter_order_tree(snap, &order, layer_id, 0);
        if cleaned.is_empty() {
            cfg.remove("Order");
        } else {
            cfg.set("Order", cleaned);
        }
    }

    let rb_groups = read::array(snap, cfg, "RBGroups");
    if !rb_groups.is_empty() {
        let mut kept_groups = Vec::new();
        for group in rb_groups {
            if let Some(items) = snap.resolve(&group).as_array() {
                let filtered: Vec<Object> = items
                    .iter()
                    .filter(|item| !is_ref(item, layer_id))
                    .cloned()
                    .collect();
                if filtered.len() >= 2 {
                    kept_groups.push(Object::from(filtered));
                }
            }
        }
        if kept_groups.is_empty() {
            cfg.remove("RBGroups");
        } else {
            cfg.set("RBGroups", kept_groups);
        }
    }

    let rules = read::array(snap, cfg, "AS");
    if !rules.is_empty() {
        let mut kept_rules = Vec::new();
        for rule in rules {
            if let Some(mut rdict) = snap.resolve(&rule).as_dict().cloned() {
                let mut ocgs = read::array(snap, &rdict, "OCGs");
                ocgs.retain(|item| !is_ref(item, layer_id));
                if !ocgs.is_empty() {
                    rdict.set("OCGs", ocgs);
                    kept_rules.push(Object::from(rdict));
                }
            }
        }
        if kept_rules.is_empty() {
            cfg.remove("AS");
        } else {
            cfg.set("AS", kept_rules);
        }
    }
}

fn filter_order_tree(snap: &File, items: &[Object], layer_id: ObjRef, depth: usize) -> Vec<Object> {
    if depth > 32 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if is_ref(item, layer_id) {
            continue;
        }
        let resolved = snap.resolve(item);
        if let Some(sub) = resolved.as_array() {
            let filtered = filter_order_tree(snap, sub, layer_id, depth + 1);
            if !filtered.is_empty() {
                out.push(Object::from(filtered));
            }
        } else {
            out.push(item.clone());
        }
    }
    out
}

enum OcDeleteAction {
    Unchanged,
    RemoveContent,
    StripOc,
    RewriteOcmd(Dict),
}

enum VeSimplified {
    AlwaysTrue,
    AlwaysFalse,
    Expr(Object),
}

fn simplify_ve_for_deleted_layer(
    file: &File,
    obj: &Object,
    target: ObjRef,
    deleted_value: bool,
    depth: usize,
) -> VeSimplified {
    if depth > 16 {
        return VeSimplified::Expr(obj.clone());
    }
    if is_ref(obj, target) {
        return if deleted_value {
            VeSimplified::AlwaysTrue
        } else {
            VeSimplified::AlwaysFalse
        };
    }
    let resolved = file.resolve(obj);
    let Some(arr) = resolved.as_array() else {
        return VeSimplified::Expr(obj.clone());
    };
    let Some(op_name) = arr.first().and_then(|o| file.resolve(o).as_name().cloned()) else {
        return VeSimplified::Expr(obj.clone());
    };
    match op_name.as_bytes() {
        b"Not" => match arr.get(1) {
            Some(arg) => {
                match simplify_ve_for_deleted_layer(file, arg, target, deleted_value, depth + 1) {
                    VeSimplified::AlwaysTrue => VeSimplified::AlwaysFalse,
                    VeSimplified::AlwaysFalse => VeSimplified::AlwaysTrue,
                    VeSimplified::Expr(sub) => {
                        VeSimplified::Expr(Object::from(vec![Object::Name(op_name), sub]))
                    }
                }
            }
            None => VeSimplified::AlwaysTrue,
        },
        b"And" => {
            let mut kept = Vec::new();
            for item in arr.iter().skip(1) {
                match simplify_ve_for_deleted_layer(file, item, target, deleted_value, depth + 1) {
                    VeSimplified::AlwaysFalse => return VeSimplified::AlwaysFalse,
                    VeSimplified::AlwaysTrue => {}
                    VeSimplified::Expr(sub) => kept.push(sub),
                }
            }
            if kept.is_empty() {
                VeSimplified::AlwaysTrue
            } else {
                let mut out = Vec::with_capacity(kept.len() + 1);
                out.push(Object::Name(op_name));
                out.extend(kept);
                VeSimplified::Expr(Object::from(out))
            }
        }
        b"Or" => {
            let mut kept = Vec::new();
            for item in arr.iter().skip(1) {
                match simplify_ve_for_deleted_layer(file, item, target, deleted_value, depth + 1) {
                    VeSimplified::AlwaysTrue => return VeSimplified::AlwaysTrue,
                    VeSimplified::AlwaysFalse => {}
                    VeSimplified::Expr(sub) => kept.push(sub),
                }
            }
            if kept.is_empty() {
                VeSimplified::AlwaysFalse
            } else {
                let mut out = Vec::with_capacity(kept.len() + 1);
                out.push(Object::Name(op_name));
                out.extend(kept);
                VeSimplified::Expr(Object::from(out))
            }
        }
        _ => VeSimplified::Expr(obj.clone()),
    }
}

fn classify_oc_for_delete(
    file: &File,
    value: &Object,
    layer_id: ObjRef,
    mode: DeleteLayerMode,
) -> OcDeleteAction {
    if is_ref(value, layer_id) {
        return match mode {
            DeleteLayerMode::RemoveContent => OcDeleteAction::RemoveContent,
            DeleteLayerMode::KeepContent => OcDeleteAction::StripOc,
        };
    }
    let resolved = file.resolve(value);
    let Some(dict) = resolved.as_dict() else {
        return OcDeleteAction::Unchanged;
    };
    if !dict.is_type("OCMD") {
        return OcDeleteAction::Unchanged;
    }

    // Per ISO 32000-1 §8.11.2.2, `/VE` takes precedence over `/OCGs` and `/P` when present.
    if let Some(ve) = dict.get("VE") {
        if !object_mentions_ref(file, ve, layer_id, 0) {
            return OcDeleteAction::Unchanged;
        }
        let mut new_ocmd = Dict::clone(dict);
        // Clean `/OCGs` too so no dangling reference to `layer_id` remains on the OCMD.
        if let Some(ocgs_val) = dict.get("OCGs") {
            if is_ref(ocgs_val, layer_id) {
                new_ocmd.remove("OCGs");
            } else if let Some(arr) = file.resolve(ocgs_val).as_array() {
                let kept: Vec<Object> = arr
                    .iter()
                    .filter(|item| !is_ref(item, layer_id))
                    .cloned()
                    .collect();
                if kept.is_empty() {
                    new_ocmd.remove("OCGs");
                } else {
                    new_ocmd.set("OCGs", kept);
                }
            }
        }

        return match mode {
            DeleteLayerMode::RemoveContent => {
                // Evaluate `/VE` with deleted `layer_id = false`.
                match simplify_ve_for_deleted_layer(file, ve, layer_id, false, 0) {
                    VeSimplified::AlwaysFalse => OcDeleteAction::RemoveContent,
                    VeSimplified::AlwaysTrue => OcDeleteAction::StripOc,
                    VeSimplified::Expr(new_ve) => {
                        new_ocmd.set("VE", new_ve);
                        OcDeleteAction::RewriteOcmd(new_ocmd)
                    }
                }
            }
            DeleteLayerMode::KeepContent => {
                match simplify_ve_for_deleted_layer(file, ve, layer_id, true, 0) {
                    VeSimplified::AlwaysTrue | VeSimplified::AlwaysFalse => OcDeleteAction::StripOc,
                    VeSimplified::Expr(new_ve) => {
                        new_ocmd.set("VE", new_ve);
                        OcDeleteAction::RewriteOcmd(new_ocmd)
                    }
                }
            }
        };
    }

    let policy = read::name(file, dict, "P").unwrap_or_else(|| "AnyOn".to_owned());
    let mut references_layer = false;
    let mut new_ocmd = Dict::clone(dict);

    if let Some(ocgs_val) = dict.get("OCGs") {
        if is_ref(ocgs_val, layer_id) {
            references_layer = true;
            new_ocmd.remove("OCGs");
        } else if let Some(arr) = file.resolve(ocgs_val).as_array()
            && arr.iter().any(|item| is_ref(item, layer_id))
        {
            references_layer = true;
            let kept: Vec<Object> = arr
                .iter()
                .filter(|item| !is_ref(item, layer_id))
                .cloned()
                .collect();
            if kept.is_empty() {
                new_ocmd.remove("OCGs");
            } else {
                new_ocmd.set("OCGs", kept);
            }
        }
    }

    if !references_layer {
        return OcDeleteAction::Unchanged;
    }

    let has_remaining_ocgs = new_ocmd.contains_key("OCGs");
    match mode {
        DeleteLayerMode::RemoveContent => match policy.as_str() {
            "AllOff" => {
                if has_remaining_ocgs {
                    OcDeleteAction::RewriteOcmd(new_ocmd)
                } else {
                    OcDeleteAction::StripOc
                }
            }
            "AnyOff" => OcDeleteAction::StripOc,
            "AllOn" => OcDeleteAction::RemoveContent,
            _ => {
                // AnyOn (default): if no other layers remain, content becomes invisible -> remove.
                if !has_remaining_ocgs {
                    OcDeleteAction::RemoveContent
                } else {
                    OcDeleteAction::RewriteOcmd(new_ocmd)
                }
            }
        },
        DeleteLayerMode::KeepContent => {
            if !has_remaining_ocgs {
                OcDeleteAction::StripOc
            } else {
                OcDeleteAction::RewriteOcmd(new_ocmd)
            }
        }
    }
}

fn object_mentions_ref(file: &File, obj: &Object, target: ObjRef, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    if is_ref(obj, target) {
        return true;
    }
    if let Some(arr) = file.resolve(obj).as_array() {
        return arr
            .iter()
            .any(|item| object_mentions_ref(file, item, target, depth + 1));
    }
    false
}

fn clean_appearance_stream_for_deleted_layer(
    edit: &mut Edit,
    entry: &Object,
    fallback_res: &Dict,
    layer_id: ObjRef,
    mode: DeleteLayerMode,
    max_depth: usize,
    visited_forms: &mut HashSet<u32>,
) -> Result<Option<Object>, ProtectError> {
    let cur_snap = edit.file().clone();
    let Object::Stream(stream) = cur_snap.resolve(entry) else {
        return Ok(None);
    };
    let mut dict_copy = stream.dict.clone();
    let mut dict_modified = false;
    if let Some(oc_entry) = stream.dict.get("OC") {
        match classify_oc_for_delete(&cur_snap, oc_entry, layer_id, mode) {
            OcDeleteAction::Unchanged => {}
            OcDeleteAction::RemoveContent => {
                dict_copy.remove("OC");
                let empty_stream = Stream::new(dict_copy, Vec::new());
                return match entry.as_reference() {
                    Some(sref) => {
                        edit.set(sref, empty_stream);
                        Ok(None)
                    }
                    None => Ok(Some(edit.add(empty_stream).into())),
                };
            }
            OcDeleteAction::StripOc => {
                dict_copy.remove("OC");
                dict_modified = true;
            }
            OcDeleteAction::RewriteOcmd(new_ocmd) => {
                if let Some(ocmd_ref) = oc_entry.as_reference() {
                    edit.set(ocmd_ref, new_ocmd);
                } else {
                    dict_copy.set("OC", new_ocmd);
                    dict_modified = true;
                }
            }
        }
    }

    let can_visit = entry
        .as_reference()
        .is_none_or(|id| visited_forms.insert(id.number));
    let (new_bytes, new_res) = if can_visit {
        let own_res = match cur_snap.get(&stream.dict, "Resources") {
            Object::Dict(d) => Dict::clone(&d),
            _ => fallback_res.clone(),
        };
        let form_bytes = cur_snap.stream_bytes(&stream).data;
        clean_stream_and_resources_for_deleted_layer(
            edit,
            &own_res,
            &form_bytes,
            layer_id,
            mode,
            max_depth,
            visited_forms,
            1,
        )?
    } else {
        (None, None)
    };

    if !dict_modified && new_bytes.is_none() && new_res.is_none() {
        return Ok(None);
    }

    if let Some(res) = new_res {
        dict_copy.set("Resources", res);
    }
    let updated_stream = match new_bytes {
        Some(bytes) => pack_stream(dict_copy, bytes),
        None => Stream {
            dict: dict_copy,
            data: stream.data.clone(),
        },
    };
    match entry.as_reference() {
        Some(sref) => {
            edit.set(sref, updated_stream);
            Ok(None)
        }
        None => Ok(Some(edit.add(updated_stream).into())),
    }
}

fn clean_appearance_dict_for_deleted_layer(
    edit: &mut Edit,
    ap_dict: &Dict,
    fallback_res: &Dict,
    layer_id: ObjRef,
    mode: DeleteLayerMode,
    max_depth: usize,
    visited_forms: &mut HashSet<u32>,
) -> Result<Option<Dict>, ProtectError> {
    let mut updated_ap = ap_dict.clone();
    let mut ap_changed = false;

    for key in ["N", "R", "D"] {
        let Some(entry) = ap_dict.get(key) else {
            continue;
        };
        let snap = edit.file().clone();
        match snap.resolve(entry) {
            Object::Stream(_) => {
                if let Some(replacement) = clean_appearance_stream_for_deleted_layer(
                    edit,
                    entry,
                    fallback_res,
                    layer_id,
                    mode,
                    max_depth,
                    visited_forms,
                )? {
                    updated_ap.set(key, replacement);
                    ap_changed = true;
                }
            }
            Object::Dict(states) => {
                let mut updated_states = Dict::clone(&states);
                let mut states_changed = false;
                for (sname, sval) in states.iter() {
                    if let Some(replacement) = clean_appearance_stream_for_deleted_layer(
                        edit,
                        sval,
                        fallback_res,
                        layer_id,
                        mode,
                        max_depth,
                        visited_forms,
                    )? {
                        updated_states.insert(sname.clone(), replacement);
                        states_changed = true;
                    }
                }
                if states_changed {
                    match entry.as_reference() {
                        Some(dref) => edit.set(dref, updated_states),
                        None => {
                            updated_ap.set(key, updated_states);
                            ap_changed = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    Ok(ap_changed.then_some(updated_ap))
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive layer-deletion walk threads edit state, stream/resources, layer target, mode, visited set, and depth"
)]
fn clean_stream_and_resources_for_deleted_layer(
    edit: &mut Edit,
    resources: &Dict,
    content: &[u8],
    layer_id: ObjRef,
    mode: DeleteLayerMode,
    max_depth: usize,
    visited_forms: &mut HashSet<u32>,
    depth: usize,
) -> Result<(Option<Vec<u8>>, Option<Dict>), ProtectError> {
    if depth > MAX_XOBJECT_DEPTH {
        return Ok((None, None));
    }
    let snap = edit.file().clone();
    let mut updated_res = resources.clone();
    let mut res_changed = false;

    // 1. Inspect `/Properties` for OCG and single-/multi-layer OCMD entries.
    let properties = read::dict(&snap, resources, "Properties");
    let mut prop_actions: HashMap<Name, MarkAction> = HashMap::new();
    let mut updated_props = properties.clone();
    let mut props_changed = false;
    for (prop_name, prop_val) in properties.iter() {
        match classify_oc_for_delete(&snap, prop_val, layer_id, mode) {
            OcDeleteAction::Unchanged => {}
            OcDeleteAction::RemoveContent => {
                prop_actions.insert(prop_name.clone(), MarkAction::Drop);
                updated_props.remove(&prop_name.to_text());
                props_changed = true;
            }
            OcDeleteAction::StripOc => {
                prop_actions.insert(prop_name.clone(), MarkAction::Unwrap);
                updated_props.remove(&prop_name.to_text());
                props_changed = true;
            }
            OcDeleteAction::RewriteOcmd(new_ocmd) => {
                if let Some(ocmd_ref) = prop_val.as_reference() {
                    edit.set(ocmd_ref, new_ocmd);
                } else {
                    updated_props.insert(prop_name.clone(), new_ocmd.into());
                    props_changed = true;
                }
            }
        }
    }
    if props_changed {
        if updated_props.is_empty() {
            updated_res.remove("Properties");
        } else {
            updated_res.set("Properties", updated_props);
        }
        res_changed = true;
    }

    // 2. Inspect `/Pattern` for `/OC` references and nested tiling pattern streams/resources.
    let patterns = read::dict(&snap, resources, "Pattern");
    let mut updated_patterns = patterns.clone();
    let mut patterns_changed = false;
    for (pname, pval) in patterns.iter() {
        let cur_snap = edit.file().clone();
        match cur_snap.resolve(pval) {
            Object::Stream(stream) => {
                let mut dict_copy = stream.dict.clone();
                let mut dict_modified = false;
                let mut clear_pattern_content = false;
                if let Some(oc_entry) = stream.dict.get("OC") {
                    match classify_oc_for_delete(&cur_snap, oc_entry, layer_id, mode) {
                        OcDeleteAction::Unchanged => {}
                        OcDeleteAction::RemoveContent => {
                            dict_copy.remove("OC");
                            dict_modified = true;
                            clear_pattern_content = true;
                        }
                        OcDeleteAction::StripOc => {
                            dict_copy.remove("OC");
                            dict_modified = true;
                        }
                        OcDeleteAction::RewriteOcmd(new_ocmd) => {
                            if let Some(ocmd_ref) = oc_entry.as_reference() {
                                edit.set(ocmd_ref, new_ocmd);
                            } else {
                                dict_copy.set("OC", new_ocmd);
                                dict_modified = true;
                            }
                        }
                    }
                }
                let can_visit = pval
                    .as_reference()
                    .is_none_or(|id| visited_forms.insert(id.number));
                let (new_pat_bytes, new_pat_res) = if clear_pattern_content {
                    (Some(Vec::new()), None)
                } else if can_visit {
                    let pat_res = match cur_snap.get(&stream.dict, "Resources") {
                        Object::Dict(d) => Dict::clone(&d),
                        _ => resources.clone(),
                    };
                    let pat_bytes = cur_snap.stream_bytes(&stream).data;
                    clean_stream_and_resources_for_deleted_layer(
                        edit,
                        &pat_res,
                        &pat_bytes,
                        layer_id,
                        mode,
                        max_depth,
                        visited_forms,
                        depth + 1,
                    )?
                } else {
                    (None, None)
                };
                if dict_modified || new_pat_bytes.is_some() || new_pat_res.is_some() {
                    if let Some(res) = new_pat_res {
                        dict_copy.set("Resources", res);
                    }
                    let updated_stream = match new_pat_bytes {
                        Some(bytes) => pack_stream(dict_copy, bytes),
                        None => Stream {
                            dict: dict_copy,
                            data: stream.data.clone(),
                        },
                    };
                    match pval.as_reference() {
                        Some(pref) => edit.set(pref, updated_stream),
                        None => {
                            let r = edit.add(updated_stream);
                            updated_patterns.insert(pname.clone(), r.into());
                            patterns_changed = true;
                        }
                    }
                }
            }
            Object::Dict(pdict) => {
                if let Some(oc_entry) = pdict.get("OC") {
                    match classify_oc_for_delete(&cur_snap, oc_entry, layer_id, mode) {
                        OcDeleteAction::Unchanged => {}
                        OcDeleteAction::RemoveContent | OcDeleteAction::StripOc => {
                            let mut copy = Dict::clone(&pdict);
                            copy.remove("OC");
                            match pval.as_reference() {
                                Some(pref) => edit.set(pref, copy),
                                None => {
                                    updated_patterns.insert(pname.clone(), copy.into());
                                    patterns_changed = true;
                                }
                            }
                        }
                        OcDeleteAction::RewriteOcmd(new_ocmd) => {
                            if let Some(ocmd_ref) = oc_entry.as_reference() {
                                edit.set(ocmd_ref, new_ocmd);
                            } else {
                                let mut copy = Dict::clone(&pdict);
                                copy.set("OC", new_ocmd);
                                match pval.as_reference() {
                                    Some(pref) => edit.set(pref, copy),
                                    None => {
                                        updated_patterns.insert(pname.clone(), copy.into());
                                        patterns_changed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if patterns_changed {
        updated_res.set("Pattern", updated_patterns);
        res_changed = true;
    }

    // 3. Inspect `/XObject` for Image/Form `/OC` entries and recursively clean Form XObjects.
    let xobjects = read::dict(&snap, resources, "XObject");
    let mut dropped_xobjects: HashSet<Name> = HashSet::new();
    let mut updated_xobjects = xobjects.clone();
    let mut xobj_changed = false;
    for (xname, xval) in xobjects.iter() {
        let cur_snap = edit.file().clone();
        let Object::Stream(stream) = cur_snap.resolve(xval) else {
            continue;
        };
        if let Some(oc_entry) = stream.dict.get("OC") {
            match classify_oc_for_delete(&cur_snap, oc_entry, layer_id, mode) {
                OcDeleteAction::Unchanged => {}
                OcDeleteAction::RemoveContent => {
                    dropped_xobjects.insert(xname.clone());
                    updated_xobjects.remove(&xname.to_text());
                    xobj_changed = true;
                    continue;
                }
                OcDeleteAction::StripOc => {
                    let mut copy = Stream::clone(&stream);
                    copy.dict.remove("OC");
                    match xval.as_reference() {
                        Some(xref) => edit.set(xref, copy),
                        None => {
                            let r = edit.add(copy);
                            updated_xobjects.insert(xname.clone(), r.into());
                            xobj_changed = true;
                        }
                    }
                }
                OcDeleteAction::RewriteOcmd(new_ocmd) => {
                    if let Some(ocmd_ref) = oc_entry.as_reference() {
                        edit.set(ocmd_ref, new_ocmd);
                    } else {
                        let mut copy = Stream::clone(&stream);
                        copy.dict.set("OC", new_ocmd);
                        match xval.as_reference() {
                            Some(xref) => edit.set(xref, copy),
                            None => {
                                let r = edit.add(copy);
                                updated_xobjects.insert(xname.clone(), r.into());
                                xobj_changed = true;
                            }
                        }
                    }
                }
            }
        }

        // Recurse into Form XObjects to clean nested `/OC` BDC blocks and nested XObjects.
        if read::name(&cur_snap, &stream.dict, "Subtype").as_deref() == Some("Form") {
            let can_visit = xval
                .as_reference()
                .is_none_or(|id| visited_forms.insert(id.number));
            if can_visit {
                let form_res = match cur_snap.get(&stream.dict, "Resources") {
                    Object::Dict(d) => Dict::clone(&d),
                    _ => resources.clone(),
                };
                let form_bytes = cur_snap.stream_bytes(&stream).data;
                let (new_form_bytes, new_form_res) = clean_stream_and_resources_for_deleted_layer(
                    edit,
                    &form_res,
                    &form_bytes,
                    layer_id,
                    mode,
                    max_depth,
                    visited_forms,
                    depth + 1,
                )?;
                if new_form_bytes.is_some() || new_form_res.is_some() {
                    let latest_snap = edit.file().clone();
                    let latest_stream = match xval.as_reference() {
                        Some(r) => match latest_snap.object(r) {
                            Object::Stream(s) => s,
                            _ => stream,
                        },
                        None => stream,
                    };
                    let mut new_dict = latest_stream.dict.clone();
                    if let Some(res) = new_form_res {
                        new_dict.set("Resources", res);
                    }
                    let updated_stream = match new_form_bytes {
                        Some(bytes) => pack_stream(new_dict, bytes),
                        None => Stream {
                            dict: new_dict,
                            data: latest_stream.data.clone(),
                        },
                    };
                    match xval.as_reference() {
                        Some(xref) => edit.set(xref, updated_stream),
                        None => {
                            let r = edit.add(updated_stream);
                            updated_xobjects.insert(xname.clone(), r.into());
                            xobj_changed = true;
                        }
                    }
                }
            }
        }
    }
    if xobj_changed {
        if updated_xobjects.is_empty() {
            updated_res.remove("XObject");
        } else {
            updated_res.set("XObject", updated_xobjects);
        }
        res_changed = true;
    }

    // 4. Rewrite content stream operations for matched `/OC` properties and dropped XObjects.
    let new_content = if !prop_actions.is_empty() || !dropped_xobjects.is_empty() {
        let ops: Vec<Operation> = OperationParser::new(content, max_depth).collect();
        let (rewritten, modified) =
            rewrite_ops_for_deleted_layer(&ops, &prop_actions, &dropped_xobjects, mode);
        modified.then(|| write_operations(&rewritten))
    } else {
        None
    };

    Ok((new_content, res_changed.then_some(updated_res)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkAction {
    Keep,
    Unwrap,
    Drop,
}

fn rewrite_ops_for_deleted_layer(
    ops: &[Operation],
    prop_actions: &HashMap<Name, MarkAction>,
    dropped_xobjects: &HashSet<Name>,
    mode: DeleteLayerMode,
) -> (Vec<Operation>, bool) {
    let mut out = Vec::with_capacity(ops.len());
    let mut stack: Vec<MarkAction> = Vec::new();
    let mut drop_depth = 0_usize;
    let mut modified = false;

    for op in ops {
        match op {
            Operation::BeginMarked { tag, properties } => {
                if drop_depth > 0 {
                    stack.push(MarkAction::Drop);
                    drop_depth += 1;
                    modified = true;
                    continue;
                }
                let action = if *tag == "OC"
                    && let Some(Properties::Named(prop_name)) = properties
                {
                    prop_actions.get(prop_name).copied()
                } else {
                    None
                };
                match action {
                    Some(MarkAction::Unwrap) => {
                        modified = true;
                        stack.push(MarkAction::Unwrap);
                    }
                    Some(MarkAction::Drop) => {
                        modified = true;
                        stack.push(MarkAction::Drop);
                        drop_depth += 1;
                    }
                    _ => {
                        stack.push(MarkAction::Keep);
                        out.push(op.clone());
                    }
                }
            }
            Operation::EndMarked => match stack.pop() {
                Some(MarkAction::Keep) | None => {
                    if drop_depth == 0 {
                        out.push(Operation::EndMarked);
                    }
                }
                Some(MarkAction::Unwrap) => {
                    modified = true;
                }
                Some(MarkAction::Drop) => {
                    drop_depth = drop_depth.saturating_sub(1);
                    modified = true;
                }
            },
            Operation::XObject(name)
                if drop_depth == 0
                    && mode == DeleteLayerMode::RemoveContent
                    && dropped_xobjects.contains(name) =>
            {
                modified = true;
            }
            _ => {
                if drop_depth == 0 {
                    out.push(op.clone());
                } else {
                    modified = true;
                }
            }
        }
    }

    (out, modified)
}

enum FontTarget {
    Indirect(ObjRef),
    Inline {
        owner_id: ObjRef,
        page_index: Option<usize>,
        resource_name: Name,
        dict: Dict,
    },
}

impl FontTarget {
    fn resolve_dict(&self, file: &File) -> Dict {
        match self {
            Self::Indirect(id) => file.object(*id).as_dict().cloned().unwrap_or_default(),
            Self::Inline { dict, .. } => dict.clone(),
        }
    }

    fn apply(&self, edit: &mut Edit, updated: Dict) -> Result<(), ProtectError> {
        match self {
            Self::Indirect(id) => {
                edit.set(*id, updated);
            }
            Self::Inline {
                owner_id,
                page_index,
                resource_name,
                ..
            } => {
                let new_ref = edit.add(updated);
                let snap = edit.file().clone();
                // Start from inherited page `/Resources` when targeting a page so other inherited
                // fonts, images, and color spaces are preserved.
                let mut res = if let Some(idx) = page_index
                    && let Ok(page) = snap.page(*idx)
                {
                    Dict::clone(&read::page_resources(&snap, &page))
                } else {
                    let owner_dict = snap
                        .object(*owner_id)
                        .as_dict()
                        .cloned()
                        .unwrap_or_default();
                    read::dict(&snap, &owner_dict, "Resources")
                };
                let mut fonts = read::dict(&snap, &res, "Font");
                fonts.insert(resource_name.clone(), new_ref.into());
                res.set("Font", fonts);
                edit.update_dict(*owner_id, |d| {
                    d.set("Resources", res);
                })?;
            }
        }
        Ok(())
    }
}

fn collect_simple_fonts(file: &File) -> Result<(Vec<FontTarget>, Vec<String>), ProtectError> {
    let mut targets = Vec::new();
    let mut skipped_cid_names = Vec::new();
    let mut seen_indirect: BTreeSet<u32> = BTreeSet::new();
    let mut seen_forms: HashSet<u32> = HashSet::new();

    for page_index in 0..file.page_count() {
        let page = file.page(page_index)?;
        let resources = read::page_resources(file, &page);
        collect_fonts_from_resources(
            file,
            page.id(),
            Some(page_index),
            &resources,
            &mut targets,
            &mut skipped_cid_names,
            &mut seen_indirect,
            &mut seen_forms,
            0,
        );

        // Descend into annotation `/AP` appearance streams (`/N`, `/R`, `/D`).
        for annot_item in read::array(file, page.dict(), "Annots") {
            let resolved = file.resolve(&annot_item);
            let Some(adict) = resolved.as_dict() else {
                continue;
            };
            let Some(ap) = file.get(adict, "AP").as_dict().cloned() else {
                continue;
            };
            for key in ["N", "R", "D"] {
                let Some(entry) = ap.get(key) else {
                    continue;
                };
                collect_fonts_from_ap_entry(
                    file,
                    entry,
                    &mut targets,
                    &mut skipped_cid_names,
                    &mut seen_indirect,
                    &mut seen_forms,
                );
            }
        }
    }
    Ok((targets, skipped_cid_names))
}

fn collect_fonts_from_ap_entry(
    file: &File,
    entry: &Object,
    targets: &mut Vec<FontTarget>,
    skipped_cid_names: &mut Vec<String>,
    seen_indirect: &mut BTreeSet<u32>,
    seen_forms: &mut HashSet<u32>,
) {
    let entry_id = entry.as_reference();
    if let Some(id) = entry_id
        && !seen_forms.insert(id.number)
    {
        return;
    }
    match file.resolve(entry) {
        Object::Stream(stream) => {
            let form_res = read::dict(file, &stream.dict, "Resources");
            if !form_res.is_empty() {
                collect_fonts_from_resources(
                    file,
                    entry_id,
                    None,
                    &form_res,
                    targets,
                    skipped_cid_names,
                    seen_indirect,
                    seen_forms,
                    1,
                );
            }
        }
        Object::Dict(states) => {
            for (_, sval) in states.iter() {
                let sid = sval.as_reference();
                if let Some(id) = sid
                    && !seen_forms.insert(id.number)
                {
                    continue;
                }
                if let Object::Stream(stream) = file.resolve(sval) {
                    let form_res = read::dict(file, &stream.dict, "Resources");
                    if !form_res.is_empty() {
                        collect_fonts_from_resources(
                            file,
                            sid,
                            None,
                            &form_res,
                            targets,
                            skipped_cid_names,
                            seen_indirect,
                            seen_forms,
                            1,
                        );
                    }
                }
            }
        }
        _ => {}
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive font discovery walk threads file, owner/page context, resource dict, output accumulators, visited sets, and depth"
)]
fn collect_fonts_from_resources(
    file: &File,
    owner_id: Option<ObjRef>,
    page_index: Option<usize>,
    resources: &Dict,
    targets: &mut Vec<FontTarget>,
    skipped_cid_names: &mut Vec<String>,
    seen_indirect: &mut BTreeSet<u32>,
    seen_forms: &mut HashSet<u32>,
    depth: usize,
) {
    if depth > MAX_XOBJECT_DEPTH {
        return;
    }
    let fonts = read::dict(file, resources, "Font");
    for (res_name, val) in fonts.iter() {
        if let Some(font_ref) = val.as_reference() {
            if !seen_indirect.insert(font_ref.number) {
                continue;
            }
            if let Some(dict) = file.object(font_ref).as_dict() {
                if is_simple_font_dict(file, dict) {
                    targets.push(FontTarget::Indirect(font_ref));
                } else if is_unembedded_cid_font(file, dict)
                    && let Some(name) = read::name(file, dict, "BaseFont")
                {
                    skipped_cid_names.push(name);
                }
            }
        } else if let Some(dict) = val.as_dict() {
            if is_simple_font_dict(file, dict)
                && let Some(owner) = owner_id
            {
                targets.push(FontTarget::Inline {
                    owner_id: owner,
                    page_index,
                    resource_name: res_name.clone(),
                    dict: dict.clone(),
                });
            } else if is_unembedded_cid_font(file, dict)
                && let Some(name) = read::name(file, dict, "BaseFont")
            {
                skipped_cid_names.push(name);
            }
        }
    }

    let xobjects = read::dict(file, resources, "XObject");
    for (_, xval) in xobjects.iter() {
        let form_id = xval.as_reference();
        if let Some(id) = form_id
            && !seen_forms.insert(id.number)
        {
            continue;
        }
        if let Object::Stream(stream) = file.resolve(xval)
            && read::name(file, &stream.dict, "Subtype").as_deref() == Some("Form")
        {
            let form_res = read::dict(file, &stream.dict, "Resources");
            if !form_res.is_empty() {
                collect_fonts_from_resources(
                    file,
                    form_id,
                    None,
                    &form_res,
                    targets,
                    skipped_cid_names,
                    seen_indirect,
                    seen_forms,
                    depth + 1,
                );
            }
        }
    }

    // Descend into tiling `/Pattern` `/Resources`.
    let patterns = read::dict(file, resources, "Pattern");
    for (_, pval) in patterns.iter() {
        let pat_id = pval.as_reference();
        if let Some(id) = pat_id
            && !seen_forms.insert(id.number)
        {
            continue;
        }
        if let Object::Stream(stream) = file.resolve(pval) {
            let pat_res = read::dict(file, &stream.dict, "Resources");
            if !pat_res.is_empty() {
                collect_fonts_from_resources(
                    file,
                    pat_id,
                    None,
                    &pat_res,
                    targets,
                    skipped_cid_names,
                    seen_indirect,
                    seen_forms,
                    depth + 1,
                );
            }
        }
    }
}

fn is_unembedded_cid_font(file: &File, dict: &Dict) -> bool {
    if read::name(file, dict, "Subtype").as_deref() != Some("Type0") {
        return false;
    }
    let descendants = read::array(file, dict, "DescendantFonts");
    descendants.iter().any(|desc_obj| {
        file.resolve(desc_obj)
            .as_dict()
            .is_some_and(|d| !is_font_embedded(file, d))
    })
}

fn is_simple_font_dict(file: &File, dict: &Dict) -> bool {
    if dict.contains_key("DescendantFonts") || dict.contains_key("CharProcs") {
        return false;
    }
    matches!(
        read::name(file, dict, "Subtype").as_deref(),
        Some("Type1" | "TrueType" | "MMType1") | None
    )
}

fn is_font_embedded(file: &File, font_dict: &Dict) -> bool {
    if font_dict.contains_key("CharProcs") {
        return true;
    }
    let desc = file.get(font_dict, "FontDescriptor");
    let Some(desc_dict) = desc.as_dict() else {
        return false;
    };
    ["FontFile", "FontFile2", "FontFile3"]
        .iter()
        .any(|key| file.get(desc_dict, key).as_stream().is_some())
}

fn query_from_font_dict(file: &File, font_dict: &Dict, base_font: &str) -> FallbackQuery {
    let desc = read::dict(file, font_dict, "FontDescriptor");
    let flags = read::int(file, &desc, "Flags").unwrap_or(0);
    let italic_angle = read::real(&file.get(&desc, "ItalicAngle")).unwrap_or(0.0);
    let lower = base_font.to_ascii_lowercase();
    let is_bold = (flags & (1 << 18)) != 0
        || lower.contains("bold")
        || lower.contains("black")
        || lower.contains("heavy");
    let is_italic = (flags & 64) != 0
        || italic_angle != 0.0
        || lower.contains("italic")
        || lower.contains("oblique");
    FallbackQuery {
        script: None,
        language: None,
        weight: if is_bold { 700 } else { 400 },
        italic: is_italic,
        serif: (flags & 2) != 0 || lower.contains("times") || lower.contains("serif"),
        monospace: (flags & 1) != 0 || lower.contains("courier") || lower.contains("mono"),
    }
}

fn read_simple_encoding(file: &File, font_dict: &Dict, base_font: &str) -> (Encoding, bool) {
    let std_name = standard_font_name(base_font);
    let is_truetype = read::name(file, font_dict, "Subtype").as_deref() == Some("TrueType");
    let default_base = match std_name {
        Some("Symbol") => BaseEncoding::Symbol,
        Some("ZapfDingbats") => BaseEncoding::ZapfDingbats,
        // Per ISO 32000-1 §9.6.6.1, an unembedded Type 1 font lacking /Encoding defaults to
        // StandardEncoding (not WinAnsiEncoding).
        _ if is_truetype => BaseEncoding::WinAnsi,
        _ => BaseEncoding::Standard,
    };
    let enc_obj = file.get(font_dict, "Encoding");
    match enc_obj {
        Object::Name(name) => {
            let base = BaseEncoding::from_pdf_name(&name.to_text()).unwrap_or(default_base);
            (Encoding::new(Some(base)), true)
        }
        Object::Dict(dict) => {
            let base = read::name(file, &dict, "BaseEncoding")
                .and_then(|n| BaseEncoding::from_pdf_name(&n))
                .or(Some(default_base));
            let mut enc = Encoding::new(base);
            let mut code = 0_u16;
            for item in read::array(file, &dict, "Differences") {
                match file.resolve(&item) {
                    Object::Int(n) if (0..=255).contains(&n) => code = n as u16,
                    Object::Name(gname) => {
                        if let Ok(byte) = u8::try_from(code) {
                            enc.set_difference(byte, &gname.to_text());
                        }
                        code = code.saturating_add(1);
                    }
                    _ => {}
                }
            }
            (enc, true)
        }
        _ => (Encoding::new(Some(default_base)), false),
    }
}

fn build_embedded_simple_font(
    file: &File,
    edit: &mut Edit,
    orig_dict: &Dict,
    font: &Font,
    base_font: &str,
    stream_cache: &mut HashMap<u64, (ObjRef, FontFormat)>,
) -> Result<Dict, ProtectError> {
    let (stream_ref, format) = if let Some(&cached) = stream_cache.get(&font.id()) {
        cached
    } else {
        let raw = font.to_bytes().ok_or(ProtectError::Unsupported(
            "font format does not expose raw embeddable bytes",
        ))?;
        let fmt = font.format();
        let compressed = encode_flate(&raw, FLATE_LEVEL);
        let mut sdict = Dict::new();
        sdict.set("Filter", Object::name("FlateDecode"));
        match fmt {
            FontFormat::TrueType => {
                sdict.set("Length1", read::count(raw.len()));
            }
            FontFormat::OpenTypeCff => {
                sdict.set("Subtype", Object::name("OpenType"));
            }
            FontFormat::Cff => {
                sdict.set("Subtype", Object::name("Type1C"));
            }
            FontFormat::Type1 => {
                return Err(ProtectError::Unsupported(
                    "Type 1 font cannot be embedded without raw program bytes",
                ));
            }
            _ => {
                sdict.set("Length1", read::count(raw.len()));
            }
        }
        let sref = edit.add(Stream::new(sdict, compressed));
        stream_cache.insert(font.id(), (sref, fmt));
        (sref, fmt)
    };

    let (encoding, has_encoding) = read_simple_encoding(file, orig_dict, base_font);
    let is_symbolic = matches!(
        encoding.base(),
        Some(BaseEncoding::Symbol | BaseEncoding::ZapfDingbats)
    );
    let notdef_w = font.advance(GlyphId::NOTDEF, WritingMode::Horizontal) * 1000.0;
    let missing_width = if notdef_w > 0.0 && notdef_w.is_finite() {
        notdef_w
    } else {
        500.0
    };

    let mut widths: Vec<Object> = Vec::with_capacity(256);
    for code in 0..=u8::MAX {
        let glyph = encoding
            .name(code)
            .and_then(|gname| font.glyph_for_name(gname))
            .or_else(|| {
                encoding
                    .unicode(code)
                    .and_then(|s| s.chars().next())
                    .and_then(|ch| font.glyph_for_char(ch))
            })
            .or_else(|| {
                (0x20..=0x7E)
                    .contains(&code)
                    .then(|| font.glyph_for_char(char::from(code)))
                    .flatten()
            });
        let w = glyph
            .map(|gid| font.advance(gid, WritingMode::Horizontal) * 1000.0)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(missing_width);
        widths.push(read::number(w.round()));
    }

    let metrics = font.metrics();
    let bbox = font.bbox();
    let mut flags: i64 = if is_symbolic { 4 } else { 32 };
    if font.is_monospace() {
        flags |= 1;
    }
    if font.is_serif() {
        flags |= 2;
    }
    if font.is_italic() {
        flags |= 64;
    }
    let stem_v = if font.is_bold() { 120 } else { 80 };
    let cap_height = metrics.cap_height.unwrap_or(metrics.ascent * 0.72) * 1000.0;

    let clean_name = sanitize_ps_name(base_font);
    let mut desc = Dict::new();
    desc.set("Type", Object::name("FontDescriptor"));
    desc.set("FontName", Object::name(&clean_name));
    desc.set("Flags", flags);
    desc.set(
        "FontBBox",
        read::rect_object(Rect::new(
            (bbox.x0 * 1000.0).round(),
            (bbox.y0 * 1000.0).round(),
            (bbox.x1 * 1000.0).round(),
            (bbox.y1 * 1000.0).round(),
        )),
    );
    desc.set("ItalicAngle", read::number(metrics.italic_angle));
    desc.set("Ascent", read::number((metrics.ascent * 1000.0).round()));
    desc.set("Descent", read::number((metrics.descent * 1000.0).round()));
    desc.set("CapHeight", read::number(cap_height.round()));
    desc.set("StemV", stem_v);
    desc.set("MissingWidth", read::number(missing_width.round()));
    let (file_key, subtype) = match format {
        FontFormat::OpenTypeCff | FontFormat::Cff => ("FontFile3", "Type1"),
        _ => ("FontFile2", "TrueType"),
    };
    desc.set(file_key, stream_ref);
    let desc_ref = edit.add(desc);

    let mut updated = orig_dict.clone();
    updated.set("Type", Object::name("Font"));
    updated.set("Subtype", Object::name(subtype));
    updated.set("BaseFont", Object::name(&clean_name));
    if !has_encoding && !is_symbolic {
        if encoding.base() == Some(BaseEncoding::Standard) {
            if subtype == "TrueType" {
                updated.set("Encoding", build_standard_encoding_differences_dict());
            } else {
                updated.set("Encoding", Object::name("StandardEncoding"));
            }
        } else {
            updated.set("Encoding", Object::name("WinAnsiEncoding"));
        }
    }
    updated.set("FirstChar", 0);
    updated.set("LastChar", 255);
    updated.set("Widths", widths);
    updated.set("FontDescriptor", desc_ref);
    Ok(updated)
}

fn build_standard_encoding_differences_dict() -> Dict {
    let mut diffs: Vec<Object> = Vec::new();
    let mut in_run = false;
    for code in 0..=u8::MAX {
        let std_name = BaseEncoding::Standard.name(code);
        let win_name = BaseEncoding::WinAnsi.name(code);
        if std_name != win_name {
            if let Some(gname) = std_name {
                if !in_run {
                    diffs.push(Object::Int(i64::from(code)));
                    in_run = true;
                }
                diffs.push(Object::name(gname));
            } else {
                in_run = false;
            }
        } else {
            in_run = false;
        }
    }
    let mut enc = Dict::new();
    enc.set("Type", Object::name("Encoding"));
    enc.set("BaseEncoding", Object::name("WinAnsiEncoding"));
    if !diffs.is_empty() {
        enc.set("Differences", diffs);
    }
    enc
}

fn strip_subset_prefix(name: &str) -> &str {
    match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => name,
    }
}

fn sanitize_ps_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_graphic() && !matches!(c, '/' | '(' | ')' | '<' | '>' | '[' | ']'))
        .collect();
    if clean.is_empty() {
        "EmbeddedFont".to_owned()
    } else {
        clean
    }
}

fn pack_stream(mut dict: Dict, data: Vec<u8>) -> Stream {
    let packed = encode_flate(&data, FLATE_LEVEL);
    if packed.len() + 20 < data.len() {
        dict.set("Filter", Object::name("FlateDecode"));
        Stream::new(dict, packed)
    } else {
        Stream::new(dict, data)
    }
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<LayerDefaultVisibility>();
    assert_shared::<LayerLockPolicy>();
    assert_shared::<LayerSpec>();
    assert_shared::<DeleteLayerMode>();
    assert_shared::<FontEmbedReport>();
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rupdf_display::{PageOptions, PagedDocument};
    use rupdf_font::cmap::NoCMaps;

    use super::*;
    use crate::PdfDocument;
    use crate::content::{LayerState, LayerVisibility, Layers};
    use crate::protect::testing::{page_file, page_text};
    use crate::resource::LoaderOptions;

    fn synthetic_ttf(name: &str) -> Font {
        let chars: Vec<char> = (0x20_u8..=0x7E_u8).map(char::from).collect();
        let count = u16::try_from(chars.len() + 1).expect("small glyph count");
        let words =
            |vals: &[i16]| -> Vec<u8> { vals.iter().flat_map(|v| v.to_be_bytes()).collect() };

        let mut glyf = Vec::new();
        let mut loca = vec![0_u8; 8];
        for idx in 0..chars.len() {
            let side = 300 + (idx as i16 % 15) * 10;
            let pts = [
                (60_i16, 0_i16),
                (60, side),
                (60 + side, side),
                (60 + side, 0),
            ];
            let mut g = words(&[1, 60, 0, 500, 500, 3, 0]);
            g.extend([1_u8; 4]);
            let mut px = 0_i16;
            for &(x, _) in &pts {
                g.extend((x - px).to_be_bytes());
                px = x;
            }
            let mut py = 0_i16;
            for &(_, y) in &pts {
                g.extend((y - py).to_be_bytes());
                py = y;
            }
            g.resize(g.len().next_multiple_of(4), 0);
            glyf.extend(g);
            loca.extend((glyf.len() as u32).to_be_bytes());
        }

        let mut head = vec![0_u8; 54];
        head[..4].copy_from_slice(&[0, 1, 0, 0]);
        head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
        head[36..44].copy_from_slice(&words(&[0, -200, 600, 800]));
        head[51] = 1;

        let mut hhea = vec![0_u8; 36];
        hhea[..8].copy_from_slice(&words(&[1, 0, 800, -200]));
        hhea[34..36].copy_from_slice(&count.to_be_bytes());

        let mut hmtx = [550_u16.to_be_bytes(), [0, 0]].concat();
        for _ in &chars {
            hmtx.extend(580_u16.to_be_bytes());
            hmtx.extend(60_i16.to_be_bytes());
        }

        let mut maxp = vec![0_u8; 32];
        maxp[..4].copy_from_slice(&[0, 1, 0, 0]);
        maxp[4..6].copy_from_slice(&count.to_be_bytes());
        maxp[7] = 64;
        maxp[9] = 1;
        maxp[15] = 2;

        let groups = chars.len() as u32;
        let mut cmap = Vec::new();
        for v in [0_u16, 1, 3, 10, 0, 12, 12, 0] {
            cmap.extend(v.to_be_bytes());
        }
        for v in [16 + groups * 12, 0, groups] {
            cmap.extend(v.to_be_bytes());
        }
        for (gid, ch) in (1_u32..).zip(&chars) {
            for v in [u32::from(*ch), u32::from(*ch), gid] {
                cmap.extend(v.to_be_bytes());
            }
        }

        let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let len = utf16.len() as u16;
        let mut name_tbl = Vec::new();
        for v in [0_u16, 2, 30, 3, 1, 0x409, 1, len, 0, 3, 1, 0x409, 6, len, 0] {
            name_tbl.extend(v.to_be_bytes());
        }
        name_tbl.extend(utf16);

        let mut tables = vec![
            (*b"cmap", cmap),
            (*b"glyf", glyf),
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"hmtx", hmtx),
            (*b"loca", loca),
            (*b"maxp", maxp),
            (*b"name", name_tbl),
        ];
        tables.sort_by_key(|(tag, _)| *tag);

        let mut sfnt = vec![0_u8, 1, 0, 0];
        sfnt.extend((tables.len() as u16).to_be_bytes());
        sfnt.extend([0_u8; 6]);
        let mut offset = 12 + tables.len() * 16;
        for (tag, data) in &tables {
            sfnt.extend(tag);
            sfnt.extend([0; 4]);
            sfnt.extend((offset as u32).to_be_bytes());
            sfnt.extend((data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in &tables {
            sfnt.extend(data);
            sfnt.resize(sfnt.len().next_multiple_of(4), 0);
        }
        Font::from_bytes(Arc::from(sfnt), 0).expect("valid synthetic TrueType font")
    }

    #[test]
    fn ocg_layer_lifecycle_create_rename_visibility_assign_and_delete() {
        let base = page_file("", "10 10 40 20 re f", "");

        // 1. Create a visible layer and a hidden layer.
        let (f1, layer_a) = create_layer(
            &base,
            &LayerSpec::new("Watermark").with_visibility(LayerDefaultVisibility::Off),
        )
        .expect("creates layer A");
        let (f2, layer_b) = create_layer(
            &f1,
            &LayerSpec::new("Annotations").with_visibility(LayerDefaultVisibility::On),
        )
        .expect("creates layer B");

        let layers = Layers::read(&f2);
        assert_eq!(layers.layers().len(), 2);
        assert_eq!(layers.layer(layer_a).expect("A").name, "Watermark");
        let state = LayerState::new(Arc::new(layers));
        assert_eq!(state.visibility(layer_a), Some(LayerVisibility::Hidden));
        assert_eq!(state.visibility(layer_b), Some(LayerVisibility::Shown));

        // 2. Rename and toggle default visibility.
        let f3 = rename_layer(&f2, layer_a, "Draft Stamp").expect("renames");
        let f4 = set_layer_default_visibility(&f3, layer_a, LayerDefaultVisibility::On)
            .expect("turns layer A on");
        let layers4 = Layers::read(&f4);
        assert_eq!(layers4.layer(layer_a).expect("A").name, "Draft Stamp");
        let state4 = LayerState::new(Arc::new(layers4));
        assert_eq!(state4.visibility(layer_a), Some(LayerVisibility::Shown));

        // 3. Assign page content to layer_a.
        let f5 = assign_page_content_to_layer(&f4, 0, layer_a, "OC1").expect("assigns");
        let content5 = page_text(&f5, 0);
        assert!(content5.contains("/OC /OC1 BDC"));
        assert!(content5.contains("10 10 40 20 re f"));
        assert!(content5.contains("EMC"));

        // 4. Delete layer_a with KeepContent -> content stays, BDC/EMC stripped.
        let kept = delete_layer(&f5, layer_a, DeleteLayerMode::KeepContent)
            .expect("deletes keeping content");
        assert!(Layers::read(&kept).layer(layer_a).is_none());
        assert_eq!(Layers::read(&kept).layers().len(), 1);
        let kept_text = page_text(&kept, 0);
        assert!(kept_text.contains("10 10 40 20 re"), "got: {kept_text:?}");
        assert!(kept_text.contains("\nf"), "got: {kept_text:?}");
        assert!(!kept_text.contains("BDC"));

        // 5. Delete layer_a with RemoveContent -> wrapped painted content disappears.
        let removed = delete_layer(&f5, layer_a, DeleteLayerMode::RemoveContent)
            .expect("deletes removing content");
        let removed_text = page_text(&removed, 0);
        assert!(!removed_text.contains("10 10 40 20 re"));
        assert!(!removed_text.contains("BDC"));
    }

    #[test]
    fn embed_missing_fonts_and_replace_font_write_descriptors_and_widths() {
        let base = page_file(
            "/Resources << /Font << /F1 10 0 R /F2 11 0 R >> >>",
            "BT /F1 12 Tf 10 60 Td (Hello) Tj /F2 12 Tf 0 -20 Td (Custom) Tj ET",
            "10 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n\
             11 0 obj << /Type /Font /Subtype /TrueType /BaseFont /CustomSans >> endobj\n",
        );

        let library = FontLibrary::bundled();
        let custom_ttf = synthetic_ttf("CustomSans");
        library.add(custom_ttf);

        let (embedded, report) = embed_missing_fonts(&base, &library).expect("embeds missing");
        assert_eq!(report.fonts_inspected, 2);
        assert_eq!(report.fonts_embedded, 2);
        assert!(report.missing_names.is_empty());

        // Check /F1 (Helvetica -> bundled OpenTypeCff -> FontFile3) and /F2 (CustomSans -> TrueType -> FontFile2).
        let f1_dict = embedded.object(ObjRef::new(10, 0));
        let f1_desc = embedded.get(f1_dict.as_dict().expect("f1"), "FontDescriptor");
        assert!(
            embedded
                .get(f1_desc.as_dict().expect("desc1"), "FontFile3")
                .as_stream()
                .is_some()
        );
        assert_eq!(
            embedded
                .get(f1_dict.as_dict().expect("f1"), "Widths")
                .as_array()
                .map(<[Object]>::len),
            Some(256)
        );

        let f2_dict = embedded.object(ObjRef::new(11, 0));
        let f2_desc = embedded.get(f2_dict.as_dict().expect("f2"), "FontDescriptor");
        assert!(
            embedded
                .get(f2_desc.as_dict().expect("desc2"), "FontFile2")
                .as_stream()
                .is_some()
        );

        // Replace Helvetica with a new TrueType font and verify rendering with empty FontLibrary.
        let replacement = synthetic_ttf("BrandSans");
        let (replaced, rep_report) =
            replace_font(&embedded, "Helvetica", &replacement).expect("replaces font");
        assert_eq!(rep_report.fonts_replaced, 1);
        let new_f1 = replaced.object(ObjRef::new(10, 0));
        let new_f1_dict = new_f1.as_dict().expect("replaced f1");
        assert_eq!(
            read::name(&replaced, new_f1_dict, "BaseFont").as_deref(),
            Some("BrandSans")
        );
        let new_desc = replaced.get(new_f1_dict, "FontDescriptor");
        assert!(
            replaced
                .get(new_desc.as_dict().expect("new desc"), "FontFile2")
                .as_stream()
                .is_some()
        );

        // Document renders cleanly with an empty FontLibrary because every font is now embedded.
        let doc = PdfDocument::new(
            replaced,
            LoaderOptions {
                fonts: Arc::new(FontLibrary::new()),
                cmaps: Arc::new(NoCMaps),
            },
        );
        let list = doc
            .display_list(0, &PageOptions::default())
            .expect("displays with embedded fonts");
        assert!(!list.is_empty());
    }

    #[test]
    fn layer_property_collision_ve_not_preservation_and_ap_pattern_cleanup() {
        let base = page_file("", "10 10 40 20 re f", "");
        let (f1, layer_a) = create_layer(&base, &LayerSpec::new("A")).expect("layer A");
        let (f2, layer_b) = create_layer(&f1, &LayerSpec::new("B")).expect("layer B");

        // Assign twice with same requested name "OC1" for different layers -> collision-free key.
        let f3 = assign_page_content_to_layer(&f2, 0, layer_a, "OC1").expect("assign A");
        let f4 = assign_page_content_to_layer(&f3, 0, layer_b, "OC1").expect("assign B");
        let p0 = f4.page(0).expect("page 0");
        let res = read::page_resources(&f4, &p0);
        let props = read::dict(&f4, &res, "Properties");
        assert_eq!(props.get("OC1"), Some(&Object::Reference(layer_a)));
        assert_eq!(props.get("OC1_1"), Some(&Object::Reference(layer_b)));

        // Build an OCMD with /VE [/Not layer_a]: deleting layer_a with RemoveContent MUST keep
        // content guarded by [/Not layer_a] because !false == true!
        let mut edit = Edit::new(&f2);
        let mut ocmd = Dict::new();
        ocmd.set("Type", Object::name("OCMD"));
        ocmd.set("VE", vec![Object::name("Not"), Object::Reference(layer_a)]);
        let ocmd_ref = edit.add(ocmd);
        let pid = f2.page(0).expect("p0").id().expect("pid");
        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"/OC /NotA BDC 10 10 20 20 re f EMC\n".to_vec(),
        ));
        // Also attach an annotation whose /AP /N stream carries /OC layer_a.
        let mut ap_dict = Dict::new();
        ap_dict.set("Type", Object::name("XObject"));
        ap_dict.set("Subtype", Object::name("Form"));
        ap_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(10),
                Object::Int(10),
            ],
        );
        ap_dict.set("OC", layer_a);
        let ap_ref = edit.add(Stream::new(ap_dict, b"0 0 10 10 re f".to_vec()));
        let mut annot = Dict::new();
        annot.set("Type", Object::name("Annot"));
        annot.set("Subtype", Object::name("Stamp"));
        annot.set(
            "Rect",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(10),
                Object::Int(10),
            ],
        );
        let mut ap = Dict::new();
        ap.set("N", ap_ref);
        annot.set("AP", ap);
        let annot_ref = edit.add(annot);
        edit.update_dict(pid, |d| {
            let mut p = Dict::new();
            p.set("NotA", ocmd_ref);
            let mut r = Dict::new();
            r.set("Properties", p);
            d.set("Resources", r);
            d.set("Contents", content_ref);
            d.set("Annots", vec![Object::Reference(annot_ref)]);
        })
        .expect("sets page");
        let with_not = edit.commit();

        let deleted =
            delete_layer(&with_not, layer_a, DeleteLayerMode::RemoveContent).expect("deletes");
        let text = page_text(&deleted, 0);
        assert!(
            text.contains("10 10 20 20 re"),
            "content under [/Not layer_a] must survive RemoveContent, got: {text:?}"
        );
        assert!(!text.contains("BDC"));
        let ap_after = deleted.object(ap_ref);
        assert!(
            !ap_after
                .as_stream()
                .expect("ap stream")
                .dict
                .contains_key("OC"),
            "deleted layer /OC must be stripped from /AP stream"
        );
    }

    #[test]
    fn type1_without_encoding_defaults_to_standard_encoding_and_collects_ap_pattern_fonts() {
        let raw = "\
%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 200] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 10 0 R >> /Pattern << /P1 12 0 R >> >> /Annots [13 0 R] >> endobj
4 0 obj << /Length 0 >>\nstream\n\nendstream\nendobj
10 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj
11 0 obj << /Type /Font /Subtype /TrueType /BaseFont /ApCustom >> endobj
12 0 obj << /Type /Pattern /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 10 10] /XStep 10 /YStep 10 /Resources << /Font << /FP 14 0 R >> >> /Length 0 >>\nstream\n\nendstream\nendobj
13 0 obj << /Type /Annot /Subtype /FreeText /Rect [0 0 50 20] /AP << /N 15 0 R >> >> endobj
14 0 obj << /Type /Font /Subtype /TrueType /BaseFont /PatCustom >> endobj
15 0 obj << /Type /XObject /Subtype /Form /BBox [0 0 50 20] /Resources << /Font << /FA 11 0 R >> >> /Length 0 >>\nstream\n\nendstream\nendobj
trailer << /Root 1 0 R >>
startxref
0
%%EOF
";
        let file = File::open(
            Arc::from(raw.as_bytes().to_vec()),
            &crate::syntax::OpenOptions::default(),
        )
        .expect("opens");
        let library = FontLibrary::bundled();
        library.add(synthetic_ttf("ApCustom"));
        library.add(synthetic_ttf("PatCustom"));

        let (embedded, report) = embed_missing_fonts(&file, &library).expect("embeds");
        assert_eq!(report.fonts_embedded, 3);
        let f1 = embedded.object(ObjRef::new(10, 0));
        let enc_name = read::name(&embedded, f1.as_dict().expect("f1"), "Encoding");
        assert_eq!(enc_name.as_deref(), Some("StandardEncoding"));
        assert!(is_font_embedded(
            &embedded,
            embedded
                .object(ObjRef::new(11, 0))
                .as_dict()
                .expect("ap font")
        ));
        assert!(is_font_embedded(
            &embedded,
            embedded
                .object(ObjRef::new(14, 0))
                .as_dict()
                .expect("pat font")
        ));
    }
}
