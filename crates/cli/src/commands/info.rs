//! `rupdf info` -- report document metadata, page boxes, fonts, images, shadings, patterns, and
//! `XObject`s.

use std::collections::{BTreeSet, HashSet};

use rupdf::{Document, MetadataKey, OpenOptions};
use rupdf_core::CancelToken;
use rupdf_pdf::protect::{InvoiceInfo, read_collection, read_invoice};
use rupdf_pdf::syntax::write::{WriteOptions, save};
use rupdf_pdf::syntax::{Dict, File};
use serde_json::{Value, json};

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::commands::phase19_20_cmds::{PageInkCoverage, compute_ink_report, write_ink_report};
use crate::commands::protect_cmds::{
    apply_embed_invoice, apply_portfolio_layout, collection_view_name,
};
use crate::error::{CliError, CliResult};
use crate::output_fmt::{RunIo, apply_parsed_resource_dirs};
use crate::pages::parse_page_ranges;

const INFO_SHORT: &str = "p:o:FIMPXSZ";
const INFO_LONG: &[LongFlag] = &[
    LongFlag::value("password"),
    LongFlag::value("output"),
    LongFlag::switch("zugferd"),
    LongFlag::switch("invoice"),
    LongFlag::value("embed-invoice"),
    LongFlag::value("invoice-standard"),
    LongFlag::value("invoice-profile"),
    LongFlag::value("portfolio"),
    LongFlag::value("collection"),
    LongFlag::switch("ink"),
    LongFlag::value("ink-dpi"),
    LongFlag::value("font-dir"),
    LongFlag::value("cmap-dir"),
];

