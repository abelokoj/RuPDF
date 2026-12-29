<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.svg">
  <img alt="RuPDF" src="docs/images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Language:</strong> <a href="README.md">English</a> | <a href="docs/ar/README.md">العربية</a> | <a href="docs/pt-BR/README.md">Português (Brasil)</a> | <a href="README.zh-CN.md">简体中文</a> | <a href="docs/zh-TW/README.md">繁體中文</a> | <a href="docs/ja-JP/README.md">日本語</a> | <a href="docs/ko-KR/README.md">한국어</a> | <a href="docs/tr/README.md">Türkçe</a> | <a href="docs/ru/README.md">Русский</a> | <a href="docs/vi-VN/README.md">Tiếng Việt</a> | <a href="docs/th/README.md">ไทย</a> | <a href="docs/de-DE/README.md">Deutsch</a> | <a href="docs/es/README.md">Español</a> | <a href="docs/uk-UA/README.md">Українська</a> | <a href="docs/pl/README.md">Polski</a> | <a href="docs/bn/README.md">বাংলা</a> | <a href="docs/it-IT/README.md">Italiano</a> | <a href="docs/fr-FR/README.md">Français</a></p>

### Fast. Safe. Pure Rust.

An independent, 100% memory-safe (`#![forbid(unsafe_code)]`) document engine built from scratch in Pure Rust with zero C/C++ engine dependencies. It covers PDF, Office, e-books, EPS, SVG, OCR, barcodes, redaction, signing, and RAG through modular `rupdf` and `ruoffice` crates. The workspace ships a 43-subcommand CLI, a GPU desktop viewer, a browser WebViewer, a sandboxed MCP server, and six native language bindings.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="docs/getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentation"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Why it exists</a> · <a href="#overview">Overview</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#download">Download</a> · <a href="#the-tour">Tour</a> · <a href="#security-and-safety">Security</a> · <a href="#cli-and-sdks">CLI &amp; SDKs</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Build</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="Download v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Read Documentation"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Why it exists

Untrusted PDFs, Office suites, fonts, and embedded images are one of the highest-risk parser surfaces in modern software. Yet most document pipelines still stitch together decades-old C and C++ libraries for rendering with separate runtimes for Office conversion and OCR. They also rely on brittle visual overlays for redaction and per-thread context locks that fight multi-core servers and WebAssembly.

**RuPDF** takes a clean-slate path. Every parser, image codec, ICC color pipeline, OpenType shaper, software rasterizer, Office/e-book layout engine, barcode codec, OCR runtime, and cryptographic signer lives inside one `#![forbid(unsafe_code)]` Pure Rust workspace. The engine has zero C/C++ dependencies and exposes `Send + Sync` immutable document snapshots. One engine powers a 43-subcommand multicall CLI, a native GPU desktop viewer, a browser WebViewer, a sandboxed MCP server, modular Rust crates (`rupdf` and `ruoffice`), and six native language bindings.

> **Beta Status (`v0.1.0-beta.2`):** RuPDF's renderer, damaged-file recovery, redaction engine, and signature verifier were independently audited on 28–29 December 2026 against MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf, and pyHanko. Public APIs and PDF/A conformance checks are still maturing, and crates.io, PyPI (`pyrupdf`), npm, and NuGet packages are not published yet. For legally binding PDF/A archival certification, run external [`veraPDF`](https://verapdf.org/) alongside RuPDF.

---

<a id="overview"></a>

## 🚀 Overview

