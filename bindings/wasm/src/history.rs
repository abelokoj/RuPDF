//! Shared document session state, snapshot-based undo/redo history, and JSON DTO helpers for
//! `rupdf-wasm`.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use rupdf::{Document, MetadataKey};
use rupdf_core::{Matrix, Quad, Rect};
use rupdf_display::{Destination, DestinationView, Link, LinkTarget, OutlineItem};
use rupdf_pdf::syntax::write::{
    Compression, EncryptionChange, Garbage, StreamMode, WriteMode, WriteOptions,
};
use rupdf_pdf::syntax::{EncryptionMethod, EncryptionSettings, File as PdfFile, Permissions};
use serde::Serialize;

use crate::error::{WasmError, WasmResult};

/// Snapshot-based undo/redo history for mutable PDF documents in WASM.
#[derive(Debug, Clone)]
pub struct PdfSnapshotHistory {
    steps: Vec<(String, PdfFile)>,
    position: usize,
    saved_position: usize,
}

impl PdfSnapshotHistory {
    /// Creates a new history starting from `initial`.
    #[must_use]
    pub fn new(initial: PdfFile) -> Self {
        Self {
            steps: vec![(String::new(), initial)],
            position: 0,
            saved_position: 0,
        }
    }

    /// Returns the current snapshot.
    #[must_use]
    pub fn current(&self) -> &PdfFile {
        &self.steps[self.position].1
    }

    /// Appends a new snapshot, truncating any redo branch ahead of `position`.
    pub fn push(&mut self, name: impl Into<String>, file: PdfFile) {
        self.steps.truncate(self.position + 1);
        self.steps.push((name.into(), file));
        self.position += 1;
        if self.saved_position > self.position {
            self.saved_position = usize::MAX;
        }
    }

    /// Returns whether an undo step is available.
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        self.position > 0
    }

    /// Returns whether a redo step is available.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.position + 1 < self.steps.len()
    }

    /// Returns the name of the operation that [`Self::undo`] would undo.
    #[must_use]
    pub fn undo_name(&self) -> Option<&str> {
        (self.position > 0).then(|| self.steps[self.position].0.as_str())
    }

    /// Returns the name of the operation that [`Self::redo`] would redo.
    #[must_use]
    pub fn redo_name(&self) -> Option<&str> {
        self.steps
            .get(self.position + 1)
            .map(|(name, _)| name.as_str())
    }

    /// Steps back one edit and returns the restored snapshot.
    pub fn undo(&mut self) -> Option<&PdfFile> {
        self.position = self.position.checked_sub(1)?;
        Some(self.current())
    }

    /// Steps forward one edit and returns the replayed snapshot.
    pub fn redo(&mut self) -> Option<&PdfFile> {
        if self.position + 1 >= self.steps.len() {
            return None;
        }
        self.position += 1;
        Some(self.current())
    }

    /// Marks the current snapshot as saved.
    pub const fn mark_saved(&mut self) {
        self.saved_position = self.position;
    }

    /// Returns whether unsaved modifications exist.
    #[must_use]
    pub fn has_unsaved_changes(&self) -> bool {
        self.position != self.saved_position || self.current().is_changed()
    }
}

/// Shared mutable document session held by `Document`, `PDFDocument`, `PDFPage`, `PDFAnnotation`,
/// `PDFWidget`, `PDFObject`, and `OutlineIterator`.
#[derive(Debug)]
pub struct WasmDocState {
    /// Active document snapshot.
    pub document: Document,
    /// Optional undo/redo history for unlocked PDFs.
    pub history: Option<PdfSnapshotHistory>,
    /// Active operation label (`beginOperation` / `endOperation`).
    pub pending_operation: Option<String>,
}

impl WasmDocState {
    /// Wraps an opened [`Document`] in a shared state cell.
    #[must_use]
    pub fn new(document: Document) -> Arc<Mutex<Self>> {
        let history = document.pdf_file().cloned().map(PdfSnapshotHistory::new);
        Arc::new(Mutex::new(Self {
            document,
            history,
            pending_operation: None,
        }))
    }

    /// Returns a cloned [`PdfFile`] snapshot if this document is an unlocked PDF.
    ///
    /// # Errors
    ///
    /// Returns [`WasmError::RuPdf`] (`Error::NotPdf`) for non-PDF or locked documents.
    pub fn pdf_file(&self) -> WasmResult<PdfFile> {
        self.document
            .pdf_file()
            .cloned()
            .ok_or_else(|| WasmError::RuPdf(rupdf::Error::NotPdf))
    }

