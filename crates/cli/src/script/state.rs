//! Shared scripting runtime state, sandboxed filesystem access, and value conversion helpers.

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use rupdf_color::ColorSpace;
use rupdf_core::{Limits, Matrix, Point, Quad, Rect};
use rupdf_display::{BlendMode, LineCap, LineJoin, Paint, StrokeStyle};
use rupdf_font::FontLibrary;
use rupdf_js::{Object, Scope, ScriptError, Value};
use rupdf_pdf::syntax::{Dict, Object as PdfObject, PdfString};
use rupdf_render::AntiAliasing;
use serde_json::{Map, Value as JsonValue};

use crate::output_fmt::build_font_library;
use crate::script::draw::JsStrokeState;
use crate::script::geometry::{JsBuffer, JsColorSpace, JsMatrix, JsQuad, JsRect};
use crate::script::pdf::JsPdfObject;

/// Host filesystem permission policy for `rupdf run`.
#[derive(Debug, Clone, Default)]
pub enum FileAccess {
    /// Full access to local files (default `mutool run` compatibility).
    #[default]
    Unrestricted,
    /// Only allow reads and writes inside these canonicalized directories.
    AllowedDirs(Vec<PathBuf>),
    /// Refuse all host filesystem reads and writes (`--sandbox`).
    Denied,
}

/// Shared mutable state held by host functions inside one JS [`rupdf_js::Runtime`].
#[derive(Debug)]
pub(crate) struct ScriptState {
    pub(crate) file_access: FileAccess,
    pub(crate) base_dir: Option<PathBuf>,
    pub(crate) stdout: String,
    pub(crate) stdout_tx: Option<mpsc::Sender<String>>,
    pub(crate) exit_code: Option<i32>,
    pub(crate) limits: Limits,
    pub(crate) font_library: Arc<FontLibrary>,
    pub(crate) cmap_dirs: Vec<PathBuf>,
    pub(crate) icc_enabled: bool,
    pub(crate) graphics_aa: AntiAliasing,
    pub(crate) text_aa: AntiAliasing,
    pub(crate) load_font_callback: Option<Object>,
}

/// Shared handle to [`ScriptState`].
pub(crate) type SharedScriptState = Rc<RefCell<ScriptState>>;

impl ScriptState {
    pub(crate) fn new(
        file_access: FileAccess,
        base_dir: Option<PathBuf>,
        limits: Limits,
        font_dirs: &[PathBuf],
        cmap_dirs: Vec<PathBuf>,
        stdout_tx: Option<mpsc::Sender<String>>,
    ) -> SharedScriptState {
        let font_library = if font_dirs.is_empty() {
            Arc::new(FontLibrary::bundled().with_system_fonts())
        } else {
            build_font_library(font_dirs)
                .unwrap_or_else(|_| Arc::new(FontLibrary::bundled().with_system_fonts()))
        };
        Rc::new(RefCell::new(Self {
            file_access,
            base_dir,
            stdout: String::new(),
            stdout_tx,
            exit_code: None,
            limits,
            font_library,
            cmap_dirs,
            icc_enabled: true,
            graphics_aa: AntiAliasing::Full,
            text_aa: AntiAliasing::Full,
            load_font_callback: None,
        }))
    }

    pub(crate) fn write_stdout(&mut self, text: &str) {
        self.stdout.push_str(text);
        if let Some(tx) = &self.stdout_tx {
            let _ = tx.send(text.to_owned());
        }
    }

    pub(crate) fn open_options(&self) -> rupdf::OpenOptions {
        let mut opts = rupdf::OpenOptions::default().with_fonts(Arc::clone(&self.font_library));
        opts.limits = self.limits;
        if !self.cmap_dirs.is_empty() {
            opts.cmaps = Some(Arc::new(crate::output_fmt::DirCMapSource::new(
                self.cmap_dirs.clone(),
            )));
        }
        opts
    }

    pub(crate) fn loader_options(&self) -> rupdf_pdf::resource::LoaderOptions {
        let mut opts = rupdf_pdf::resource::LoaderOptions::default();
        opts.fonts = Arc::clone(&self.font_library);
        if !self.cmap_dirs.is_empty() {
            opts.cmaps = Arc::new(crate::output_fmt::DirCMapSource::new(
                self.cmap_dirs.clone(),
            ));
        }
        opts
    }

