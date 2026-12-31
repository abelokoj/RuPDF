//! Model Context Protocol (`MCP`) `JSON-RPC` 2.0 stdio server for `RuPDF` (`E-32`).
//!
//! Exposes `RuPDF` document inspection, text extraction, multi-strategy scored table detection,
//! `RAG` chunking, exact/regex/fuzzy search, `PNG` page rendering, `PDF/A` + `PDF/UA` validation,
//! and `AcroForm` listing over newline-delimited `JSON-RPC` 2.0 (`stdin`/`stdout`), enforcing
//! strict [`AllowedRoot`] path sandboxing on every file access.

#![forbid(unsafe_code)]

use std::error::Error as StdError;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

use rupdf::{
    Conformance, Document, InsertTextOptions, OpenOptions, PdfALevel, PdfUaLevel, RenderConfig,
    add_detected_web_links, insert_htmlbox, insert_text, validate_pdf_detailed,
};
use rupdf_codec::image::encode::png;
use rupdf_codec::image::{AlphaMode, ImageData, SampleModel};
use rupdf_color::ColorSpaceKind;
use rupdf_core::{CancelToken, Point, Quad, Rect};
use rupdf_display::{DEFAULT_MAX_EVENTS, MetadataKey, PageOptions};
use rupdf_ocr::{LayoutClassifier, extract_charts_from_display_list, extract_key_value_pairs};
use rupdf_output::{
    ChunkBoundary, ChunkOptions, ExactHtmlOptions, extract_rag_chunks, write_alto_v4,
    write_bbox_layout_xhtml, write_exact_html, write_hocr, write_tsv_words,
};
use rupdf_pdf::content::{CaseSensitivity, PageEditor, TextReplaceOptions};
use rupdf_pdf::interactive::{FieldKind, Form};
use rupdf_pdf::syntax::write::{WriteOptions as PdfSyntaxWriteOptions, save as save_pdf_file};
use rupdf_pdf::writer::{ConformanceReport, ExtendedProfile, check_extended_conformance};
use rupdf_reflow::{TemplateValue, render_docx_template_value, render_html_template_value};
use rupdf_render::{Pixmap, Samples};
use rupdf_stext::{
    Block, BlockContent, CaseMode, FuzzySearchOptions, NeedleSyntax, OcrConfusionWeights,
    OutputFormat as StextFormat, OutputOptions as StextOutputOptions, RunningMarginConfig,
    SearchOptions, Searcher, StextOptions, Table, TableStrategy, TextPage,
    detect_running_headers_footers, detect_tables_with_strategy, extract_mathml_from_page,
    search_fuzzy, strip_running_headers_footers,
};
use serde_json::{Map, Value, json};

/// `MCP` protocol revision advertised by [`McpServer`] during `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// Errors produced by `MCP` configuration, path sandboxing, or server operations.
#[derive(Debug)]
#[non_exhaustive]
pub enum McpError {
    /// Filesystem or stdio I/O error.
    Io(io::Error),
    /// The configured root path is not an existing directory.
    InvalidRoot(String),
    /// A requested document path falls outside every configured [`AllowedRoot`].
    AccessDenied(String),
    /// Invalid tool arguments or request parameters.
    InvalidArgument(String),
    /// Underlying `RuPDF` document processing failure.
    Document(String),
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::InvalidRoot(msg) => write!(f, "invalid allowed root: {msg}"),
            Self::AccessDenied(msg) => write!(f, "path access denied: {msg}"),
            Self::InvalidArgument(msg) => write!(f, "invalid argument: {msg}"),
            Self::Document(msg) => write!(f, "document error: {msg}"),
        }
    }
}

impl StdError for McpError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for McpError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// Canonicalized filesystem directory that [`McpServer`] is permitted to read documents from.
///
/// Every path passed to a tool call is canonicalized and verified to remain inside at least one
/// configured [`AllowedRoot`], preventing `..` traversal and symlink escapes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AllowedRoot {
    canonical: PathBuf,
}

impl AllowedRoot {
    /// Creates an [`AllowedRoot`] after canonicalizing `path` and verifying it is a directory.
    ///
    /// # Errors
    ///
    /// Returns [`McpError::Io`] or [`McpError::InvalidRoot`] if `path` does not exist or is not a
    /// directory.
    pub fn new(path: impl AsRef<Path>) -> Result<Self, McpError> {
        let canonical = fs::canonicalize(path.as_ref())?;
        if !canonical.is_dir() {
            return Err(McpError::InvalidRoot(format!(
                "{} is not a directory",
                canonical.display()
            )));
        }
        Ok(Self { canonical })
    }

    /// Returns the canonical root directory path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.canonical
    }

    /// Resolves `candidate` within this root if it exists and stays inside [`Self::path`].
    #[must_use]
    pub fn resolve_within(&self, candidate: &Path) -> Option<PathBuf> {
        let joined = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.canonical.join(candidate)
        };
        let resolved = fs::canonicalize(&joined).ok()?;
        resolved.starts_with(&self.canonical).then_some(resolved)
    }
}

/// Runtime limits and path sandbox configuration for [`McpServer`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct McpConfig {
    /// Directories from which tools may open documents. Empty denies all file access.
    pub allowed_roots: Vec<AllowedRoot>,
    /// Maximum rendering resolution allowed for `rupdf_render_page` (default `300.0`).
    pub max_render_dpi: f32,
    /// Maximum number of pages processed in a single multi-page tool call (default `200`).
    pub max_pages_per_call: usize,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            allowed_roots: Vec::new(),
            max_render_dpi: 300.0,
            max_pages_per_call: 200,
        }
    }
}

/// Stateful `MCP` `JSON-RPC` 2.0 server backed by `RuPDF`.
#[derive(Debug, Clone)]
pub struct McpServer {
    config: McpConfig,
    initialized: bool,
}

impl McpServer {
    /// Creates a new `MCP` server enforcing `config`.
    #[must_use]
    pub const fn new(config: McpConfig) -> Self {
        Self {
            config,
            initialized: false,
        }
    }

    /// Returns the active server configuration.
    #[must_use]
    pub const fn config(&self) -> &McpConfig {
        &self.config
    }

    /// Runs a newline-delimited `JSON-RPC` 2.0 session reading from `reader` and writing responses
    /// to `writer` until EOF.
    ///
    /// # Errors
    ///
    /// Returns [`io::Error`] if reading from `reader` or writing to `writer` fails.
    pub fn run_stdio<R: BufRead, W: Write>(&mut self, reader: R, writer: &mut W) -> io::Result<()> {
        for line_res in reader.lines() {
            let line = line_res?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(reply) = self.handle_message(trimmed) {
                writer.write_all(reply.as_bytes())?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Processes a single `JSON-RPC` 2.0 message line and returns an optional serialized JSON
    /// response (`None` for notifications).
    #[must_use]
    pub fn handle_message(&mut self, raw: &str) -> Option<String> {
        let parsed: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => {
                return Some(
                    json_rpc_error(Value::Null, -32700, format!("parse error: {err}")).to_string(),
                );
            }
        };

        let Some(obj) = parsed.as_object() else {
            return Some(
                json_rpc_error(Value::Null, -32600, "request must be a JSON object").to_string(),
            );
        };

        let id = obj.get("id").cloned();
        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return id.map(|req_id| {
                json_rpc_error(req_id, -32600, "missing string 'method'").to_string()
            });
        };

        let params = obj
            .get("params")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new()));

        // Notifications have no `id` (or use the `notifications/` namespace) and receive no reply.
        if id.is_none() || method.starts_with("notifications/") {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        }
        let req_id = id.unwrap_or(Value::Null);

        let response = match method {
            "initialize" => {
                self.initialized = true;
                json_rpc_ok(
                    req_id,
                    json!({
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "capabilities": {
                            "tools": {
                                "listChanged": false
                            }
                        },
                        "serverInfo": {
                            "name": "rupdf-mcp",
                            "version": rupdf_core::BUILD_VERSION,
                            "releaseDate": rupdf_core::RELEASE_DATE
                        }
                    }),
                )
            }
            "ping" => json_rpc_ok(req_id, json!({})),
            "tools/list" => json_rpc_ok(req_id, json!({ "tools": tool_definitions() })),
            "tools/call" => self.handle_tool_call(req_id, &params),
            other => json_rpc_error(req_id, -32601, format!("method not found: {other}")),
        };

