# Rust API & Workspace Architecture

The top-level **`rupdf`** umbrella crate unifies RuPDF's **20 workspace crates** behind one ergonomic, `Send + Sync` facade with **modular Cargo feature flags** (`pdf`, `ebooks`, `office`, `ocr`, `barcode`, `js`, `sevenz`). It pre-wires cross-crate hooks and re-exports core modules (`core`, `codec`, `color`, `font`, `display`, `render`, `stext`, `output`, `barcode`, `ocr`, `pdf`, `reflow`, and `js`).

For applications that only need Office document reading, rendering, extraction, and templating without PDF JavaScript, OCR, or barcode crates, the sibling **`ruoffice`** crate (`crates/ruoffice`) provides a dedicated lean facade.

---

## 20-Crate Workspace Architecture

```mermaid
flowchart TD
    subgraph Apps["Applications & Tooling"]
        CLI["rupdf-cli (rupdf multicall + rupdf-raster)"]
        VIEWER["rupdf-viewer (wgpu + winit + accesskit)"]
        MCP["rupdf-mcp (JSON-RPC 2.0 MCP)"]
        PARITY["rupdf-parity"]
        XTASK["xtask"]
    end

    subgraph Facade["Unified & Specialized Facades"]
        RUPDF["rupdf (Document, Page, RenderConfig, ConversionPreset, Writers, Compare, Validate, Reflow)"]
        RUOFFICE["ruoffice (OfficeDocument, OfficePage, Templates, optional pdf-export)"]
    end

    subgraph Engines["Execution & Format Engines"]
        PDF["rupdf-pdf"]
        REFLOW["rupdf-reflow"]
        RENDER["rupdf-render"]
        STEXT["rupdf-stext"]
        OUTPUT["rupdf-output"]
        OCR["rupdf-ocr"]
        BARCODE["rupdf-barcode"]
    end

    subgraph Abstraction["Format-Agnostic Protocol"]
        DISPLAY["rupdf-display (Device, DisplayList, PagedDocument)"]
    end

    subgraph Foundation["Foundation Crates"]
        CORE["rupdf-core"]
        CODEC["rupdf-codec"]
        COLOR["rupdf-color"]
        FONT["rupdf-font"]
        JS["rupdf-js"]
    end

    CLI --> RUPDF
    VIEWER --> RUPDF
    MCP --> RUPDF
    PARITY --> RUPDF

    RUPDF --> PDF & REFLOW & RENDER & STEXT & OUTPUT & OCR & BARCODE
    RUOFFICE --> REFLOW & RENDER & STEXT & OUTPUT
    RUOFFICE -. optional .-> PDF
    PDF & REFLOW & RENDER & STEXT & OUTPUT & OCR & BARCODE --> DISPLAY
    DISPLAY --> CORE & COLOR & FONT
    PDF --> CODEC & JS
    REFLOW --> CODEC
    RENDER --> CODEC
    OUTPUT --> CODEC
```

---

## Modular Cargo Feature Flags (`rupdf`)

All seven additive feature flags are enabled in `rupdf`'s `default` feature set so existing callers get the full engine out of the box. Size-sensitive services can opt into only the components they need, and `--no-default-features` compiles cleanly:

