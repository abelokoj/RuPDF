# Migrating from PyMuPDF (`fitz`) to `pyrupdf`

RuPDF's official Python package is **`pyrupdf`** (built in pure Rust with PyO3 `abi3-py39`). It mirrors familiar PyMuPDF workflows while removing C/C++ memory-safety risks, releasing the Python GIL on every heavy operation, and shipping complete PEP 484 type stubs.

!!! info "Install `pyrupdf`, not `rupdf`"
    The name `rupdf` on PyPI belongs to an unrelated third-party project. Download a release wheel from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) and install it with `pip install --find-links . pyrupdf --pre` (or `pip install pyrupdf` once PyPI publication is live).

---

## API Comparison Table

| Task | PyMuPDF (`fitz` / `pymupdf`) | RuPDF (`pyrupdf`) |
|---|---|---|
| Import & open file | `import pymupdf; doc = pymupdf.open("a.pdf")` | `import pyrupdf; doc = pyrupdf.open("a.pdf")` |
| Open from bytes | `pymupdf.open(stream=data, filetype="pdf")` | `pyrupdf.open(stream=data, filetype="pdf")` or `pyrupdf.open_bytes(data, "a.pdf")` |
| Page count & indexing | `len(doc)`, `doc[0]`, `doc[-1]` | `len(doc)`, `doc[0]`, `doc[-1]` |
| Render page at 150 DPI | `pix = doc[0].get_pixmap(dpi=150)` | `pix = doc[0].render(dpi=150.0)` *(or `doc[0].get_pixmap(dpi=150.0)`)* |
| Save PNG / get bytes | `pix.save("p1.png")`, `pix.tobytes("png")` | `pix.save("p1.png")`, `pix.to_png()` / `pix.tobytes("png")` |
| Extract plain text | `doc[0].get_text("text")` | `doc[0].get_text("text")` |
| Extract Markdown | Separate `pymupdf4llm` package | Built-in `doc[0].get_text("markdown")` or `doc[0].get_textpage().extract_markdown()` |
| Extract tables | `doc[0].find_tables()` | `doc[0].get_textpage().tables()` *(returns `Table` with `.to_csv()` and `.extract()`)* |
| Search single page | `doc[0].search_for("term")` | `doc[0].search_for("term")` |
| Search entire document | Manual page loop in Python | `doc.search_all("term")` *(parallel in Rust, GIL released)* |
| Multi-threaded rendering | Requires multiprocessing (single-threaded C state) | `ThreadPoolExecutor` works directly (`Document` is thread-safe and GIL-free) |
| Redact & save | `page.add_redact_annot(rect); page.apply_redactions(); doc.save(...)` | `pdf = doc.as_pdf(); pdf.redact(0, rect, overlay_text="[REDACTED]"); pdf.save(...)` |
| Validate PDF/A or PDF/UA | Requires external tool | `pyrupdf.validate_pdf(doc, pdf_a="2b", pdf_ua="1")` |
| Compare two documents | Manual pixel or text diff | `pyrupdf.compare_documents(doc_a, doc_b, dpi=150.0)` |
| Office, EPS, e-books | Partial (requires extra deps or LibreOffice) | Built-in DOCX/XLSX/PPTX, ODT/ODS/ODP, legacy Office, EPS, EPUB, MOBI, DjVu (`IW44`/`TXTz`/`DIRM`), OFD |

---

## Side-by-Side Example

=== "Before (PyMuPDF)"

    ```python
    import pymupdf

    with pymupdf.open("report.pdf") as doc:
        page = doc[0]
        pix = page.get_pixmap(dpi=150)
        pix.save("page-1.png")
        print(page.get_text("text"))

        for rect in page.search_for("CONFIDENTIAL"):
            page.add_redact_annot(rect, text="[REDACTED]")
        page.apply_redactions()
        doc.save("report-redacted.pdf", garbage=4, deflate=True)
    ```

=== "After (`pyrupdf`)"

    ```python
    import pyrupdf

    with pyrupdf.open("report.pdf") as doc:
        page = doc[0]
        pix = page.render(dpi=150.0)
        pix.save("page-1.png")
        print(page.get_text("markdown"))

        pdf = doc.as_pdf()
        for hit in page.search_for("CONFIDENTIAL"):
            pdf.redact(0, hit.rect, overlay_text="[REDACTED]")
        pdf.save("report-redacted.pdf", garbage=4, compress=True)

    with pyrupdf.open("report-redacted.pdf") as redacted:
        assert not redacted.search_all("CONFIDENTIAL")
    ```

---

## Key Behavioral Differences to Know

1. **Read-only `Document` vs. mutable `PdfDocument`.** Opening a file returns an immutable, thread-safe `Document` snapshot. Call `pdf = doc.as_pdf()` whenever you want to edit pages, forms, annotations, redactions, or signatures. This keeps snapshots safe for concurrent threads and gives you `pdf.undo()` and `pdf.redo()`.
2. **True thread parallelism without `multiprocessing`.** Every heavy call releases the Python GIL, so `concurrent.futures.ThreadPoolExecutor` scales directly across CPU cores without copying PDF bytes between processes.
3. **Strict parameter validation.** Passing an invalid `dpi` (`<= 0`, `NaN`, or `inf`) raises Python `ValueError` rather than silently falling back to `72.0`.
4. **Hardened redaction defaults.** `pyrupdf` rewrites content streams, scrubs raster pixels, strips JPEG comments and metadata, scrubs link targets and stream form fields, and warns on uninspected attachments.
5. **Zero C/C++ memory bugs.** The entire Python extension compiles pure safe Rust (`#![forbid(unsafe_code)]` in all engine crates), eliminating C/C++ parser memory corruption vulnerabilities.

See the full [Python Bindings Reference](../reference/python.md) for every class and method signature.
