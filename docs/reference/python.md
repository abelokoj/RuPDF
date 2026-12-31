# Python Bindings (`pyrupdf`)

The official Python distribution for RuPDF is **`pyrupdf`** (`bindings/python`, built with PyO3 `abi3-py39` and Maturin).

!!! info "Why `pyrupdf` instead of `rupdf`?"
    The package name `rupdf` on PyPI already belongs to an unrelated project. To avoid install collisions and follow the MuPDF &rarr; PyMuPDF convention, RuPDF's official Python package and module name is **`pyrupdf`** (`pip install pyrupdf`, `import pyrupdf`).

`pyrupdf` ships complete PEP 484 type stubs (`py.typed` + `__init__.pyi`) and **releases the Python GIL** across all heavy operations. Opening, rendering, text extraction, parallel search, format conversion, saving, OCR, barcode decoding, comparison, and validation therefore scale linearly with `ThreadPoolExecutor` across CPU cores.

---

## Top-Level Functions

| Function | Signature | Description |
|---|---|---|
| `pyrupdf.version()` | `() -> str` | Build version string (also `pyrupdf.__version__`, e.g. `0.1.0-beta.5`). |
| `pyrupdf.release_date()` | `() -> str` | UTC build/release date string (`YYYY-MM-DD`, also `pyrupdf.__release_date__`). |
| `pyrupdf.open(...)` | `(path=None, *, stream=None, filetype=None, password=None, width=None, height=None, font_size=None, user_css=None, max_memory=None, cancel=None) -> Document` | Open a document from disk (`PathLike`), bytes (`stream`), or create an empty PDF if both are omitted. |
| `pyrupdf.open_bytes(...)` | `(data, hint=None, *, password=None, cancel=None) -> Document` | Open a document directly from `bytes` with optional filename/extension/MIME hint. |
| `pyrupdf.compare_documents(...)` | `(left, right, mode="both", dpi=150.0) -> ComparisonReport` | Parallel text and/or visual comparison (`mode` accepts `"text"`, `"visual"`, or `"both"`). |
| `pyrupdf.validate_pdf(...)` | `(doc, pdf_a=None, pdf_ua=None) -> ValidationReport` | Structural plus optional PDF/A (`"1b"`, `"1a"`, `"2b"`, `"2u"`, `"2a"`, `"3b"`, `"4"`, `"4e"`, `"4f"`) and PDF/UA (`"1"`, `"2"`) validation. |
| `pyrupdf.reflow_document(...)` | `(doc, width=420.0, height=595.0, font_size=12.0, continuous=False) -> Document` | Convert a fixed-layout document into a reflowable HTML book. |

---

## Exception Hierarchy

All exceptions inherit from `pyrupdf.RuPdfError(Exception)`:

- `PasswordRequiredError`. Encrypted PDF accessed before authentication.
- `WrongPasswordError`. Authentication failed with an incorrect password.
- `CancelledError`. Operation aborted via `CancelToken.cancel()`.
- `LimitExceededError`. Document exceeded a configured resource limit (`max_memory`, stream size, depth).
- `UnsupportedFormatError`. Format unrecognized or unsupported for the operation.

Passing an invalid `dpi` value (`<= 0`, `NaN`, or `inf`) to `render`, `get_pixmap`, or comparison functions raises standard Python `ValueError` rather than silently falling back to `72.0`.

---

## Core Classes

### Document, Page & Pixmap

- **`Document`.** Context manager (`with pyrupdf.open(...) as doc:`) supporting `len(doc)`, indexing `doc[0]` and `doc[-1]`, slicing `doc[0:3]`, and iteration `for page in doc:`. Inspection members cover `format`, `page_count`, `needs_password`, `is_encrypted`, `is_reflowable`, `is_pdf`, `permissions`, `metadata`, `authenticate(pw)`, `layout(...)`, `reflow(...)`, `outline()`, `get_toc()`, `page_label(i)`, and `load_page(i)`. Workflow methods include `search_all(...)`, `convert_to_file(...)`, `convert_to_bytes(...)`, `save(...)`, `tobytes(...)`, `as_pdf()`, `validate_pdf(...)`, `compare(...)`, and `take_warnings()`.
- **`Page`.** Geometry members include `number`/`index`, `rect`/`bounds`, `width`, `height`, and `display_list()`. Rendering uses `render(dpi=72.0, rotation=0.0, matrix=None, colorspace=None, alpha=False, transparent=False, clip=None, anti_aliasing=8, bits_per_sample=8, cancel=None)` or `get_pixmap(...)`. Text and link helpers include `get_textpage(preserve_whitespace=False, tables=True, cancel=None)`, `get_text(format="text", ...)`, `search_for(needle, options=None)`, and `get_links()`.
- **`Pixmap`.** Properties include `width`, `height`, `n`, `stride`, `samples` (`bytes`), `samples_mv` (zero-copy `memoryview`), `colorspace`, `resolution`, and `pixel(x, y)`. Image transforms include `clear()`, `invert()`, `invert_luminance()`, `gamma(g)`, `tint(black, white)`, `convert(cs)`, `to_opaque()`, `crop(irect)`, `subsample(shift)`, `deskew()`, and `autowarp()`. Encoders include `to_png()`, `to_jpeg(quality=85)`, `tobytes(output="png", quality=85)`, and `save(path, quality=85)`.

