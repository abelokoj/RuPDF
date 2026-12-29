<div align="center">
  <img src="assets/logo.svg" alt="RuPDF Logo" width="84" height="84" />
  <h1>RuPDF</h1>
  <p>
    <strong>100% pure-Rust, memory-safe multi-format document engine, editor, desktop viewer, and multi-language SDK.</strong>
  </p>
  <p>
    <a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/docs-rupdf.readthedocs.io-D92B2B?style=flat-square" alt="Documentation" /></a>
    <a href="https://github.com/abelokoj/RuPDF/releases"><img src="https://img.shields.io/badge/release-v0.1.0--beta.1-111111?style=flat-square" alt="Beta Release" /></a>
    <a href="docs/reference/security-and-safety.md"><img src="https://img.shields.io/badge/unsafe_code-forbid-15803D?style=flat-square" alt="forbid unsafe_code" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-blue?style=flat-square" alt="License AGPL-3.0-or-later" /></a>
    <img src="https://img.shields.io/badge/Rust-2024%20%7C%20MSRV%201.93-orange?style=flat-square" alt="Rust 2024 MSRV 1.93" />
  </p>
  <p>
    <a href="https://rupdf.readthedocs.io/"><strong>Read the Docs</strong></a> &middot;
    <a href="docs/getting-started/quickstart.md">Quickstart</a> &middot;
    <a href="docs/getting-started/supported-formats.md">Supported Formats</a> &middot;
    <a href="docs/benchmarks/index.md">Benchmarks</a> &middot;
    <a href="https://github.com/abelokoj/RuPDF/releases">Downloads (<code>v0.1.0-beta.1</code>)</a>
  </p>
</div>

---

**RuPDF** is an independent, 100% memory-safe (`#![forbid(unsafe_code)]`) pure-Rust document engine built from scratch with **zero C/C++ engine dependencies** across **20 workspace crates** (including the lean **`ruoffice`** sibling crate). Open, render, edit, sign, redact, validate, search, OCR, and convert **29+ input formats** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, legacy DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, comic archives, and 15+ image codecs) to **35+ output formats** from a **43-subcommand multicall CLI**, a **native GPU desktop viewer** (`rupdf-viewer`), a **browser starter WebViewer** (`apps/webviewer/`), a **sandboxed MCP server** (`rupdf-mcp`), and native bindings for **Rust, C11, C++20, C# (.NET 8), Python, Java, Android, Apple iOS/macOS, and WebAssembly/TypeScript**.

> **Beta Status (`v0.1.0-beta.1`):** RuPDF's renderer, damaged-file recovery, redaction engine, and signature verifier have been independently benchmarked against MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf, and pyHanko. Public APIs and PDF/A conformance checks are still maturing — for legally binding PDF/A certification, run external [`veraPDF`](https://verapdf.org/) alongside RuPDF.

---

## Independent Unseen-Corpus Benchmarks

Measured on **unseen real-world PDFs** never used during RuPDF development (28 December 2026, AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI uncompressed output, **per-process start-up time removed** so steady-state library throughput is compared fairly). See [Benchmarks &amp; Verification](docs/benchmarks/index.md) for full methodology, confidence intervals, caveats, and CI regression suites.