| Feature | Underlying Dependency | Included Capabilities |
|---|---|---|
| `pdf` *(default)* | `dep:rupdf-pdf` | PDF 1.0–2.0 parsing, repair, editing, forms, signing, redaction, PDF/A/UA/X, `PdfWriter` |
| `ebooks` *(default)* | `dep:rupdf-reflow` | EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, EPS, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` unsupported), OFD, comics |
| `office` *(default)* | `dep:rupdf-reflow` | DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX, legacy DOC/XLS/PPT, HTML/DOCX templates |
| `ocr` *(default)* | `dep:rupdf-ocr` | Pure-Rust `ocrs`/`rten` &amp; Safetensors OCR and layout/chart/KV intelligence |
| `barcode` *(default)* | `dep:rupdf-barcode` | 21-symbology 1D/2D barcode encoder &amp; decoder |
| `js` *(default)* | `dep:rupdf-js` | Metered sandboxed JavaScript runtime |
| `sevenz` *(default)* | `rupdf-core/sevenz`, `rupdf-reflow?/sevenz` | `.cb7` / `.7z` archive decoding |

---

## Lean Office Facade (`ruoffice`)

`crates/ruoffice` is a `#![forbid(unsafe_code)]`, `Send + Sync` sibling crate tailored for pure-Rust Office workloads without `rupdf-js`, `rupdf-ocr`, or `rupdf-barcode`. It covers DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX, and legacy `.doc`, `.xls`, and `.ppt` files.

Key exports in `ruoffice`:

- **`OfficeDocument` &amp; `OfficePage`.** Open Office documents from disk or bytes (`OfficeDocument::open`, `open_with(&OfficeOpenOptions)`), inspect `OfficeFormat`, and render pages (`render(&OfficeRenderConfig)`). You can also extract structured `TextPage` (`text`) and tables (`tables`), search (`search`), export to any `OutputFormat` (`convert_to`), or write native PDF (`to_pdf()`, enabled via the default `pdf-export` feature).
- **`OfficeOpenOptions`, `OfficeRenderConfig`, `OfficeOptions`, `TrackedChanges`, `NotesPlacement`.** Control resource limits, layout, slide speaker notes, tracked revision handling (`Accept`/`Reject`/`ShowMarkup`), comments, and hidden sheets/slides.
- **`render_docx_template` &amp; `render_html_template`.** Mustache-style data-driven template rendering.

```rust
use ruoffice::{OfficeDocument, OfficeOpenOptions, OfficeOptions, TrackedChanges};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut office = OfficeOptions::default();
    office.tracked_changes = TrackedChanges::ShowMarkup;
    office.include_comments = true;

    let open_opts = OfficeOpenOptions::new().with_office(office);
    let doc = OfficeDocument::open_with("proposal.docx", &open_opts)?;
    let page = doc.page(0)?;
    let text = page.text()?;
    let pdf_bytes = doc.to_pdf()?; // requires default `pdf-export` feature
    std::fs::write("proposal.pdf", pdf_bytes)?;
    println!("Extracted {} lines from page 1", text.lines().len());
    Ok(())
}
```

### Automatic Cross-Crate Hooks in `rupdf`

When you open documents or create writers through the `rupdf` umbrella crate:

1. **OpenType SVG color glyphs:** `SvgGlyphRenderer` is wired automatically into `RenderConfig` and `WriterOptions`.
2. **SVG pixel filters:** `SvgFilterRasterizer` (backed by `rupdf-render`) is wired into `rupdf-reflow` for blurs and filter effects.
3. **Interactive PDF appearances:** `InteractiveAppearances` is wired into `PdfDocument` to synthesize missing annotation and form widget appearance streams on demand.
4. **Bundled + system fonts & CMaps:** `FontLibrary::bundled().with_system_fonts()` and `BundledCMaps` are initialized lazily once per process (`LazyLock`).

---

## Thread Safety (`Send + Sync`)

Compile-time assertions in `crates/rupdf/src/lib.rs` guarantee that every primary handle is `Send + Sync + 'static`:

- `Document`, `Page`, `OpenOptions`, `RenderConfig`
- `ComparisonReport`, `PageComparison`, `TextDiff`, `VisualDiff`, `DiffRegion`
- `ValidationReport`, `ReflowOptions`, `ReflowMode`
- `SvgGlyphRenderer`, `Error`, `InsertTextOptions`
- **Lower-level handles:** `CancelToken`, `Limits`, `Diagnostics`, `DisplayList`, `Pixmap`, `TextPage`, `Font`, `FontLibrary`, `PdfFile`

