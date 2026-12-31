<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.svg">
  <img alt="RuPDF" src="docs/images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Language:</strong> <a href="README.md">English</a> | <a href="docs/ar/README.md">العربية</a> | <a href="docs/pt-BR/README.md">Português (Brasil)</a> | <a href="README.zh-CN.md">简体中文</a> | <a href="docs/zh-TW/README.md">繁體中文</a> | <a href="docs/ja-JP/README.md">日本語</a> | <a href="docs/ko-KR/README.md">한국어</a> | <a href="docs/tr/README.md">Türkçe</a> | <a href="docs/ru/README.md">Русский</a> | <a href="docs/vi-VN/README.md">Tiếng Việt</a> | <a href="docs/th/README.md">ไทย</a> | <a href="docs/de-DE/README.md">Deutsch</a> | <a href="docs/es/README.md">Español</a> | <a href="docs/uk-UA/README.md">Українська</a> | <a href="docs/pl/README.md">Polski</a> | <a href="docs/bn/README.md">বাংলা</a> | <a href="docs/it-IT/README.md">Italiano</a> | <a href="docs/fr-FR/README.md">Français</a></p>

### Fast. Safe. Pure Rust.

**RuPDF reads, draws, edits, signs, and redacts PDF files.** It also converts Office suites, e-books, vector graphics, and images into 35+ output formats. Everything runs offline in one pure-Rust engine with zero C or C++ dependencies across a CLI, a desktop viewer, a browser WebViewer, an MCP server, and six language bindings.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.4-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.4"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="docs/getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentation"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Quickstart</a> · <a href="#features">Features</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Security</a> · <a href="#build-it-yourself">Build</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.4-168349?style=for-the-badge&logo=github&logoColor=white" alt="Download v0.1.0-beta.4"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Read Documentation"></a>

</div>

---

> **Beta Status (`v0.1.0-beta.4`):** Ready for evaluation, rendering, conversion, text extraction, and verifiable pipelines. For legally binding PDF/A archival certification, run external [`veraPDF`](https://verapdf.org/) alongside RuPDF. Read [Known Limits](docs/reference/known-limits.md), [Troubleshooting](docs/guides/troubleshooting.md), and [`CHANGELOG.md`](CHANGELOG.md). Docs live at **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (mirror at [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Which file should I download?

Get verified **`v0.1.0-beta.4`** binaries and `SHA256SUMS.txt` from **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4)** (registries like crates.io, PyPI, npm, NuGet, and Maven Central are not live yet during beta):