    /// Validates and resolves `path` against the active [`FileAccess`] policy.
    pub(crate) fn check_path(&self, raw_path: &str, write: bool) -> Result<PathBuf, ScriptError> {
        let candidate = Path::new(raw_path);
        let resolved = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if let Some(base) = &self.base_dir {
            base.join(candidate)
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(candidate)
        };

        match &self.file_access {
            FileAccess::Unrestricted => Ok(if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                PathBuf::from(raw_path)
            }),
            FileAccess::Denied => Err(ScriptError::not_allowed(if write {
                "filesystem write"
            } else {
                "filesystem read"
            })),
            FileAccess::AllowedDirs(dirs) => {
                if raw_path.is_empty() {
                    return Err(ScriptError::not_allowed("empty path"));
                }
                if candidate
                    .components()
                    .any(|comp| matches!(comp, Component::ParentDir))
                {
                    return Err(ScriptError::not_allowed("path outside --allow-dir"));
                }
                if write
                    && !matches!(
                        candidate.components().next_back(),
                        Some(Component::Normal(_))
                    )
                {
                    return Err(ScriptError::not_allowed("path outside --allow-dir"));
                }
                for dir in dirs {
                    let Ok(allowed) = fs::canonicalize(dir) else {
                        continue;
                    };
                    if let Some(checked) = resolve_within_allowed_dir(&resolved, &allowed, write) {
                        return Ok(checked);
                    }
                }
                Err(ScriptError::not_allowed("path outside --allow-dir"))
            }
        }
    }

    /// Reads a file subject to [`FileAccess`].
    pub(crate) fn read_file(&self, path: &str) -> Result<Vec<u8>, ScriptError> {
        let resolved = self.check_path(path, false)?;
        fs::read(&resolved)
            .map_err(|err| ScriptError::error(format!("cannot read {path:?}: {err}")))
    }

    /// Writes a file subject to [`FileAccess`].
    pub(crate) fn write_file(&self, path: &str, data: &[u8]) -> Result<(), ScriptError> {
        let resolved = self.check_path(path, true)?;
        if let Some(parent) = resolved.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| {
                ScriptError::error(format!("cannot create directory for {path:?}: {err}"))
            })?;
        }
        if matches!(self.file_access, FileAccess::AllowedDirs(_))
            && fs::symlink_metadata(&resolved).is_ok_and(|meta| meta.file_type().is_symlink())
        {
            return Err(ScriptError::not_allowed("writing through a symbolic link"));
        }
        fs::write(&resolved, data)
            .map_err(|err| ScriptError::error(format!("cannot write {path:?}: {err}")))
    }
}

/// Resolves `resolved` against canonical `allowed_canonical`, walking upward to the deepest
/// existing ancestor so new subdirectories match canonical prefixes (including Windows `\\?\` and
/// macOS `/private/var`), rejecting `..` suffix components, and rejecting leaf symlinks on write.
fn resolve_within_allowed_dir(
    resolved: &Path,
    allowed_canonical: &Path,
    write: bool,
) -> Option<PathBuf> {
    if write
        && let Ok(meta) = fs::symlink_metadata(resolved)
        && meta.file_type().is_symlink()
    {
        return None;
    }

    let mut cur = resolved.to_path_buf();
    let mut suffix: Vec<OsString> = Vec::new();
    let canon_ancestor = loop {
        match fs::symlink_metadata(&cur) {
            Ok(_) => {
                let canon = fs::canonicalize(&cur).ok()?;
                break canon;
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                match cur.components().next_back()? {
                    Component::Normal(seg) => suffix.push(seg.to_os_string()),
                    _ => return None,
                }
                cur = cur.parent()?.to_path_buf();
            }
            Err(_) => return None,
        }
    };

    if !canon_ancestor.starts_with(allowed_canonical) {
        return None;
    }

    let mut final_path = canon_ancestor;
    for seg in suffix.into_iter().rev() {
        final_path.push(seg);
    }

    if !final_path.starts_with(allowed_canonical) {
        return None;
    }
    if write && let Ok(meta) = fs::symlink_metadata(&final_path) {
        if meta.file_type().is_symlink() {
            return None;
        }
        let canon_final = fs::canonicalize(&final_path).ok()?;
        if !canon_final.starts_with(allowed_canonical) {
            return None;
        }
    }
    Some(final_path)
}

/// Sentinel error name thrown by `quit(code)` so the runner exits cleanly without error text.
pub(crate) const QUIT_SENTINEL: &str = "__RUPDF_QUIT__";

pub(crate) fn arg(args: &[Value], index: usize) -> &Value {
    args.get(index).unwrap_or(&Value::Undefined)
}

pub(crate) fn val_to_f64(
    scope: &mut Scope<'_>,
    v: &Value,
    default: f64,
) -> Result<f64, ScriptError> {
    if v.is_nullish() {
        return Ok(default);
    }
    let n = scope.to_number(v)?;
    if n.is_finite() { Ok(n) } else { Ok(default) }
}

