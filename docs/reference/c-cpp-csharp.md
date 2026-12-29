# C11, C++20 & C# (.NET 8) Bindings

RuPDF provides a stable **C11 ABI** (`rupdf.h`, `RUPDF_ABI_VERSION = 1`), a header-only **C++20 RAII** wrapper (`rupdf.hpp`), and Native-AOT-compatible **C# / .NET 8** bindings (`RuPDF.csproj`) built on the same `rupdf_c` library.

---

## C11 ABI (`bindings/cpp/include/rupdf.h`)

### Ownership & Memory Rules

1. **Opaque handles:** Every pointer returned by a constructor or loader (`rupdf_context*`, `rupdf_document*`, `rupdf_page*`, `rupdf_pixmap*`, `rupdf_text_page*`, `rupdf_pdf*`, `rupdf_story*`, `rupdf_writer*`, etc.) must be released with its matching `rupdf_*_free()`. Passing `NULL` to any `*_free()` function is a safe no-op.
2. **Owned strings & byte buffers:** `char*` return values must be freed via `rupdf_string_free(ptr)`; buffers returned via `(uint8_t **out_data, size_t *out_len)` must be freed via `rupdf_bytes_free(data, len)`.
3. **Borrowed pointers:** `const char*` from `rupdf_version()`, `rupdf_error_message()`, `rupdf_last_error_message()`, and `const uint8_t*` from `rupdf_pixmap_samples()` are borrowed and must **not** be freed.
4. **Thread safety:** Snapshot-backed handles (`rupdf_context`, `rupdf_document`, `rupdf_page`, `rupdf_display_list`, `rupdf_text_page`, `rupdf_pixmap`, `rupdf_cancel_token`, `rupdf_color_space`, `rupdf_archive`, `rupdf_ocr_engine`) are safe to share across threads without external locking. Mutable handles (`rupdf_pdf`, `rupdf_story`, `rupdf_writer`) require exclusive access during mutation.

### Error Handling

Every fallible C function accepts an optional `rupdf_error **out_err` out-parameter and also records thread-local state (`rupdf_last_error_code()`, `rupdf_last_error_message()`, `rupdf_clear_error()`). Error codes cover `RUPDF_ERR_OK` (`0`) through `RUPDF_ERR_PROTECT` (`22`), `RUPDF_ERR_PANIC` (`99`), and `RUPDF_ERR_OTHER` (`100`).

### C11 Example

```c
#include "rupdf.h"
#include <stdio.h>

int main(int argc, char **argv) {
    if (argc < 3) return 1;

    rupdf_context *ctx = rupdf_context_new();
    rupdf_error *err = NULL;

    rupdf_document *doc = rupdf_document_open(ctx, argv[1], NULL, &err);
    if (!doc) {
        fprintf(stderr, "Open failed (%d): %s\n",
                rupdf_error_get_code(err), rupdf_error_message(err));
        rupdf_error_free(err);
        rupdf_context_free(ctx);
        return 1;
    }

    rupdf_page *page = rupdf_document_load_page(doc, 0, &err);
    if (page) {
        rupdf_render_config cfg = rupdf_render_config_default();
        cfg.dpi = 150.0f;
        rupdf_pixmap *pix = rupdf_page_render(page, &cfg, &err);
        if (pix) {
            rupdf_pixmap_save_png(pix, argv[2], &err);
            rupdf_pixmap_free(pix);
        }
        rupdf_text_page *tp = rupdf_page_text(page, NULL, &err);
        if (tp) {
            char *txt = rupdf_text_page_to_string(tp, "text", &err);
            if (txt) {
                puts(txt);
                rupdf_string_free(txt);
            }
            rupdf_text_page_free(tp);
        }
        rupdf_page_free(page);
    }

    if (err) rupdf_error_free(err);
    rupdf_document_free(doc);
    rupdf_context_free(ctx);
    return 0;
}
```

---

## C++20 RAII Wrapper (`bindings/cpp/include/rupdf.hpp`)

`rupdf.hpp` is a header-only C++20 wrapper (`CMakeLists.txt` sets `cxx_std_20`, using `std::span`, `std::optional`, and `std::string_view`) with move-only RAII types and typed `rupdf::Error` exceptions carrying `rupdf_error_code`.

### Key Classes in `namespace rupdf`

