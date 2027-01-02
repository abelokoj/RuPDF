---
title: "RuPDF: Pure-Rust Document Engine"
description: 100% memory-safe pure-Rust document engine for PDF, Office, e-books, vector, raster, OCR, barcodes, MCP, and native viewing.
hide:
  - navigation
  - toc
---

<div class="rupdf-hero" markdown>

# RuPDF

<p class="rupdf-tagline">
  <strong>RuPDF reads, draws, edits, signs, and redacts PDF files.</strong> It also converts Office suites, e-books, vector graphics, and images in one offline pure-Rust engine with zero C or C++ dependencies. Use it through the CLI, desktop viewer, browser WebViewer, MCP server, Rust crates (<code>rupdf</code> &amp; <code>ruoffice</code>), or six native language bindings.
</p>

<div class="rupdf-badges">
  <span class="rupdf-badge rupdf-badge--accent">#![forbid(unsafe_code)]</span>
  <span class="rupdf-badge">Zero C/C++ Engine Deps</span>
  <span class="rupdf-badge">20 Workspace Crates</span>
  <span class="rupdf-badge">44 CLI Commands</span>
  <span class="rupdf-badge">29+ Inputs &rarr; 35+ Outputs</span>
  <span class="rupdf-badge">Rust 2024 &middot; MSRV 1.93</span>
</div>

<div class="rupdf-hero-actions">
  <a href="getting-started/quickstart/" class="md-button md-button--primary">5-Minute Quickstart</a>
  <a href="getting-started/installation/" class="md-button">Install RuPDF</a>
  <a href="benchmarks/" class="md-button">View Benchmarks</a>
</div>

</div>

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 unsafe</span>
    <span class="rupdf-stat-label">Workspace-enforced <code>#![forbid(unsafe_code)]</code> across all 20 crates</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">29+ &rarr; 35+</span>
    <span class="rupdf-stat-label">Input formats (incl. EPS &amp; Office) &amp; output writers (raster, print, PDF, EPS, Office, RAG)</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">44 CLI</span>
    <span class="rupdf-stat-label">Multicall <code>rupdf</code> CLI (incl. <code>raster</code> &amp; <code>pdfua</code>) plus <code>rupdf-viewer</code>, <code>apps/webviewer</code> &amp; <code>rupdf-mcp</code></span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">6+ Langs</span>
    <span class="rupdf-stat-label">First-class Rust, C11, C++20, C# (.NET 8), Python, Java/Android, iOS/Swift &amp; WASM/TS</span>
  </div>
</div>

## Why RuPDF?

<div class="grid cards" markdown>

-   :material-shield-lock-outline:{ .lg .middle } **Memory-Safe by Construction**

    ---

    Every workspace crate enforces `#![forbid(unsafe_code)]` and `cargo deny` blocks `cc`, `cmake`, and `bindgen` across desktop and WebAssembly targets. Strict `Limits` caps and cooperative `CancelToken`s contain adversarial documents safely.

    [:octicons-arrow-right-24: Security & Safety Model](reference/security-and-safety.md)