pub(crate) fn val_to_f32(
    scope: &mut Scope<'_>,
    v: &Value,
    default: f32,
) -> Result<f32, ScriptError> {
    Ok(val_to_f64(scope, v, f64::from(default))? as f32)
}

pub(crate) fn val_to_i32(
    scope: &mut Scope<'_>,
    v: &Value,
    default: i32,
) -> Result<i32, ScriptError> {
    Ok(val_to_f64(scope, v, f64::from(default))?.trunc() as i32)
}

pub(crate) fn val_to_usize(
    scope: &mut Scope<'_>,
    v: &Value,
    default: usize,
) -> Result<usize, ScriptError> {
    if v.is_nullish() {
        return Ok(default);
    }
    let n = scope.to_number(v)?;
    if !n.is_finite() || n < 0.0 {
        return Err(ScriptError::range_error("expected non-negative integer"));
    }
    Ok(n.trunc() as usize)
}

pub(crate) fn val_to_string(scope: &mut Scope<'_>, v: &Value) -> Result<String, ScriptError> {
    if v.is_nullish() {
        return Ok(String::new());
    }
    scope.to_text(v)
}

pub(crate) fn val_to_bool(v: &Value, default: bool) -> bool {
    if v.is_nullish() {
        default
    } else {
        v.is_truthy()
    }
}

/// Maximum length accepted for a plain (non-`Array`, non-`Buffer`) array-like object without
/// verifying density via own keys.
const MAX_PLAIN_ARRAY_LIKE_LEN: usize = 65_536;

/// Hard upper bound on bytes extracted from an array-like object.
const MAX_VAL_TO_BYTES_LEN: usize = 64 * 1024 * 1024;

/// Converts a JS `Buffer`, `string`, or numeric byte array into bytes.
pub(crate) fn val_to_bytes(scope: &mut Scope<'_>, v: &Value) -> Result<Vec<u8>, ScriptError> {
    match v {
        Value::Undefined | Value::Null => Ok(Vec::new()),
        Value::String(s) => Ok(s.as_bytes().to_vec()),
        Value::Array(items) => {
            scope.charge(items.len())?;
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                if i.is_multiple_of(64) {
                    scope.charge(64)?;
                }
                let n = scope.to_number(item)?;
                out.push((n.trunc() as i64 & 0xFF) as u8);
            }
            Ok(out)
        }
        Value::Object(obj) => {
            if let Some(buf) = scope.host_value::<JsBuffer>(obj) {
                let bytes = buf.bytes();
                scope.charge(bytes.len())?;
                return Ok(bytes);
            }
            let len_val = scope.get(obj, "length")?;
            if let Some(len) = len_val.as_number()
                && len.is_finite()
                && len >= 0.0
            {
                if len > MAX_VAL_TO_BYTES_LEN as f64 {
                    return Err(ScriptError::MemoryLimit);
                }
                let len = len as usize;
                // Reject huge sparse non-Array/non-Buffer objects (e.g. `{ length: 67108864 }`)
                // before allocating or iterating millions of empty slots.
                if len > MAX_PLAIN_ARRAY_LIKE_LEN {
                    let own_keys = scope.keys(obj)?;
                    if own_keys.len() < len {
                        return Err(ScriptError::MemoryLimit);
                    }
                }
                scope.charge(len)?;
                let mut out = Vec::with_capacity(len);
                for i in 0..len {
                    if i.is_multiple_of(64) {
                        scope.charge(64)?;
                    }
                    let elem = scope.get(obj, &i.to_string())?;
                    let b = scope.to_number(&elem)?;
                    out.push((b.trunc() as i64 & 0xFF) as u8);
                }
                return Ok(out);
            }
            Ok(scope.to_text(v)?.into_bytes())
        }
        other => Ok(scope.to_text(other)?.into_bytes()),
    }
}

/// Reads a numeric property from a JS object without overlapping mutable borrows of `scope`.
fn prop_f32(
    scope: &mut Scope<'_>,
    obj: &Object,
    key: &str,
    default: f32,
) -> Result<f32, ScriptError> {
    let val = scope.get(obj, key)?;
    val_to_f32(scope, &val, default)
}