/// Runs the `info` command.
///
/// # Errors
///
/// Returns [`CliError`] if the document cannot be opened or a page range is invalid.
pub(crate) fn run(args: &[String], io: &mut RunIo<'_>) -> CliResult<()> {
    let spec = FlagSpec {
        short: INFO_SHORT,
        long: INFO_LONG,
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        write_help(io)?;
        return Ok(());
    }

    let input_path = &parsed.positionals()[0];
    let page_specs = &parsed.positionals()[1..];

    let mut open_opts = OpenOptions::default();
    if let Some(pw) = parsed.value('p').or_else(|| parsed.long_value("password")) {
        open_opts = open_opts.with_password(pw);
    }
    open_opts = apply_parsed_resource_dirs(open_opts, io, &parsed)?;
    let mut doc = Document::open_with(input_path, &open_opts)?;

    let embed_invoice_arg = parsed.long_value("embed-invoice");
    let portfolio_arg = parsed
        .long_value("portfolio")
        .or_else(|| parsed.long_value("collection"));
    let output_opt = parsed.value('o').or_else(|| parsed.long_value("output"));

    if embed_invoice_arg.is_some() || portfolio_arg.is_some() {
        let Some(pdf) = doc.as_pdf() else {
            return Err(CliError::usage(
                "--embed-invoice and --portfolio require a PDF document",
            ));
        };
        let mut updated = pdf.file().clone();
        if let Some(xml_path) = embed_invoice_arg {
            updated = apply_embed_invoice(
                &updated,
                xml_path,
                parsed.long_value("invoice-standard"),
                parsed.long_value("invoice-profile"),
            )?;
        }
        if let Some(layout) = portfolio_arg {
            updated = apply_portfolio_layout(&updated, layout)?;
        }
        let dest = output_opt.unwrap_or("out.pdf");
        save(&updated, dest, &WriteOptions::default())?;
        doc = Document::from_pdf_file(updated, &open_opts);
    }

    let explicit_invoice = parsed.has('Z')
        || parsed.has_long("zugferd")
        || parsed.has_long("invoice")
        || embed_invoice_arg.is_some();
    let any_section = parsed.has('F')
        || parsed.has('I')
        || parsed.has('M')
        || parsed.has('P')
        || parsed.has('S')
        || parsed.has('X')
        || explicit_invoice;
    let show_fonts = !any_section || parsed.has('F');
    let show_images = !any_section || parsed.has('I');
    let show_media = !any_section || parsed.has('M');
    let show_patterns = !any_section || parsed.has('P');
    let show_shadings = !any_section || parsed.has('S');
    let show_xobjects = !any_section || parsed.has('X');
    let show_invoice = !any_section || explicit_invoice;

    let mut meta_entries: Vec<(&'static str, String)> = Vec::new();
    for (label, key) in [
        ("format", MetadataKey::Format),
        ("encryption", MetadataKey::Encryption),
        ("title", MetadataKey::Title),
        ("author", MetadataKey::Author),
        ("subject", MetadataKey::Subject),
        ("keywords", MetadataKey::Keywords),
        ("creator", MetadataKey::Creator),
        ("producer", MetadataKey::Producer),
        ("creation_date", MetadataKey::CreationDate),
        ("modification_date", MetadataKey::ModificationDate),
        ("language", MetadataKey::Language),
    ] {
        if let Some(val) = doc.metadata(key) {
            meta_entries.push((label, val));
        }
    }

    let page_count = doc.page_count();
    let selected = if doc.needs_password() {
        Vec::new()
    } else {
        parse_page_ranges(page_specs, page_count)?
    };

    let mut ink_coverages: Option<Vec<PageInkCoverage>> = None;
    if parsed.has_long("ink") {
        let Some(pdf) = doc.as_pdf() else {
            return Err(CliError::usage("--ink requires a PDF document"));
        };
        let ink_dpi = match parsed.long_value("ink-dpi") {
            Some(raw) => raw.parse::<f32>().map_err(|_| {
                CliError::usage(format!(
                    "invalid --ink-dpi {raw:?}; expected positive float"
                ))
            })?,
            None => 72.0,
        };
        let coverages = compute_ink_report(pdf, &selected, ink_dpi, &CancelToken::new())?;
        if !any_section {
            write_ink_report(io, &coverages, json_mode)?;
            return Ok(());
        }
        if !json_mode {
            write_ink_report(io, &coverages, false)?;
        }
        ink_coverages = Some(coverages);
    }

    let mut media_boxes: Vec<MediaBoxEntry> = Vec::new();
    let mut fonts_list: Vec<FontEntry> = Vec::new();
    let mut images_list: Vec<ImageEntry> = Vec::new();
    let mut patterns_list: Vec<StaticSubtypeEntry> = Vec::new();
    let mut shadings_list: Vec<StaticSubtypeEntry> = Vec::new();
    let mut xobjects_list: Vec<XObjectEntry> = Vec::new();
    let mut seen_fonts: BTreeSet<String> = BTreeSet::new();
    let mut seen_font_objs: HashSet<u32> = HashSet::new();
    let mut seen_images: BTreeSet<String> = BTreeSet::new();
    let mut seen_image_objs: HashSet<u32> = HashSet::new();
    let mut seen_patterns: BTreeSet<String> = BTreeSet::new();
    let mut seen_pattern_objs: HashSet<u32> = HashSet::new();
    let mut seen_shadings: BTreeSet<String> = BTreeSet::new();
    let mut seen_shading_objs: HashSet<u32> = HashSet::new();
    let mut seen_xobjects: BTreeSet<String> = BTreeSet::new();
    let mut seen_xobject_objs: HashSet<u32> = HashSet::new();
    let mut seen_resources_objs: HashSet<u32> = HashSet::new();
    let mut seen_font_dict_objs: HashSet<u32> = HashSet::new();
    let mut seen_xobj_dict_objs: HashSet<u32> = HashSet::new();
    let mut seen_pattern_dict_objs: HashSet<u32> = HashSet::new();
    let mut seen_shading_dict_objs: HashSet<u32> = HashSet::new();
    let mut visited_containers: HashSet<u32> = HashSet::new();
    let mut invoice_info: Option<InvoiceInfo> = None;
    let mut portfolio_info: Option<PortfolioEntry> = None;

    if let Some(pdf) = doc.as_pdf() {
        let file = pdf.file();
        if let Some(col) = read_collection(file) {
            portfolio_info = Some(PortfolioEntry {
                view: collection_view_name(col.view),
                initial_document: col.initial_document,
                schema_fields: col.schema.len(),
            });
        }
        if show_invoice && pdf_may_have_invoice(file) {
            match read_invoice(file) {
                Ok(inv) => invoice_info = inv,
                Err(err) if explicit_invoice => return Err(err.into()),
                Err(_) => {}
            }
        }
        let need_resources =
            show_fonts || show_images || show_patterns || show_shadings || show_xobjects;
        for &idx in &selected {
            let page = file.page(idx)?;
            if show_media {
                let mb = page.media_box(file);
                let cb = page.crop_box(file);
                media_boxes.push(MediaBoxEntry {
                    page: idx + 1,
                    media_box: [mb.x0, mb.y0, mb.x1, mb.y1],
                    crop_box: Some([cb.x0, cb.y0, cb.x1, cb.y1]),
                    rotate: Some(page.geometry(file).rotation()),
                });
            }
            if need_resources && let Some(res_obj) = page.attribute("Resources") {
                if let Some(res_ref) = res_obj.as_reference()
                    && !seen_resources_objs.insert(res_ref.number)
                {
                    continue;
                }
                let resolved_res = file.resolve(res_obj);
                if let Some(res_dict) = resolved_res.as_dict() {
                    let mut collector = RecursiveResourceCollector {
                        file,
                        page_num: idx + 1,
                        show_fonts,
                        show_images,
                        show_patterns,
                        show_shadings,
                        show_xobjects,
                        seen_fonts: &mut seen_fonts,
                        seen_font_objs: &mut seen_font_objs,
                        seen_images: &mut seen_images,
                        seen_image_objs: &mut seen_image_objs,
                        seen_patterns: &mut seen_patterns,
                        seen_pattern_objs: &mut seen_pattern_objs,
                        seen_shadings: &mut seen_shadings,
                        seen_shading_objs: &mut seen_shading_objs,
                        seen_xobjects: &mut seen_xobjects,
                        seen_xobject_objs: &mut seen_xobject_objs,
                        seen_resources_objs: &mut seen_resources_objs,
                        seen_font_dict_objs: &mut seen_font_dict_objs,
                        seen_xobj_dict_objs: &mut seen_xobj_dict_objs,
                        seen_pattern_dict_objs: &mut seen_pattern_dict_objs,
                        seen_shading_dict_objs: &mut seen_shading_dict_objs,
                        visited_containers: &mut visited_containers,
                        fonts_list: &mut fonts_list,
                        images_list: &mut images_list,
                        patterns_list: &mut patterns_list,
                        shadings_list: &mut shadings_list,
                        xobjects_list: &mut xobjects_list,
                    };
                    collector.walk_resources(res_dict, 0);
                }
            }
        }
    } else if show_media {
        for &idx in &selected {
            if let Ok(b) = doc.page_bounds(idx) {
                media_boxes.push(MediaBoxEntry {
                    page: idx + 1,
                    media_box: [b.x0, b.y0, b.x1, b.y1],
                    crop_box: None,
                    rotate: None,
                });
            }
        }
    }

    if json_mode {
        let mut meta_map = serde_json::Map::with_capacity(meta_entries.len());
        for (label, val) in meta_entries {
            meta_map.insert(label.to_owned(), Value::String(val));
        }
        let invoice_json = invoice_info.as_ref().map(|inv| {
            json!({
                "standard": format!("{:?}", inv.standard),
                "profile": inv.profile.conformance_level(),
                "filename": inv.filename,
                "xml_bytes": inv.xml.len(),
                "invoice_number": inv.invoice_number,
                "issue_date": inv.issue_date,
                "seller_name": inv.seller_name,
                "buyer_name": inv.buyer_name,
                "currency": inv.currency,
                "grand_total": inv.grand_total,
                "due_payable": inv.due_payable,
                "checksum_matches": inv.checksum_matches,
            })
        });
        let portfolio_json = portfolio_info.as_ref().map(|port| {
            json!({
                "view": port.view,
                "initial_document": port.initial_document,
                "schema_fields": port.schema_fields,
            })
        });
        let media_json: Vec<Value> = media_boxes
            .iter()
            .map(|m| {
                if let (Some(cb), Some(rot)) = (m.crop_box, m.rotate) {
                    json!({
                        "page": m.page,
                        "media_box": m.media_box,
                        "crop_box": cb,
                        "rotate": rot,
                    })
                } else {
                    json!({
                        "page": m.page,
                        "media_box": m.media_box,
                    })
                }
            })
            .collect();
        let fonts_json: Vec<Value> = fonts_list
            .iter()
            .map(|f| {
                json!({
                    "page": f.page,
                    "name": f.name,
                    "embedded": f.embedded,
                    "glyphs_used": Value::Null,
                    "object": f.object,
                })
            })
            .collect();
        let images_json: Vec<Value> = images_list
            .iter()
            .map(|img| {
                json!({
                    "page": img.page,
                    "width": img.width,
                    "height": img.height,
                    "bpc": img.bpc,
                    "object": img.object,
                })
            })
            .collect();
        let patterns_json: Vec<Value> = patterns_list
            .iter()
            .map(|p| {
                json!({
                    "page": p.page,
                    "name": p.name,
                    "object": p.object,
                    "subtype": p.subtype,
                })
            })
            .collect();
        let shadings_json: Vec<Value> = shadings_list
            .iter()
            .map(|s| {
                json!({
                    "page": s.page,
                    "name": s.name,
                    "object": s.object,
                    "subtype": s.subtype,
                })
            })
            .collect();
        let xobjects_json: Vec<Value> = xobjects_list
            .iter()
            .map(|x| {
                json!({
                    "page": x.page,
                    "name": x.name,
                    "object": x.object,
                    "subtype": x.subtype,
                })
            })
            .collect();
        let mut payload = json!({
            "command": "info",
            "input": input_path,
            "format": format!("{:?}", doc.format()),
            "pages": page_count,
            "needs_password": doc.needs_password(),
            "metadata": Value::Object(meta_map),
            "invoice": invoice_json,
            "portfolio": portfolio_json,
            "media_boxes": media_json,
            "fonts": fonts_json,
            "images": images_json,
            "patterns": patterns_json,
            "shadings": shadings_json,
            "xobjects": xobjects_json,
        });
        if let Some(coverages) = &ink_coverages
            && let Some(obj) = payload.as_object_mut()
        {
            let items: Vec<Value> = coverages
                .iter()
                .map(|c| {
                    json!({
                        "page": c.page + 1,
                        "cyan_pct": c.cyan_pct,
                        "magenta_pct": c.magenta_pct,
                        "yellow_pct": c.yellow_pct,
                        "black_pct": c.black_pct,
                        "total_ink_pct": c.total_ink_pct,
                        "max_pixel_tac_pct": c.max_pixel_tac_pct,
                    })
                })
                .collect();
            obj.insert("ink_coverage".to_owned(), Value::Array(items));
        }
        io.write_json(&payload)?;
        return Ok(());
    }

    writeln!(io.stdout, "{input_path}:")?;
    writeln!(io.stdout, "Format: {:?}", doc.format())?;
    writeln!(io.stdout, "Pages: {page_count}")?;
    for (k, v) in &meta_entries {
        writeln!(io.stdout, "  {k}: {v}")?;
    }
    if show_media && !media_boxes.is_empty() {
        writeln!(io.stdout, "Mediaboxes ({}):", media_boxes.len())?;
        for m in &media_boxes {
            write!(io.stdout, "  page {}: ", m.page)?;
            write_compact_box(io.stdout, m.media_box)?;
            writeln!(io.stdout)?;
        }
    }
    if show_fonts && !fonts_list.is_empty() {
        writeln!(io.stdout, "Fonts ({}):", fonts_list.len())?;
        for f in &fonts_list {
            writeln!(
                io.stdout,
                "  page {}: {} (embedded={})",
                f.page, f.name, f.embedded
            )?;
        }
    }
    if show_images && !images_list.is_empty() {
        writeln!(io.stdout, "Images ({}):", images_list.len())?;
        for img in &images_list {
            writeln!(
                io.stdout,
                "  page {}: {}x{} {}bpc",
                img.page, img.width, img.height, img.bpc
            )?;
        }
    }
    if show_patterns && !patterns_list.is_empty() {
        writeln!(io.stdout, "Patterns ({}):", patterns_list.len())?;
        for p in &patterns_list {
            writeln!(io.stdout, "  page {}: /{}", p.page, p.name)?;
        }
    }
    if show_shadings && !shadings_list.is_empty() {
        writeln!(io.stdout, "Shadings ({}):", shadings_list.len())?;
        for s in &shadings_list {
            writeln!(io.stdout, "  page {}: /{}", s.page, s.name)?;
        }
    }
    if show_xobjects && !xobjects_list.is_empty() {
        writeln!(io.stdout, "XObjects ({}):", xobjects_list.len())?;
        for x in &xobjects_list {
            writeln!(
                io.stdout,
                "  page {}: /{} ({})",
                x.page,
                x.name,
                x.subtype.as_deref().unwrap_or("unknown")
            )?;
        }
    }
    if show_invoice {
        if let Some(inv) = &invoice_info {
            writeln!(io.stdout, "Invoice (ZUGFeRD / Factur-X):")?;
            writeln!(io.stdout, "  standard: {:?}", inv.standard)?;
            writeln!(io.stdout, "  profile: {}", inv.profile.conformance_level())?;
            writeln!(
                io.stdout,
                "  filename: {} ({} bytes)",
                inv.filename,
                inv.xml.len()
            )?;
            if let Some(num) = &inv.invoice_number {
                writeln!(io.stdout, "  invoice_number: {num}")?;
            }
            if let Some(date) = &inv.issue_date {
                writeln!(io.stdout, "  issue_date: {date}")?;
            }
            if let Some(seller) = &inv.seller_name {
                writeln!(io.stdout, "  seller: {seller}")?;
            }
            if let Some(buyer) = &inv.buyer_name {
                writeln!(io.stdout, "  buyer: {buyer}")?;
            }
            if let Some(total) = &inv.grand_total {
                let ccy = inv.currency.as_deref().unwrap_or("");
                writeln!(io.stdout, "  grand_total: {} {}", total, ccy)?;
            }
            if let Some(due) = &inv.due_payable {
                let ccy = inv.currency.as_deref().unwrap_or("");
                writeln!(io.stdout, "  due_payable: {} {}", due, ccy)?;
            }
            if let Some(chk) = inv.checksum_matches {
                writeln!(io.stdout, "  checksum_matches: {chk}")?;
            }
        } else if explicit_invoice {
            writeln!(io.stdout, "Invoice: none")?;
        }
    }

    if let Some(ref port) = portfolio_info {
        writeln!(io.stdout, "Portfolio: view={}", port.view)?;
    }

    Ok(())
}

struct MediaBoxEntry {
    page: usize,
    media_box: [f32; 4],
    crop_box: Option<[f32; 4]>,
    rotate: Option<i32>,
}

struct FontEntry {
    page: usize,
    name: String,
    embedded: bool,
    object: Option<u32>,
}

struct ImageEntry {
    page: usize,
    width: i64,
    height: i64,
    bpc: i64,
    object: Option<u32>,
}

struct StaticSubtypeEntry {
    page: usize,
    name: String,
    object: Option<u32>,
    subtype: Option<&'static str>,
}

struct XObjectEntry {
    page: usize,
    name: String,
    object: Option<u32>,
    subtype: Option<String>,
}

struct PortfolioEntry {
    view: &'static str,
    initial_document: Option<String>,
    schema_fields: usize,
}

fn pdf_may_have_invoice(file: &File) -> bool {
    let root = file.root();
    if root.contains_key("AF") {
        return true;
    }
    file.get(&root, "Names")
        .as_dict()
        .is_some_and(|names| names.contains_key("EmbeddedFiles"))
}

fn write_compact_box(out: &mut dyn std::io::Write, b: [f32; 4]) -> std::io::Result<()> {
    out.write_all(b"[")?;
    for (i, v) in b.into_iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        let d = f64::from(v);
        if d.is_finite() && d.fract() == 0.0 && d.abs() < 1e15 {
            write!(out, "{d:.1}")?;
        } else {
            write!(out, "{d}")?;
        }
    }
    out.write_all(b"]")
}