RuPDF unifies fixed-layout documents, reflowable e-books, modern and legacy Office suites, vector graphics, and raster images behind a single thread-safe Pure Rust pipeline. Everything runs offline with zero C/C++ build toolchains and zero silent network calls.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++-Class Safe Speed</h3><p><b>0.21%</b> standalone visual outlier rate across 572 PDFs, tying PDFium &amp; hayro, with <b>0 crashes</b> on 5,000 damaged files. Ties MuPDF &amp; PDFium on 1,200 book pages (<code>27.7 s</code>, work only) and runs <b>~2.5&times; faster</b> than MuPDF CLI on 8 threads.</p></td>
<td width="33%" valign="top"><h3>🔐 Security &amp; True Redaction</h3><p>Workspace-wide <code>#![forbid(unsafe_code)]</code> and zero C/C++ engine policy, interpretation-time <code>Limits</code>/<code>--timeout</code> bounds, <b>36/39</b> default redaction cleanup (plus <code>/AF</code> scrubbing &amp; post-save scan in <code>beta.2</code>), and <b>16/16</b> signature tampering attacks caught.</p></td>
<td width="33%" valign="top"><h3>🖥️ One Engine, Everywhere</h3><p><b>29+</b> inputs to <b>35+</b> outputs (PDF, Office, EPS, e-books, OCR, 21 barcodes), modular <code>rupdf</code> &amp; lean <code>ruoffice</code> crates, 43-subcommand CLI, GPU desktop viewer, browser WebViewer, MCP server, and 6 native SDKs.</p></td>
</tr>
</table>

### ✨ What RuPDF includes