/// Converts a JS `[a,b,c,d,e,f]` array or `Matrix` host object into [`Matrix`].
pub(crate) fn val_to_matrix(scope: &mut Scope<'_>, v: &Value) -> Result<Matrix, ScriptError> {
    if v.is_nullish() {
        return Ok(Matrix::IDENTITY);
    }
    match v {
        Value::Array(items) if items.len() >= 6 => Ok(Matrix::new(
            val_to_f32(scope, &items[0], 1.0)?,
            val_to_f32(scope, &items[1], 0.0)?,
            val_to_f32(scope, &items[2], 0.0)?,
            val_to_f32(scope, &items[3], 1.0)?,
            val_to_f32(scope, &items[4], 0.0)?,
            val_to_f32(scope, &items[5], 0.0)?,
        )),
        Value::Object(obj) => {
            if let Some(m) = scope.host_value::<JsMatrix>(obj) {
                return Ok(m.get());
            }
            let a = prop_f32(scope, obj, "a", 1.0)?;
            let b = prop_f32(scope, obj, "b", 0.0)?;
            let c = prop_f32(scope, obj, "c", 0.0)?;
            let d = prop_f32(scope, obj, "d", 1.0)?;
            let e = prop_f32(scope, obj, "e", 0.0)?;
            let f = prop_f32(scope, obj, "f", 0.0)?;
            Ok(Matrix::new(a, b, c, d, e, f))
        }
        _ => Err(ScriptError::type_error(
            "expected a Matrix or 6-element number array",
        )),
    }
}

/// Converts [`Matrix`] to a JS `[a, b, c, d, e, f]` array (`MuPDF` standard representation).
#[must_use]
pub(crate) fn matrix_to_js_array(m: Matrix) -> Value {
    Value::Array(vec![
        Value::Number(f64::from(m.a)),
        Value::Number(f64::from(m.b)),
        Value::Number(f64::from(m.c)),
        Value::Number(f64::from(m.d)),
        Value::Number(f64::from(m.e)),
        Value::Number(f64::from(m.f)),
    ])
}

/// Converts a JS `[x0, y0, x1, y1]` array or `Rect` host object into [`Rect`].
pub(crate) fn val_to_rect(scope: &mut Scope<'_>, v: &Value) -> Result<Rect, ScriptError> {
    if v.is_nullish() {
        return Ok(Rect::default());
    }
    match v {
        Value::Array(items) if items.len() >= 4 => Ok(Rect::new(
            val_to_f32(scope, &items[0], 0.0)?,
            val_to_f32(scope, &items[1], 0.0)?,
            val_to_f32(scope, &items[2], 0.0)?,
            val_to_f32(scope, &items[3], 0.0)?,
        )),
        Value::Object(obj) => {
            if let Some(r) = scope.host_value::<JsRect>(obj) {
                return Ok(r.get());
            }
            let x0 = prop_f32(scope, obj, "x0", 0.0)?;
            let y0 = prop_f32(scope, obj, "y0", 0.0)?;
            let x1 = prop_f32(scope, obj, "x1", 0.0)?;
            let y1 = prop_f32(scope, obj, "y1", 0.0)?;
            Ok(Rect::new(x0, y0, x1, y1))
        }
        _ => Err(ScriptError::type_error(
            "expected a Rect or 4-element number array",
        )),
    }
}

/// Converts [`Rect`] to a JS `[x0, y0, x1, y1]` array.
#[must_use]
pub(crate) fn rect_to_js_array(r: Rect) -> Value {
    Value::Array(vec![
        Value::Number(f64::from(r.x0)),
        Value::Number(f64::from(r.y0)),
        Value::Number(f64::from(r.x1)),
        Value::Number(f64::from(r.y1)),
    ])
}

/// Converts a JS `[ulx, uly, urx, ury, llx, lly, lrx, lry]` array or `Quad` host object into [`Quad`].
pub(crate) fn val_to_quad(scope: &mut Scope<'_>, v: &Value) -> Result<Quad, ScriptError> {
    match v {
        Value::Array(items) if items.len() >= 8 => Ok(Quad {
            ul: Point::new(
                val_to_f32(scope, &items[0], 0.0)?,
                val_to_f32(scope, &items[1], 0.0)?,
            ),
            ur: Point::new(
                val_to_f32(scope, &items[2], 0.0)?,
                val_to_f32(scope, &items[3], 0.0)?,
            ),
            ll: Point::new(
                val_to_f32(scope, &items[4], 0.0)?,
                val_to_f32(scope, &items[5], 0.0)?,
            ),
            lr: Point::new(
                val_to_f32(scope, &items[6], 0.0)?,
                val_to_f32(scope, &items[7], 0.0)?,
            ),
        }),
        Value::Object(obj) => {
            if let Some(q) = scope.host_value::<JsQuad>(obj) {
                return Ok(q.get());
            }
            let r = val_to_rect(scope, v)?;
            Ok(Quad::from_rect(r))
        }
        _ => Err(ScriptError::type_error(
            "expected a Quad or 8-element number array",
        )),
    }
}