| Benchmark | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | Other Engines |
|---|---|---|---|---|
| **Visual accuracy** (572 unseen GovDocs1 + SafeDocs PDFs, 1,031 pages — standalone outlier rate, lower is better) | **`0.21%`** (2 pages; **98.9%** MuPDF agreement) | `0.42%` (4 pages) | `0.21%` (2 pages) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.55%` (15 pages) |
| **Long books** (12 &times; 100 pages = 1,200 pages, start-up removed) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`, Poppler `44.3 s`, Xpdf `51.1 s` |
| **Mixed files** (40 files &le;8p, start-up removed) | `12.4 s` (`1.11x` MuPDF, `1.09x` PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`, Xpdf `19.8 s`, Poppler `21.3 s`; 3&ndash;7&times; faster than Ghostscript/pdf.js/PDFBox |
| **Multi-threaded** (8 threads, 300 pages, start-up included) | **`3.1 s`** (**2.55&times; faster** than MuPDF CLI) | `7.9 s` | Single-threaded | RuPDF 1-thread `9.3 s` vs MuPDF 1-thread `11.8 s` |
| **Damaged PDFs** (3,000 randomly corrupted files) | **`0` crashes / `0` hangs** (`2,585` opened, `415` refused) | `0` crashes (`1,748` opened) | `0` crashes (`1,746` opened) | Poppler `1` crash, hayro `612` crashes |
| **Hostile DoS peak draw RAM** (16 adversarial files) | **`532 MB`** | — | `5.1 GB` | Typical 40-file RAM: RuPDF `32 MB` vs PDFBox `247 MB`, pdf.js `514 MB` |
| **Redaction thoroughness** (39 hiding places) | **`36 / 39`** cleaned | — | — | PyMuPDF `19 / 39` default, `25 / 39` extra clean-up |
| **Signature tampering** (16 forged/modified attacks) | **`16 / 16`** caught | — | — | Matches `pyHanko 0.38.2` (`16/16`) |

---

## Installation (`v0.1.0-beta.1`)

### Prebuilt Binaries, Installers & Mobile SDKs

Download prebuilt archives, installers, and checksums (`SHA256SUMS.txt`) from **[GitHub Releases (`v0.1.0-beta.1`)](https://github.com/abelokoj/RuPDF/releases)**:

- **Desktop CLI &amp; MCP:** Windows (`x64`/`x86`/`arm64` ZIP), macOS (`arm64`/`x86_64`/`Universal2` tar.gz), Linux (`x86_64`/`aarch64`/static `musl`/`i686`/`armv7` tar.gz, `.deb`, `.rpm`). Package-manager templates live under `packaging/` (Homebrew, Winget, Scoop, AppImage, Flatpak).
- **Desktop GPU Viewer (`rupdf-viewer`):** Dedicated `RuPDF-Viewer-*.msi`/`.zip` (Windows), `RuPDF-Viewer-*.dmg` (macOS), and `rupdf-viewer-*.tar.gz` (Linux).
- **C / C++ SDK:** Compact shared library archives (`rupdf-c-sdk-*`) and separate static library archives (`rupdf-c-static-*`).
- **Apple iOS &amp; macOS:** `rupdf-v0.1.0-beta.1-apple-xcframework.zip` (`RuPDF.xcframework` + SwiftPM `Package.swift` + Swift wrapper + SwiftUI sample).
- **Android (API 24+):** `rupdf-v0.1.0-beta.1-android.aar` bundling all **4 ABIs** (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`) + Jetpack Compose sample.
- **Python, .NET 8, Java &amp; WASM:** `cp39-abi3` wheels + sdist, multi-RID `RuPDF.<ver>.nupkg`, Java JAR + multi-platform JNI natives, and `rupdf-wasm-*.tar.gz`.

### Rust (Cargo — MSRV 1.93, Rust 2024)

```toml
[dependencies]
# Full engine (default features: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# Or pick only the modules you need:
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# Or use the lean Office-only crate (no JS, OCR, or barcode dependencies):
# ruoffice = "0.1"
```

```bash
# Install CLI (multicall `rupdf` + `rupdf-raster`), Desktop Viewer, or MCP Server
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

### Language Bindings & Starter WebViewer

| Ecosystem | Package / Path | Quick Install / Build |
|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`, GIL-releasing `abi3-py39`) | `pip install rupdf-*.whl` or `cd bindings/python && maturin develop --release` |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` |
| **Browser WebViewer** | `apps/webviewer/` (zero-framework starter viewer) | `cd apps/webviewer && npm install && npm start` |
| **Apple iOS / macOS** | `bindings/ios` (`RuPDF.xcframework` SwiftPM package) | Add unpacked `rupdf-*-apple-xcframework` as a Swift Package dependency |
| **Android &amp; JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android`) | Add `rupdf-*-android.aar` or `cd bindings/java && ./gradlew test` |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h` / header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` |