        Some(response.to_string())
    }

    fn handle_tool_call(&self, req_id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return json_rpc_error(req_id, -32602, "tools/call requires string 'name'");
        };
        let args = params
            .get("arguments")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        let outcome = match name {
            "rupdf_info" => self.tool_info(&args),
            "rupdf_extract_text" => self.tool_extract_text(&args),
            "rupdf_extract_tables" => self.tool_extract_tables(&args),
            "rupdf_extract_chunks" => self.tool_extract_chunks(&args),
            "rupdf_search" => self.tool_search(&args),
            "rupdf_render_page" => self.tool_render_page(&args),
            "rupdf_validate" => self.tool_validate(&args),
            "rupdf_list_forms" => self.tool_list_forms(&args),
            "rupdf_edit" => self.tool_edit(&args),
            "rupdf_template" => self.tool_template(&args),
            "rupdf_intel" => self.tool_intel(&args),
            unknown => {
                return json_rpc_error(req_id, -32602, format!("unknown tool: {unknown}"));
            }
        };

        match outcome {
            Ok(content_blocks) => json_rpc_ok(
                req_id,
                json!({
                    "content": content_blocks,
                    "isError": false
                }),
            ),
            Err(err) => json_rpc_ok(
                req_id,
                json!({
                    "content": [
                        {
                            "type": "text",
                            "text": err.to_string()
                        }
                    ],
                    "isError": true
                }),
            ),
        }
    }

    /// Resolves `raw_path` strictly inside the configured [`AllowedRoot`] sandbox.
    ///
    /// # Errors
    ///
    /// Returns [`McpError::AccessDenied`] if no allowed roots are configured or `raw_path` lies
    /// outside every allowed root.
    pub fn resolve_path(&self, raw_path: &str) -> Result<PathBuf, McpError> {
        if self.config.allowed_roots.is_empty() {
            return Err(McpError::AccessDenied(
                "no allowed roots configured for MCP server".to_owned(),
            ));
        }
        let candidate = Path::new(raw_path);
        for root in &self.config.allowed_roots {
            if let Some(resolved) = root.resolve_within(candidate) {
                return Ok(resolved);
            }
        }
        Err(McpError::AccessDenied(format!(
            "path {raw_path:?} is outside allowed roots or does not exist"
        )))
    }

    /// Resolves a writable output path strictly inside the configured [`AllowedRoot`] sandbox.
    ///
    /// Walks upward to the deepest existing ancestor, canonicalizes it, verifies it remains inside
    /// an [`AllowedRoot`], rejects non-normal trailing components (such as `..`), and immediately
    /// rejects any live or dangling symbolic link at the destination path.
    ///
    /// # Errors
    ///
    /// Returns [`McpError::AccessDenied`] if no allowed root contains the target path, if a
    /// traversal component escapes the sandbox, or if the destination is a symbolic link.
    pub fn resolve_output_path(&self, raw_path: &str) -> Result<PathBuf, McpError> {
        if self.config.allowed_roots.is_empty() {
            return Err(McpError::AccessDenied(
                "no allowed roots configured for MCP server".to_owned(),
            ));
        }
        let candidate = Path::new(raw_path);
        if candidate
            .components()
            .any(|comp| matches!(comp, Component::ParentDir))
        {
            return Err(McpError::AccessDenied(format!(
                "output path {raw_path:?} contains disallowed parent directory traversal"
            )));
        }
        let has_normal_leaf = matches!(
            candidate.components().next_back(),
            Some(Component::Normal(_))
        );
        if !has_normal_leaf || candidate.file_name().is_none_or(|n| n.is_empty()) {
            return Err(McpError::InvalidArgument(format!(
                "invalid output path {raw_path:?}"
            )));
        }

        for root in &self.config.allowed_roots {
            let joined = if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                root.path().join(candidate)
            };
            if let Some(final_path) = resolve_output_within_root(&joined, root.path()) {
                return Ok(final_path);
            }
        }
        Err(McpError::AccessDenied(format!(
            "output path {raw_path:?} is outside allowed roots or targets a symbolic link"
        )))
    }

    fn open_document(&self, args: &Map<String, Value>) -> Result<(PathBuf, Document), McpError> {
        let raw_path = required_str(args, "path")?;
        let resolved = self.resolve_path(raw_path)?;
        let mut opts = OpenOptions::default();
        if let Some(pw) = args.get("password").and_then(Value::as_str) {
            opts = opts.with_password(pw);
        }
        let doc = Document::open_with(&resolved, &opts)
            .map_err(|err| McpError::Document(err.to_string()))?;
        if doc.needs_password() {
            return Err(McpError::Document(
                "document is encrypted; provide 'password'".to_owned(),
            ));
        }
        Ok((resolved, doc))
    }

    fn select_pages(
        &self,
        args: &Map<String, Value>,
        total_pages: usize,
    ) -> Result<Vec<usize>, McpError> {
        let limit = self.config.max_pages_per_call.max(1);
        let Some(raw) = args.get("pages") else {
            return Ok((0..total_pages.min(limit)).collect());
        };
        let mut selected = Vec::new();
        match raw {
            Value::Array(items) => {
                for item in items {
                    let idx = item
                        .as_u64()
                        .and_then(|v| usize::try_from(v).ok())
                        .ok_or_else(|| {
                            McpError::InvalidArgument(
                                "'pages' entries must be 0-based integers".to_owned(),
                            )
                        })?;
                    if idx >= total_pages {
                        return Err(McpError::InvalidArgument(format!(
                            "page index {idx} out of range for {total_pages} pages"
                        )));
                    }
                    selected.push(idx);
                }
            }
            Value::String(spec) => {
                // Accept 1-based human page specs like "1-3,5".
                for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some((a_s, b_s)) = part.split_once('-') {
                        let a: usize = a_s.trim().parse().map_err(|_| {
                            McpError::InvalidArgument(format!("invalid page range {part:?}"))
                        })?;
                        let b: usize = b_s.trim().parse().map_err(|_| {
                            McpError::InvalidArgument(format!("invalid page range {part:?}"))
                        })?;
                        if a == 0 || b == 0 || a > b || b > total_pages {
                            return Err(McpError::InvalidArgument(format!(
                                "page range {part:?} out of range (1..={total_pages})"
                            )));
                        }
                        selected.extend((a - 1)..b);
                    } else {
                        let p: usize = part.parse().map_err(|_| {
                            McpError::InvalidArgument(format!("invalid page number {part:?}"))
                        })?;
                        if p == 0 || p > total_pages {
                            return Err(McpError::InvalidArgument(format!(
                                "page {p} out of range (1..={total_pages})"
                            )));
                        }
                        selected.push(p - 1);
                    }
                }
            }
            _ => {
                return Err(McpError::InvalidArgument(
                    "'pages' must be an array of 0-based indices or a 1-based range string"
                        .to_owned(),
                ));
            }
        }
        selected.truncate(limit);
        Ok(selected)
    }

    // ---------------------------------------------------------------------
    // Tool 1: rupdf_info
    // ---------------------------------------------------------------------

    fn tool_info(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (path, doc) = self.open_document(args)?;
        let page_count = doc
            .try_page_count(doc.cancel_token())
            .map_err(|err| McpError::Document(err.to_string()))?;
        let mut page_sizes = Vec::new();
        for idx in 0..page_count.min(self.config.max_pages_per_call) {
            if let Ok(bounds) = doc.page_bounds(idx) {
                page_sizes.push(json!({
                    "page": idx,
                    "width": bounds.width(),
                    "height": bounds.height(),
                }));
            }
        }
        let payload = json!({
            "path": path.display().to_string(),
            "format": format!("{:?}", doc.format()),
            "page_count": page_count,
            "is_encrypted": doc.pdf_file().is_some_and(rupdf_pdf::syntax::File::is_encrypted),
            "outline_items": doc.outline().len(),
            "metadata": {
                "format": doc.metadata(MetadataKey::Format),
                "encryption": doc.metadata(MetadataKey::Encryption),
                "title": doc.metadata(MetadataKey::Title),
                "author": doc.metadata(MetadataKey::Author),
                "subject": doc.metadata(MetadataKey::Subject),
                "keywords": doc.metadata(MetadataKey::Keywords),
                "creator": doc.metadata(MetadataKey::Creator),
                "producer": doc.metadata(MetadataKey::Producer),
                "creation_date": doc.metadata(MetadataKey::CreationDate),
                "modification_date": doc.metadata(MetadataKey::ModificationDate),
                "language": doc.metadata(MetadataKey::Language),
            },
            "pages": page_sizes,
        });
        Ok(vec![text_content(payload.to_string())])
    }

    // ---------------------------------------------------------------------
    // Tool 2: rupdf_extract_text
    // ---------------------------------------------------------------------

    fn tool_extract_text(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let total = doc
            .try_page_count(doc.cancel_token())
            .map_err(|err| McpError::Document(err.to_string()))?;
        let pages_idx = self.select_pages(args, total)?;

        let mut stext_opts = StextOptions::semantic();
        if let Some(clip_val) = args.get("clip") {
            stext_opts.clip_rect = Some(parse_clip_value(clip_val)?);
        }

        let cancel = CancelToken::new();
        let mut text_pages = Vec::with_capacity(pages_idx.len());
        for &idx in &pages_idx {
            let tp = doc
                .page(idx)
                .and_then(|p| p.text_with(&stext_opts, &cancel))
                .map_err(|err| McpError::Document(err.to_string()))?;
            text_pages.push(tp);
        }

        if args
            .get("strip_headers")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && text_pages.len() >= 2
        {
            let margins =
                detect_running_headers_footers(&text_pages, &RunningMarginConfig::default());
            text_pages = text_pages
                .iter()
                .map(|p| strip_running_headers_footers(p, &margins))
                .collect();
        }

        let format = args
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or("text")
            .to_ascii_lowercase();

        let mut buf = Vec::new();
        match format.as_str() {
            "text" | "txt" => {
                for (i, tp) in text_pages.iter().enumerate() {
                    if i > 0 {
                        buf.push(0x0C);
                    }
                    tp.write_to(
                        &mut buf,
                        StextFormat::Text,
                        i + 1,
                        &StextOutputOptions::default(),
                    )
                    .map_err(McpError::Io)?;
                }
            }
            "markdown" | "md" => {
                for (i, tp) in text_pages.iter().enumerate() {
                    if i > 0 {
                        buf.extend_from_slice(b"\n\n---\n\n");
                    }
                    tp.write_to(
                        &mut buf,
                        StextFormat::Markdown,
                        i + 1,
                        &StextOutputOptions::default(),
                    )
                    .map_err(McpError::Io)?;
                }
            }
            "tsv" => write_tsv_words(&text_pages, &mut buf)
                .map_err(|err| McpError::Document(err.to_string()))?,
            "bbox-layout" | "bbox" => write_bbox_layout_xhtml(&text_pages, &mut buf)
                .map_err(|err| McpError::Document(err.to_string()))?,
            "hocr" => write_hocr(&text_pages, &mut buf)
                .map_err(|err| McpError::Document(err.to_string()))?,
            "alto" => write_alto_v4(&text_pages, &mut buf)
                .map_err(|err| McpError::Document(err.to_string()))?,
            "exact_html" | "exact-html" => {
                write_exact_html(&text_pages, &ExactHtmlOptions::default(), &mut buf)
                    .map_err(|err| McpError::Document(err.to_string()))?;
            }
            other => {
                return Err(McpError::InvalidArgument(format!(
                    "unsupported text format {other:?}"
                )));
            }
        }

        let text = String::from_utf8_lossy(&buf).into_owned();
        Ok(vec![text_content(text)])
    }

    // ---------------------------------------------------------------------
    // Tool 3: rupdf_extract_tables
    // ---------------------------------------------------------------------

    fn tool_extract_tables(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let total = doc
            .try_page_count(doc.cancel_token())
            .map_err(|err| McpError::Document(err.to_string()))?;
        let pages_idx = self.select_pages(args, total)?;

        let strategy = match args
            .get("strategy")
            .and_then(Value::as_str)
            .unwrap_or("auto")
            .to_ascii_lowercase()
            .as_str()
        {
            "auto" => TableStrategy::Auto,
            "lattice" => TableStrategy::Lattice,
            "stream" => TableStrategy::Stream,
            "grid" => TableStrategy::Grid,
            "hybrid" => TableStrategy::Hybrid,
            other => {
                return Err(McpError::InvalidArgument(format!(
                    "invalid table strategy {other:?}; expected auto, lattice, stream, grid, or hybrid"
                )));
            }
        };

        let mut stext_opts = StextOptions::semantic();
        stext_opts.vectors = true;
        let cancel = CancelToken::new();
        let mut all_tables = Vec::new();

        for &page_idx in &pages_idx {
            let tp = doc
                .page(page_idx)
                .and_then(|p| p.text_with(&stext_opts, &cancel))
                .map_err(|err| McpError::Document(err.to_string()))?;
            for scored in detect_tables_with_strategy(&tp, strategy) {
                let grid = table_to_string_rows(&tp, &scored.table);
                all_tables.push(json!({
                    "page": page_idx,
                    "strategy": format!("{:?}", scored.strategy),
                    "rows": scored.table.rows(),
                    "columns": scored.table.columns(),
                    "score": {
                        "overall": scored.score.overall,
                        "alignment": scored.score.alignment,
                        "completeness": scored.score.completeness,
                        "ruling_support": scored.score.ruling_support,
                        "regularity": scored.score.regularity,
                    },
                    "cells": grid,
                }));
            }
        }

        let payload = json!({ "tables": all_tables });
        Ok(vec![text_content(payload.to_string())])
    }

    // ---------------------------------------------------------------------
    // Tool 4: rupdf_extract_chunks
    // ---------------------------------------------------------------------

    fn tool_extract_chunks(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let total = doc
            .try_page_count(doc.cancel_token())
            .map_err(|err| McpError::Document(err.to_string()))?;
        let pages_idx = self.select_pages(args, total)?;

        let cancel = CancelToken::new();
        let stext_opts = StextOptions::semantic();
        let mut text_pages = Vec::with_capacity(pages_idx.len());
        for &idx in &pages_idx {
            let tp = doc
                .page(idx)
                .and_then(|p| p.text_with(&stext_opts, &cancel))
                .map_err(|err| McpError::Document(err.to_string()))?;
            text_pages.push(tp);
        }

        if args
            .get("strip_headers")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && text_pages.len() >= 2
        {
            let margins =
                detect_running_headers_footers(&text_pages, &RunningMarginConfig::default());
            text_pages = text_pages
                .iter()
                .map(|p| strip_running_headers_footers(p, &margins))
                .collect();
        }

        let max_tokens = args
            .get("max_tokens")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(512);
        let overlap_tokens = args
            .get("overlap_tokens")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(64);
        let boundary = if args
            .get("fixed_size")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            ChunkBoundary::FixedSize
        } else {
            ChunkBoundary::HeadingAware
        };

        let mut chunk_opts = ChunkOptions::default();
        chunk_opts.max_tokens = max_tokens;
        chunk_opts.overlap_tokens = overlap_tokens;
        chunk_opts.boundary = boundary;
        let chunks = extract_rag_chunks(&text_pages, &chunk_opts);

        let chunk_values: Vec<Value> = chunks
            .iter()
            .map(|c| {
                let bboxes: Vec<Value> = c
                    .bboxes
                    .iter()
                    .map(|b| {
                        json!({
                            "page": pages_idx.get(b.page).copied().unwrap_or(b.page),
                            "x0": b.bbox.x0,
                            "y0": b.bbox.y0,
                            "x1": b.bbox.x1,
                            "y1": b.bbox.y1,
                        })
                    })
                    .collect();
                json!({
                    "id": c.id,
                    "page_start": pages_idx.get(c.page_start).copied().unwrap_or(c.page_start),
                    "page_end": pages_idx.get(c.page_end).copied().unwrap_or(c.page_end),
                    "heading_path": c.heading_path,
                    "text": c.text,
                    "token_estimate": c.token_estimate,
                    "bboxes": bboxes,
                })
            })
            .collect();

        Ok(vec![text_content(
            json!({ "chunks": chunk_values }).to_string(),
        )])
    }

    // ---------------------------------------------------------------------
    // Tool 5: rupdf_search
    // ---------------------------------------------------------------------

    fn tool_search(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let query = required_str(args, "query")?;
        let total = doc
            .try_page_count(doc.cancel_token())
            .map_err(|err| McpError::Document(err.to_string()))?;
        let pages_idx = self.select_pages(args, total)?;

        let mode = args
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("text")
            .to_ascii_lowercase();
        let case_sensitive = args
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let cancel = CancelToken::new();
        let stext_opts = StextOptions::default();
        let mut hits_json = Vec::new();

        if mode == "fuzzy" {
            let max_distance = args
                .get("max_distance")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(2);
            let min_similarity = args
                .get("min_similarity")
                .and_then(Value::as_f64)
                .map_or(0.7_f32, |v| v as f32);
            let mut fuzzy_opts = FuzzySearchOptions::default();
            fuzzy_opts.max_distance = max_distance;
            fuzzy_opts.min_similarity = min_similarity;
            fuzzy_opts.ocr_confusion_weights = OcrConfusionWeights::Enabled;
            fuzzy_opts.case_mode = if case_sensitive {
                CaseMode::Sensitive
            } else {
                CaseMode::Insensitive
            };
            for &page_idx in &pages_idx {
                let tp = doc
                    .page(page_idx)
                    .and_then(|p| p.text_with(&stext_opts, &cancel))
                    .map_err(|err| McpError::Document(err.to_string()))?;
                for hit in search_fuzzy(&tp, page_idx, query, &fuzzy_opts) {
                    let quads: Vec<Value> = hit.quads.iter().map(quad_to_json).collect();
                    hits_json.push(json!({
                        "page": hit.page,
                        "text": hit.text,
                        "distance": hit.distance,
                        "similarity": hit.similarity,
                        "quads": quads,
                    }));
                }
            }
        } else {
            let syntax = match mode.as_str() {
                "text" => NeedleSyntax::Text,
                "exact" => NeedleSyntax::Exact,
                "regex" | "regexp" => NeedleSyntax::Regexp,
                other => {
                    return Err(McpError::InvalidArgument(format!(
                        "invalid search mode {other:?}; expected text, exact, regex, or fuzzy"
                    )));
                }
            };
            let search_opts = SearchOptions {
                syntax,
                ignore_case: !case_sensitive,
                ..SearchOptions::default()
            };
            let searcher = Searcher::new([query], &search_opts)
                .map_err(|err| McpError::InvalidArgument(err.to_string()))?;
            for &page_idx in &pages_idx {
                let tp = doc
                    .page(page_idx)
                    .and_then(|p| p.text_with(&stext_opts, &cancel))
                    .map_err(|err| McpError::Document(err.to_string()))?;
                for hit in searcher.search_page(&tp, page_idx) {
                    let text = tp.copy(hit.chars.clone());
                    let quads: Vec<Value> = hit.quads.iter().map(quad_to_json).collect();
                    hits_json.push(json!({
                        "page": hit.page,
                        "text": text,
                        "quads": quads,
                    }));
                }
            }
        }

        let payload = json!({
            "query": query,
            "mode": mode,
            "count": hits_json.len(),
            "hits": hits_json,
        });
        Ok(vec![text_content(payload.to_string())])
    }

    // ---------------------------------------------------------------------
    // Tool 6: rupdf_render_page
    // ---------------------------------------------------------------------

    fn tool_render_page(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let page_idx = args
            .get("page")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(0);
        let raw_dpi = args
            .get("dpi")
            .and_then(Value::as_f64)
            .map_or(144.0_f32, |v| v as f32);
        let dpi = if raw_dpi.is_finite() {
            raw_dpi.clamp(18.0, self.config.max_render_dpi.max(18.0))
        } else {
            144.0
        };

        let page = doc
            .page(page_idx)
            .map_err(|err| McpError::Document(err.to_string()))?;
        let pixmap = page
            .render(&RenderConfig::for_dpi(dpi))
            .map_err(|err| McpError::Document(err.to_string()))?;
        let img = pixmap_to_image(&pixmap);
        let png_bytes = png(&img).map_err(|err| McpError::Document(err.to_string()))?;
        let b64 = base64_encode(&png_bytes);

        Ok(vec![
            json!({
                "type": "image",
                "data": b64,
                "mimeType": "image/png",
            }),
            text_content(
                json!({
                    "page": page_idx,
                    "dpi": dpi,
                    "width": pixmap.width(),
                    "height": pixmap.height(),
                    "bytes": png_bytes.len(),
                })
                .to_string(),
            ),
        ])
    }

    // ---------------------------------------------------------------------
    // Tool 7: rupdf_validate
    // ---------------------------------------------------------------------

    fn tool_validate(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let mut pdf_a: Option<PdfALevel> = None;
        let mut extended_pdf_a: Option<ExtendedProfile> = None;
        if let Some(raw) = args.get("pdfa").and_then(Value::as_str) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                match trimmed.to_ascii_lowercase().as_str() {
                    "1b" | "a-1b" | "pdfa-1b" | "pdf/a-1b" => pdf_a = Some(PdfALevel::A1b),
                    "1a" | "a-1a" | "pdfa-1a" | "pdf/a-1a" => pdf_a = Some(PdfALevel::A1a),
                    "2b" | "a-2b" | "pdfa-2b" | "pdf/a-2b" => pdf_a = Some(PdfALevel::A2b),
                    "2u" | "a-2u" | "pdfa-2u" | "pdf/a-2u" => pdf_a = Some(PdfALevel::A2u),
                    "2a" | "a-2a" | "pdfa-2a" | "pdf/a-2a" => pdf_a = Some(PdfALevel::A2a),
                    "3b" | "a-3b" | "pdfa-3b" | "pdf/a-3b" => pdf_a = Some(PdfALevel::A3b),
                    "3u" | "a-3u" | "pdfa-3u" | "pdf/a-3u" => {
                        extended_pdf_a = Some(ExtendedProfile::PdfA3u);
                    }
                    "3a" | "a-3a" | "pdfa-3a" | "pdf/a-3a" => {
                        extended_pdf_a = Some(ExtendedProfile::PdfA3a);
                    }
                    "4" | "a-4" | "pdfa-4" | "pdf/a-4" => pdf_a = Some(PdfALevel::A4),
                    "4e" | "a-4e" | "pdfa-4e" | "pdf/a-4e" => pdf_a = Some(PdfALevel::A4e),
                    "4f" | "a-4f" | "pdfa-4f" | "pdf/a-4f" => pdf_a = Some(PdfALevel::A4f),
                    other => {
                        return Err(McpError::InvalidArgument(format!(
                            "unsupported pdfa level {other:?}; expected 1b, 1a, 2b, 2u, 2a, 3b, 3u, 3a, 4, 4e, or 4f"
                        )));
                    }
                }
            }
        }
        let pdf_ua = match args.get("pdfua").and_then(Value::as_str) {
            None | Some("") => None,
            Some(raw) => Some(match raw.trim().to_ascii_lowercase().as_str() {
                "1" | "ua-1" | "pdf/ua-1" => PdfUaLevel::Ua1,
                "2" | "ua-2" | "pdf/ua-2" => PdfUaLevel::Ua2,
                other => {
                    return Err(McpError::InvalidArgument(format!(
                        "unsupported pdfua level {other:?}; expected 1 or 2"
                    )));
                }
            }),
        };

        let target = Conformance { pdf_a, pdf_ua };
        let report = validate_pdf_detailed(&doc, target)
            .map_err(|err| McpError::Document(err.to_string()))?;
        let extended_report = match (extended_pdf_a, doc.pdf_file()) {
            (Some(profile), Some(pdf_file)) => Some(check_extended_conformance(pdf_file, profile)),
            (Some(_), None) => {
                return Err(McpError::InvalidArgument(
                    "PDF/A validation requires a PDF document".to_owned(),
                ));
            }
            (None, _) => None,
        };

        let syntax_problems: Vec<Value> = report
            .syntax
            .problems
            .iter()
            .map(|p| {
                json!({
                    "object": p.object.map(|id| id.to_string()),
                    "message": p.message,
                    "is_fixed": p.is_fixed,
                })
            })
            .collect();
        let mut violations: Vec<Value> = report
            .conformance
            .violations
            .iter()
            .map(|v| {
                json!({
                    "standard": v.standard,
                    "clause": v.clause,
                    "message": v.message,
                    "object": v.object.map(|id| id.to_string()),
                })
            })
            .collect();
        if let Some(ref ext) = extended_report {
            for v in &ext.violations {
                violations.push(json!({
                    "standard": v.standard,
                    "clause": v.clause,
                    "message": v.message,
                    "object": v.object.map(|id| id.to_string()),
                }));
            }
        }
        let valid = report.is_valid()
            && extended_report
                .as_ref()
                .is_none_or(ConformanceReport::is_conformant);
        let conformance_label = extended_pdf_a
            .map(|p| p.label().to_owned())
            .unwrap_or_else(|| report.conformance.conformance.to_string());

        let payload = json!({
            "valid": valid,
            "conformance": conformance_label,
            "syntax_problems": syntax_problems,
            "violations": violations,
        });
        Ok(vec![text_content(payload.to_string())])
    }

    // ---------------------------------------------------------------------
    // Tool 8: rupdf_list_forms
    // ---------------------------------------------------------------------

    fn tool_list_forms(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let Some(pdf_file) = doc.pdf_file() else {
            return Err(McpError::Document(
                "rupdf_list_forms requires a PDF document".to_owned(),
            ));
        };
        let form = Form::new(pdf_file);
        let fields_json: Vec<Value> = form
            .fields()
            .iter()
            .map(|field| {
                let kind = field.kind().map(FieldKind::js_name).unwrap_or("unknown");
                let opts: Vec<Value> = field
                    .options()
                    .into_iter()
                    .map(|o| json!({ "export": o.export, "label": o.label }))
                    .collect();
                json!({
                    "name": field.full_name(),
                    "kind": kind,
                    "value": field.value().to_plain_string(),
                    "default_value": field.default_value().to_plain_string(),
                    "read_only": field.is_read_only(),
                    "required": field.is_required(),
                    "options": opts,
                    "widgets": field.widgets().len(),
                })
            })
            .collect();

        let payload = json!({
            "has_form": form.has_form(),
            "has_xfa": form.has_xfa(),
            "count": fields_json.len(),
            "fields": fields_json,
        });
        Ok(vec![text_content(payload.to_string())])
    }

    // ---------------------------------------------------------------------
    // Tool 9: rupdf_edit
    // ---------------------------------------------------------------------

    fn tool_edit(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let Some(pdf_file) = doc.pdf_file().cloned() else {
            return Err(McpError::Document(
                "rupdf_edit requires a PDF document".to_owned(),
            ));
        };
        let operation = required_str(args, "operation")?;
        let page_idx = args
            .get("page")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(0);

        match operation {
            "objects" => {
                let editor = PageEditor::open(&pdf_file, page_idx)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                let objs: Vec<Value> = editor
                    .objects()
                    .iter()
                    .map(|o| {
                        json!({
                            "id": o.id.0,
                            "kind": format!("{:?}", o.kind),
                            "bounds": [o.bounds.x0, o.bounds.y0, o.bounds.x1, o.bounds.y1],
                            "text": o.text,
                            "resource": o.resource_name,
                        })
                    })
                    .collect();
                Ok(vec![text_content(
                    json!({
                        "operation": "objects",
                        "page": page_idx,
                        "count": objs.len(),
                        "objects": objs,
                    })
                    .to_string(),
                )])
            }
            "replace_text" => {
                let find = required_str(args, "find")?;
                let replacement = args.get("replace").and_then(Value::as_str).ok_or_else(|| {
                    McpError::InvalidArgument("missing string argument 'replace'".to_owned())
                })?;
                let output_path = self.resolve_output_path(required_str(args, "output_path")?)?;
                let mut opts = TextReplaceOptions::default();
                if args
                    .get("ignore_case")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    opts.case = CaseSensitivity::Insensitive;
                }
                let mut editor = PageEditor::open(&pdf_file, page_idx)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                let rep = editor
                    .find_and_replace_text(find, replacement, &opts)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                let updated = editor
                    .commit()
                    .map_err(|err| McpError::Document(err.to_string()))?;
                prepare_output_parent(&output_path)?;
                save_pdf_file(&updated, &output_path, &PdfSyntaxWriteOptions::default())
                    .map_err(|err| McpError::Document(err.to_string()))?;
                Ok(vec![text_content(
                    json!({
                        "operation": "replace_text",
                        "output_path": output_path.display().to_string(),
                        "occurrences_replaced": rep.occurrences_replaced,
                        "objects_modified": rep.objects_modified,
                    })
                    .to_string(),
                )])
            }
            "insert_text" => {
                let text = required_str(args, "text")?;
                let output_path = self.resolve_output_path(required_str(args, "output_path")?)?;
                let x = args.get("x").and_then(Value::as_f64).unwrap_or(72.0) as f32;
                let y = args.get("y").and_then(Value::as_f64).unwrap_or(72.0) as f32;
                let font_size = args
                    .get("font_size")
                    .and_then(Value::as_f64)
                    .unwrap_or(12.0) as f32;
                let opts = InsertTextOptions::new(text, Point::new(x, y), font_size);
                let updated = insert_text(&pdf_file, page_idx, &opts)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                prepare_output_parent(&output_path)?;
                save_pdf_file(&updated, &output_path, &PdfSyntaxWriteOptions::default())
                    .map_err(|err| McpError::Document(err.to_string()))?;
                Ok(vec![text_content(
                    json!({
                        "operation": "insert_text",
                        "page": page_idx,
                        "output_path": output_path.display().to_string(),
                    })
                    .to_string(),
                )])
            }
            "insert_html" => {
                let html = required_str(args, "html")?;
                let css = args.get("css").and_then(Value::as_str);
                let rect_val = args.get("rect").ok_or_else(|| {
                    McpError::InvalidArgument("insert_html requires 'rect'".to_owned())
                })?;
                let rect = parse_clip_value(rect_val)?;
                let output_path = self.resolve_output_path(required_str(args, "output_path")?)?;
                let updated = insert_htmlbox(&pdf_file, page_idx, rect, html, css)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                prepare_output_parent(&output_path)?;
                save_pdf_file(&updated, &output_path, &PdfSyntaxWriteOptions::default())
                    .map_err(|err| McpError::Document(err.to_string()))?;
                Ok(vec![text_content(
                    json!({
                        "operation": "insert_html",
                        "page": page_idx,
                        "output_path": output_path.display().to_string(),
                    })
                    .to_string(),
                )])
            }
            "autolink" => {
                let output_path = self.resolve_output_path(required_str(args, "output_path")?)?;
                let (updated, added) = add_detected_web_links(&pdf_file)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                prepare_output_parent(&output_path)?;
                save_pdf_file(&updated, &output_path, &PdfSyntaxWriteOptions::default())
                    .map_err(|err| McpError::Document(err.to_string()))?;
                Ok(vec![text_content(
                    json!({
                        "operation": "autolink",
                        "links_added": added,
                        "output_path": output_path.display().to_string(),
                    })
                    .to_string(),
                )])
            }
            other => Err(McpError::InvalidArgument(format!(
                "unsupported rupdf_edit operation {other:?}; expected objects, replace_text, insert_text, insert_html, or autolink"
            ))),
        }
    }

    // ---------------------------------------------------------------------
    // Tool 10: rupdf_template
    // ---------------------------------------------------------------------

    fn tool_template(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let mode = args.get("mode").and_then(Value::as_str).unwrap_or("html");
        let data_json = match args.get("data") {
            Some(Value::String(s)) => s.clone(),
            Some(v) => v.to_string(),
            None => "{}".to_owned(),
        };
        let data = TemplateValue::parse_json(&data_json)
            .map_err(|err| McpError::InvalidArgument(format!("invalid template data: {err}")))?;

        match mode {
            "html" => {
                let template_str =
                    if let Some(inline) = args.get("template").and_then(Value::as_str) {
                        inline.to_owned()
                    } else {
                        let path = self.resolve_path(required_str(args, "path")?)?;
                        fs::read_to_string(&path)?
                    };
                let rendered = render_html_template_value(&template_str, &data)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                if let Some(out_raw) = args.get("output_path").and_then(Value::as_str) {
                    let out_path = self.resolve_output_path(out_raw)?;
                    prepare_output_parent(&out_path)?;
                    fs::write(&out_path, rendered.as_bytes())?;
                }
                Ok(vec![text_content(
                    json!({
                        "mode": "html",
                        "rendered": rendered,
                    })
                    .to_string(),
                )])
            }
            "docx" => {
                let in_path = self.resolve_path(required_str(args, "path")?)?;
                let out_path = self.resolve_output_path(required_str(args, "output_path")?)?;
                let raw_docx = fs::read(&in_path)?;
                let rendered = render_docx_template_value(&raw_docx, &data)
                    .map_err(|err| McpError::Document(err.to_string()))?;
                prepare_output_parent(&out_path)?;
                fs::write(&out_path, &rendered)?;
                Ok(vec![text_content(
                    json!({
                        "mode": "docx",
                        "output_path": out_path.display().to_string(),
                        "bytes": rendered.len(),
                    })
                    .to_string(),
                )])
            }
            other => Err(McpError::InvalidArgument(format!(
                "unsupported template mode {other:?}; expected html or docx"
            ))),
        }
    }

    // ---------------------------------------------------------------------
    // Tool 11: rupdf_intel
    // ---------------------------------------------------------------------

    fn tool_intel(&self, args: &Map<String, Value>) -> Result<Vec<Value>, McpError> {
        let (_, doc) = self.open_document(args)?;
        let pages_idx = self.select_pages(args, doc.page_count())?;
        let cancel = CancelToken::new();
        let mut page_opts = PageOptions::default();
        page_opts.cancel = cancel.clone();
        page_opts.skip_system_fonts = true;
        if let Some(limit) = args
            .get("max_form_expansions")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v > 0)
        {
            page_opts.max_form_expansions = Some(limit);
            page_opts.max_nested_form_expansions = Some(limit);
            page_opts.max_events = Some(limit.saturating_mul(10).max(DEFAULT_MAX_EVENTS));
        }
        let classifier = LayoutClassifier::new();
        let stext_opts = StextOptions {
            structured: true,
            ..StextOptions::default()
        };

        let mut pages_json = Vec::with_capacity(pages_idx.len());
        for &page_idx in &pages_idx {
            let page = doc
                .page(page_idx)
                .map_err(|err| McpError::Document(err.to_string()))?;
            let list = page
                .display_list_with(&page_opts)
                .map_err(|err| McpError::Document(err.to_string()))?;
            let tp = TextPage::from_display_list(&list, &stext_opts, &cancel)
                .map_err(|err| McpError::Document(err.to_string()))?;

            let layout: Vec<Value> = classifier
                .classify_page(&tp)
                .into_iter()
                .map(|b| {
                    json!({
                        "kind": format!("{:?}", b.kind),
                        "bbox": [b.bbox.x0, b.bbox.y0, b.bbox.x1, b.bbox.y1],
                        "confidence": b.confidence,
                        "text": b.text,
                    })
                })
                .collect();
            let charts: Vec<Value> = extract_charts_from_display_list(&list, &tp)
                .into_iter()
                .map(|c| {
                    json!({
                        "kind": format!("{:?}", c.kind),
                        "title": c.title,
                        "headers": c.headers,
                        "rows": c.rows,
                        "confidence": c.confidence,
                    })
                })
                .collect();
            let key_values: Vec<Value> = extract_key_value_pairs(&tp)
                .into_iter()
                .map(|kv| {
                    json!({
                        "key": kv.key,
                        "value": kv.value,
                        "confidence": kv.confidence,
                    })
                })
                .collect();
            let formulas: Vec<Value> = extract_mathml_from_page(&tp, page_idx)
                .into_iter()
                .map(|f| {
                    json!({
                        "page": f.page,
                        "mathml": f.mathml,
                        "latex_fallback": f.latex_fallback,
                    })
                })
                .collect();
            pages_json.push(json!({
                "page": page_idx,
                "layout": layout,
                "charts": charts,
                "key_values": key_values,
                "formulas": formulas,
            }));
        }

        Ok(vec![text_content(
            json!({
                "pages": pages_json,
            })
            .to_string(),
        )])
    }
}