const MAX_FORM_RESOURCE_DEPTH: usize = 16;

struct RecursiveResourceCollector<'a> {
    file: &'a File,
    page_num: usize,
    show_fonts: bool,
    show_images: bool,
    show_patterns: bool,
    show_shadings: bool,
    show_xobjects: bool,
    seen_fonts: &'a mut BTreeSet<String>,
    seen_font_objs: &'a mut HashSet<u32>,
    seen_images: &'a mut BTreeSet<String>,
    seen_image_objs: &'a mut HashSet<u32>,
    seen_patterns: &'a mut BTreeSet<String>,
    seen_pattern_objs: &'a mut HashSet<u32>,
    seen_shadings: &'a mut BTreeSet<String>,
    seen_shading_objs: &'a mut HashSet<u32>,
    seen_xobjects: &'a mut BTreeSet<String>,
    seen_xobject_objs: &'a mut HashSet<u32>,
    seen_resources_objs: &'a mut HashSet<u32>,
    seen_font_dict_objs: &'a mut HashSet<u32>,
    seen_xobj_dict_objs: &'a mut HashSet<u32>,
    seen_pattern_dict_objs: &'a mut HashSet<u32>,
    seen_shading_dict_objs: &'a mut HashSet<u32>,
    visited_containers: &'a mut HashSet<u32>,
    fonts_list: &'a mut Vec<FontEntry>,
    images_list: &'a mut Vec<ImageEntry>,
    patterns_list: &'a mut Vec<StaticSubtypeEntry>,
    shadings_list: &'a mut Vec<StaticSubtypeEntry>,
    xobjects_list: &'a mut Vec<XObjectEntry>,
}