    /// Commits a new PDF snapshot into `history` and refreshes `document`.
    ///
    /// # Errors
    ///
    /// Returns [`WasmError`] if this document is not a PDF.
    pub fn commit_pdf(&mut self, file: PdfFile, op_name: &str) -> WasmResult<()> {
        let label = self
            .pending_operation
            .as_deref()
            .unwrap_or(op_name)
            .to_owned();
        if let Some(history) = &mut self.history {
            history.push(label, file.clone());
        } else {
            self.history = Some(PdfSnapshotHistory::new(file.clone()));
        }
        self.document = self.document.with_pdf_file(file)?;
        Ok(())
    }

    /// Synchronizes `document` with `history.current()` after undo/redo.
    ///
    /// # Errors
    ///
    /// Returns [`WasmError`] if this document is not a PDF.
    pub fn sync_from_history(&mut self) -> WasmResult<()> {
        if let Some(history) = &self.history {
            let current = history.current().clone();
            self.document = self.document.with_pdf_file(current)?;
        }
        Ok(())
    }
}

/// Converts a 6-element slice `[a, b, c, d, e, f]` into a [`Matrix`] (defaulting to identity).
#[must_use]
pub fn matrix_from_slice(values: &[f32]) -> Matrix {
    if values.len() >= 6 {
        Matrix::new(
            values[0], values[1], values[2], values[3], values[4], values[5],
        )
    } else {
        Matrix::IDENTITY
    }
}

/// Converts a 4-element slice `[x0, y0, x1, y1]` into a [`Rect`].
#[must_use]
pub fn rect_from_slice(values: &[f32]) -> Rect {
    if values.len() >= 4 {
        Rect::new(values[0], values[1], values[2], values[3])
    } else {
        Rect::INVALID
    }
}

/// Converts a [`Rect`] into `[x0, y0, x1, y1]`.
#[must_use]
pub const fn rect_to_array(r: Rect) -> [f32; 4] {
    [r.x0, r.y0, r.x1, r.y1]
}

/// Converts a [`Quad`] into `[ul_x, ul_y, ur_x, ur_y, ll_x, ll_y, lr_x, lr_y]`.
#[must_use]
pub const fn quad_to_array(q: Quad) -> [f32; 8] {
    [
        q.ul.x, q.ul.y, q.ur.x, q.ur.y, q.ll.x, q.ll.y, q.lr.x, q.lr.y,
    ]
}

/// Parses MuPDF/RuPDF metadata key strings into [`MetadataKey`].
#[must_use]
pub fn parse_metadata_key(key: &str) -> Option<MetadataKey> {
    match key.trim().to_ascii_lowercase().as_str() {
        "format" => Some(MetadataKey::Format),
        "encryption" => Some(MetadataKey::Encryption),
        "title" | "info:title" => Some(MetadataKey::Title),
        "author" | "info:author" => Some(MetadataKey::Author),
        "subject" | "info:subject" => Some(MetadataKey::Subject),
        "keywords" | "info:keywords" => Some(MetadataKey::Keywords),
        "creator" | "info:creator" => Some(MetadataKey::Creator),
        "producer" | "info:producer" => Some(MetadataKey::Producer),
        "creationdate" | "info:creationdate" => Some(MetadataKey::CreationDate),
        "moddate" | "modificationdate" | "info:moddate" => Some(MetadataKey::ModificationDate),
        "language" | "lang" => Some(MetadataKey::Language),
        _ => None,
    }
}

fn parse_bool_opt(key: &str, value: &str) -> WasmResult<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" | "on" => Ok(true),
        "no" | "false" | "0" | "off" => Ok(false),
        other => Err(WasmError::InvalidArgument(format!(
            "invalid boolean value {other:?} for PDF save option {key:?}"
        ))),
    }
}

fn parse_permissions_int(value: &str) -> WasmResult<Permissions> {
    let trimmed = value.trim();
    let parsed = if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16)
            .map(|n| n as i32)
            .map_err(|_| ())
    } else {
        trimmed.parse::<i32>().map_err(|_| ())
    };
    parsed.map(Permissions::from_entry).map_err(|()| {
        WasmError::InvalidArgument(format!("invalid permissions integer {trimmed:?}"))
    })
}