// =========================================================================
// Helpers & Tool Schema Definitions
// =========================================================================

fn required_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, McpError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            McpError::InvalidArgument(format!("missing required string argument '{key}'"))
        })
}

fn parse_clip_value(val: &Value) -> Result<Rect, McpError> {
    match val {
        Value::String(s) => {
            let parts: Vec<f32> = s
                .split(',')
                .map(str::trim)
                .filter_map(|p| p.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .collect();
            if parts.len() == 4 {
                let rect = Rect::new(parts[0], parts[1], parts[2], parts[3]);
                if !rect.is_empty() {
                    return Ok(rect);
                }
            }
            Err(McpError::InvalidArgument(format!(
                "invalid clip rectangle {s:?}; expected 'x0,y0,x1,y1'"
            )))
        }
        Value::Array(arr) if arr.len() == 4 => {
            let nums: Vec<f32> = arr
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| v as f32)
                .filter(|v| v.is_finite())
                .collect();
            if nums.len() == 4 {
                let rect = Rect::new(nums[0], nums[1], nums[2], nums[3]);
                if !rect.is_empty() {
                    return Ok(rect);
                }
            }
            Err(McpError::InvalidArgument(
                "clip array must contain 4 finite numbers [x0, y0, x1, y1]".to_owned(),
            ))
        }
        _ => Err(McpError::InvalidArgument(
            "'clip' must be 'x0,y0,x1,y1' or [x0, y0, x1, y1]".to_owned(),
        )),
    }
}