Cloning a `Document` or `Page` is an `Arc` clone. Mutations on a PDF (`Edit`, `insert_text`, `redact`, `sign_document`, `Document::with_pdf_file`) produce a new immutable snapshot while existing clones remain untouched.

---

## Primary Facade Types & Functions

### `OpenOptions`

Configures opening documents from disk (`Document::open_with`) or memory (`Document::from_bytes`, `Document::from_bytes_as`):

| Builder / Field | Purpose |
|---|---|
| `with_password(pw)` | Unlock encrypted PDFs upfront (omitting returns a locked `Document` with `needs_password() == true`). |
| `with_limits(Limits)` | Memory, decoded stream, bitmap, cache, nesting, and script execution caps. |
| `with_layout(Layout)` | Initial width, height, font size, and user CSS for reflowable formats. |
| `with_text_line_mode(LineMode)` | Line-wrap policy for plain text files. |
| `with_office(OfficeOptions)` | Slide notes, tracked changes, review comments, and hidden slides/sheets. |
| `with_cancel(CancelToken)` | Cooperative cancellation token. |
| `with_fonts(Arc<FontLibrary>)` | Custom font library overriding the default bundled + system library. |
| `with_resources(Arc<dyn Archive>)` | Resource archive for standalone HTML/SVG files. |
| `with_jxl_filter(JxlFilterPolicy)` | Opt-in decoding of non-standard `/JXLDecode` PDF image streams (disabled by default). |
| `available: Option<Available>` | Byte ranges received so far for progressive loading of linearized PDFs. |

### `Document`

| Method | Signature / Behavior |
|---|---|
| `Document::open(path)` / `open_with(path, &opts)` | Opens a document from disk (magic bytes first, then extension, auto-attaching any sibling `FolderArchive`). |
| `Document::from_bytes(Arc<[u8]>, hint, &opts)` | Detects format from bytes + optional filename/extension/MIME hint (auto-unwraps up to 4 gzip layers). |
| `Document::from_bytes_as(Arc<[u8]>, DocumentFormat, &opts)` | Opens bytes using an explicit `DocumentFormat`. |
| `Document::from_pdf_file(PdfFile, &opts)` | Wraps an existing or edited `PdfFile` as a `Document`. |
| `format()`, `page_count()`, `try_page_count(&cancel)` | Inspect detected format and page count. |
| `needs_password()`, `authenticate(&mut self, pw)`, `authenticated(&self, pw)` | Inspect lock state and unlock in place or as a new snapshot. |
| `permissions()`, `metadata(MetadataKey)`, `outline()`, `page_label(i)`, `named_destination(name)` | Read permissions, metadata, table of contents, page labels, and destinations. |
| `is_reflowable()`, `with_layout(&Layout)` | Re-paginate reflowable documents to a new viewport size or font scale. |
| `page(index)`, `page_bounds(index)` | Open a 0-based `Page` handle or query bounds in points. |
| `search_all(needles, &opts)`, `build_search_index()`, `search_all_with_index(needle, &opts, idx)` | Parallel whole-document search via Rayon, optionally accelerated by a trigram `SearchIndex`. |
| `as_pdf()`, `pdf_file()`, `with_pdf_file(PdfFile)` | Access or swap the underlying PDF syntax snapshot. |
| `save_pdf(&WriteOptions)`, `save_pdf_to_path(path, &WriteOptions)` | Serialize PDF bytes or atomically save to disk. |
| `page_change_since(&earlier, page, &PageOptions)` | Report visual regions changed between two snapshots. |
| `diagnostics()`, `take_warnings()` | Drain non-fatal parser and renderer warnings. |

### `Page` & `RenderConfig`