- **Core & Geometry:** `Context`, `CancelToken`, `ColorSpace`, `Archive`, `Error`, `Point`, `Rect`, `IRect`, `Quad`, `Matrix`, `Placement`.
- **Documents & Rendering:** `Document` (range-for iterable over `Page`), `Page`, `DisplayList`, `Pixmap`, `TextPage`, `SearchHit`, `Outline`, `Link`, `OfficeDocument`.
- **Creation & PDF Editing:** `Story`, `DocumentWriter`, `PdfDocument`, `Annotation`, `Widget`, `Barcode`, `OcrEngine`, `ComparisonReport`, `ValidationReport`, `SignatureReport`.

### C++20 Example

```cpp
#include "rupdf.hpp"
#include <iostream>

int main() {
    try {
        rupdf::Context ctx;
        ctx.set_max_bitmap(256ULL * 1024ULL * 1024ULL);

        // Build a PDF from HTML/CSS using Story
        rupdf::Story story("<h1>RuPDF C++20 Report</h1><p>Zero C/C++ engine deps.</p>");
        story.append_element("p", "Second paragraph via DOM API.", "color", "#D92B2B");
        auto pdf_bytes = story.write_pdf_bytes({0, 0, 595, 842}, {36, 36, 559, 806});

        // Open from memory, render, extract Markdown, and validate
        auto doc = rupdf::Document::from_bytes(pdf_bytes, "report.pdf", &ctx);
        for (auto page : doc) {
            auto pix = page.render(144.0f);
            std::cout << "Page " << page.index() << ": "
                      << pix.width() << "x" << pix.height() << " px\n"
                      << page.text().to_string("markdown") << "\n";
        }
        auto validation = doc.validate_pdf();
        std::cout << "Valid PDF: " << (validation.is_valid() ? "yes" : "no") << "\n";

        // Edit annotations, forms, XFDF, outline, and flatten
        auto pdf = rupdf::PdfDocument::from_document(doc);
        auto field = pdf.create_widget(0, "approval.status", "text", {200, 700, 360, 728});
        pdf.set_widget_value(field, "APPROVED");
        pdf.bake(true, true);
    } catch (const rupdf::Error &e) {
        std::cerr << "RuPDF error [" << static_cast<int>(e.code()) << "]: " << e.what() << "\n";
        return 1;
    }
}
```

---

## C# / .NET 8 Bindings (`bindings/csharp/`)

The `RuPDF` .NET 8 assembly (`TargetFramework = net8.0`, `IsAotCompatible = true`, `EnableTrimAnalyzer = true`) wraps every native handle in a dedicated `SafeHandleZeroOrMinusOneIsInvalid` subclass (`SafeDocumentHandle`, `SafePageHandle`, `SafePixmapHandle`, `SafePdfHandle`, etc.) and uses a stack-only `SafeHandleLease` (`DangerousAddRef` / `DangerousRelease`) during P/Invoke calls to prevent GC finalizer races.

### Key Classes in `namespace RuPDF`

- `Context`, `CancelToken`, `ColorSpace`, `Archive`, `OpenOptions`, `RenderConfig`, `Layout`, `Point`, `Rect`, `IRect`, `Quad`, `Matrix`
- `Document` (`IDisposable`, `IEnumerable<Page>`, indexer `doc[i]`), `Page`, `DisplayList`, `Pixmap`, `TextPage`, `SearchHit`, `OutlineItem`, `Link`, `OfficeDocument`
- `PdfDocument` (annotations, widgets, undo/redo, XFDF/FDF, redaction, signing, verification, baking, attachments, Factur-X), `Story`, `DocumentWriter`, `Barcode`, `OcrEngine`, `ComparisonReport`, `ValidationReport`, `SignatureReport`

### C# / .NET 8 Example

```csharp
using RuPDF;

using var ctx = new Context();
using var doc = Document.Open("report.pdf", context: ctx);

Console.WriteLine($"Format: {doc.Format}, Pages: {doc.PageCount}");

foreach (var page in doc)
{
    using (page)
    {
        using var pix = page.Render(150f);
        File.WriteAllBytes($"page-{page.Index + 1}.png", pix.ToPng());

        using var textPage = page.ExtractText();
        Console.WriteLine(textPage.ToString());
    }
}

// Create a PDF from HTML, edit forms with undo/redo, and export XFDF
using var pdf = new PdfDocument();
pdf.InsertBlankPage(0, 595, 842);
using var field = pdf.CreateWidget(0, "invoice.total", "text", new Rect(20, 100, 180, 124));
pdf.SetWidgetValue(field, "420.00");
string xfdf = pdf.ExportXfdf();
pdf.Save("invoice.pdf");
```
