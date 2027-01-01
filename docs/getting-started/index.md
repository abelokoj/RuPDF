# What is RuPDF?

**RuPDF** is an independent, pure-Rust multi-format document engine designed for high-throughput server pipelines, desktop applications, mobile apps, WebAssembly web viewers, and AI agent workflows.

Instead of wrapping legacy C or C++ libraries, RuPDF implements every core subsystem directly in safe Rust. Its core crates cover PDF parsing and repair, stream codecs, ICC color management, OpenType and Type 1 font shaping and subsetting, and exact-coverage software rasterization. Higher layers add HTML5/CSS/Taffy reflow layout, Office and e-book conversion, structured text & table extraction, 21-symbology barcode codecs, pure-Rust OCR, and sandboxed JavaScript.

## Design Philosophy

1. **100% Safe Pure Rust (`#![forbid(unsafe_code)]`)**
   Every single one of RuPDF's 20 workspace crates inherits `[workspace.lints.rust] unsafe_code = "forbid"` and `unsafe_op_in_unsafe_fn = "forbid"`. Buffer over-reads, use-after-free bugs, and undefined behavior inside document parsers, image decoders, font parsers, and rasterizers are eliminated at compile time.
2. **Zero C/C++ Engine Dependencies**
   Verified in CI by `cargo deny` ([`deny.toml`](../reference/security-and-safety.md#zero-cc-build-policy-cargo-deny)) across `x86_64`/`aarch64` Linux, Windows MSVC, macOS, and `wasm32-unknown-unknown`. There are no C compilers, `cmake`, or `bindgen` toolchains needed to compile the core engine.
3. **Immutable Snapshots & Lock-Free Parallelism**
   `Document`, `Page`, `PdfFile`, `DisplayList`, `Font`, and `Pixmap` are cheap-to-clone, `Send + Sync` handles. Multi-page rendering, document search, OCR, and comparison scale across CPU cores via Rayon without per-thread context gymnastics. Edits return new snapshots while prior snapshots stay valid for instant undo/redo (`History`) and incremental diffing (`page_change_since`).
4. **Deterministic & Bounded Execution**
   Every decoder, layout pass, rasterizer, and script runtime honors [`Limits`](../reference/options-and-coords.md#limits-rupdf_corelimits) (decoded stream cap, bitmap cap, cache cap, nesting depth, script steps/memory) and cooperative [`CancelToken`](../reference/security-and-safety.md#cancellation-and-resource-limits).
5. **Offline-First & Zero Silent Network Calls**
   Opening a document never fetches remote fonts, remote CSS, remote images, or remote OCR models. Network I/O occurs only when explicitly requested (e.g. progressive HTTP viewer loading, live RFC 3161 TSA timestamping, or `--aia` / `--revocation` checks).

## Three-Tier Font & CMap Asset Packaging

RuPDF resolves fonts and CJK CMaps cleanly across embedded, bundled, and host environments without bloating binaries or requiring external setup:

| Tier | Asset Source | How It Works |
|---|---|---|
| **Tier 1 (Bundled Core)** | `BundledAssets` (`rupdf-font`) & `BundledCMaps` | The 14 standard PDF URW Base 35 OpenType fonts (`NimbusSans`, `NimbusRoman`, `NimbusMonoPS`, `StandardSymbolsPS`, `D050000L`) and standard Adobe CJK CMaps are deflate-compressed inside the binary and unpacked lazily at most once per process (`OnceLock`). |
| **Tier 2 (Explicit / Programmatic)** | `FontLibrary::add_*`, `--font-dir`, `--cmap-dir`, custom `AssetSource` | Callers and CLI pipelines register additional font directories, custom `AssetSource` providers (e.g. Noto/CJK asset packs), or compiled CMap tables (via `rupdf cmapdump`) with top lookup priority. |
| **Tier 3 (Host System Fallback)** | `FontLibrary::with_system_fonts()` (`fontique`) | When a document references an unembedded font or glyph absent from Tier 1 and Tier 2, RuPDF queries installed OS fonts by script, BCP 47 language, weight, italic, serif, and monospace attributes (`FallbackQuery`). |

## Licensing

RuPDF is distributed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** ([SPDX AGPL-3.0-or-later](https://spdx.org/licenses/AGPL-3.0-or-later.html)).

- The bundled URW Base 35 fonts are likewise licensed under `AGPL-3.0-or-later` with the PostScript/PDF document embedding exception.
- All third-party Rust crate dependencies are license-audited via `cargo deny` against an explicit allowlist (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `MPL-2.0`, `Zlib`, `Unicode-3.0`, `OFL-1.1`, `BSL-1.0`, `IJG`, `CDLA-Permissive-2.0`, `AGPL-3.0-or-later`).

## Workspace Crate Map (20 Crates)

Most Rust users depend on the top-level **`rupdf`** umbrella crate, which exposes additive Cargo features (`pdf`, `ebooks`, `office`, `ocr`, `barcode`, `js`, and `sevenz`, all enabled by default). Teams with Office-only workflows can depend on the lean **`ruoffice`** sibling crate without PDF JavaScript, OCR, or barcode dependencies. Lower-level crates are also available individually when building specialized tools:

| Crate | Layer | Responsibility |
|---|---|---|
| `rupdf-core` | Foundation | Geometry (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `Options`, `DocumentFormat`, `Archive` (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`/`Folder`) |
| `rupdf-codec` | Foundation | PDF stream filters (Flate/Zopfli, Brotli, LZW, ASCII85, ASCIIHex, RunLength, CCITT G3/G4, JBIG2, Predictors), 15+ image codecs, SHA-256/AES/RC4/X.509/CMS crypto |
| `rupdf-color` | Foundation | ICC v2/v4 profile color management, Device/Calibrated/Lab/Indexed/Separation/DeviceN color spaces, soft-proofing, overprint |
| `rupdf-font` | Foundation | OpenType/TrueType/CFF/Type 1 parsing, HarfRust complex text shaping, CJK CMaps, font subsetting, color glyphs (`COLR`/`CPAL`/`SVG`/`CBDT`), `FontLibrary` |
| `rupdf-js` | Foundation | Metered, sandboxed JavaScript runtime (`Runtime`, `Scope`, `ScriptHost`) for PDF AcroForm scripts and `rupdf run` |
| `rupdf-display` | Abstraction | Format-agnostic `Device` protocol, `DisplayList` recording/replay, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `rupdf-pdf` | Format Engine | Independent PDF 1.0–2.0 syntax parser, repairer, immutable `Edit`/`History`, content interpreter & editor, AcroForms/annotations, signing, redaction, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `rupdf-reflow` | Format Engine | HTML5/CSS/Taffy `Story` & `Book` pagination engine, e-books (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office (DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX/DOC/XLS/PPT), fixed formats (XPS/SVG/EPS/DjVu `IW44`+`TXTz`+`DIRM`/OFD/CBZ/Image), templates, XFA |
| `rupdf-render` | Execution | Exact-area-coverage software rasterizer, `Pixmap`, banded rendering, dense glyph/outline caching, tile splitting, transitions |
| `rupdf-stext` | Execution | Structured text extraction (`TextPage`), reading order, 5-strategy scored table detection, exact/regex/fuzzy search, trigram `SearchIndex`, MathML, autolink |
| `rupdf-output` | Execution | 34 non-PDF writers (PNG, JPEG, JP2, TIFF, PSD, PNM/PAM/PBM/PKM, PWG, URF, PCL, PCLm, PS, EPS, CBZ, SVG, TXT/Flat, HTML/XHTML, JSON/XML, Markdown, CSV, Trace, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG chunking, hOCR, ALTO v4, TSV |
| `rupdf-barcode` | Execution | Pure-Rust encoder & decoder for all 21 ISO/IEC and SMPTE 1D & 2D barcode symbologies |
| `rupdf-ocr` | Execution | Pure-Rust OCR (`ocrs` + `rten` `.rten` models, Safetensors neural runtime, selective OCR, deskew/binarization, `ocr.*` outputs) + document intelligence (layout, charts, key-value) |
| **`rupdf`** | **Umbrella API** | Unified `Send + Sync` facade (`Document`, `Page`, `RenderConfig`, `OpenOptions`, `ConversionPreset`, `create_writer`, `convert_document`, `compare_documents`, `validate_pdf`, `reflow_document`) with modular Cargo feature flags |
| **`ruoffice`** | **Office Facade** | Lean `Send + Sync` pure-Rust Office facade (`OfficeDocument`, `OfficePage`, `OfficeFormat`, templates, optional `pdf-export`) for DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX/DOC/XLS/PPT without JS, OCR, or barcode dependencies |
| `rupdf-cli` | Application | Multicall `rupdf` (44 subcommands including `rupdf raster`, `rupdf pdfua`, and JS host) and `rupdf-raster` (banded printer rasterizer) binaries |
| `rupdf-mcp` | Application | `rupdf-mcp` JSON-RPC 2.0 stdio Model Context Protocol server (11 tools, `AllowedRoot` sandboxing) |
| `rupdf-viewer` | Application | `rupdf-viewer` cross-platform GPU desktop viewer (`wgpu` + `winit` + `accesskit`) |
| `rupdf-parity` | Verification | Differential testing, wild-corpus harness, veraPDF &amp; linearization gates, API coverage ledger, CI benchmarks |
| `xtask` | Tooling | Workspace verification, packaging, and automation tasks |

!!! tip "Next Steps"
    - Ready to install? Head to [Installation](installation.md).
    - Want working code in 5 minutes? Try the [Quickstart](quickstart.md).
    - Looking for the full format matrix? See [Supported Formats](supported-formats.md).