fn quad_to_json(q: &Quad) -> Value {
    json!({
        "ul": [q.ul.x, q.ul.y],
        "ur": [q.ur.x, q.ur.y],
        "ll": [q.ll.x, q.ll.y],
        "lr": [q.lr.x, q.lr.y],
    })
}

fn table_to_string_rows(page: &TextPage, table: &Table) -> Vec<Vec<String>> {
    let mut rows = Vec::with_capacity(table.rows());
    for r in 0..table.rows() {
        let mut row = Vec::with_capacity(table.columns());
        for c in 0..table.columns() {
            let text = table
                .cell(r, c)
                .filter(|cell| cell.row as usize == r && cell.column as usize == c)
                .map(|cell| collect_cell_text(page, &cell.blocks))
                .unwrap_or_default();
            row.push(text);
        }
        rows.push(row);
    }
    rows
}

fn collect_cell_text(page: &TextPage, blocks: &[Block]) -> String {
    let mut parts = Vec::new();
    for block in blocks {
        match &block.content {
            BlockContent::Text(tb) => {
                for line in page.block_lines(tb) {
                    let t = page.line_text(line);
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_owned());
                    }
                }
            }
            BlockContent::Structure(sb) => {
                let inner = collect_cell_text(page, &sb.children);
                if !inner.is_empty() {
                    parts.push(inner);
                }
            }
            _ => {}
        }
    }
    parts.join(" ")
}

