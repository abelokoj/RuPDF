# 5-Minute Quickstart

This walkthrough performs five everyday document operations in your choice of **CLI**, **Rust**, **Python**, **TypeScript/WASM**, or **C++20**:

1. Open a PDF (or Office/EPUB/SVG/image file).
2. Inspect document format, page count, and metadata.
3. Render page 1 to a 150-DPI PNG image.
4. Extract structured reading-order text.
5. Search across the document for a phrase and get match bounding boxes.

=== "CLI"

    ```bash
    # 1 & 2. Inspect format, page count, metadata, and resources
    rupdf info report.pdf
    rupdf info --json report.pdf

    # 3. Render page 1 to a 150-DPI PNG
    rupdf draw -r 150 -o page-1.png report.pdf 1

    # 4. Extract reading-order plain text or Markdown
    rupdf draw -F txt -o - report.pdf 1
    rupdf convert -F md -o report.md report.pdf

    # 5. Search across pages with bounding boxes in JSON
    rupdf grep -i -b --json "quarterly" report.pdf
    ```

=== "Rust"

    ```rust
    use rupdf::{
        Document, MetadataKey, RenderConfig, SearchOptions, TextOptions,
    };
    use rupdf::codec::image::{encode::png, AlphaMode, ImageData, SampleModel};
    use rupdf::render::Samples;
    use rupdf::stext::{OutputFormat as TextFmt, OutputOptions as TextOutOpts};

    fn main() -> Result<(), Box<dyn std::error::Error>> {
        // 1. Open any supported format (PDF, DOCX, EPUB, SVG, PNG, ...)
        let doc = Document::open("report.pdf")?;

        // 2. Inspect format, page count, and metadata
        println!(
            "Format: {:?}, Pages: {}, Title: {:?}",
            doc.format(),
            doc.page_count(),
            doc.metadata(MetadataKey::Title),
        );

        // 3. Render page 0 (0-based) at 150 DPI
        let page = doc.page(0)?;
        let pix = page.render(&RenderConfig::for_dpi(150.0))?;
        let Samples::Eight(bytes) = pix.samples() else { unreachable!() };
        let img = ImageData {
            width: pix.width(),
            height: pix.height(),
            bits_per_component: 8,
            model: SampleModel::Rgb,
            alpha: AlphaMode::None,
            stride: (pix.width() as usize) * pix.channels(),
            data: bytes.to_vec(),
            icc: None,
            dpi: Some(pix.resolution()),
            orientation: 1,
        };
        std::fs::write("page-1.png", png(&img)?)?;

        // 4. Extract semantic structured text as Markdown
        let text_page = page.text(&TextOptions::semantic())?;
        let mut md = Vec::new();
        text_page.write_to(&mut md, TextFmt::Markdown, 1, &TextOutOpts::default())?;
        println!("{}", String::from_utf8_lossy(&md));

        // 5. Parallel whole-document search
        let mut search_opts = SearchOptions::default();
        search_opts.ignore_case = true;
        let hits = doc.search_all(["quarterly"], &search_opts)?;
        for hit in &hits {
            println!("Page {}: {} quad(s)", hit.page + 1, hit.quads.len());
        }
        Ok(())
    }
    ```

=== "Python"

    ```python
    import pyrupdf

    # 1. Open with automatic resource cleanup
    with pyrupdf.open("report.pdf") as doc:
        # 2. Inspect metadata & page count
        print(f"Format: {doc.format}, Pages: {len(doc)}, Title: {doc.metadata.get('title')}")

        # 3. Render page 0 at 150 DPI and save as PNG
        page = doc[0]
        pix = page.render(dpi=150.0)
        pix.save("page-1.png")

        # 4. Extract structured text & tables
        tp = page.get_textpage()
        print(tp.extract_markdown())
        for table in tp.tables():
            print(table.to_csv())

        # 5. Parallel document-wide search (releases the GIL)
        hits = doc.search_all("quarterly", options="ignore-case")
        for hit in hits:
            print(f"Page {hit.page + 1}: {hit.rect}")
    ```

=== "TypeScript / WASM"

    ```ts
    import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

    // Initialize the compiled WebAssembly module once
    await initRuPdf();

    const response = await fetch("/report.pdf");
    const pdfBytes = new Uint8Array(await response.arrayBuffer());

    // 1. Open from bytes (TypeScript 5.2+ `using` calls destroy() automatically)
    using doc = Document.openDocument(pdfBytes, "report.pdf");

    // 2. Inspect format, page count, and metadata
    console.log({
      format: doc.getFormat(),
      pages: doc.countPages(),
      title: doc.getMetaData("info:Title"),
    });

    // 3. Render page 0 at 150 DPI -> PNG bytes or browser ImageData
    using page = doc.loadPage(0);
    using cs = ColorSpace.DeviceRGB;
    using pix = page.toPixmap(Matrix.scale(150 / 72), cs, true);
    const pngBytes = pix.asPNG();
    // In a browser canvas: ctx.putImageData(pix.toImageData(), 0, 0);

    // 4. Extract Markdown text
    using stext = page.toStructuredText();
    console.log(stext.asMarkdown());

    // 5. Search all pages
    const hits = doc.searchAll("quarterly", /* ignoreCase */ true);
    console.log(`Found ${hits.length} match(es)`);
    ```

=== "C++20"

    ```cpp
    #include "rupdf.hpp"
    #include <iostream>

    int main() {
        rupdf::Context ctx;

        // 1. Open document from disk
        auto doc = rupdf::Document::open("report.pdf", &ctx);

        // 2. Inspect metadata & page count
        std::cout << "Pages: " << doc.page_count()
                  << ", Title: " << doc.metadata("title").value_or("(untitled)") << "\n";

        // 3. Render page 0 at 150 DPI to PNG
        auto page = doc.load_page(0);
        auto pix = page.render(150.0f);
        pix.save_png("page-1.png");

        // 4. Extract Markdown text
        std::cout << page.text().to_string("markdown") << "\n";

        // 5. Parallel document search
        auto hits = doc.search("quarterly", "ignore-case");
        std::cout << "Found " << hits.count() << " match(es)\n";
        return 0;
    }
    ```

## Unlocking Encrypted PDFs

When opening a password-protected PDF without providing a password upfront, RuPDF returns a locked `Document` handle (`needs_password() == true`) rather than failing immediately, allowing interactive applications to prompt for credentials:

=== "Rust"

    ```rust
    use rupdf::{Document, OpenOptions};

    // Option A: Supply password upfront
    let doc = Document::open_with("secret.pdf", &OpenOptions::new().with_password("open-sesame"))?;

    // Option B: Inspect lock status and authenticate afterward
    let mut doc = Document::open("secret.pdf")?;
    if doc.needs_password() {
        assert!(doc.authenticate("open-sesame")?);
    }
    ```

=== "Python"

    ```python
    import pyrupdf

    # Option A: Keyword argument
    with pyrupdf.open("secret.pdf", password="open-sesame") as doc:
        print(len(doc))

    # Option B: Interactive unlock
    with pyrupdf.open("secret.pdf") as doc:
        if doc.needs_password:
            assert doc.authenticate("open-sesame")
    ```

=== "CLI"

    ```bash
    rupdf draw -p "open-sesame" -r 150 -o page-%d.png secret.pdf
    ```

## Where to Go Next

- Browse every supported input & output format in [Supported Formats](supported-formats.md).
- Learn all 43 CLI commands in the [CLI & Rasterizer Guide](../guides/cli.md).
- Build production pipelines with the [Cookbook](../cookbook/index.md).
- Connect AI assistants via the [MCP Server Guide](../guides/mcp-server.md).
