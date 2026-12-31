# Migrating from MuPDF to RuPDF

This guide maps MuPDF CLI tools (`mutool`, `muraster`, `mupdf-gl`), C/C++ APIs (`fz_context`, `fz_document`, `fz_page`), PyMuPDF (`fitz`), `mupdf.js`, and `mutool run` JavaScript scripts to their native **RuPDF** equivalents. It also highlights every ergonomic upgrade and safety difference.

*(Compared against upstream [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7).)*

---

## Tool & Binary Mapping

| MuPDF Binary | RuPDF Native Binary | Notes |
|---|---|---|
| `mutool` | **`rupdf`** | Implements all 20 core subcommands plus 23 extended commands (`compare`, `validate`, `ocr`, `form`, `attach`, `assemble`, `split`, `stamp`, `redact`, `pdfa`, `tag`, `json`, `multifill`, `chunks`, `job`, `completions`, `debug-layout`, `edit`, `template`, `pdfx`, `intel`, `xfa`, `raster`), with `--json` everywhere. |
| `muraster` | **`rupdf-raster`** / **`rupdf raster`** | Streaming/banded printer rasterizer (`PWG`, `URF`, `PCL`, `PCLm`, `PS`, `TIFF`, `PNG`, `PSD`, `PNM`/`PAM`, `PBM`, `PKM`), also dispatched via multicall `rupdf raster` or a `rupdf-raster` symlink. |
| `mupdf-gl` / `mupdf-curl` | **`rupdf-viewer`** | Pure-Rust `wgpu` + `winit` + `accesskit` GPU desktop viewer with tabs, photo-preserving dark mode, SyncTeX, progressive HTTPS, and JSON keymaps (`Keymap::standard_defaults()`). |
| *(no equivalent)* | **`rupdf-mcp`** | Sandboxed Model Context Protocol (MCP) JSON-RPC 2.0 server with 11 AI agent tools. |

---

## CLI Subcommand & Flag Comparison

Every classic `mutool` command maps 1-to-1 to `rupdf` with familiar flags, plus structured `--json` output and stable exit codes (`0` ok, `1` runtime, `2` usage, `3` check failed):

| Task | `mutool` | `rupdf` |
|---|---|---|
| Render pages at 150 DPI | `mutool draw -r 150 -o p%d.png in.pdf 1-3` | `rupdf draw -r 150 -o p%d.png in.pdf 1-3` |
| Banded 600-DPI PWG print | `muraster -r 600 -M 16M -F pwg -o out.pwg in.pdf` | `rupdf-raster -r 600 -M 16M -F pwg -o out.pwg in.pdf` |
| Convert to PDF / Office / MD | `mutool convert -o out.pdf in.epub` | `rupdf convert --pdfa 2b -o out.pdf in.epub` |
| Garbage-collect & linearize | `mutool clean -gggg -z -l in.pdf out.pdf` | `rupdf clean -gggg -z -l --object-streams in.pdf out.pdf` |
| Merge PDFs | `mutool merge -o out.pdf a.pdf 1-2 b.pdf` | `rupdf merge -o out.pdf a.pdf 1-2 b.pdf` |
| Sign & verify PDF | `mutool sign -s cert.pfx -o out.pdf in.pdf` | `rupdf sign -s cert.pfx --level b-b -o out.pdf in.pdf` *(SHA-256 default!)* |
| Decode / encode barcodes | `mutool barcode -d in.pdf` | `rupdf barcode -d --json in.pdf` *(Rust helper: `BarcodeFormat::cli_name()`)* |
| Run JS script | `mutool run script.js arg1` | `rupdf run --allow-dir ./work script.js arg1` |
| Search across PDFs | `mutool grep "term" *.pdf` | `rupdf grep -i -b --json "term" *.pdf` |

---

## C / C++ / Rust Concept Mapping

In MuPDF's C API, callers manage per-thread `fz_context*` handles, manual `fz_try` / `fz_catch` (`setjmp`/`longjmp`) exception frames, and explicit `fz_keep_*` / `fz_drop_*` ref-counting. RuPDF eliminates `setjmp`/`longjmp` and makes snapshot handles natively thread-safe (`Send + Sync`):