/// Converts [`Quad`] to a JS 8-element array `[ul.x, ul.y, ur.x, ur.y, ll.x, ll.y, lr.x, lr.y]`.
#[must_use]
pub(crate) fn quad_to_js_array(q: Quad) -> Value {
    Value::Array(vec![
        Value::Number(f64::from(q.ul.x)),
        Value::Number(f64::from(q.ul.y)),
        Value::Number(f64::from(q.ur.x)),
        Value::Number(f64::from(q.ur.y)),
        Value::Number(f64::from(q.ll.x)),
        Value::Number(f64::from(q.ll.y)),
        Value::Number(f64::from(q.lr.x)),
        Value::Number(f64::from(q.lr.y)),
    ])
}

/// Converts a JS `[x, y]` array or `{x, y}` object into [`Point`].
pub(crate) fn val_to_point(scope: &mut Scope<'_>, v: &Value) -> Result<Point, ScriptError> {
    match v {
        Value::Array(items) if items.len() >= 2 => Ok(Point::new(
            val_to_f32(scope, &items[0], 0.0)?,
            val_to_f32(scope, &items[1], 0.0)?,
        )),
        Value::Object(obj) => Ok(Point::new(
            prop_f32(scope, obj, "x", 0.0)?,
            prop_f32(scope, obj, "y", 0.0)?,
        )),
        _ => Err(ScriptError::type_error(
            "expected a [x, y] point array or {x, y} object",
        )),
    }
}

/// Converts a JS [`ColorSpace`] object or name string into [`ColorSpace`].
pub(crate) fn val_to_colorspace(
    scope: &mut Scope<'_>,
    v: &Value,
) -> Result<ColorSpace, ScriptError> {
    if v.is_nullish() {
        return Ok(ColorSpace::device_rgb());
    }
    if let Value::Object(obj) = v
        && let Some(cs) = scope.host_value::<JsColorSpace>(obj)
    {
        return Ok(cs.space().clone());
    }
    let name = scope.to_text(v)?;
    colorspace_from_name(&name)
}

/// Resolves a colorspace name string into a [`ColorSpace`].
pub(crate) fn colorspace_from_name(name: &str) -> Result<ColorSpace, ScriptError> {
    match name.trim().to_ascii_lowercase().as_str() {
        "gray" | "grey" | "devicegray" | "g" => Ok(ColorSpace::device_gray()),
        "rgb" | "devicergb" | "srgb" => Ok(ColorSpace::device_rgb()),
        "bgr" | "devicebgr" => Ok(ColorSpace::device_bgr()),
        "cmyk" | "devicecmyk" => Ok(ColorSpace::device_cmyk()),
        "lab" | "devicelab" | "cielab" => Ok(ColorSpace::lab(
            [0.95047, 1.0, 1.08883],
            [0.0, 0.0, 0.0],
            [-100.0, 100.0, -100.0, 100.0],
        )),
        _ => Err(ScriptError::type_error(format!(
            "unknown colorspace {name:?}"
        ))),
    }
}

/// Converts a JS color array into `Vec<f32>`.
pub(crate) fn val_to_color_vec(scope: &mut Scope<'_>, v: &Value) -> Result<Vec<f32>, ScriptError> {
    match v {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(val_to_f32(scope, item, 0.0)?);
            }
            Ok(out)
        }
        Value::Number(n) => Ok(vec![*n as f32]),
        Value::Undefined | Value::Null => Ok(Vec::new()),
        _ => Err(ScriptError::type_error("expected a color component array")),
    }
}

/// Builds a [`Paint`] from `(colorspace, color_array, alpha)`.
pub(crate) fn val_to_paint(
    scope: &mut Scope<'_>,
    cs_val: &Value,
    color_val: &Value,
    alpha_val: &Value,
) -> Result<Paint, ScriptError> {
    let cs = val_to_colorspace(scope, cs_val)?;
    let mut comps = val_to_color_vec(scope, color_val)?;
    let needed = cs.components();
    if comps.len() < needed {
        comps.resize(needed, 0.0);
    } else if comps.len() > needed {
        comps.truncate(needed);
    }
    let alpha = val_to_f32(scope, alpha_val, 1.0)?.clamp(0.0, 1.0);
    Ok(Paint::new(cs, comps).with_alpha(alpha))
}