/// Parses comma-separated `RuPDF` PDF save option strings into [`WriteOptions`].
///
/// Supports `incremental`, `snapshot`, `compress`/`deflate`, `decompress`/`expand`,
/// `compress-fonts`, `compress-images`, `pretty`, `ascii`, `linear`/`linearize`, `clean`/
/// `deterministic`, `use-objstms`/`object-streams`, `garbage=0..4`, `decrypt`,
/// `encrypt=none|keep|rc4-40|rc4-128|aes-128|aes-256|aes-256-gcm`, `user-password=...`,
/// `owner-password=...`, `permissions=<int>`, and `plain-metadata`.
///
/// # Errors
///
/// Returns [`WasmError::InvalidArgument`] on any unrecognized option name, invalid option value,
/// or conflicting `decrypt` and encryption flags.
pub fn parse_pdf_write_options(raw: &str) -> WasmResult<WriteOptions> {
    let mut opts = WriteOptions::default();
    let mut encrypt_mode: Option<Option<EncryptionMethod>> = None;
    let mut keep_encryption = false;
    let mut decrypt_requested = false;
    let mut user_password: Option<String> = None;
    let mut owner_password: Option<String> = None;
    let mut permissions: Option<Permissions> = None;
    let mut plain_metadata: Option<bool> = None;

    for token in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (key_raw, val_opt) = match token.split_once('=') {
            Some((k, v)) => (k.trim(), Some(v)),
            None => (token, None),
        };
        let key = key_raw.to_ascii_lowercase();
        let val = val_opt.unwrap_or("yes");
        match key.as_str() {
            "incremental" => {
                if parse_bool_opt(&key, val)? {
                    opts.mode = WriteMode::Incremental;
                }
            }
            "snapshot" => {
                if parse_bool_opt(&key, val)? {
                    opts.mode = WriteMode::Snapshot;
                }
            }
            "compress" | "deflate" => {
                if parse_bool_opt(&key, val)? {
                    opts.streams = StreamMode::Compress;
                    opts.compression = Compression::Flate(6);
                } else {
                    opts.streams = StreamMode::Keep;
                }
            }
            "compress-fonts" | "deflate-fonts" => {
                opts.compress_fonts = Some(parse_bool_opt(&key, val)?);
            }
            "compress-images" | "deflate-images" => {
                opts.compress_images = Some(parse_bool_opt(&key, val)?);
            }
            "decompress" | "expand" => {
                if parse_bool_opt(&key, val)? {
                    opts.streams = StreamMode::Decompress;
                } else {
                    opts.streams = StreamMode::Keep;
                }
            }
            "pretty" => opts.pretty = parse_bool_opt(&key, val)?,
            "ascii" => opts.ascii = parse_bool_opt(&key, val)?,
            "linear" | "linearize" => opts.linearize = parse_bool_opt(&key, val)?,
            "clean" | "deterministic" => opts.deterministic = parse_bool_opt(&key, val)?,
            "use-objstms" | "object-streams" => opts.object_streams = parse_bool_opt(&key, val)?,
            "garbage" => {
                opts.garbage = match val.trim().to_ascii_lowercase().as_str() {
                    "0" | "no" | "false" | "none" => Garbage::None,
                    "1" | "yes" | "true" | "unused" => Garbage::Unused,
                    "2" | "compact" => Garbage::Compact,
                    "3" | "deduplicate" => Garbage::MergeDuplicates,
                    "4" | "streams" => Garbage::MergeStreams,
                    other => {
                        return Err(WasmError::InvalidArgument(format!(
                            "invalid garbage level {other:?}; expected 0..=4"
                        )));
                    }
                };
            }
            "decrypt" => {
                if parse_bool_opt(&key, val)? {
                    decrypt_requested = true;
                }
            }
            "encrypt" => {
                let algo = val_opt.ok_or_else(|| {
                    WasmError::InvalidArgument(
                        "encrypt option requires a value (none, keep, rc4-40, rc4-128, aes-128, aes-256, aes-256-gcm)"
                            .to_owned(),
                    )
                })?;
                match algo.trim().to_ascii_lowercase().as_str() {
                    "none" | "no" | "false" | "off" => {
                        encrypt_mode = Some(None);
                        keep_encryption = false;
                    }
                    "keep" => {
                        encrypt_mode = None;
                        keep_encryption = true;
                    }
                    "rc4-40" => encrypt_mode = Some(Some(EncryptionMethod::Rc4Bits40)),
                    "rc4-128" => encrypt_mode = Some(Some(EncryptionMethod::Rc4Bits128)),
                    "aes-128" => encrypt_mode = Some(Some(EncryptionMethod::Aes128)),
                    "aes-256" => encrypt_mode = Some(Some(EncryptionMethod::Aes256)),
                    "aes-256-gcm" => encrypt_mode = Some(Some(EncryptionMethod::Aes256Gcm)),
                    other => {
                        return Err(WasmError::InvalidArgument(format!(
                            "unknown PDF encryption algorithm {other:?}; expected none, rc4-40, rc4-128, aes-128, aes-256, or aes-256-gcm"
                        )));
                    }
                }
            }
            "user-password" => {
                let pw = val_opt.ok_or_else(|| {
                    WasmError::InvalidArgument(
                        "user-password option requires '=' (e.g. user-password=secret)".to_owned(),
                    )
                })?;
                user_password = Some(pw.to_owned());
            }
            "owner-password" => {
                let pw = val_opt.ok_or_else(|| {
                    WasmError::InvalidArgument(
                        "owner-password option requires '=' (e.g. owner-password=secret)"
                            .to_owned(),
                    )
                })?;
                owner_password = Some(pw.to_owned());
            }
            "permissions" => {
                let raw_perm = val_opt.ok_or_else(|| {
                    WasmError::InvalidArgument(
                        "permissions option requires an integer value".to_owned(),
                    )
                })?;
                permissions = Some(parse_permissions_int(raw_perm)?);
            }
            "plain-metadata" => {
                plain_metadata = Some(parse_bool_opt(&key, val)?);
            }
            unknown => {
                return Err(WasmError::InvalidArgument(format!(
                    "unrecognized PDF save option {unknown:?}"
                )));
            }
        }
    }

    let has_enc_params = user_password.is_some()
        || owner_password.is_some()
        || permissions.is_some()
        || plain_metadata.is_some();

    if decrypt_requested {
        if matches!(encrypt_mode, Some(Some(_))) || has_enc_params {
            return Err(WasmError::InvalidArgument(
                "cannot combine decrypt with encrypt, password, or permissions options".to_owned(),
            ));
        }
        opts.encryption = EncryptionChange::Remove;
    } else if let Some(None) = encrypt_mode {
        if has_enc_params {
            return Err(WasmError::InvalidArgument(
                "cannot combine encrypt=none with password or permissions options".to_owned(),
            ));
        }
        opts.encryption = EncryptionChange::Remove;
    } else if let Some(Some(method)) = encrypt_mode {
        opts.encryption = EncryptionChange::Set(EncryptionSettings {
            method,
            user_password: user_password.unwrap_or_default(),
            owner_password: owner_password.unwrap_or_default(),
            permissions: permissions.unwrap_or(Permissions::ALL),
            plain_metadata: plain_metadata.unwrap_or(false),
        });
    } else if has_enc_params {
        if keep_encryption {
            return Err(WasmError::InvalidArgument(
                "cannot combine encrypt=keep with password or permissions options".to_owned(),
            ));
        }
        opts.encryption = EncryptionChange::Set(EncryptionSettings {
            method: EncryptionMethod::Aes256,
            user_password: user_password.unwrap_or_default(),
            owner_password: owner_password.unwrap_or_default(),
            permissions: permissions.unwrap_or(Permissions::ALL),
            plain_metadata: plain_metadata.unwrap_or(false),
        });
    }

    Ok(opts)
}