-   :material-file-multiple-outline:{ .lg .middle } **Unified Multi-Format Engine**

    ---

    One thread-safe (`Send + Sync`) `Document` API and the lean standalone `ruoffice` crate open 29+ formats behind one interface. Supported inputs include PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, legacy DOC/XLS/PPT, and HWPX. They also cover EPUB, MOBI/KF8, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`), OFD, comic archives, and 15+ image codecs.

    [:octicons-arrow-right-24: Supported Formats](getting-started/supported-formats.md)

-   :material-console:{ .lg .middle } **Complete CLI & Tooling Suite**

    ---

    Ship a single self-contained multicall `rupdf` binary with 44 subcommands (including `rupdf raster` and `rupdf pdfua`), `rupdf-viewer` (`wgpu` + `winit` + `accesskit`) for native GPU viewing, and `rupdf-mcp` for sandboxed AI agent tooling.

    [:octicons-arrow-right-24: CLI Reference](guides/cli.md)

-   :material-file-certificate-outline:{ .lg .middle } **Standards, Signing & True Redaction**

    ---

    Validate PDF/A (1b–4f), PDF/UA (1/2), and PDF/X (1a/3/4), with beta PDF/A and PDF/UA writing verified against external `veraPDF`. Sign and verify PAdES/PKCS#7 SHA-256 and Ed25519 with LTV, and encrypt with AES-256, AES-256-GCM, or X.509 `/PubSec`. Permanently scrub content streams with verified true redaction.

    [:octicons-arrow-right-24: PDF Standards & Security](guides/pdf-standards.md)

-   :material-text-box-search-outline:{ .lg .middle } **Structured Text, Tables, OCR & RAG**

    ---

    Reading-order text extraction (`stext`), 5-strategy scored table detection, heading-contextualized RAG chunking, exact/regex/fuzzy search, pure-Rust OCR (`ocrs` + `rten`), chart-to-table, key-value pairs, and MathML extraction.

    [:octicons-arrow-right-24: Text, Tables, OCR & RAG](guides/text-and-rag.md)

-   :material-speedometer:{ .lg .middle } **Honest Independent Benchmarks**

    ---

    In the 1 January 2027 audit (`v0.1.0-beta.5`), RuPDF ranked first across 8 areas, including drawing speed (`5.4 s` new mixed, `0.78 s` text, `2.6 s` 8-thread), drawing accuracy (`0 / 430` unseen outliers), and damaged files (`5,025 / 5,800` opened, `0` crashes). CMYK accuracy reached `1.6` CIE76, `clean -S` matched MuPDF and Poppler dot-for-dot, and PDF/UA small-page writing reached `36/37` old and `55/62` unseen. Version `v0.1.0-beta.6` adds lock-free multi-chapter book pagination, honest `--pdfua` verification, real-document PDF/UA repairs, and Excel/ODP/HWPX fixes.

    [:octicons-arrow-right-24: Benchmarks & Verification](benchmarks/index.md) · [:octicons-arrow-right-24: Known Limits](reference/known-limits.md)

</div>

## 5-Line Preview

=== "CLI"

    ```bash
    # Inspect metadata, render page 1 at 150 DPI, and extract Markdown text
    rupdf info report.pdf
    rupdf draw -r 150 -o page-%03d.png report.pdf 1
    rupdf convert -F md -o report.md report.pdf
    ```

=== "Rust"

    ```rust
    use rupdf::{Document, RenderConfig, TextOptions};

    let doc = Document::open("report.pdf")?;
    let page = doc.page(0)?;
    let pixmap = page.render(&RenderConfig::for_dpi(150.0))?;
    let text = page.text(&TextOptions::semantic())?;
    println!("{}x{} px, {} lines", pixmap.width(), pixmap.height(), text.lines().len());
    ```

=== "Python"

    ```python
    import pyrupdf

    with pyrupdf.open("report.pdf") as doc:
        page = doc[0]
        page.render(dpi=150.0).save("page-1.png")
        print(page.get_text("markdown"))
    ```

=== "TypeScript / WASM"

    ```ts
    import { Document, Matrix, ColorSpace, initRuPdf } from "@rupdf/wasm";

    await initRuPdf();
    using doc = Document.openDocument(pdfBytes, "report.pdf");
    using page = doc.loadPage(0);
    using pix = page.toPixmap(Matrix.scale(150 / 72), ColorSpace.DeviceRGB, true);
    const pngBytes = pix.asPNG();
    ```

## Explore the Documentation

<div class="grid cards" markdown>

-   **Getting Started**

    [Architecture & Philosophy](getting-started/index.md) · [Installation](getting-started/installation.md) · [Quickstart](getting-started/quickstart.md) · [Supported Formats](getting-started/supported-formats.md) · [Troubleshooting](guides/troubleshooting.md)

-   **User Guides**

    [CLI & Rasterizer](guides/cli.md) · [Desktop Viewer](guides/viewer.md) · [MCP Server](guides/mcp-server.md) · [PDF Standards](guides/pdf-standards.md) · [Text & RAG](guides/text-and-rag.md) · [Reflow & Stories](guides/reflow-and-stories.md)

-   **Cookbook & Migration**

    [Recipe Index](cookbook/index.md) · [Rendering & Color](cookbook/rendering.md) · [Editing, Forms & Signing](cookbook/editing-and-forms.md) · [Automation & JS](cookbook/automation-and-js.md) · [From PyMuPDF](migration/from-pymupdf.md) · [From MuPDF](migration/from-mupdf.md) · [From PDFium, Poppler & qpdf](migration/from-pdfium-poppler-qpdf.md)

-   **API & Trust**

    [Rust API](reference/rust-api.md) · [C / C++ / C#](reference/c-cpp-csharp.md) · [Python (`pyrupdf`)](reference/python.md) · [Java, Android & iOS](reference/java-android.md) · [WASM & TS](reference/wasm-typescript.md) · [Options & Coords](reference/options-and-coords.md) · [Known Limits](reference/known-limits.md) · [Security](reference/security-and-safety.md) · [Benchmarks](benchmarks/index.md)

</div>