### Text, Tables & Search

- **`TextPage`.** Exposes `bounds`, `extract(format="text")`, `extract_text()`, `extract_markdown()`, `extract_html()`, `extract_json()`, `lines()`, `blocks()`, `tables() -> list[Table]`, `copy_selection(a, b, mode="char")`, `highlight(a, b)`, and `search(needle, options=None)`.
- **`Table`.** Exposes `rows`, `columns`, `header_rows`, `kind`, `column_edges`, `row_edges`, `bbox`, `to_csv()`, `extract() -> list[list[str]]`, and `cell(row, col)`.
- **`SearchHit`.** Exposes `page`, `needle`, `quads`, and `rect`.

### PDF Editing, Forms, Redaction & Signing (`PdfDocument`)

- **`PdfDocument`.** Mutable PDF editor supporting snapshot undo/redo (`undo()`, `redo()`, `can_undo`, `can_redo`), page operations (`insert_blank_page`, `delete_page`, `move_page`, `rearrange_pages`, `merge_pdf`, `graft_pages`), and low-level `PdfObject` and `PdfGraftMap` access. Interactive APIs cover `Annotation` (`annotations`, `create_annotation`, `delete_annotation`), `Widget` (`widgets`, `find_widget`, `create_widget`, `set_widget_value`), and `export_xfdf`/`import_xfdf`/`export_fdf`/`import_fdf`. Security and optimization methods include `sign_pkcs12`, `verify_signatures`, `clear_signatures`, `bake`, `redact`, `rewrite_images`, `subset_fonts`, `deduplicate`, `recolor`, `trim`, `poster`, and `audit`. Layer, attachment, and output helpers cover `layers`/`set_layer_visible`, `embedded_files` (`add`/`extract`/`delete`), `set_collection`, `embed_invoice`/`extract_invoice`, `set_outline`, `add_ocr_layer`, `save`, and `tobytes`.

### Layout, Writers, Barcodes, OCR & Geometry

- **`Story` &amp; `Placement`.** Paginate HTML/CSS (`place`, `place_fitted`, `draw_to_display_list`, `draw_to_writer`, `advance`, `restart`, `write_pdf_bytes`).
- **`DocumentWriter`.** Context-managed streaming writer to any `OutputFormat` (`add_page`, `set_info`, `finish`, `finish_bytes`).
- **`OfficeDocument`.** Dedicated Office opener with `layout()`, `to_pdf_bytes()`, and `save_pdf()`.
- **`Barcode` &amp; `BarcodeResult`.** Provides `Barcode.encode(fmt, payload)`, `decode_pixmap`, `decode_page`, `to_pixmap`, `to_svg`, and `to_display_list`.
- **`OcrEngine` &amp; `OcrResult`.** Provides `OcrEngine.from_dir(model_dir, language="eng")`, `from_bytes(...)`, `neural(...)`, `template()`, and `recognize(pixmap)`.
- **Geometry & Graphics:** `Point`, `Rect`, `IRect`, `Quad`, `Matrix` (with `*`, `~`, `|`, `&`, `in` operators), `ColorSpace`, `Path`, `StrokeState`, `Font`, `Image`, `Shade`, `Text`, `DisplayList`, `Device`, `DrawDevice`, `Archive`, `CancelToken`.

---

## End-to-End Python Examples

### Render Pages in Parallel with `ThreadPoolExecutor`

```python
from concurrent.futures import ThreadPoolExecutor
import pyrupdf

with pyrupdf.open("large-manual.pdf") as doc:
    def render_one(idx: int) -> tuple[int, bytes]:
        # GIL is released inside render() and to_png()
        return idx, doc[idx].render(dpi=150.0).to_png()

    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(render_one, range(len(doc))))

for idx, png in results:
    with open(f"page-{idx + 1:03d}.png", "wb") as f:
        f.write(png)
```

### Extract Tables, Edit Forms, Redact & Validate

```python
import pyrupdf

with pyrupdf.open("statement.pdf") as doc:
    # Extract every detected table as CSV
    for page in doc:
        for i, table in enumerate(page.get_textpage().tables()):
            print(f"Page {page.index + 1} Table {i + 1}:\n{table.to_csv()}")

    # Edit, redact a sensitive area, and save compressed + encrypted
    pdf = doc.as_pdf()
    pdf.redact(0, pyrupdf.Rect(50, 120, 260, 145), overlay_text="[REDACTED]")
    pdf.save(
        "statement-redacted.pdf",
        garbage=4,
        compress=True,
        encrypt="aes-256",
        user_password="view",
        owner_password="admin",
    )

# Re-open the redacted output file to verify content and PDF/A conformance
with pyrupdf.open("statement-redacted.pdf", password="view") as redacted:
    report = pyrupdf.validate_pdf(redacted, pdf_a="2b")
    print("Valid PDF/A-2b:", report.is_valid, report.violations)
```