See the full [Installation Guide](docs/getting-started/installation.md) for platform flags and cross-compilation instructions.

---

## Quickstart

### CLI (`rupdf` &amp; `rupdf raster`)

```bash
# Inspect metadata & render pages 1-3 at 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Convert with one-flag presets (archive | print | web | rag | editable) or to/from EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Server-safe text extraction in stream order with a cooperative timeout & strict warnings
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Permanent PII redaction + scrub embedded attachments (exits 3 on 0 matches or uninspected files)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Banded 600-DPI printer rasterization via multicall `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` &amp; `ruoffice`)

```rust
use rupdf::{Document, RenderConfig, TextOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::open("report.pdf")?;
    let page = doc.page(0)?;
    let pix = page.render(&RenderConfig::for_dpi(150.0))?;
    let text = page.text(&TextOptions::semantic())?;
    println!("{}x{} px, {} lines", pix.width(), pix.height(), text.lines().len());
    Ok(())
}
```

```rust
use ruoffice::{OfficeDocument, OfficeOpenOptions, OfficeOptions, TrackedChanges};

let mut office = OfficeOptions::default();
office.tracked_changes = TrackedChanges::ShowMarkup;
let open_opts = OfficeOpenOptions::new().with_office(office);
let doc = OfficeDocument::open_with("proposal.docx", &open_opts)?;
std::fs::write("proposal.pdf", doc.to_pdf()?)?;
```

### Python

```python
import rupdf

with rupdf.open("report.pdf") as doc:
    page = doc[0]
    page.render(dpi=150.0).save("page-1.png")
    print(page.get_text("markdown"))
```

### TypeScript / WebAssembly

```ts
import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

await initRuPdf();
using doc = Document.openDocument(pdfBytes, "report.pdf");
using page = doc.loadPage(0);
using pix = page.toPixmap(Matrix.scale(150 / 72), ColorSpace.DeviceRGB, true);
const pngBytes = pix.asPNG();
```

---

## Workspace Overview (20 Crates + 6 Bindings + WebViewer)

| Group | Components |
|---|---|
| **Facades** | `rupdf` (unified `Send + Sync` API, modular features), `ruoffice` (lean Office facade) |
| **Foundation** | `rupdf-core`, `rupdf-codec`, `rupdf-color`, `rupdf-font`, `rupdf-js`, `rupdf-display` |
| **Engines** | `rupdf-pdf`, `rupdf-reflow` (e-books, Office, HTML/CSS, SVG, XPS, EPS, DjVu, OFD), `rupdf-render`, `rupdf-stext`, `rupdf-output`, `rupdf-barcode`, `rupdf-ocr` |
| **Applications** | `rupdf-cli` (`rupdf` + `rupdf-raster`), `rupdf-viewer` (`wgpu`/`winit`/`accesskit`), `rupdf-mcp` (11 MCP tools), `apps/webviewer/` |
| **Verification** | `rupdf-parity`, `xtask`, 13 libFuzzer targets (`fuzz/`) |
| **Bindings** | `bindings/cpp` (C11/C++20), `bindings/csharp` (.NET 8), `bindings/python` (PyO3), `bindings/java` (JVM + Android 4-ABI AAR), `bindings/ios` (SwiftPM + XCFramework), `bindings/wasm` (`@rupdf/wasm`) |

Full architectural documentation, cookbooks, and API guides are hosted at **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)** (source in [`docs/`](docs/index.md)).

---

## Contributing & License

RuPDF is an independent implementation; contributors study specifications and reference engines without copying code. See [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines and pre-commit checks.

Licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