/// Converts a JS blend mode name or numeric index into [`BlendMode`].
pub(crate) fn val_to_blend_mode(
    scope: &mut Scope<'_>,
    v: &Value,
) -> Result<BlendMode, ScriptError> {
    if v.is_nullish() {
        return Ok(BlendMode::Normal);
    }
    if let Some(n) = v.as_number() {
        let mode = match n.trunc() as i32 {
            1 => BlendMode::Multiply,
            2 => BlendMode::Screen,
            3 => BlendMode::Overlay,
            4 => BlendMode::Darken,
            5 => BlendMode::Lighten,
            6 => BlendMode::ColorDodge,
            7 => BlendMode::ColorBurn,
            8 => BlendMode::HardLight,
            9 => BlendMode::SoftLight,
            10 => BlendMode::Difference,
            11 => BlendMode::Exclusion,
            12 => BlendMode::Hue,
            13 => BlendMode::Saturation,
            14 => BlendMode::Color,
            15 => BlendMode::Luminosity,
            _ => BlendMode::Normal,
        };
        return Ok(mode);
    }
    let name = scope.to_text(v)?;
    Ok(BlendMode::from_name(&name).unwrap_or(BlendMode::Normal))
}

/// Converts a JS [`crate::script::draw::JsStrokeState`] or plain object into [`StrokeStyle`].
pub(crate) fn val_to_stroke_style(
    scope: &mut Scope<'_>,
    v: &Value,
) -> Result<StrokeStyle, ScriptError> {
    if v.is_nullish() {
        return Ok(StrokeStyle::default());
    }
    if let Value::Object(obj) = v {
        if let Some(st) = scope.host_value::<JsStrokeState>(obj) {
            return Ok(st.style().clone());
        }
        let mut style = StrokeStyle::default();
        let lw = scope.get(obj, "lineWidth")?;
        if !lw.is_nullish() {
            style.width = val_to_f32(scope, &lw, 1.0)?;
        }
        let ml = scope.get(obj, "miterLimit")?;
        if !ml.is_nullish() {
            style.miter_limit = val_to_f32(scope, &ml, 10.0)?;
        }
        let cap = scope.get(obj, "lineCap")?;
        if !cap.is_nullish() {
            let c = parse_line_cap(scope, &cap)?;
            style.start_cap = c;
            style.dash_cap = c;
            style.end_cap = c;
        }
        let join = scope.get(obj, "lineJoin")?;
        if !join.is_nullish() {
            style.join = parse_line_join(scope, &join)?;
        }
        let dp = scope.get(obj, "dashPhase")?;
        if !dp.is_nullish() {
            style.dash_phase = val_to_f32(scope, &dp, 0.0)?;
        }
        let dashes = scope.get(obj, "dashes")?;
        if let Value::Array(items) = dashes {
            let mut vals = Vec::with_capacity(items.len());
            for item in &items {
                vals.push(val_to_f32(scope, item, 0.0)?);
            }
            style.dashes = vals.into();
        }
        return Ok(style);
    }
    Err(ScriptError::type_error(
        "expected a StrokeState or stroke options object",
    ))
}

pub(crate) fn parse_line_cap(scope: &mut Scope<'_>, v: &Value) -> Result<LineCap, ScriptError> {
    if let Some(n) = v.as_number() {
        return Ok(match n.trunc() as i32 {
            1 => LineCap::Round,
            2 => LineCap::Square,
            3 => LineCap::Triangle,
            _ => LineCap::Butt,
        });
    }
    match scope.to_text(v)?.to_ascii_lowercase().as_str() {
        "round" => Ok(LineCap::Round),
        "square" => Ok(LineCap::Square),
        "triangle" => Ok(LineCap::Triangle),
        _ => Ok(LineCap::Butt),
    }
}

pub(crate) fn parse_line_join(scope: &mut Scope<'_>, v: &Value) -> Result<LineJoin, ScriptError> {
    if let Some(n) = v.as_number() {
        return Ok(match n.trunc() as i32 {
            1 => LineJoin::Round,
            2 => LineJoin::Bevel,
            3 => LineJoin::MiterClip,
            _ => LineJoin::Miter,
        });
    }
    match scope.to_text(v)?.to_ascii_lowercase().as_str() {
        "round" => Ok(LineJoin::Round),
        "bevel" => Ok(LineJoin::Bevel),
        "miterclip" | "miter-clip" => Ok(LineJoin::MiterClip),
        _ => Ok(LineJoin::Miter),
    }
}