/// Serializable DTO for a link target or internal destination.
#[derive(Debug, Clone, Serialize)]
pub struct LinkTargetDto {
    /// Target kind (`"internal"`, `"uri"`, `"file"`, `"attachment"`, `"named"`, `"command"`, `"launch"`, `"script"`).
    pub kind: &'static str,
    /// URI or string payload if applicable.
    pub uri: Option<String>,
    /// 0-based page index if internal.
    pub page: Option<usize>,
    /// Internal view fit mode.
    pub view: Option<&'static str>,
    /// Optional x coordinate.
    pub x: Option<f32>,
    /// Optional y coordinate.
    pub y: Option<f32>,
    /// Optional zoom factor.
    pub zoom: Option<f32>,
    /// Optional fit rectangle.
    pub area: Option<[f32; 4]>,
}

impl LinkTargetDto {
    /// Converts a [`Destination`] into a [`LinkTargetDto`].
    #[must_use]
    pub fn from_destination(dest: Destination) -> Self {
        let (view, x, y, zoom, area) = match dest.view {
            DestinationView::Position { x, y, zoom } => ("xyz", x, y, zoom, None),
            DestinationView::Fit => ("fit", None, None, None, None),
            DestinationView::FitWidth(top) => ("fith", None, top, None, None),
            DestinationView::FitHeight(left) => ("fitv", left, None, None, None),
            DestinationView::FitArea(r) => ("fitr", None, None, None, Some(rect_to_array(r))),
            _ => ("fit", None, None, None, None),
        };
        Self {
            kind: "internal",
            uri: Some(format!("#page={}", dest.page + 1)),
            page: Some(dest.page),
            view: Some(view),
            x,
            y,
            zoom,
            area,
        }
    }