| MuPDF C (`fitz.h`) | RuPDF C11 (`rupdf.h`) | RuPDF C++20 (`rupdf.hpp`) | RuPDF Rust (`rupdf`) |
|---|---|---|---|
| `fz_context *ctx` (1 per thread) | `rupdf_context *ctx` *(thread-safe)* | `rupdf::Context` | *(not needed, use `OpenOptions` + `Limits`)* |
| `fz_try` / `fz_catch` | `rupdf_error **out_err` + `rupdf_error_code` | `try { ... } catch (const rupdf::Error &)` | `Result<T, rupdf::Error>` |
| `fz_open_document(ctx, path)` | `rupdf_document_open(ctx, path, opts, &err)` | `rupdf::Document::open(path, &ctx)` | `Document::open(path)?` |
| `fz_count_pages(ctx, doc)` | `rupdf_document_page_count(doc, &err)` | `doc.page_count()` | `doc.page_count()` / `try_page_count(&cancel)` |
| `fz_load_page(ctx, doc, i)` | `rupdf_document_load_page(doc, i, &err)` | `doc.page(i)` or `for (auto p : doc)` | `doc.page(i)?` |
| `fz_new_pixmap_from_page(...)` | `rupdf_page_render(page, &cfg, &err)` | `page.render(150.0f)` | `page.render(&RenderConfig::for_dpi(150.0))?` |
| `fz_new_stext_page_from_page(...)` | `rupdf_page_text(page, opts, &err)` | `page.text()` | `page.text(&TextOptions::semantic())?` |
| `pdf_document *` | `rupdf_pdf *` | `rupdf::PdfDocument` | `PdfFile` (`doc.pdf_file()`) + `Edit` |
| `fz_story *` | `rupdf_story *` | `rupdf::Story` | `rupdf::Story` |
| `fz_document_writer *` | `rupdf_writer *` | `rupdf::DocumentWriter` | `create_writer(...) -> Box<dyn DocumentWriter>` |
| `fz_cookie` | `rupdf_cancel_token *` | `rupdf::CancelToken` | `rupdf::CancelToken` + `ProgressListener` |

---

## Python Migration: PyMuPDF (`fitz`) &rarr; `pyrupdf`

RuPDF's official Python package is **`pyrupdf`** (`pip install pyrupdf`, mirroring MuPDF &rarr; PyMuPDF because `rupdf` on PyPI belongs to an unrelated project). It preserves familiar workflows while adding GIL release on every heavy call, PEP 484 stubs, and immutable snapshot safety:

| Operation | PyMuPDF (`fitz`) | RuPDF (`pyrupdf`) |
|---|---|---|
| Import & open | `import fitz; doc = fitz.open("a.pdf")` | `import pyrupdf; doc = pyrupdf.open("a.pdf")` |
| Open from bytes | `fitz.open(stream=data, filetype="pdf")` | `pyrupdf.open(stream=data, filetype="pdf")` or `pyrupdf.open_bytes(data, "a.pdf")` |
| Render page at 150 DPI | `pix = doc[0].get_pixmap(dpi=150)` | `pix = doc[0].render(dpi=150.0)` *(or `doc[0].get_pixmap(dpi=150.0)`)* |
| Save PNG | `pix.save("p1.png")` | `pix.save("p1.png")` |
| Extract text / Markdown | `doc[0].get_text("text")` | `doc[0].get_text("text")` / `doc[0].get_textpage().extract_markdown()` |
| Extract tables | `doc[0].find_tables()` | `doc[0].get_textpage().tables()` |
| Search page / whole doc | `doc[0].search_for("term")` | `doc[0].search_for("term")` / `doc.search_all("term")` *(parallel!)* |
| Edit / redact / save | `doc.save("out.pdf", garbage=4, deflate=True)` | `pdf = doc.as_pdf(); pdf.redact(...); pdf.save("out.pdf", garbage=4, compress=True)` |
| Validate PDF/A | *(external tool)* | `pyrupdf.validate_pdf(doc, pdf_a="2b")` |
| Compare two PDFs | *(manual pixel diff)* | `pyrupdf.compare_documents(doc_a, doc_b, dpi=150.0)` |