/// Converts a [`serde_json::Value`] into a JS [`Value`].
pub(crate) fn json_to_js_value(scope: &mut Scope<'_>, v: &JsonValue) -> Result<Value, ScriptError> {
    match v {
        JsonValue::Null => Ok(Value::Null),
        JsonValue::Bool(b) => Ok(Value::Bool(*b)),
        JsonValue::Number(n) => Ok(Value::Number(n.as_f64().unwrap_or(0.0))),
        JsonValue::String(s) => Ok(Value::String(s.clone())),
        JsonValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(json_to_js_value(scope, item)?);
            }
            Ok(Value::Array(out))
        }
        JsonValue::Object(map) => {
            let obj = scope.object()?;
            for (k, val) in map {
                let js_val = json_to_js_value(scope, val)?;
                scope.set(&obj, k, &js_val)?;
            }
            Ok(Value::Object(obj))
        }
    }
}

/// Converts a JS [`Value`] into a [`serde_json::Value`] for `--json` output.
pub(crate) fn js_value_to_json(scope: &mut Scope<'_>, v: &Value, depth: usize) -> JsonValue {
    if depth > 16 {
        return JsonValue::Null;
    }
    match v {
        Value::Undefined | Value::Null => JsonValue::Null,
        Value::Bool(b) => JsonValue::Bool(*b),
        Value::Number(n) => {
            if n.is_finite()
                && n.fract() == 0.0
                && *n >= -9_007_199_254_740_991.0
                && *n <= 9_007_199_254_740_991.0
            {
                JsonValue::Number((*n as i64).into())
            } else {
                serde_json::Number::from_f64(*n).map_or(JsonValue::Null, JsonValue::Number)
            }
        }
        Value::String(s) => JsonValue::String(s.clone()),
        Value::Array(items) => JsonValue::Array(
            items
                .iter()
                .map(|item| js_value_to_json(scope, item, depth + 1))
                .collect(),
        ),
        Value::Object(obj) => {
            if let Ok(keys) = scope.keys(obj) {
                let mut map = Map::new();
                for key in keys {
                    if let Ok(val) = scope.get(obj, &key) {
                        map.insert(key, js_value_to_json(scope, &val, depth + 1));
                    }
                }
                JsonValue::Object(map)
            } else {
                JsonValue::String(scope.to_text(v).unwrap_or_default())
            }
        }
    }
}

/// Converts a JS value (primitive, array, plain object, or `PDFObject`) into a PDF [`PdfObject`].
pub(crate) fn js_value_to_pdf_object(
    scope: &mut Scope<'_>,
    v: &Value,
    depth: usize,
) -> Result<PdfObject, ScriptError> {
    if depth > 64 {
        return Err(ScriptError::DepthLimit);
    }
    match v {
        Value::Undefined | Value::Null => Ok(PdfObject::Null),
        Value::Bool(b) => Ok(PdfObject::Bool(*b)),
        Value::Number(n) => {
            if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                Ok(PdfObject::Int(*n as i64))
            } else {
                Ok(PdfObject::from(*n))
            }
        }
        Value::String(s) => Ok(PdfObject::String(PdfString::from_text(s))),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(js_value_to_pdf_object(scope, item, depth + 1)?);
            }
            Ok(PdfObject::from(out))
        }
        Value::Object(obj) => {
            if let Some(pdf_obj) = scope.host_value::<JsPdfObject>(obj) {
                return Ok(pdf_obj.as_entry_value());
            }
            if let Some(buf) = scope.host_value::<JsBuffer>(obj) {
                return Ok(PdfObject::String(PdfString::new(buf.bytes())));
            }
            let keys = scope.keys(obj)?;
            let mut dict = Dict::new();
            for key in keys {
                let val = scope.get(obj, &key)?;
                let pdf_val = js_value_to_pdf_object(scope, &val, depth + 1)?;
                dict.set(key.as_str(), pdf_val);
            }
            Ok(PdfObject::from(dict))
        }
    }
}

/// Maps a numeric anti-aliasing level (`0..=10`) to [`AntiAliasing`].
pub(crate) fn aa_from_level(level: i32) -> Result<AntiAliasing, ScriptError> {
    match level {
        0 => Ok(AntiAliasing::Off),
        1..=7 => Ok(AntiAliasing::Bits(level as u8)),
        8 => Ok(AntiAliasing::Full),
        9 => Ok(AntiAliasing::CenterOfPixel),
        10 => Ok(AntiAliasing::AnyPartOfPixel),
        _ => Err(ScriptError::range_error(format!(
            "anti-aliasing level {level} out of range (expected 0..=10)"
        ))),
    }
}