fn pixmap_to_image(pixmap: &Pixmap) -> ImageData {
    let model = match pixmap.color_space().kind() {
        ColorSpaceKind::Gray | ColorSpaceKind::CalGray => SampleModel::Gray,
        ColorSpaceKind::Cmyk => SampleModel::Cmyk,
        _ => SampleModel::Rgb,
    };
    let alpha = if pixmap.has_alpha() {
        AlphaMode::Premultiplied
    } else {
        AlphaMode::None
    };
    let width = pixmap.width();
    let height = pixmap.height();
    let channels = pixmap.channels();
    let area = pixmap.area();
    let (bpc, stride, data) = match pixmap.samples() {
        Samples::Eight(_) => {
            let stride = (width as usize).saturating_mul(channels);
            let mut buf = Vec::with_capacity(stride.saturating_mul(height as usize));
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_8(y) {
                    buf.extend_from_slice(row);
                }
            }
            (8_u8, stride, buf)
        }
        Samples::Sixteen(_) => {
            let stride = (width as usize).saturating_mul(channels).saturating_mul(2);
            let mut buf = Vec::with_capacity(stride.saturating_mul(height as usize));
            for y in area.y0..area.y1 {
                if let Some(row) = pixmap.row_16(y) {
                    for &s in row {
                        buf.extend_from_slice(&s.to_be_bytes());
                    }
                }
            }
            (16_u8, stride, buf)
        }
    };
    ImageData {
        width,
        height,
        bits_per_component: bpc,
        model,
        alpha,
        stride,
        data,
        icc: None,
        dpi: Some(pixmap.resolution()),
        orientation: 1,
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map_or(0, u32::from);
        let b2 = chunk.get(2).copied().map_or(0, u32::from);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((triple >> 18) & 0x3F) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3F) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((triple >> 6) & 0x3F) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(triple & 0x3F) as usize])
        } else {
            '='
        });
    }
    out
}

