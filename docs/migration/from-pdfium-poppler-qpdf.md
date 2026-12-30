# Migrating from PDFium, Poppler & qpdf to RuPDF

Many document pipelines stitch together Poppler CLI tools for rendering and text, `qpdf` for encryption and structural cleanup, and PDFium for embedded rendering. RuPDF consolidates those workflows into one pure-Rust binary (`rupdf`) and one thread-safe library.

---

## From Poppler CLI (`poppler-utils`) to `rupdf`

Every common `poppler-utils` command maps cleanly to a `rupdf` subcommand with consistent `--json` support, `--timeout`, and stable exit codes (`0`, `1`, `2`, `3`):

| Task | Poppler (`poppler-utils`) | RuPDF (`rupdf`) |
|---|---|---|
| Render pages to PNG at 150 DPI | `pdftoppm -png -r 150 -f 1 -l 3 in.pdf page` | `rupdf draw -r 150 -o page-%d.png in.pdf 1-3` |
| Extract plain text | `pdftotext in.pdf out.txt` | `rupdf draw -F txt -o out.txt in.pdf` |
| Extract layout-preserved text | `pdftotext -layout in.pdf out.txt` | `rupdf draw -F txt --order layout -o out.txt in.pdf` |
| Extract text in content-stream order | `pdftotext -raw in.pdf out.txt` | `rupdf draw -F txt --order stream -o out.txt in.pdf` |
| Inspect metadata & page count | `pdfinfo in.pdf` | `rupdf info in.pdf` *(or `rupdf info --json in.pdf`)* |
| List fonts in a PDF | `pdffonts in.pdf` | `rupdf info -F in.pdf` |
| Extract embedded images | `pdfimages -png in.pdf img` | `rupdf extract --out-dir ./img in.pdf` |
| Merge PDFs | `pdfunite a.pdf b.pdf out.pdf` | `rupdf merge -o out.pdf a.pdf b.pdf` |
| Split into single-page PDFs | `pdfseparate in.pdf page-%d.pdf` | `rupdf split --every 1 --output-dir parts/ --prefix page in.pdf` |
| Verify digital signatures | `pdfsig in.pdf` | `rupdf sign -v --ca roots.pem in.pdf` |
| List / extract attachments | `pdfdetach -list in.pdf` | `rupdf attach -l in.pdf` *(extract via `rupdf attach -x ./out in.pdf`)* |

---

## From `qpdf` to `rupdf`

RuPDF covers structural inspection, linearization, encryption, decryption, page selection, PDF-to-JSON, and editable QDF output directly inside `rupdf clean`, `rupdf merge`, and `rupdf json`:

| Task | `qpdf` | RuPDF (`rupdf`) |
|---|---|---|
| Structural check | `qpdf --check in.pdf` | `rupdf validate in.pdf` |
| Linearize for fast web view | `qpdf --linearize in.pdf out.pdf` | `rupdf clean -l -z --object-streams in.pdf out.pdf` |
| Check linearization | `qpdf --check-linearization in.pdf` | `rupdf json --check-linearization in.pdf` |
| Encrypt with AES-256 | `qpdf --encrypt user owner 256 -- in.pdf out.pdf` | `rupdf clean -E aes-256 -U user -O owner in.pdf out.pdf` |
| Decrypt a PDF | `qpdf --password=pw --decrypt in.pdf out.pdf` | `rupdf clean -D -p pw in.pdf out.pdf` |
| Select / reorder pages | `qpdf --empty --pages a.pdf 1-3 b.pdf 2 -- out.pdf` | `rupdf merge -o out.pdf a.pdf 1-3 b.pdf 2` |
| Decompress streams for inspection | `qpdf --qdf --object-streams=disable in.pdf out.pdf` | `rupdf json --qdf -o out.qdf in.pdf` |
| Lossless JSON round-trip | `qpdf --json in.pdf` | `rupdf json --to-json -o doc.json in.pdf` |

---

## From PDFium (`FPDF_*` C API) to RuPDF

PDFium requires callers to serialize every library call on a single thread (or spawn separate processes) and can allocate several gigabytes on hostile input. RuPDF provides thread-safe immutable snapshots (`Send + Sync`) and bounded memory limits across its C11, C++20, Rust, Python, Java, C#, and WASM APIs:

| PDFium (`fpdfview.h` / `fpdf_text.h`) | RuPDF C11 (`rupdf.h`) | RuPDF C++20 (`rupdf.hpp`) | RuPDF Rust (`rupdf`) |
|---|---|---|---|
| `FPDF_InitLibrary()` / `FPDF_DestroyLibrary()` | `rupdf_context_new()` / `rupdf_context_free(ctx)` | `rupdf::Context ctx;` | *(no global init required)* |
| `FPDF_LoadDocument(path, pw)` | `rupdf_document_open(ctx, path, opts, &err)` | `rupdf::Document::open(path, &ctx)` | `Document::open(path)?` |
| `FPDF_GetPageCount(doc)` | `rupdf_document_page_count(doc, &err)` | `doc.page_count()` | `doc.page_count()` |
| `FPDF_LoadPage(doc, idx)` | `rupdf_document_load_page(doc, idx, &err)` | `doc.page(idx)` | `doc.page(idx)?` |
| `FPDFBitmap_Create` + `FPDF_RenderPageBitmap` | `rupdf_page_render(page, &cfg, &err)` | `page.render(150.0f)` | `page.render(&RenderConfig::for_dpi(150.0))?` |
| `FPDFText_LoadPage` + `FPDFText_GetText` | `rupdf_page_text` + `rupdf_text_page_to_string` | `page.text().to_string("text")` | `page.text(&TextOptions::semantic())?` |
| Process-wide single-thread lock | Thread-safe snapshot handles | Thread-safe `Document` / `Page` | Native `Send + Sync` + Rayon parallelism |

### Why Teams Consolidate on RuPDF

- **Single-process multi-threading.** Render multiple pages concurrently in one process (`rupdf draw -T 8` or `ThreadPoolExecutor` / Rayon) without process-pool memory overhead.
- **Fast CLI start-up on unembedded standard fonts.** On a page referencing standard PDF fonts, RuPDF starts in ~`9.5 ms` compared to ~`82 ms` for PDFium's host font scan.
- **Bounded adversarial memory.** On 16 hostile DoS PDFs, RuPDF peaked at `532 MB` drawing RAM compared to `5.1 GB` for PDFium, with `0` crashes and `0` hangs across 5,200 randomly damaged files.
- **Built-in Office, e-books, EPS, OCR, barcodes, redaction, and signing.** Replace separate Poppler, `qpdf`, LibreOffice, and barcode tools with one memory-safe binary.

See [Benchmarks & Verification](../benchmarks/index.md) for side-by-side timings and [Known Limits](../reference/known-limits.md) for honest beta caveats.