/// Maps [`AntiAliasing`] back to its numeric `MuPDF` level (`0..=10`).
#[must_use]
pub(crate) const fn aa_to_level(aa: AntiAliasing) -> i32 {
    match aa {
        AntiAliasing::Off => 0,
        AntiAliasing::Bits(n) => n as i32,
        AntiAliasing::Full => 8,
        AntiAliasing::CenterOfPixel => 9,
        AntiAliasing::AnyPartOfPixel => 10,
    }
}

/// Attaches a named Rust function property to a JS [`Object`].
pub(crate) fn set_fn(
    scope: &mut Scope<'_>,
    target: &Object,
    name: &str,
    arity: usize,
    func: impl Fn(&mut Scope<'_>, &[Value]) -> Result<Value, ScriptError> + 'static,
) -> Result<(), ScriptError> {
    let f = scope.function(name, arity, func)?;
    scope.set(target, name, &Value::Object(f))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use rupdf_js::{RefusingHost, Runtime};

    use super::*;

    static STATE_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = STATE_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "rupdf_script_state_{label}_{}_{}",
                std::process::id(),
                id
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self { path: dir }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn check_path_and_write_file_allow_nested_subdirs_and_block_escapes_and_symlinks() {
        let allowed = TempDir::new("allowed");
        let outside = TempDir::new("outside");
        let outside_file = outside.path.join("outside.txt");
        fs::write(&outside_file, b"keep").expect("write outside");

        let state = ScriptState::new(
            FileAccess::AllowedDirs(vec![allowed.path.clone()]),
            Some(allowed.path.clone()),
            Limits::default(),
            &[],
            Vec::new(),
            None,
        );

        // Nested not-yet-created directory under `--allow-dir` works across Windows/macOS/Linux.
        state
            .borrow()
            .write_file("new_dir/sub/hello.txt", b"ok")
            .expect("nested write inside --allow-dir should succeed");
        assert_eq!(
            fs::read(allowed.path.join("new_dir/sub/hello.txt")).expect("read written"),
            b"ok"
        );

        // Traversal via `..` in nonexistent suffix or escaping root must be rejected.
        assert!(
            state
                .borrow()
                .check_path("nonexistent/../escape.txt", true)
                .is_err()
        );
        assert!(state.borrow().check_path("../outside.txt", true).is_err());

        #[cfg(unix)]
        let symlink_setup = || -> Option<()> {
            use std::os::unix::fs::symlink;
            symlink(&outside_file, allowed.path.join("live_leaf.txt")).expect("live symlink");
            symlink(
                outside.path.join("dangling.txt"),
                allowed.path.join("dangling_leaf.txt"),
            )
            .expect("dangling symlink");
            symlink(&outside.path, allowed.path.join("dir_escape")).expect("dir symlink");
            Some(())
        };
        #[cfg(windows)]
        let symlink_setup = || -> Option<()> {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            if let Err(err) = symlink_file(&outside_file, allowed.path.join("live_leaf.txt")) {
                if err.raw_os_error() == Some(1314) {
                    return None;
                }
                panic!("create live symlink: {err}");
            }
            symlink_file(
                outside.path.join("dangling.txt"),
                allowed.path.join("dangling_leaf.txt"),
            )
            .expect("dangling symlink");
            symlink_dir(&outside.path, allowed.path.join("dir_escape")).expect("dir symlink");
            Some(())
        };

        if symlink_setup().is_some() {
            assert!(
                state.borrow().write_file("live_leaf.txt", b"pwn").is_err(),
                "live leaf symlink write must be rejected"
            );
            assert!(
                state
                    .borrow()
                    .write_file("dangling_leaf.txt", b"pwn")
                    .is_err(),
                "dangling leaf symlink write must be rejected"
            );
            assert!(
                state
                    .borrow()
                    .write_file("dir_escape/new_sub/pwn.txt", b"pwn")
                    .is_err(),
                "new subdir under escaping dir symlink must be rejected"
            );
            assert_eq!(fs::read(&outside_file).expect("outside intact"), b"keep");
        }
    }

    #[test]
    fn val_to_bytes_rejects_huge_sparse_object_with_sandbox_limit_error() {
        let mut runtime = Runtime::new(&Limits::default(), RefusingHost).expect("runtime");
        let err = runtime
            .enter(|scope| {
                let val = scope.evaluate("test.js", "({ length: 67108864 })")?;
                val_to_bytes(scope, &val)
            })
            .expect_err("sparse 64 MiB object must fail with sandbox limit error");
        assert!(
            matches!(err, ScriptError::MemoryLimit | ScriptError::StepLimit),
            "expected sandbox limit error, got {err:?}"
        );
    }
}