fn text_content(text: String) -> Value {
    json!({
        "type": "text",
        "text": text,
    })
}

fn json_rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn json_rpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "rupdf_info",
            "description": "Inspect document format, page count, page sizes, encryption status, outline count, and metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Document file path within an allowed root." },
                    "password": { "type": "string", "description": "Optional password for encrypted PDFs." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_extract_text",
            "description": "Extract text, Markdown, TSV, hOCR, ALTO v4, bbox-layout XHTML, or exact HTML with optional clip rectangle and running header/footer stripping.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "pages": { "description": "Optional 0-based page array or 1-based range string." },
                    "password": { "type": "string" },
                    "clip": { "description": "Optional clip rectangle as 'x0,y0,x1,y1' or [x0,y0,x1,y1]." },
                    "strip_headers": { "type": "boolean" },
                    "format": { "type": "string", "enum": ["text", "markdown", "tsv", "bbox-layout", "hocr", "alto", "exact_html"] }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_extract_tables",
            "description": "Detect tables with selectable strategy (auto, lattice, stream, grid, hybrid) and normalized quality scores.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "pages": {},
                    "password": { "type": "string" },
                    "strategy": { "type": "string", "enum": ["auto", "lattice", "stream", "grid", "hybrid"] }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_extract_chunks",
            "description": "Extract heading-aware RAG document chunks with page ranges, token estimates, and bounding boxes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "pages": {},
                    "password": { "type": "string" },
                    "max_tokens": { "type": "integer" },
                    "overlap_tokens": { "type": "integer" },
                    "fixed_size": { "type": "boolean" },
                    "strip_headers": { "type": "boolean" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_search",
            "description": "Search document text using normalized text, exact, regular expression, or OCR-aware fuzzy matching.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "query": { "type": "string" },
                    "mode": { "type": "string", "enum": ["text", "exact", "regex", "fuzzy"] },
                    "pages": {},
                    "password": { "type": "string" },
                    "case_sensitive": { "type": "boolean" },
                    "max_distance": { "type": "integer" },
                    "min_similarity": { "type": "number" }
                },
                "required": ["path", "query"]
            }
        },
        {
            "name": "rupdf_render_page",
            "description": "Render one 0-based page to a Base64-encoded PNG image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "page": { "type": "integer", "minimum": 0 },
                    "dpi": { "type": "number" },
                    "password": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_validate",
            "description": "Validate PDF syntax structure and optional PDF/A or PDF/UA conformance profiles.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "pdfa": { "type": "string", "enum": ["1b", "1a", "2b", "2u", "2a", "3b", "3u", "3a", "4", "4e", "4f"] },
                    "pdfua": { "type": "string", "enum": ["1", "2"] },
                    "password": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_list_forms",
            "description": "List interactive AcroForm fields, types, values, flags, and choice options in a PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "password": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "rupdf_edit",
            "description": "Inspect painted page objects, replace text, insert text or HTML boxes, or add auto-detected web links in a PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "operation": { "type": "string", "enum": ["objects", "replace_text", "insert_text", "insert_html", "autolink"] },
                    "page": { "type": "integer", "minimum": 0 },
                    "output_path": { "type": "string" },
                    "find": { "type": "string" },
                    "replace": { "type": "string" },
                    "ignore_case": { "type": "boolean" },
                    "text": { "type": "string" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "font_size": { "type": "number" },
                    "html": { "type": "string" },
                    "css": { "type": "string" },
                    "rect": {},
                    "password": { "type": "string" }
                },
                "required": ["path", "operation"]
            }
        },
        {
            "name": "rupdf_template",
            "description": "Render Mustache-style HTML or DOCX templates using JSON data.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["html", "docx"] },
                    "path": { "type": "string" },
                    "template": { "type": "string" },
                    "data": {},
                    "output_path": { "type": "string" }
                }
            }
        },
        {
            "name": "rupdf_intel",
            "description": "Run document intelligence: semantic layout classification, chart-to-table extraction, key-value extraction, and MathML formula extraction.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "pages": {},
                    "password": { "type": "string" }
                },
                "required": ["path"]
            }
        }
    ])
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<McpError>();
    assert_shared::<AllowedRoot>();
    assert_shared::<McpConfig>();
    assert_shared::<McpServer>();
};