| Method | Purpose |
|---|---|
| `page.index()`, `page.bounds()`, `page.document()` | Page index, bounds (`Rect`, origin top-left, y down), and parent reference. |
| `page.display_list()` / `display_list_with(&DisplayOptions)` | Lazily cached recorded `DisplayList` for fast repeated rendering + text extraction. |
| `page.render(&RenderConfig)` | Rasterize full page to `Pixmap`. |
| `page.render_area(&RenderConfig, IntRect)` | Rasterize only a pixel sub-rectangle. |
| `page.render_bands(&RenderConfig, band_height, cb)` | Stream horizontal bands in bounded memory. |
| `page.text(&TextOptions)` / `text_with(&opts, &cancel)` | Extract structured `TextPage` (reading order, blocks, lines, tables). |
| `page.search(needles, &SearchOptions)` | Search single page for text/exact/regex needles. |
| `page.links()`, `page.annotations()`, `page.presentation()`, `page.transition()` | Extract links, PDF annotations, and slide transitions. |

`RenderConfig` provides fluent builders for scale and geometry (`for_dpi`, `for_scale`, `with_dpi`, `with_rotation`, `with_transform`, `with_area`). Color and rendering builders cover `with_color_space`, `with_alpha`, `with_background`, `with_depth`, `with_anti_aliasing`, `with_parts`, `with_usage`, and `with_cancel`. Direct fields cover `proof_space`, `separations`, `overprint`, `min_line_width`, `flatness`, `image_filter`, `dithering`, `splitting`, `limits`, `progress`, and `svg_glyphs`.

### Unified Writers & Converters

- **`Sink`.** `Sink::path(path)`, `Sink::stream(writer)`, or `Sink::memory() -> (Sink, SharedBuffer)`.
- **`create_writer(OutputFormat, WriterOptions, Sink) -> Result<Box<dyn DocumentWriter>, Error>`.** Streams `DisplayList` pages into any of all **35 `OutputFormat`s** including `OutputFormat::Pdf` and `OutputFormat::Eps`.
- **`create_pdf_writer(PdfWriteOptions, Sink)`.** Typed `PdfWriter` with `PdfALevel`, `PdfUaLevel`, `ConformanceMode`, font subsetting, and deterministic output.
- **`convert_document(&doc, OutputFormat, WriterOptions, Sink, Option<&[usize]>)`, `convert_document_to_pdf(...)`, &amp; `ConversionPreset`** (`Archive`, `Print`, `Web`, `Rag`, `Editable`). One-call document conversion preserving outlines, page labels, named destinations, and remapped internal links for PDF output.

### Comparison, Validation, Reflow & One-Call Editing

- **`BUILD_VERSION`, `RELEASE_DATE`, &amp; `version_banner(bin_name)`.** Shared build version (`0.1.0-beta.6`) and UTC release date (`YYYY-MM-DD`) re-exported from `rupdf-core` across `rupdf`, `ruoffice`, binaries, and language bindings.
- **`compare_documents(&left, &right, &CompareOptions) -> Result<ComparisonReport, Error>`.** Parallel per-page text LCS diff and shift-tolerant connected-component visual diff (`CompareMode::TextOnly`, `VisualOnly`, `TextAndVisual`), with optional highlighted `diff_pixmap`.
- **`validate_pdf(&doc, Conformance)` &amp; `validate_pdf_detailed(&doc, Conformance) -> Result<ValidationReport, Error>`.** Combines structural `syntax::check` with `PDF/A` (`1b`, `1a`, `2b`, `2u`, `2a`, `3b`, `4`, `4e`, `4f`) and `PDF/UA` (`1`, `2`) conformance checks.
- **`reflow_document(&doc, &Layout, &OpenOptions)` &amp; `reflow_document_with(..., &ReflowOptions)`.** Converts fixed-layout documents into reflowable HTML `Book`s (`ReflowMode::PerPage` or `Continuous`).
- **`insert_text`, `insert_htmlbox`, `insert_image`, `add_detected_web_links`.** High-level immutable PDF editing helpers in `rupdf`.