    /// Converts a [`LinkTarget`] into a [`LinkTargetDto`].
    #[must_use]
    pub fn from_target(target: &LinkTarget) -> Self {
        match target {
            LinkTarget::Internal(dest) => Self::from_destination(*dest),
            LinkTarget::Uri(uri) => Self {
                kind: "uri",
                uri: Some(uri.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            LinkTarget::File { path, .. } => Self {
                kind: "file",
                uri: Some(path.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            LinkTarget::Attachment { name, .. } => Self {
                kind: "attachment",
                uri: Some(name.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            LinkTarget::Named(name) => Self {
                kind: "named",
                uri: Some(name.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            LinkTarget::Command(cmd) => Self {
                kind: "command",
                uri: Some(cmd.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            LinkTarget::Launch(target) => Self {
                kind: "launch",
                uri: Some(target.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            LinkTarget::Script(script) => Self {
                kind: "script",
                uri: Some(script.clone()),
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
            _ => Self {
                kind: "unknown",
                uri: None,
                page: None,
                view: None,
                x: None,
                y: None,
                zoom: None,
                area: None,
            },
        }
    }
}

/// Serializable DTO for a page [`Link`].
#[derive(Debug, Clone, Serialize)]
pub struct LinkDto {
    /// Bounds `[x0, y0, x1, y1]` in page space.
    pub bounds: [f32; 4],
    /// Destination details.
    pub target: LinkTargetDto,
}

impl LinkDto {
    /// Converts a [`Link`] into a [`LinkDto`].
    #[must_use]
    pub fn from_link(link: &Link) -> Self {
        let bounds = link
            .areas
            .iter()
            .fold(Rect::INVALID, |acc, q| acc.enclose(q.bounds()));
        let bounds = if bounds.is_valid() {
            rect_to_array(bounds)
        } else {
            [0.0; 4]
        };
        Self {
            bounds,
            target: LinkTargetDto::from_target(&link.target),
        }
    }
}

/// Serializable DTO for a document [`OutlineItem`] tree.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineDto {
    /// Display title.
    pub title: String,
    /// Whether child entries are expanded by default.
    pub open: bool,
    /// Optional target destination.
    pub target: Option<LinkTargetDto>,
    /// Nested child outline entries.
    pub children: Vec<Self>,
}

impl OutlineDto {
    /// Recursively converts an [`OutlineItem`] into an [`OutlineDto`].
    #[must_use]
    pub fn from_item(item: &OutlineItem) -> Self {
        Self {
            title: item.title.clone(),
            open: item.open,
            target: item.target.as_ref().map(LinkTargetDto::from_target),
            children: item.children.iter().map(Self::from_item).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rupdf::OpenOptions;
    use rupdf_pdf::syntax::{Dict, Edit};

    #[test]
    fn wasm_doc_state_supports_undo_and_redo() {
        let doc = Document::from_pdf_file(PdfFile::empty(), &OpenOptions::default());
        let state = WasmDocState::new(doc);
        {
            let mut guard = state.lock().expect("lock");
            let file = guard.pdf_file().expect("pdf");
            let mut edit = Edit::new(&file);
            edit.insert_page(0, Dict::new()).expect("insert");
            guard
                .commit_pdf(edit.commit(), "insert page")
                .expect("commit");
            assert_eq!(guard.document.page_count(), 1);
            assert!(guard.history.as_ref().expect("hist").can_undo());
            guard.history.as_mut().expect("hist").undo();
            guard.sync_from_history().expect("sync");
            assert_eq!(guard.document.page_count(), 0);
        }
    }
}