impl RecursiveResourceCollector<'_> {
    fn walk_resources(&mut self, resources: &Dict, depth: usize) {
        if depth >= MAX_FORM_RESOURCE_DEPTH {
            return;
        }

        if self.show_fonts
            && let Some(font_entry) = resources.get("Font")
            && font_entry
                .as_reference()
                .is_none_or(|r| self.seen_font_dict_objs.insert(r.number))
        {
            let resolved_font = self.file.resolve(font_entry);
            if let Some(font_dict) = resolved_font.as_dict() {
                for (res_name, val) in font_dict.iter() {
                    let obj_num = val.as_reference().map(|r| r.number);
                    if let Some(n) = obj_num
                        && !self.seen_font_objs.insert(n)
                    {
                        continue;
                    }
                    let resolved = self.file.resolve(val);
                    let Some(fdict) = resolved.as_dict() else {
                        continue;
                    };
                    let base_font = self.file.get(fdict, "BaseFont");
                    let fallback_name = self.file.get(fdict, "Name");
                    let font_name = base_font
                        .as_name()
                        .or_else(|| fallback_name.as_name())
                        .map_or_else(
                            || res_name.to_text().into_owned(),
                            |n| n.to_text().into_owned(),
                        );
                    let embedded = is_font_dict_embedded(self.file, fdict);
                    let key = format!("{font_name}|{embedded}");
                    if self.seen_fonts.insert(key) {
                        self.fonts_list.push(FontEntry {
                            page: self.page_num,
                            name: font_name,
                            embedded,
                            object: obj_num,
                        });
                    }
                }
            }
        }

        if self.show_shadings
            && let Some(sh_entry) = resources.get("Shading")
            && sh_entry
                .as_reference()
                .is_none_or(|r| self.seen_shading_dict_objs.insert(r.number))
        {
            let resolved_sh = self.file.resolve(sh_entry);
            if let Some(sh_dict) = resolved_sh.as_dict() {
                for (name, val) in sh_dict.iter() {
                    let obj_num = val.as_reference().map(|r| r.number);
                    if let Some(n) = obj_num
                        && !self.seen_shading_objs.insert(n)
                    {
                        continue;
                    }
                    let key = format!("{}|{:?}", name.to_text(), obj_num);
                    if !self.seen_shadings.insert(key) {
                        continue;
                    }
                    let resolved = self.file.resolve(val);
                    let subtype = resolved.as_dict().and_then(|d| {
                        self.file
                            .get(d, "ShadingType")
                            .as_int()
                            .and_then(shading_type_name)
                    });
                    self.shadings_list.push(StaticSubtypeEntry {
                        page: self.page_num,
                        name: name.to_text().into_owned(),
                        object: obj_num,
                        subtype,
                    });
                }
            }
        }

        if let Some(pat_entry) = resources.get("Pattern")
            && pat_entry
                .as_reference()
                .is_none_or(|r| self.seen_pattern_dict_objs.insert(r.number))
        {
            let resolved_pat = self.file.resolve(pat_entry);
            if let Some(pat_dict) = resolved_pat.as_dict() {
                for (name, val) in pat_dict.iter() {
                    let obj_num = val.as_reference().map(|r| r.number);
                    if let Some(n) = obj_num
                        && !self.seen_pattern_objs.insert(n)
                    {
                        continue;
                    }
                    let resolved = self.file.resolve(val);
                    if self.show_patterns {
                        let key = format!("{}|{:?}", name.to_text(), obj_num);
                        if self.seen_patterns.insert(key) {
                            let subtype = resolved.as_dict().and_then(|d| {
                                self.file
                                    .get(d, "PatternType")
                                    .as_int()
                                    .and_then(pattern_type_name)
                            });
                            self.patterns_list.push(StaticSubtypeEntry {
                                page: self.page_num,
                                name: name.to_text().into_owned(),
                                object: obj_num,
                                subtype,
                            });
                        }
                    }
                    // Tiling patterns (PatternType 1) carry their own /Resources dictionary.
                    if let Some(pdict) = resolved.as_dict()
                        && let Some(nested_entry) = pdict.get("Resources")
                        && nested_entry
                            .as_reference()
                            .is_none_or(|r| self.seen_resources_objs.insert(r.number))
                    {
                        let resolved_nested = self.file.resolve(nested_entry);
                        if let Some(nested_res) = resolved_nested.as_dict() {
                            let can_enter =
                                obj_num.is_none_or(|n| self.visited_containers.insert(n));
                            if can_enter {
                                self.walk_resources(nested_res, depth + 1);
                            }
                        }
                    }
                }
            }
        }

        if let Some(xobj_entry) = resources.get("XObject")
            && xobj_entry
                .as_reference()
                .is_none_or(|r| self.seen_xobj_dict_objs.insert(r.number))
        {
            let resolved_xobj = self.file.resolve(xobj_entry);
            if let Some(xobj_dict) = resolved_xobj.as_dict() {
                for (name, val) in xobj_dict.iter() {
                    let obj_num = val.as_reference().map(|r| r.number);
                    if let Some(n) = obj_num
                        && !self.seen_xobject_objs.insert(n)
                    {
                        continue;
                    }
                    let resolved = self.file.resolve(val);
                    let subtype = resolved.as_dict().and_then(|d| {
                        self.file
                            .get(d, "Subtype")
                            .as_name()
                            .map(|n| n.to_text().into_owned())
                    });
                    if self.show_xobjects {
                        let key = format!("{}|{:?}", name.to_text(), obj_num);
                        if self.seen_xobjects.insert(key) {
                            self.xobjects_list.push(XObjectEntry {
                                page: self.page_num,
                                name: name.to_text().into_owned(),
                                object: obj_num,
                                subtype: subtype.clone(),
                            });
                        }
                    }
                    if self.show_images
                        && subtype.as_deref() == Some("Image")
                        && let Some(idict) = resolved.as_dict()
                    {
                        let already = obj_num.is_some_and(|n| !self.seen_image_objs.insert(n));
                        if !already {
                            let w = self.file.get(idict, "Width").as_int().unwrap_or(0);
                            let h = self.file.get(idict, "Height").as_int().unwrap_or(0);
                            let is_mask = self.file.get(idict, "ImageMask").as_bool() == Some(true);
                            let bpc = self
                                .file
                                .get(idict, "BitsPerComponent")
                                .as_int()
                                .unwrap_or(if is_mask { 1 } else { 8 });
                            let key = format!("{obj_num:?}|{w}x{h}");
                            if self.seen_images.insert(key) {
                                self.images_list.push(ImageEntry {
                                    page: self.page_num,
                                    width: w,
                                    height: h,
                                    bpc,
                                    object: obj_num,
                                });
                            }
                        }
                    }
                    if subtype.as_deref() == Some("Form")
                        && let Some(fdict) = resolved.as_dict()
                        && let Some(nested_entry) = fdict.get("Resources")
                        && nested_entry
                            .as_reference()
                            .is_none_or(|r| self.seen_resources_objs.insert(r.number))
                    {
                        let resolved_nested = self.file.resolve(nested_entry);
                        if let Some(nested_res) = resolved_nested.as_dict() {
                            let can_enter =
                                obj_num.is_none_or(|n| self.visited_containers.insert(n));
                            if can_enter {
                                self.walk_resources(nested_res, depth + 1);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn is_font_dict_embedded(file: &File, font_dict: &Dict) -> bool {
    if file
        .get(font_dict, "Subtype")
        .as_name()
        .is_some_and(|n| n.as_bytes() == b"Type3")
    {
        return true;
    }
    let check_descriptor = |desc: &Dict| -> bool {
        !file.get(desc, "FontFile").is_null()
            || !file.get(desc, "FontFile2").is_null()
            || !file.get(desc, "FontFile3").is_null()
    };
    if let Some(desc) = file.get(font_dict, "FontDescriptor").as_dict()
        && check_descriptor(desc)
    {
        return true;
    }
    if let Some(descendants) = file.get(font_dict, "DescendantFonts").as_array() {
        for item in descendants {
            if let Some(cid_dict) = file.resolve(item).as_dict()
                && let Some(desc) = file.get(cid_dict, "FontDescriptor").as_dict()
                && check_descriptor(desc)
            {
                return true;
            }
        }
    }
    false
}

fn shading_type_name(kind: i64) -> Option<&'static str> {
    match kind {
        1 => Some("FunctionBased"),
        2 => Some("Axial"),
        3 => Some("Radial"),
        4 => Some("FreeFormGouraud"),
        5 => Some("LatticeFormGouraud"),
        6 => Some("CoonsPatch"),
        7 => Some("TensorProductPatch"),
        _ => None,
    }
}

fn pattern_type_name(kind: i64) -> Option<&'static str> {
    match kind {
        1 => Some("Tiling"),
        2 => Some("Shading"),
        _ => None,
    }
}

fn write_help(io: &mut RunIo<'_>) -> CliResult<()> {
    writeln!(
        io.stdout,
        "Usage: {} info [options] <file> [pages...]\n\
         \n\
         Display document metadata, page dimensions, ZUGFeRD/Factur-X invoices, and resource summaries.\n\
         \n\
         Options:\n\
           -p <password>  Password for encrypted PDFs\n\
           -F             List fonts (including nested Form XObjects)\n\
           -I             List images (including nested Form XObjects)\n\
           -M             List page media/crop boxes\n\
           -P             List patterns\n\
           -S             List shadings\n\
           -X             List XObjects\n\
           -Z             Inspect embedded ZUGFeRD / Factur-X / XRechnung / Order-X invoice\n\
           --ink          Compute per-page CMYK ink coverage and peak TAC\n\
           --ink-dpi <N>  Rasterization DPI for --ink coverage (default 72)\n\
           --embed-invoice <xml>  Embed a Factur-X / ZUGFeRD XML invoice and save to -o <out.pdf>\n\
           --portfolio <layout>   Set PDF portfolio view (details, tile, hidden, custom, none)\n\
           -o <out.pdf>   Output PDF path when --embed-invoice or --portfolio is used\n\
           --json         Emit structured JSON report",
        io.program
    )?;

    Ok(())
}