### Structure Attributes, Fonts & Tag-Preserving APIs (`v0.1.0-beta.5`–`beta.6`)

- **Structure events (`rupdf-display`, re-exported by `rupdf_pdf::writer::structure`).** `Event::BeginStructure` carries `attrs: Option<Box<StructureAttributes>>` alongside `role`, `name`, and `index`. `StructureAttributes` exposes `/Alt`, `/ActualText`, `/E`, `/T`, `/Lang`, `/ID`, `TableScope` (`Row`, `Column`, `Both`), `row_span`, `col_span`, `headers`, `table_summary`, `ListNumbering`, `math_ml`, and `is_artifact`. Heading normalization clamps generated headings to `H1`–`H6`, and table completion caps inferred columns at `MAX_TABLE_COLS` (`1,024`).
- **Document metadata overrides (`rupdf`, `rupdf-pdf`).** `rupdf::document_info` and `Options::set` forward `--title` and `--lang` overrides into PDF metadata across all input formats, alongside RTF `\deflang`/`\lang` and legacy `.doc` LCID-to-BCP-47 detection.
- **Fast font checks & Type 1 preservation (`rupdf-font`).** `Font::has_bytes(&self) -> bool` checks embedded byte availability in `O(1)` without copying font data. `Face::Type1` retains original program bytes so `PdfWriter` embeds `/Subtype /Type1` `/FontFile` streams rather than Type 3 outline fallbacks.
- **Honest auto-tagging & idempotent PDF 2.0 upgrade (`rupdf_pdf::interactive::tag_editor`).** `AutoTagOptions::default_figure_alt: Option<String>` defaults to `None` (never fabricating `"Figure"` alt text). `auto_tag_pdf` preserves existing author `/Alt` strings across `--force` and indirect `/Properties` MCIDs, while `upgrade_tags_to_pdf2` reuses existing `http://iso.org/pdf2/ssn` namespaces and upgrades `/Note` to `/FENote`. `AutoTagReport` reports `tables`, `links`, `artifacts`, `figures_missing_alt`, and `warnings`.
- **PDF/UA-2 & PDF/A conformance checks (`rupdf_pdf::writer::conformance`, `protect::pdfa_convert`).** Validation detects Private Use Area glyphs in `/ToUnicode` maps without `/ActualText` (`ISO 14289-2, 8.4.3`) and flags ISO 32005 Table 5 block-in-`P`/`H1`–`H6` and direct-`Document` MCID violations. PDF/A conversion also scans inline `/ColorSpace` sub-dictionaries and Form XObjects for `/Separation` conflicts.
- **Tag-preserving PDF edits (`rupdf-pdf`).** `rupdf_pdf::syntax::merge_files`, `Edit::delete_page`, `Edit::rearrange_pages`, `resize_pages`, stamps/Bates, `redact`, visible signatures, and `convert_to_pdfa` preserve `/StructTreeRoot`, `/ParentTree`, `/RoleMap`, `/IDTree` (disambiguating colliding `/ID` values), and `/MarkInfo`. `Security::create` keeps `Permissions::ACCESSIBILITY` enabled per ISO 14289-1.

### Barcode Format Helper (`rupdf::barcode`)

Every one of the 21 symbologies in `BarcodeFormat::ALL` exposes:

- `BarcodeFormat::from_name(&str) -> Option<BarcodeFormat>`. Case-insensitive parser accepting standard aliases (`"GS1-128"`, `"ITF-14"`, `"rMQR"`, `"qrcode"`, etc.).
- **`BarcodeFormat::cli_name(self) -> &'static str`.** Canonical lowercase CLI format identifier (`"qrcode"`, `"code128"`, `"ean13"`, `"pdf417"`, `"datamatrix"`, `"aztec"`, `"maxicode"`, etc.).
- `BarcodeFormat::canonical_name(self)`. Human-readable standard name (`"QR Code"`, `"Code 128"`, etc.).
