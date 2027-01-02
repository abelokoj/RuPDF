<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.svg">
  <img alt="RuPDF" src="docs/images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Language:</strong> <a href="README.md">English</a> | <a href="docs/ar/README.md">العربية</a> | <a href="docs/pt-BR/README.md">Português (Brasil)</a> | <a href="README.zh-CN.md">简体中文</a> | <a href="docs/zh-TW/README.md">繁體中文</a> | <a href="docs/ja-JP/README.md">日本語</a> | <a href="docs/ko-KR/README.md">한국어</a> | <a href="docs/tr/README.md">Türkçe</a> | <a href="docs/ru/README.md">Русский</a> | <a href="docs/vi-VN/README.md">Tiếng Việt</a> | <a href="docs/th/README.md">ไทย</a> | <a href="docs/de-DE/README.md">Deutsch</a> | <a href="docs/es/README.md">Español</a> | <a href="docs/uk-UA/README.md">Українська</a> | <a href="docs/pl/README.md">Polski</a> | <a href="docs/bn/README.md">বাংলা</a> | <a href="docs/it-IT/README.md">Italiano</a> | <a href="docs/fr-FR/README.md">Français</a></p>

### Fast. Safe. Pure Rust.

**RuPDF reads, draws, edits, signs, and redacts PDF files.** It also converts Office suites, e-books, vector graphics, and images into 35+ output formats. Everything runs offline in one pure-Rust engine with zero C or C++ dependencies across a CLI, a desktop viewer, a browser WebViewer, an MCP server, and six language bindings.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.6-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.6"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="docs/getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentation"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Quickstart</a> · <a href="#features">Features</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Security</a> · <a href="#build-it-yourself">Build</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.6-168349?style=for-the-badge&logo=github&logoColor=white" alt="Download v0.1.0-beta.6"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Read Documentation"></a>

</div>

---