| Area | Highlights |
| :--- | :--- |
| 🖼️ **Rendering &amp; Viewing** | Exact-coverage software rasterizer, ICC v2/v4 color management, CMYK &amp; spot overprint, banded 600+ DPI streaming (`rupdf raster`), native `wgpu` + `winit` + `AccessKit` GPU desktop viewer (`rupdf-viewer`), and starter browser WebViewer (`apps/webviewer/`). |
| 🔄 **Universal Conversion** | **29+ input formats** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, legacy DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, comics, 15+ image codecs) to **35+ outputs** with one-flag presets (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Editing, Signing &amp; Redaction** | Immutable snapshot `Edit`/`History`, AcroForms &amp; XFDF/FDF/`multifill`, removable stamps &amp; Bates numbering, PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) &amp; Ed25519 signing, Factur-X/ZUGFeRD e-invoices, and true content-stream redaction with `--scrub-attachments`. |
| 🔍 **Text, Tables &amp; RAG** | Reading-order &amp; content-stream (`--order stream`) extraction, 5-strategy scored table detection, heading-contextualized RAG chunking (`rupdf chunks` plus `tsv`, `hocr`, `alto`, `exact-html`), trigram &amp; OCR-fuzzy search, and MathML/chart/key-value `rupdf intel`. |
| 🏷️ **OCR &amp; 21 Barcodes** | Pure-Rust offline neural (`ocrs`/`rten` &amp; Safetensors) selective OCR producing searchable `ocr.pdf` layers, plus pure-Rust encode/decode across all 21 ISO/IEC &amp; SMPTE 1D/2D barcode symbologies with automatic tilt &amp; noise fallbacks. |
| 🧩 **Modular Crates &amp; SDKs** | 7 additive Cargo features on `rupdf` + lean `ruoffice` Office crate, 43-subcommand multicall CLI, 11-tool sandboxed MCP server (`rupdf-mcp`), plus C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework, and `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Independent benchmarks

An independent audit measured the `v0.1.0-beta.1` release binaries on 29 December 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI uncompressed output, median of 3 runs, 2 runs for long books). Both **work-only** (start-up removed) and **one-start-per-file** timings are reported below. Those files were unseen on 28 December, and audit findings since then guided `v0.1.0-beta.2` fixes, so future releases will be evaluated on a held-out fresh corpus. See [Benchmarks &amp; Verification](docs/benchmarks/index.md) for confidence intervals, caveats, and CI gates.

| Benchmark | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Other Engines |
|---|---|---|---|---|
| **Visual accuracy** (572 GovDocs1 + SafeDocs PDFs, 1,031 pages, standalone outlier rate, lower is better) | **`0.21%`** (2/952 pages, **98.9%** MuPDF agreement) | `0.41%` (4/965 pages) | `0.21%` (2/967 pages) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 pages) |
| **Long books** (12 &times; 100 pages = 1,200 pages, work only) | `27.7 s` (tie) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Mixed files, work only** (40 files &le;8p, start-up removed) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Mixed files, 1 start/file** (40 files &le;8p, start-up included) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Start-up** (blank page / unembedded-font scan) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Multi-threaded** (8 threads, 300 pages, 3-run median, CLI only) | **`3.7 s`** (**~2.5&times; faster** than MuPDF CLI) | `9.0 s` | Single-threaded | 1-thread `9.6 s` vs MuPDF CLI `13.0 s` (MuPDF library callers can parallelize pages directly) |
| **Damaged PDFs** (5,000 randomly corrupted files) | **`0` crashes / `0` hangs** (`4,330` opened, `670` refused) | `0` crashes (`2,919` opened) | `0` crashes (`2,892` opened, `1` &gt;15 s) | Poppler `1` crash (`2` &gt;15 s), hayro `986` crashes. 37% of 260 RuPDF-only opens rendered blank with warnings |
| **Hostile DoS peak draw RAM** (16 adversarial files) | **`532 MB`** | — | `5.1 GB` | Typical 40-file RAM: RuPDF `31 MB` vs MuPDF/PDFium `24 MB`, Xpdf `20 MB` |
| **Redaction thoroughness** (39 hiding places, default mode) | **`36 / 39`** cleaned *(without `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` default, `25 / 39` extra. `beta.2` fixes `/AF` scrubbing &amp; adds post-save verification |
| **Signature tampering** (16 forged/modified attacks) | **`16 / 16`** caught | — | — | Matches `pyHanko 0.38.2` (`21/21` valid + tampered) |

---

<a id="download"></a><a id="install"></a>

## 📥 Download &amp; Install

Automated GitHub Actions builds ([`release.yml`](.github/workflows/release.yml)) publish verified artifacts and `SHA256SUMS.txt` for **`v0.1.0-beta.2`** on **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)**, gated by clean Debian 12, Node 22, JVM 17, and Python consumer smoke tests:

| Platform / Target | Package Formats (`v0.1.0-beta.2`) | Notes |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` &amp; `.zip`, dedicated `RuPDF-Viewer-*.msi`/`.zip`, shared `rupdf-c-sdk-*.zip` &amp; static `rupdf-c-static-*.zip` | Multicall `rupdf.exe` + `rupdf-raster.cmd` shim + `rupdf-mcp.exe` with embedded `VERSIONINFO` and release dates. Winget &amp; Scoop templates included |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, shared &amp; static C/C++ SDK `.tar.gz` | Native Apple Silicon, Intel, and Universal2 builds. Homebrew formula &amp; cask templates under `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, static `musl`, `i686`, `armv7`) | CLI &amp; dedicated `rupdf-viewer` `.tar.gz`, `.deb`, `.rpm`, shared &amp; static C/C++ SDK `.tar.gz` | Desktop builds target `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) alongside zero-dependency static `musl` builds. AppImage &amp; Flatpak templates included |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | SwiftPM package (`Package.swift`, `RuPDF.xcframework` for iOS, Simulator, macOS, `opt-level = "s"`), Swift wrapper, and SwiftUI sample |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Bundles all 4 ABIs (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + zero-copy `AndroidDrawDevice` + Jetpack Compose sample |
| **Language Packages** | Python `pyrupdf` `cp39-abi3` wheels + clean sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (auto-extracts bundled natives) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Prebuilt across Linux/macOS/Windows. Verify every download against `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

Crates are not published to crates.io yet during the beta cycle, so depend on the pinned Git release tag for now:

```toml
[dependencies]
# Full engine (default features: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Minimal PDF-only build (additive features, omit what you do not need):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Lean Office-only sibling crate (no JS, OCR, or barcode dependencies):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

See the full [Installation Guide](docs/getting-started/installation.md) for cross-compilation flags, Android `cargo-ndk` builds, and package-manager templates under `packaging/`.

---

<a id="the-tour"></a>

## 🧭 The tour

### 📄 Rendering, Editing and Standards

- **C/C++-class rendering in safe Rust.** Fixed-point DDA scanline stepping, lock-free `OnceLock` per-font outline caching, a 2,048-slot L1 glyph cache, and direct whole-page streaming (`PdfDocument::interpret_into`) keep rendering fast. The pipeline supports 8-bit/16-bit RGB, Gray, CMYK, ICC soft-proofing, overprint, soft masks, and OpenType SVG/COLR color glyphs.
- **Immutable PDF editing with snapshot history.** Create, merge, duplex-collate, split, trim, posterize, linearize (`clean -l`), subset fonts, and flatten (`bake`) through immutable snapshots. Edit AcroForm widgets, batch-fill from CSV/JSON (`multifill`), exchange FDF/XFDF, and apply removable tagged stamps, watermarks, headers/footers, and Bates numbers.
- **Standards, e-invoices, and cryptographic signing.** Validate and convert toward PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`), and PDF/X (`1a`/`3`/`4`), and embed Factur-X, ZUGFeRD, or XRechnung XML invoices and `/Collection` portfolios. Apply or verify SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP, and ISO/TS 32004 `/MAC` signatures.

### 🔄 Universal Conversion, Office and EPS

- **29+ input formats to 35+ outputs.** Open fixed-layout, reflowable, archive, image, and Office formats behind one `Document` API. Export to PDF, EPS, SVG, PNG, JPEG, JP2, multi-page TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX, or EPUB, or pick goal-oriented defaults with `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Bounded pure-Rust EPS read and write.** `DocumentFormat::Eps` decodes ASCII `%!PS-Adobe-` EPSF and binary DOS EPS headers using a bounded PostScript graphics subset (`copy` plus step- and depth-capped control flow, naming any unsupported operator). `OutputFormat::Eps` emits clean `%!PS-Adobe-3.0 EPSF-3.0` with exact `%%BoundingBox` and `%%HiResBoundingBox`.
- **Lean `ruoffice` crate, HTML `Story`, and Mustache templates.** Depend on `ruoffice` when you only need DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX or legacy Office without JS, OCR, or barcode dependencies. Generate paginated PDFs from HTML5/CSS/Taffy via `Story`, or fill Mustache HTML and Word `.docx` templates via `rupdf template`.

### 🔍 Text Extraction, OCR and Barcodes

- **Structured text with selectable ordering.** Extract semantic text, styles, and tight character quads with `ReadingOrder::Automatic`, `Layout`, `Tags`, or plain content-stream order (`--order <auto|stream|layout|visual|tags>`). Version `0.1.0-beta.2` adds space-and-dot glyph preservation, letter-spacing tracking, baseline line joining, and per-page plain-text ordering.
- **Tables, RAG chunks, and document intelligence.** Run 5-strategy scored table extraction (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) and heading-contextualized RAG chunking (`rupdf chunks` plus `tsv`, `hocr`, `alto`, `exact-html`). Add persistent trigram or OCR-aware fuzzy search (`rupdf grep`) and layout, chart-to-table, key-value, and MathML extraction (`rupdf intel`).
- **Offline pure-Rust OCR and 21 barcode symbologies.** Turn scanned pages or image-only regions into searchable `ocr.pdf` files using local `.rten` (`ocrs`/`rten`) or Safetensors neural weights with zero automatic downloads. Encode or decode all 21 ISO/IEC and SMPTE 1D/2D barcode symbologies with automatic deskew and despeckle fallbacks for tilted or noisy scans.

### 🖥️ Desktop Viewer, WebViewer and MCP

- **Native GPU desktop viewer (`rupdf-viewer`).** This cross-platform `wgpu`, `winit`, and `AccessKit` multi-tab viewer features bounded LRU tile caching, photo-preserving dark mode, dual-tone tint, and Night Light. It adds SyncTeX forward/inverse search, progressive HTTPS range loading, interactive print options (`PrintOptions`), annotations, AcroForms, and customizable JSON keymaps.
- **Zero-framework browser WebViewer (`apps/webviewer/`).** Drop-in dark/light browser viewer powered by `@rupdf/wasm` and Web Worker `RenderPool` with drag-and-drop, thumbnails, zoom, search highlights, text copy, PNG export, and metadata/outline drawers.
- **Sandboxed MCP server (`rupdf-mcp`) and multicall CLI (`rupdf`).** Expose 11 document tools over JSON-RPC 2.0 stdio inside strict canonicalized `AllowedRoot` sandboxes. Automate pipelines through the 43-subcommand multicall `rupdf` binary, including `rupdf raster` and sandboxed `rupdf run` JS scripting.

<a id="security-and-safety"></a>

### 🔒 Security and Safety

Untrusted documents are treated as hostile input across every layer of the workspace.

- **Compile-time safety and zero C/C++ engine policy.** All 20 workspace crates enforce `#![forbid(unsafe_code)]` and `#![forbid(unsafe_op_in_unsafe_fn)]`, while `cargo deny` bans `cc`, `cmake`, and `bindgen` across core engine, CLI, MCP, and WebAssembly targets.
- **Hard resource caps, timeouts, and strict warnings.** `Limits` and `CancelToken` bound decoded streams, pre-allocation image dimensions and decompression ratios, interpretation-time Form XObject expansions, display events, character counts, recursion depth, and JS execution. The CLI adds global `--timeout <secs>` watchdog cancellation and `--strict-warnings` so blank or damaged pages, empty `.xlsx` outputs, expired signing certs, and unsupported decoders (such as AVIF) never pass silently.
- **True redaction and safe encryption defaults.** `rupdf redact` rewrites content streams, scrubs raster pixels, and normalizes straight or curly quotes and dashes. It warns on `uninspected_attachments` (including document and page `/AF` files) and scrubs attachment links and underlying `/EF` streams with `--scrub-attachments`. A mandatory post-save re-open scan deletes the output and exits `3` if any redacted term survives. Passing `-U` or `-O` to `rupdf clean` without `-E` defaults safely to `aes-256` (`aes-256-gcm` is documented as an experimental ISO/TS 32003 extension with limited third-party viewer support).
- **Continuous fuzzing, soak testing, and vulnerability reporting.** Thirteen libFuzzer targets under `fuzz/fuzz_targets/`, a 2,500-iteration CI fuzz-smoke gate, a 1,000-document soak gate, and `0` crashes across 5,000 randomly damaged PDFs guard parser safety. Read the full [Security &amp; Safety Model](docs/reference/security-and-safety.md) or report vulnerabilities privately via [`SECURITY.md`](SECURITY.md).

<details>
<summary><b>The 20 workspace crates, if you want numbers</b></summary>

<br>

Twenty `#![forbid(unsafe_code)]` Pure Rust crates (Edition 2024, MSRV 1.93) form one clean, auditable workspace:

| Crate | Responsibility |
|---|---|
| `crates/rupdf` | Unified `Send + Sync` multi-format facade (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, writers, compare, validate, reflow) with 7 additive Cargo features |
| `crates/ruoffice` | Lean pure-Rust Office facade (`OfficeDocument`, `OfficePage`, templates, optional `pdf-export`) without JS, OCR, or barcode deps |
| `crates/core` | Geometry (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), archives (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Stream filters (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, predictors), 15+ image decoders, pure-Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 profile management, Device/Calibrated/Lab/Indexed/Separation/DeviceN color spaces, soft-proofing, overprint |
| `crates/font` | OpenType/TrueType/CFF/Type 1 parsing, HarfRust shaping, Adobe CJK CMaps, font subsetting, color glyphs (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Metered, sandboxed JavaScript runtime (`boa_engine`) with step, memory, and recursion budgets |
| `crates/display` | Format-agnostic `Device` protocol, `DisplayList` recording/replay, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Independent PDF 1.0–2.0 parser, XRef repair, immutable `Edit`/`History`, interpreter, AcroForms, redaction, PAdES signing, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` &amp; `Book` pagination, e-books (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office suites, fixed formats (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), templates, XFA |
| `crates/render` | Exact-area-coverage software rasterizer, `Pixmap`, banded streaming, dense glyph/outline caching, tile splitting |
| `crates/stext` | Structured text extraction (`TextPage`), reading-order reconstruction, 5-strategy scored tables, exact/regex/fuzzy search, trigram `SearchIndex`, MathML |
| `crates/output` | 34 non-PDF writers (raster, multi-page TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Pure-Rust encoder &amp; decoder for all 21 1D/2D symbologies with Radon deskew &amp; median despeckle fallbacks |
| `crates/ocr` | Pure-Rust selective OCR (`ocrs`/`rten` + Safetensors), deskew/binarization, `ocr.*` outputs, and layout/chart/KV document intelligence |
| `crates/cli` | 43-subcommand multicall `rupdf` CLI (including `rupdf raster` and `rupdf run` JS host) plus standalone `rupdf-raster` binary |
| `crates/viewer` | Cross-platform GPU desktop viewer (`wgpu` + `winit` + `AccessKit`) with tabs, dark mode, SyncTeX, HTTPS streaming, and print dialog |
| `crates/mcp` | Model Context Protocol (MCP) JSON-RPC 2.0 stdio server exposing 11 `AllowedRoot`-sandboxed tools |
| `crates/parity` | Differential parity harness, 1,017-PDF wild-corpus runner, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak, and CI benchmarks |
| `crates/xtask` | Workspace verification, external corpus fetching, and automation tasks |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI and SDKs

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

### Python (`pyrupdf`)

RuPDF's official Python package is **`pyrupdf`** (not `rupdf`, which belongs to an unrelated project on PyPI). Install a release wheel from GitHub Releases (or `pip install pyrupdf` once PyPI publication is enabled):

```python
import pyrupdf

with pyrupdf.open("report.pdf") as doc:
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

<details>
<summary><b>All 6 language bindings &amp; WebViewer quick reference</b></summary>

<br>

| Ecosystem | Path &amp; Package | Quick Build / Install | Guide |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, GIL-releasing `abi3-py39`) | `pip install pyrupdf-*.whl` or `cd bindings/python && maturin develop --release` | [Python Reference](docs/reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM &amp; TS Reference](docs/reference/wasm-typescript.md) |
| **Browser WebViewer** | `apps/webviewer/` (zero-framework starter viewer) | `cd apps/webviewer && npm install && npm start` | [WASM &amp; TS Reference](docs/reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + SwiftUI sample) | Add unpacked `rupdf-*-apple-xcframework` as a Swift Package dependency | [Java, Android &amp; iOS](docs/reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | Drop `rupdf-*-android.aar` in `app/libs/` or `cd bindings/java && ./gradlew test` | [Java, Android &amp; iOS](docs/reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [C, C++ &amp; C# Reference](docs/reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ &amp; C# Reference](docs/reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>Does RuPDF link any C or C++ libraries?</b></summary>
<br>
No C or C++ libraries are compiled or linked anywhere in the core engine, CLI, MCP server, or WebAssembly builds. On every push, CI runs <code>cargo deny</code> with a <code>deny.toml</code> policy banning <code>cmake</code>, <code>bindgen</code>, and <code>cc</code> across desktop and <code>wasm32-unknown-unknown</code> targets, allowing one scoped Linux Wayland windowing exception in <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Can I trim dependencies with Cargo features or <code>ruoffice</code>?</b></summary>
<br>
Yes. The top-level <code>rupdf</code> crate exposes seven additive feature flags (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), all enabled by default and verified under <code>--no-default-features</code> in CI. Depend directly on the lean <code>ruoffice</code> crate (with optional <code>pdf-export</code>) if you only need Office documents and templates without JS, OCR, or barcodes. It covers DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX, and legacy DOC/XLS/PPT.
</details>

<details>
<summary><b>How does RuPDF compare to MuPDF, PDFium, and Poppler?</b></summary>
<br>
On 572 GovDocs1 and SafeDocs web PDFs (1,031 pages), RuPDF reached a <code>0.21%</code> standalone visual outlier rate and <code>98.9%</code> agreement with MuPDF. That ties PDFium and hayro while staying ahead of MuPDF 1.28.7 (<code>0.41%</code>) and Poppler (<code>1.54%</code>). On 12 &times; 100-page books (work only), RuPDF tied MuPDF and PDFium (<code>27.7 s</code> vs <code>27.8 s</code> and <code>28.1 s</code>). On 40 mixed files, MuPDF and PDFium led slightly work-only (<code>11.0 s</code> and <code>10.7 s</code> vs RuPDF <code>11.7 s</code>), while RuPDF led PDFium per-file (<code>12.0 s</code> vs <code>13.4 s</code>). On 8 threads, RuPDF ran ~2.5&times; faster than MuPDF CLI (<code>3.7 s</code> vs <code>9.0 s</code>, CLI only) and had <code>0</code> crashes across 5,000 damaged PDFs. See <a href="docs/benchmarks/index.md">Benchmarks &amp; Verification</a> for the complete data and caveats.
</details>

<details>
<summary><b>Is RuPDF's PDF/A validator enough for legally binding archival certification?</b></summary>
<br>
Not on its own today. RuPDF validates structural syntax plus PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) and PDF/UA rules, including XMP property value types and RDF container kinds. CI tracks accuracy continuously against the full public <code>veraPDF</code> corpus. When clean, it reports <i>"no issues detected by RuPDF's built-in checks"</i>. For legally binding archival compliance, run external <a href="https://verapdf.org/"><code>veraPDF</code></a> alongside RuPDF.
</details>

<details>
<summary><b>How does RuPDF protect servers against hostile PDFs and incomplete redactions?</b></summary>
<br>
All 20 workspace crates forbid <code>unsafe</code> code and enforce <code>Limits</code> plus cooperative <code>CancelToken</code> budgets. These cap pre-allocation image pixels and compression ratios, interpretation-time Form XObjects, display events, and per-page characters, alongside CLI <code>--timeout &lt;secs&gt;</code> and <code>--strict-warnings</code>. On 16 hostile DoS files, RuPDF peaked at <code>532 MB</code> drawing memory vs PDFium's <code>5.1 GB</code>. For privacy workflows, <code>rupdf redact</code> scrubbed <code>36/39</code> hiding places in default mode, strips <code>/AF</code> and <code>/EF</code> attachments with <code>--scrub-attachments</code>, and runs a mandatory post-save re-open scan. If any redacted term survives, zero matches occur, or uninspected attachments remain, it exits with code <code>3</code>.
</details>

<details>
<summary><b>Which platforms and language bindings have prebuilt binaries?</b></summary>
<br>
Every GitHub Release ships prebuilt CLI, MCP, and Viewer archives and installers for Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>), and Linux (<code>glibc 2.35+</code> for <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> plus static <code>musl</code>). Releases also bundle C/C++ shared and static SDKs, Python <code>pyrupdf</code> <code>cp39-abi3</code> wheels, a 4-ABI Android AAR, and an Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package. A multi-RID .NET 8 NuGet package, a Java JAR that auto-extracts bundled JNI natives, and a <code>@rupdf/wasm</code> web/bundler/Node tarball round out the matrix.
</details>

<details>
<summary><b>How is RuPDF licensed?</b></summary>
<br>
RuPDF is licensed under the <b>GNU Affero General Public License v3.0 or later (<code>AGPL-3.0-or-later</code>)</b>, matching its bundled URW Base 35 fonts (which carry the standard PostScript/PDF embedding exception). All third-party Rust dependencies are verified against an explicit SPDX allowlist in <code>deny.toml</code> and documented in <a href="THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Build it yourself

Requires Rust `1.93+` (`stable` channel in [`rust-toolchain.toml`](rust-toolchain.toml), Edition 2024). Zero C or C++ compiler is needed for the Rust libraries, CLI, MCP server, or WebAssembly builds. On Linux desktop when compiling `rupdf-viewer`, install system windowing headers (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Install the multicall CLI, GPU desktop viewer, or sandboxed MCP server
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Full workspace verification: formatting, clippy (-D warnings), tests, license/policy checks, and docs
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Project layout</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo configuration & aliases
├── .github/
│   └── workflows/              # CI, GitHub Pages docs, wild-corpus (1,017 PDFs), fuzz, and release pipelines
├── apps/
│   └── webviewer/              # Zero-framework interactive browser WebViewer (@rupdf/wasm + RenderPool)
├── assets/                     # Folded-Forge R brand mark SVG & identity sheet
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + header-only C++20 RAII wrapper (`rupdf.hpp`)
│   ├── csharp/                 # NativeAOT-ready .NET 8 C# binding (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM package (`Package.swift`), Swift wrapper, and SwiftUI sample
│   ├── java/                   # JVM 17+ JNI binding, 4-ABI Android AAR, and Jetpack Compose sample
│   ├── python/                 # Pure-Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) & Web Worker `RenderPool`
├── crates/                     # 20 `#![forbid(unsafe_code)]` Pure Rust workspace crates
│   ├── barcode/                # 21 pure-Rust 1D/2D barcode codecs + deskew/despeckle
│   ├── cli/                    # 43-subcommand multicall `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # Stream filters, 15+ image codecs, pure-Rust cryptography
│   ├── color/                  # ICC v2/v4 color management, CMYK/spot separations, overprint
│   ├── core/                   # Geometry, limits, cancellation, archives, 29+ format detection
│   ├── display/                # Format-agnostic `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, HarfRust shaping, Adobe CMaps, subsetting
│   ├── js/                     # Metered sandboxed JavaScript engine (`boa_engine`)
│   ├── mcp/                    # Sandboxed Model Context Protocol JSON-RPC 2.0 server (11 tools)
│   ├── ocr/                    # Pure-Rust `ocrs`/`rten` & Safetensors OCR + layout/chart/KV intel
│   ├── output/                 # 34 non-PDF writers (raster, TIFF, print, EPS, SVG, Office, RAG)
│   ├── parity/                 # Differential parity, wild-corpus, veraPDF & linearization gates
│   ├── pdf/                    # Independent PDF 1.0-2.0 engine, editor, redaction, signing, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, e-books, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Exact-coverage software rasterizer, `Pixmap`, bands & tiles
│   ├── ruoffice/               # Lean pure-Rust Office facade (`OfficeDocument`, templates, PDF export)
│   ├── rupdf/                  # Unified `Send + Sync` umbrella facade with 7 modular Cargo features
│   ├── stext/                  # Structured text, reading order, 5-strategy tables, trigram/fuzzy search
│   ├── viewer/                 # Cross-platform `wgpu` + `winit` + `AccessKit` desktop viewer
│   └── xtask/                  # Workspace verification and external corpus automation
├── docs/
│   ├── images/                 # Adaptive dark/light Folded-Forge SVG homepage banners
│   └── ...                     # 25-page GitHub Pages / Material for MkDocs portal & localized READMEs
├── fuzz/                       # 13 isolated libFuzzer harnesses
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Pinned SHA-256 external parity corpus manifest & fixtures
├── tools/                      # Differential oracle helpers
├── .readthedocs.yaml           # Optional Read the Docs v2 mirror configuration
├── Cargo.toml                  # 20-crate workspace manifest & forbid(unsafe_code) lints
├── CONTRIBUTING.md             # Independent-implementation rules & PR checklist
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── SECURITY.md                 # Vulnerability reporting policy & supported versions
├── THIRD_PARTY_NOTICES.md      # Full dependency, font, CMap, and glyph list attribution
├── deny.toml                   # Zero-C/C++ build policy & SPDX license allowlist
├── mkdocs.yml                  # Material for MkDocs configuration (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Pinned stable Rust toolchain + rustfmt/clippy components
```

</details>

---

<a id="credits"></a>

## 📜 Credits &amp; License

RuPDF is an independent implementation. Contributors study open specifications and established engines without copying code. Full contribution rules live in [`CONTRIBUTING.md`](CONTRIBUTING.md), security reporting lives in [`SECURITY.md`](SECURITY.md), and third-party crate, font, CMap, and glyph-list attributions live in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md). The full user &amp; API documentation portal is hosted at **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (source in [`docs/index.md`](docs/index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)**, and **[fontique](https://github.com/linebender/parley)** for pure-Rust OpenType shaping, outline decoding, and host font discovery.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)**, and **[comrak](https://github.com/kivikakk/comrak)** for HTML5, CSS Flexbox/Grid, and CommonMark layout.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** for pure-Rust offline neural OCR, and **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** for native GPU viewing and OS screen-reader accessibility.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` with Font Exception) and **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [`LICENSE`](LICENSE) for the full text.