/// Resolves a writable output path `joined` within canonical `root_canonical`, walking upward to
/// the deepest existing ancestor, rejecting non-normal trailing components, and rejecting any live
/// or dangling symlink at the destination.
fn resolve_output_within_root(joined: &Path, root_canonical: &Path) -> Option<PathBuf> {
    if joined
        .components()
        .any(|comp| matches!(comp, Component::ParentDir))
    {
        return None;
    }
    if let Ok(meta) = fs::symlink_metadata(joined)
        && meta.file_type().is_symlink()
    {
        return None;
    }

    let mut cur = joined.to_path_buf();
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

    if !canon_ancestor.starts_with(root_canonical) {
        return None;
    }

    let mut final_path = canon_ancestor;
    for seg in suffix.into_iter().rev() {
        final_path.push(seg);
    }

    if !final_path.starts_with(root_canonical) {
        return None;
    }
    if let Ok(meta) = fs::symlink_metadata(&final_path) {
        if meta.file_type().is_symlink() {
            return None;
        }
        let canon_final = fs::canonicalize(&final_path).ok()?;
        if !canon_final.starts_with(root_canonical) {
            return None;
        }
    }
    Some(final_path)
}

/// Creates missing parent directories for a sandbox-validated output path and re-checks that the
/// destination itself is not a symbolic link immediately before writing.
fn prepare_output_parent(path: &Path) -> Result<(), McpError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(McpError::AccessDenied(format!(
            "refusing to write through symbolic link {}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicU64, Ordering};

    use rupdf_pdf::interactive::{Appearances, FieldValue, FormEdit, WritePolicy};
    use rupdf_pdf::resource::LoaderOptions;
    use rupdf_pdf::syntax::write::{WriteOptions, write as write_pdf};
    use rupdf_pdf::syntax::{Dict, Edit, File, Object, PdfString, Stream};

    use super::*;

    static SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempSandbox {
        dir: PathBuf,
    }

    impl TempSandbox {
        fn new(label: &str) -> Self {
            let id = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = env::temp_dir().join(format!(
                "rupdf_mcp_test_{label}_{}_{id}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("mkdir");
            Self { dir }
        }
    }

    impl Drop for TempSandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn build_sample_pdf(path: &Path) {
        let mut edit = Edit::new(&File::empty());
        let mut font = Dict::new();
        font.set("Type", Object::name("Font"));
        font.set("Subtype", Object::name("Type1"));
        font.set("BaseFont", Object::name("Helvetica"));
        let font_ref = edit.add(font);

        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut resources = Dict::new();
        resources.set("Font", fonts);

        let content = b"BT /F1 18 Tf 20 160 Td (Quarterly Summary) Tj \
                        /F1 12 Tf 0 -24 Td (Invoice total for m0dern systems is 420.00) Tj ET\n";
        let content_ref = edit.add(Stream::new(Dict::new(), content.to_vec()));

        let mut page = Dict::new();
        page.set("MediaBox", vec![0.into(), 0.into(), 400.into(), 200.into()]);
        page.set("Resources", resources);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("page");

        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("MCP Sample Doc"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(info_ref.into()));

        let mut looks = Appearances::new(LoaderOptions::default());
        let field = FormEdit::new(&mut edit)
            .create_field(
                0,
                "customer",
                FieldKind::Text,
                Rect::new(20.0, 20.0, 160.0, 40.0),
                &mut looks,
            )
            .expect("field");
        FormEdit::new(&mut edit)
            .set_value(
                field,
                &FieldValue::Text("Ada".to_owned()),
                WritePolicy::EnforceReadOnly,
                &mut looks,
            )
            .expect("set value");
        looks.finish(&mut edit).expect("finish looks");

        let pdf_bytes = write_pdf(&edit.commit(), &WriteOptions::default()).expect("write pdf");
        fs::write(path, pdf_bytes).expect("write file");
    }

    fn call(server: &mut McpServer, req: Value) -> Value {
        let reply = server
            .handle_message(&req.to_string())
            .expect("expected reply");
        serde_json::from_str(&reply).expect("valid json reply")
    }

    #[test]
    fn json_rpc_lifecycle_and_all_eight_tools_work_in_memory() {
        let sandbox = TempSandbox::new("full");
        let pdf_path = sandbox.dir.join("sample.pdf");
        build_sample_pdf(&pdf_path);
        let pdf_str = pdf_path.to_string_lossy().into_owned();

        let root = AllowedRoot::new(&sandbox.dir).expect("root");
        let mut server = McpServer::new(McpConfig {
            allowed_roots: vec![root],
            ..McpConfig::default()
        });

        // 1. initialize
        let init = call(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        );
        assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert_eq!(
            init["result"]["serverInfo"]["version"],
            rupdf_core::BUILD_VERSION
        );
        assert_eq!(
            init["result"]["serverInfo"]["releaseDate"],
            rupdf_core::RELEASE_DATE
        );

        // 2. notification returns None
        assert!(
            server
                .handle_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none()
        );

        // 3. ping
        let ping = call(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}),
        );
        assert!(ping["result"].is_object());

        // 4. tools/list
        let list = call(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
        );
        let tools = list["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 11);

        // 5. rupdf_info
        let info = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": {"name": "rupdf_info", "arguments": {"path": pdf_str}}
            }),
        );
        assert_eq!(info["result"]["isError"], false);
        let info_body: Value = serde_json::from_str(
            info["result"]["content"][0]["text"]
                .as_str()
                .expect("info text"),
        )
        .expect("info json");
        assert_eq!(info_body["page_count"], 1);
        assert_eq!(info_body["metadata"]["title"], "MCP Sample Doc");

        // 6. rupdf_extract_text
        let ext = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": {"name": "rupdf_extract_text", "arguments": {"path": pdf_str, "format": "text"}}
            }),
        );
        assert_eq!(ext["result"]["isError"], false);
        assert!(
            ext["result"]["content"][0]["text"]
                .as_str()
                .expect("text")
                .contains("Quarterly Summary")
        );

        // 7. rupdf_extract_tables
        let tbl = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 6, "method": "tools/call",
                "params": {"name": "rupdf_extract_tables", "arguments": {"path": pdf_str, "strategy": "auto"}}
            }),
        );
        assert_eq!(tbl["result"]["isError"], false);

        // 8. rupdf_extract_chunks
        let chunks = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name": "rupdf_extract_chunks", "arguments": {"path": pdf_str, "max_tokens": 128}}
            }),
        );
        assert_eq!(chunks["result"]["isError"], false);
        let chunks_body: Value = serde_json::from_str(
            chunks["result"]["content"][0]["text"]
                .as_str()
                .expect("chunks text"),
        )
        .expect("chunks json");
        assert!(!chunks_body["chunks"].as_array().expect("arr").is_empty());

        // 9. rupdf_search (fuzzy OCR match: "modern" matches "m0dern")
        let search = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 8, "method": "tools/call",
                "params": {"name": "rupdf_search", "arguments": {"path": pdf_str, "query": "modern", "mode": "fuzzy"}}
            }),
        );
        assert_eq!(search["result"]["isError"], false);
        let search_body: Value = serde_json::from_str(
            search["result"]["content"][0]["text"]
                .as_str()
                .expect("search text"),
        )
        .expect("search json");
        assert!(search_body["count"].as_u64().unwrap_or(0) >= 1);

        // 10. rupdf_render_page
        let render = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 9, "method": "tools/call",
                "params": {"name": "rupdf_render_page", "arguments": {"path": pdf_str, "page": 0, "dpi": 72}}
            }),
        );
        assert_eq!(render["result"]["isError"], false);
        assert_eq!(render["result"]["content"][0]["type"], "image");
        assert_eq!(render["result"]["content"][0]["mimeType"], "image/png");
        assert!(
            render["result"]["content"][0]["data"]
                .as_str()
                .expect("b64")
                .starts_with("iVBORw0KGgo")
        );

        // 11. rupdf_validate (base syntax plus extended PDF/A levels 1a, 2a, 4e)
        let val = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 10, "method": "tools/call",
                "params": {"name": "rupdf_validate", "arguments": {"path": pdf_str}}
            }),
        );
        assert_eq!(val["result"]["isError"], false);

        for (req_id, level, expected_label) in [
            (110, "1a", "PDF/A-1a"),
            (111, "2a", "PDF/A-2a"),
            (112, "4e", "PDF/A-4e"),
        ] {
            let ext_val = call(
                &mut server,
                json!({
                    "jsonrpc": "2.0", "id": req_id, "method": "tools/call",
                    "params": {"name": "rupdf_validate", "arguments": {"path": pdf_str, "pdfa": level}}
                }),
            );
            assert_eq!(
                ext_val["result"]["isError"], false,
                "rupdf_validate should accept pdfa={level}: {ext_val}"
            );
            let ext_body: Value = serde_json::from_str(
                ext_val["result"]["content"][0]["text"]
                    .as_str()
                    .expect("validate text"),
            )
            .expect("validate json");
            assert_eq!(ext_body["conformance"], expected_label);
        }

        // 12. rupdf_list_forms
        let forms = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 11, "method": "tools/call",
                "params": {"name": "rupdf_list_forms", "arguments": {"path": pdf_str}}
            }),
        );
        assert_eq!(forms["result"]["isError"], false);
        let forms_body: Value = serde_json::from_str(
            forms["result"]["content"][0]["text"]
                .as_str()
                .expect("forms text"),
        )
        .expect("forms json");
        assert_eq!(forms_body["has_form"], true);
        assert_eq!(forms_body["fields"][0]["name"], "customer");
        assert_eq!(forms_body["fields"][0]["value"], "Ada");

        // 13. rupdf_edit (objects)
        let edit_objs = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 12, "method": "tools/call",
                "params": {"name": "rupdf_edit", "arguments": {"path": pdf_str, "operation": "objects", "page": 0}}
            }),
        );
        assert_eq!(edit_objs["result"]["isError"], false);

        // 14. rupdf_template (inline html)
        let tpl = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 13, "method": "tools/call",
                "params": {"name": "rupdf_template", "arguments": {"mode": "html", "template": "<p>Hello {{name}}</p>", "data": {"name": "RuPDF"}}}
            }),
        );
        assert_eq!(tpl["result"]["isError"], false);
        assert!(
            tpl["result"]["content"][0]["text"]
                .as_str()
                .expect("tpl")
                .contains("Hello RuPDF")
        );

        // 15. rupdf_intel
        let intel = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 14, "method": "tools/call",
                "params": {"name": "rupdf_intel", "arguments": {"path": pdf_str}}
            }),
        );
        assert_eq!(intel["result"]["isError"], false);
    }

    #[test]
    fn sandbox_denies_paths_outside_allowed_roots_and_stdio_pipes_work() {
        let sandbox = TempSandbox::new("sandbox");
        let root = AllowedRoot::new(&sandbox.dir).expect("root");
        let mut server = McpServer::new(McpConfig {
            allowed_roots: vec![root],
            ..McpConfig::default()
        });

        let escaped = call(
            &mut server,
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "rupdf_info", "arguments": {"path": "../Cargo.toml"}}
            }),
        );
        assert_eq!(escaped["result"]["isError"], true);
        assert!(
            escaped["result"]["content"][0]["text"]
                .as_str()
                .expect("err")
                .contains("denied")
        );

        // Verify stdio streaming loop.
        let input = b"{\"jsonrpc\":\"2.0\",\"id\":42,\"method\":\"ping\"}\n\
                      {\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
        let mut output = Vec::new();
        server
            .run_stdio(Cursor::new(&input[..]), &mut output)
            .expect("stdio runs");
        let out_str = String::from_utf8(output).expect("utf8");
        assert_eq!(out_str.lines().count(), 1);
        let line_json: Value = serde_json::from_str(out_str.trim()).expect("json");
        assert_eq!(line_json["id"], 42);
    }

    #[test]
    fn resolve_output_path_allows_nested_new_dir_and_rejects_traversal_and_symlinks() {
        let sandbox = TempSandbox::new("out_sandbox");
        let outside = TempSandbox::new("out_outside");
        let outside_file = outside.dir.join("secret.txt");
        fs::write(&outside_file, b"keep").expect("write outside file");

        let root = AllowedRoot::new(&sandbox.dir).expect("root");
        let server = McpServer::new(McpConfig {
            allowed_roots: vec![root],
            ..McpConfig::default()
        });

        // New nested subdirectory inside the allowed root resolves cleanly.
        let nested = server
            .resolve_output_path("sub_new/deeper/result.pdf")
            .expect("nested output inside root should be permitted");
        assert!(nested.starts_with(server.config().allowed_roots[0].path()));
        assert_eq!(
            nested.file_name().and_then(|n| n.to_str()),
            Some("result.pdf")
        );

        // Non-normal `..` traversal in a non-existent suffix must be rejected.
        assert!(
            matches!(
                server.resolve_output_path("nonexistent/../escape.pdf"),
                Err(McpError::AccessDenied(_))
            ),
            "traversal through non-existent dir must be denied"
        );
        assert!(
            matches!(
                server.resolve_output_path("../outside.pdf"),
                Err(McpError::AccessDenied(_))
            ),
            "parent escape must be denied"
        );

        // Symlink tests: reject live leaf symlink, dangling leaf symlink, and directory symlink
        // escaping outside the allowed root.
        #[cfg(unix)]
        let symlink_setup = || -> Option<()> {
            use std::os::unix::fs::symlink;
            symlink(&outside_file, sandbox.dir.join("live_link.pdf")).expect("live symlink");
            symlink(
                outside.dir.join("dangling_target.pdf"),
                sandbox.dir.join("dangling_link.pdf"),
            )
            .expect("dangling symlink");
            symlink(&outside.dir, sandbox.dir.join("dir_link")).expect("dir symlink");
            Some(())
        };
        #[cfg(windows)]
        let symlink_setup = || -> Option<()> {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            if let Err(err) = symlink_file(&outside_file, sandbox.dir.join("live_link.pdf")) {
                if err.raw_os_error() == Some(1314) {
                    return None;
                }
                panic!("create live symlink: {err}");
            }
            symlink_file(
                outside.dir.join("dangling_target.pdf"),
                sandbox.dir.join("dangling_link.pdf"),
            )
            .expect("dangling symlink");
            symlink_dir(&outside.dir, sandbox.dir.join("dir_link")).expect("dir symlink");
            Some(())
        };

        if symlink_setup().is_some() {
            assert!(
                matches!(
                    server.resolve_output_path("live_link.pdf"),
                    Err(McpError::AccessDenied(_))
                ),
                "live leaf symlink must be rejected"
            );
            assert!(
                matches!(
                    server.resolve_output_path("dangling_link.pdf"),
                    Err(McpError::AccessDenied(_))
                ),
                "dangling leaf symlink must be rejected"
            );
            assert!(
                matches!(
                    server.resolve_output_path("dir_link/new_sub/escape.pdf"),
                    Err(McpError::AccessDenied(_))
                ),
                "new subdir beneath escaping directory symlink must be rejected"
            );
        }
    }
}