> **Beta Status (`v0.1.0-beta.6`):** Ready for evaluation, PDF rendering, text extraction, verified redaction, and document conversion. PDF/A and PDF/UA writing remain in active beta, so verify critical archival or accessible files with external [`veraPDF`](https://verapdf.org/) (and a screen reader or PAC for PDF/UA). Read [Known Limits](docs/reference/known-limits.md), [Troubleshooting](docs/guides/troubleshooting.md), and [`CHANGELOG.md`](CHANGELOG.md). Docs live at **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (mirror at [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<p align="center">
  <a href="docs/guides/viewer.md"><img src="docs/assets/viewer-preview.svg" alt="RuPDF Native GPU Desktop Viewer preview displaying a scientific PDF with an embedded vector scatter plot" width="900"></a>
</p>
<p align="center"><em><strong>RuPDF Native GPU Desktop Viewer (<code>rupdf-viewer</code>).</strong> Multi-tab rendering, instant search, ICC color management, annotations, AcroForms, and redaction (<a href="docs/guides/viewer.md">Viewer Guide</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 Which file should I download?

Get verified **`v0.1.0-beta.6`** binaries and `SHA256SUMS.txt` from **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6)** (registries like crates.io, PyPI, npm, NuGet, and Maven Central are not live yet during beta):

| Your Goal | Take This File (`v0.1.0-beta.6`) | Then Do This |
|---|---|---|
| **Windows desktop viewer** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | Run the installer (also available for `x86` and `arm64`) |
| **Windows command line** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | Run the installer, then open a terminal and run `rupdf --version` |
| **macOS desktop viewer** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | Open the `.dmg` and drag `RuPDF Viewer` to Applications |
| **macOS command line** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | Extract and place `rupdf` on your `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | Run `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` (also `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | Run `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` (also `aarch64`) |
| **Older Linux / Alpine / containers** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | Extract and run directly (zero dynamic library dependencies) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b6-cp39-abi3-*.whl` for your OS | Run `pip install --find-links . pyrupdf --pre` (do **not** install `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | Run `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | Add to classpath (auto-extracts and caches bundled JNI libs) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | Place in `app/libs/` (bundles all 4 ABIs) |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | Unzip and add as a local Swift Package dependency |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | Unpack and run `npm install` against the included tarball |

Upgrading a Debian `.deb` from `v0.1.0-beta.2` requires `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb` once. Package metadata uses `0.1.0~beta.6` so final `0.1.0` upgrades cleanly. See the full [Installation Guide](docs/getting-started/installation.md) for C/C++ SDKs, Cargo features, and package-manager templates.

<a id="quickstart"></a>

## ⚡ 3-Command Quickstart

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text (pass --keep-hyphens to preserve line-end hyphens)
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and all embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ What RuPDF Includes

| Area | Highlights |
|---|---|
| 🖼️ **Rendering & Viewing** | Pure-Rust software rasterizer, ICC v2/v4 color management, CMYK overprint, 600+ DPI banded streaming (`rupdf raster`), native GPU desktop viewer (`rupdf-viewer`), and zero-framework browser WebViewer (`apps/webviewer/`). |
| 🔄 **29+ Inputs to 35+ Outputs** | Open PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, legacy DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` unsupported), OFD, comics, and 15+ image codecs. Export to PDF, EPS, SVG, images, print streams, Markdown, Office, or EPUB with `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Editing, Forms & Signing** | Immutable snapshot editing, tag-preserving `merge`/`split`/`resize`, AcroForms, `multifill`, XFDF/FDF, stamps and Bates numbering, PDF/A (`1b`–`4f`) and PDF/UA (`1`/`2`) validation & beta writing (`rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD, and SHA-256 PAdES / Ed25519 signing. |
| 🔍 **Text, Tables, OCR & RAG** | Per-page reading-order text extraction (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), 5-strategy table detection, heading-aware RAG chunks (`rupdf chunks`), trigram and fuzzy search, offline pure-Rust OCR (`ocrs`/`rten`), and 21 barcode symbologies. |
| 🔐 **True Redaction & Hardening** | Content-stream, pixel, link-destination, stream-form, OCG, page-label, JPEG metadata, and full attachment scrubbing with mandatory post-save verification across strings, non-standard PDF names, and streams. Workspace-wide `#![forbid(unsafe_code)]`, `--timeout`, and `--strict-warnings`. |
| 🧩 **Modular Crates, MCP & SDKs** | Unified `rupdf` crate (7 additive Cargo features), lean `ruoffice` Office crate, 44-subcommand CLI (`rupdf`, incl. `pdfua` & `raster`), 11-tool sandboxed MCP server (`rupdf-mcp`), plus C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift, and `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Independent Benchmarks (`v0.1.0-beta.5`, 1 January 2027)

An independent audit benchmarked the published **`v0.1.0-beta.5`** binaries on 1 January 2027 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, single thread for drawing unless noted). Read [Benchmarks & Verification](docs/benchmarks/index.md) for full tables, conversions, and `v0.1.0-beta.6` fixes, and [Known Limits](docs/reference/known-limits.md) for caveats.

| Benchmark | RuPDF `beta.5` | MuPDF `1.28.7` | PDFium `162.0` | Notes & `v0.1.0-beta.6` Updates |
|---|---|---|---|---|
| **Mixed files** (40 new / 40 known, 1 start/file) | **`5.4 s`** / **`10.0 s`** | `7.4 s` / `11.0 s` | `9.0 s` / `13.4 s` | #1 total in all 8 speed columns. Work-only totals `5.2 s` / `9.7 s` (hayro `9.8 s` / `14.1 s`) |
| **Long documents** (10 new / 12 known, 1 start/file) | **`15.3 s`** / **`24.2 s`** | `15.9 s` / `25.4 s` | `19.8 s` / `30.8 s` | Work-only totals `15.2 s` / `24.2 s` (hayro `23.5 s` / `37.6 s`) |
| **Multi-threaded** (300 pages, 8 threads, CLI) | **`2.6 s`** | `9.8 s` | Single-threaded | 1-thread `8.3 s` vs MuPDF `14.5 s`. RAM on 40 new files dropped to **`27 MB`** typical / **`49 MB`** peak |
| **Text speed** (40 new / 40 known files) | **`0.78 s`** / **`0.99 s`** | `1.40 s` / `2.28 s` | `3.00 s` / `4.32 s` | Multi-threaded by default. Single-threaded `-T 1` `1.31 s` vs MuPDF `1.42 s` |
| **Visual accuracy** (241 unseen / 2,136 earlier) | **`0 / 430`** / `0` regressions | `4 / 442` | `0 / 435` | `0` unseen GovDocs1 outliers (Poppler `17 / 453`), `0` regressions across 2,136 earlier pages |
| **Text accuracy** (254 web / 15 papers, words & order) | `97.66%` / `94.13%` & `95.46%` / `96.55%` | `97.11%` / `97.93%` & `94.13%` / `98.17%` | `97.85%` / **`98.22%`** & `94.28%` / `98.06%` | `--keep-hyphens` lifts web words to **`97.98%`** (`94.16%` order). `beta.5` web order rose from `93.57%` to `94.13%` |
| **Damaged PDFs** (5,800 newly corrupted files) | **`0` crashes / `0` hangs** (`5,025` opened) | `0` crashes (`4` &gt;15 s) | `0` crashes (`4` &gt;15 s) | `87%` opened (hayro `1,115` crashes, Poppler `7` &gt;15 s). `45%` of RuPDF-only opens rendered blank with warnings |
| **Redaction & Signatures** (63 places / 18 sigs) | **`0` leaks** (`54` clean, `9` refused), `17/18` sigs | — | — | Zero leaks across 63 hiding places. `clean -S` CFF renders dot-for-dot on MuPDF and Poppler. `1` appended-junk sig accepted with coverage note (matches `pyHanko`) |
| **Printing colors** (500 CMYK patches, CIE76) | **`1.6`** avg (`beta.4` `4.0`) | **`0.2`** avg | `0.7` avg | Cut from `4.0` to **`1.6`** avg (Poppler `5.0`). `beta.6` CI holds `1.418` (`1.210` at `K=100%`) |
| **PDF/A & PDF/UA** (`veraPDF 1.30.4`) | **`143/156`** UA-1 & **`76/84`** UA-2 (`0` FP), `1,168/1,333` PDF/A | — | — | Small pages `36/37` old & `55/62` unseen, real docs `13/158` (`57/158` with `-O`). `beta.6` fixes `W-01`–`W-14` (pending re-audit) |

---

<a id="cli-and-sdks"></a>

## 💻 Quick Code Examples

### Rust (`rupdf` & `ruoffice`, Edition 2024, MSRV 1.93)

Crates are not published to crates.io yet during beta, so depend on the pinned Git release tag:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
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
| **Java, Android & iOS** | `rupdf-java-0.1.0-beta.6.jar`, `rupdf-v0.1.0-beta.6-android.aar`, `RuPDF.xcframework` | [Java, Android & iOS](docs/reference/java-android.md) |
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
- **Key Open-Source Dependencies.** Text, layout, and OCR rely on [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts & skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), and [ocrs & rten](https://github.com/robertknight/ocrs). Desktop viewing and bundled assets use [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fonts (`AGPL-3.0-or-later` with Font Exception), and Adobe CMap Resources & Glyph List (3-Clause BSD).

Licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [`LICENSE`](LICENSE) for the full text.