---

## JavaScript & WebAssembly Migration

### `mutool run` (`mupdf.*`) &rarr; `rupdf run` (`globalThis.rupdf`)

Scripts written for `mutool run` port with minimal edits:

- Replace any explicit `mupdf.` namespace references with **`globalThis.rupdf`** (or **`rupdf.*`**). Global constructors (`Document`, `PDFDocument`, `Matrix`, `ColorSpace`, `Pixmap`, `DrawDevice`, `Path`, `Story`, `DocumentWriter`) remain available in global scope as well.
- Add `--sandbox` or `--allow-dir <dir>` plus `--max-steps` / `--max-memory` to harden untrusted scripts.

### `mupdf.js` &rarr; `@rupdf/wasm`

```ts
// Before (mupdf.js)
// import * as mupdf from "mupdf";
// const doc = mupdf.Document.openDocument(bytes, "application/pdf");

// After (@rupdf/wasm)
import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

await initRuPdf();
using doc = Document.openDocument(bytes, "application/pdf");
using page = doc.loadPage(0);
using pix = page.toPixmap(Matrix.scale(2), ColorSpace.DeviceRGB, true);
const png = pix.asPNG();
```

Key improvements in `@rupdf/wasm`:

- **No Emscripten / C toolchain:** Pure Rust compiled cleanly to `wasm32-unknown-unknown`.
- **Automatic cleanup:** Supports TypeScript 5.2+ `using` / `[Symbol.dispose]()` in addition to `.destroy()`.
- **Built-in parallel `RenderPool`:** Offload multi-page rendering, text extraction, search, and barcode decoding to Web Workers via `@rupdf/wasm/pool`.

---

## RuPDF-Native Naming & Behavioral Differences to Know

| Area | Legacy Name / Behavior | RuPDF Native Name / Behavior |
|---|---|---|
| Banded printer binary | `muraster` | **`rupdf-raster`** |
| CLI JS namespace | `mupdf` | **`rupdf`** (`globalThis.rupdf`) |
| Custom CSS line leading property | `-mupdf-leading` | **`-rupdf-leading`** |
| Barcode CLI name helper (Rust) | `mutool_name()` | **`BarcodeFormat::cli_name()`** |
| Viewer default keymap (Rust) | `mupdf_defaults()` | **`Keymap::standard_defaults()`** |
| Default digital signature digest | Legacy SHA-1 in older tools | **SHA-256 (`PAdES B-B`)** by default. SHA-1 is refused for new signatures |
| `clean -U` / `-O` without `-E` | Silently writes unencrypted file | Automatically defaults to **`aes-256`** encryption |
| `draw` `%d` numbering &amp; upper page range | Actual 1-based page number, clamping `1-9999` | Matches `mutool`. `%d` uses actual 1-based page numbers, and upper bounds clamp to page count |
| Memory safety & concurrency | C library, per-thread `fz_context` | `#![forbid(unsafe_code)]`, `Send + Sync` immutable snapshots, Rayon parallelism |
| Office, EPS &amp; extended formats | `.ods`/`.eps` limited | Native `.eps` read/write (`DocumentFormat::Eps`/`OutputFormat::Eps`), lean `ruoffice` crate, plus `.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`, `.hwpx`, `.doc`, `.xls`, `.ppt`, `.djvu` (`IW44`/`TXTz`/`DIRM`, `JB2` unsupported), `.ofd`, `.chm`, `.rtf`, `.eml` |
| Built-in RAG, MCP & Validation | Requires external tools | Native `rupdf chunks`, `rupdf validate`, `rupdf pdfa`, `rupdf pdfx`, `rupdf intel`, and `rupdf-mcp` |