| Your Goal | Take This File (`v0.1.0-beta.4`) | Then Do This |
|---|---|---|
| **Windows desktop viewer** | `RuPDF-Viewer-v0.1.0-beta.4-windows-x64.msi` | Run the installer (also available for `x86` and `arm64`) |
| **Windows command line** | `rupdf-v0.1.0-beta.4-windows-x64.msi` | Run the installer, then open a terminal and run `rupdf --version` |
| **macOS desktop viewer** | `RuPDF-Viewer-v0.1.0-beta.4-macos-universal.dmg` | Open the `.dmg` and drag `RuPDF Viewer` to Applications |
| **macOS command line** | `rupdf-v0.1.0-beta.4-macos-universal.tar.gz` | Extract and place `rupdf` on your `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.4_amd64.deb` | Run `sudo apt install ./rupdf_0.1.0.beta.4_amd64.deb` (also `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.4-1.x86_64.rpm` | Run `sudo dnf install ./rupdf-0.1.0.beta.4-1.x86_64.rpm` (also `aarch64`) |
| **Older Linux / Alpine / containers** | `rupdf-v0.1.0-beta.4-linux-x86_64-musl.tar.gz` | Extract and run directly (zero dynamic library dependencies) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b4-cp39-abi3-*.whl` for your OS | Run `pip install --find-links . pyrupdf --pre` (do **not** install `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.4.nupkg` | Run `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.4.jar` | Add to classpath (auto-extracts and caches bundled JNI libs) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.4-android.aar` | Place in `app/libs/` (bundles all 4 ABIs) |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.4-apple-xcframework.zip` | Unzip and add as a local Swift Package dependency |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.4.tar.gz` | Unpack and run `npm install` against the included tarball |

Upgrading a Debian `.deb` from `v0.1.0-beta.2` requires `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb` once. Package metadata uses `0.1.0~beta.4` so final `0.1.0` upgrades cleanly. See the full [Installation Guide](docs/getting-started/installation.md) for C/C++ SDKs, Cargo features, and package-manager templates.

<a id="quickstart"></a>

## ⚡ 3-Command Quickstart

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text or Markdown
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and all embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ What RuPDF Includes

<p align="center">
  <a href="docs/guides/viewer.md"><img src="docs/assets/viewer-preview.svg" alt="RuPDF GPU Desktop Viewer preview displaying a scientific PDF with an embedded vector scatter plot" width="880"></a>
</p>

| Area | Highlights |
|---|---|
| 🖼️ **Rendering & Viewing** | Pure-Rust software rasterizer, ICC v2/v4 color management, CMYK overprint, 600+ DPI banded streaming (`rupdf raster`), native GPU desktop viewer (`rupdf-viewer`), and zero-framework browser WebViewer (`apps/webviewer/`). |
| 🔄 **29+ Inputs to 35+ Outputs** | Open PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, legacy DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, comics, and 15+ image codecs. Export to PDF, EPS, SVG, images, print streams, Markdown, Office, or EPUB with `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Editing, Forms & Signing** | Immutable snapshot editing, AcroForms, CSV/JSON `multifill`, XFDF/FDF, removable stamps and Bates numbering, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, Factur-X/ZUGFeRD invoices, and SHA-256 PAdES / Ed25519 signing. |
| 🔍 **Text, Tables, OCR & RAG** | Per-page reading-order text extraction (`--order <auto\|stream\|layout\|visual\|tags>`), 5-strategy table detection, heading-aware RAG chunks (`rupdf chunks`), trigram and fuzzy search, offline pure-Rust OCR (`ocrs`/`rten`), and 21 barcode symbologies. |
| 🔐 **True Redaction & Hardening** | Content-stream, pixel, link-destination, stream-form, OCG, page-label, JPEG metadata, and full attachment scrubbing with mandatory post-save verification across strings, non-standard PDF names, and streams. Workspace-wide `#![forbid(unsafe_code)]`, `--timeout`, and `--strict-warnings`. |
| 🧩 **Modular Crates, MCP & SDKs** | Unified `rupdf` crate (7 additive Cargo features), lean `ruoffice` Office crate, 43-subcommand CLI, 11-tool sandboxed MCP server (`rupdf-mcp`), plus C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift, and `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Independent Benchmarks (`v0.1.0-beta.3`, 30 December 2026)

An independent audit benchmarked the published **`v0.1.0-beta.3`** binaries on 30 December 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI uncompressed, single thread unless noted). Read [Benchmarks & Verification](docs/benchmarks/index.md) for confidence intervals, full tables, and `v0.1.0-beta.4` performance changes, and [Known Limits](docs/reference/known-limits.md) for caveats.

| Benchmark | RuPDF `beta.3` | MuPDF `1.28.7` | PDFium `162.0` | Notes & `v0.1.0-beta.4` Updates |
|---|---|---|---|---|
| **Visual accuracy** (1,509 files, 2,252 checks) | **`0 / 2,252` (`0.00%`)** | `24 / 2,303` | `3 / 2,294` | `0 / 355` on 226 unseen GovDocs1 files (tied #1 with Xpdf, zero losses vs `beta.2`) |
| **Long books** (12 known / 10 new, 1 start/file) | **`19.1 s`** / **`14.5 s`** | `21.8 s` / `22.4 s` | `22.8 s` / `19.6 s` | Lowest total (hayro `32.8 s` / `26.1 s`). Work-only totals `18.9 s` / `14.2 s` |
| **Mixed files** (40 known / 40 new, 1 start/file) | **`9.8 s`** / **`9.4 s`** | `10.1 s` / `10.2 s` | `11.4 s` / `10.2 s` | Work-only: PDFium `8.9 s` / `7.7 s`, RuPDF `9.3 s` / `8.5 s`, MuPDF `9.9 s` / `10.0 s`. `beta.4` wires packed 1-bit scans (`U-08`) and fast 1:1/vector paths |
| **Multi-threaded** (300 pages, 8 threads, CLI) | **`2.63 s`** | `8.89 s` | Single-threaded | 1-thread `7.15 s` vs MuPDF `10.2 s`. `beta.4` adds dynamic work-stealing and banded single-page threading |
| **Text speed** (40 known / 40 new files) | `2.39 s` / `2.86 s` | `2.19 s` / **`1.80 s`** | `4.06 s` / `3.73 s` | `beta.3` queried OS fonts on text commands (`U-07`). `beta.4` enables `skip_system_fonts` and `skip_images_and_clips` plus Base 35 aliases |
| **Web text recall** (254 files, words / order) | **`97.98%`** / `93.58%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | `--order stream` scored `95.86%` (`beta.4` refines column/line order and hyphen joining, `U-10`) |
| **Damaged PDFs** (4,400 newly corrupted files) | **`0` crashes / `0` hangs** (`3,835` opened) | `0` crashes (`1` &gt;15 s) | `0` crashes (`2` &gt;15 s) | hayro `805` crashes, Poppler `10` &gt;15 s. `39%` of RuPDF-only opens rendered blank with warnings |
| **Printing colors** (500 CMYK patches, CIE76) | `2.8` avg | **`0.2`** avg | `0.7` avg | Improved from `5.8` in `beta.2` (Poppler `5.0`). `beta.4` upgrades to a 4D coated-paper CMYK LUT targeting `< 1.0` |
| **PDF/A & PDF/UA** (full `veraPDF` corpus) | `1,026/1,333` PDF/A (`77%`), `119/240` PDF/UA | — | — | `6%` PDF/A false alarms, **`10/10`** converted+signed passed `veraPDF`. `beta.4` adds 7 converter checks and top missed rules (`U-03`, `U-09`) |
| **Signatures, Redaction & Plots** | **`18/18`** signatures, `35/39` older secrets | — | — | `beta.4` removes all attachments under `--scrub-attachments` (`U-04`), verifies all non-standard PDF names (`U-06`), and fixes nested LaTeX/Typst plots (`U-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Quick Code Examples

### Rust (`rupdf` & `ruoffice`, Edition 2024, MSRV 1.93)

Crates are not published to crates.io yet during beta, so depend on the pinned Git release tag:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
```

```rust
use rupdf::{Document, RenderConfig, TextOptions};

let doc = Document::open("report.pdf")?;
let page = doc.page(0)?;
let pix = page.render(&RenderConfig::for_dpi(150.0))?;
let text = page.text(&TextOptions::semantic())?;
println!("{}x{} px, {} lines", pix.width(), pix.height(), text.lines().len());
```

### Python (`pyrupdf`)

Official package name is **`pyrupdf`** (not `rupdf`, which belongs to an unrelated project on PyPI). Install a downloaded wheel with `pip install --find-links . pyrupdf --pre`:

```python
import pyrupdf

with pyrupdf.open("report.pdf") as doc:
    page = doc[0]
    page.render(dpi=150.0).save("page-1.png")
    print(page.get_text("markdown"))
```

### TypeScript / WebAssembly (`@rupdf/wasm`)

```ts
import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

await initRuPdf();
using doc = Document.openDocument(pdfBytes, "report.pdf");
using page = doc.loadPage(0);
using pix = page.toPixmap(Matrix.scale(150 / 72), ColorSpace.DeviceRGB, true);
const pngBytes = pix.asPNG();
```

### All Language Bindings & Migration Guides

| Ecosystem | Quick Start | Documentation |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Python Reference](docs/reference/python.md) · [From PyMuPDF](docs/migration/from-pymupdf.md) |
| **WASM / TS & WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM & TS Reference](docs/reference/wasm-typescript.md) |
| **C11 & C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ & C# Reference](docs/reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C, C++ & C# Reference](docs/reference/c-cpp-csharp.md) |
| **Java, Android & iOS** | `rupdf-java-0.1.0-beta.4.jar`, `rupdf-v0.1.0-beta.4-android.aar`, `RuPDF.xcframework` | [Java, Android & iOS](docs/reference/java-android.md) |
| **Migrating from Other Tools** | Side-by-side CLI and API tables | [From MuPDF](docs/migration/from-mupdf.md) · [From PDFium, Poppler & qpdf](docs/migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Security & Safety

- **100% safe Rust engine.** All 20 workspace crates enforce `#![forbid(unsafe_code)]`, and `cargo deny` bans `cc`, `cmake`, and `bindgen` across core engine, CLI, MCP, and WebAssembly targets.
- **Bounded resources and strict warnings.** Hard `Limits`, flat and nested (`1,000,000`) Form XObject caps with a `4,096` amplified recursion guard, `--timeout <secs>`, `--max-form-expansions`, and `--strict-warnings` protect servers against hostile inputs.
- **Verified redaction and private reporting.** `rupdf redact` scrubs content streams, pixels, link targets, stream form values, OCG names, page labels, JPEG metadata, and all attachments under `--scrub-attachments`. It re-opens and verifies strings, non-standard PDF names, and streams before exiting `0`. Report security issues privately via [`SECURITY.md`](SECURITY.md) and read the full [Security & Safety Model](docs/reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Build from Source

Requires Rust `1.93+` (`stable` channel in [`rust-toolchain.toml`](rust-toolchain.toml), Edition 2024) with zero C or C++ compilers for core libraries, CLI, MCP, or WebAssembly. On Linux desktop when compiling `rupdf-viewer`, install system windowing headers (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # multicall rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU desktop viewer
cargo install --path crates/mcp     # sandboxed MCP server
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Documentation, Credits & License

- **Documentation:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (Read the Docs mirror at **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, source in [`docs/index.md`](docs/index.md)).
- **Project Governance:** [`CHANGELOG.md`](CHANGELOG.md), [`CONTRIBUTING.md`](CONTRIBUTING.md), [`SECURITY.md`](SECURITY.md), and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- **Key Open-Source Dependencies:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts & skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs & rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fonts (`AGPL-3.0-or-later` with Font Exception), and Adobe CMap Resources & Glyph List (3-Clause BSD).

Licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [`LICENSE`](LICENSE) for the full text.
