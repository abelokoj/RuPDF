# Third-Party Notices

**RuPDF** ([https://github.com/abelokoj/RuPDF](https://github.com/abelokoj/RuPDF)) is licensed under the GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`).

RuPDF is built in pure Rust (`#![forbid(unsafe_code)]`) with zero C/C++ codec, font, XML, or archive libraries in its core engine crates (`rupdf`, `ruoffice`, and supporting foundation/engine crates). All third-party crates are verified by `cargo-deny` (`deny.toml`) against an explicit SPDX license allow-list (`AGPL-3.0-or-later`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `BSL-1.0`, `CDLA-Permissive-2.0`, `IJG`, `ISC`, `MIT`, `MPL-2.0`, `OFL-1.1`, `Unicode-3.0`, `Zlib`).

## Core Engine Dependencies

| Crate | License(s) | Purpose in RuPDF |
|---|---|---|
| `aes`, `aes-gcm`, `cbc`, `des`, `hmac`, `md-5`, `pbkdf2`, `sha1`, `sha2`, `rsa`, `p256`, `p384`, `p521` (RustCrypto) | `Apache-2.0 OR MIT` | PDF RC4/AES-128/AES-256/AES-256-GCM encryption, content hashing, and PAdES digital signatures |
| `boa_engine` | `Unlicense OR MIT` | Sandboxed JavaScript engine (`rupdf-js`) for `rupdf run` and AcroForm scripting |
| `brotli` | `BSD-3-Clause OR MIT` | Brotli decompression and compression (`rupdf-codec`) |
| `chardetng` | `Apache-2.0 OR MIT` | Legacy character encoding detection (`rupdf-core`) |
| `comrak` | `BSD-2-Clause` | CommonMark / GFM Markdown parser (`rupdf-reflow`) |
| `deflate64` | `MIT` | Deflate64 ZIP decompression (`rupdf-core`) |
| `encoding_rs` | `Apache-2.0 OR MIT` | WHATWG character encoding conversions (`rupdf-core`) |
| `fontique` | `Apache-2.0 OR MIT` | System font discovery and fallback (`rupdf-font`) |
| `getrandom` | `Apache-2.0 OR MIT` | Cryptographic randomness (`rupdf-codec`) |
| `harfrust` | `MIT` | Pure-Rust OpenType text shaping (`rupdf-font`) |
| `hayro-jpeg2000` | `Apache-2.0 OR MIT` | Pure-Rust JPEG 2000 decoding (`rupdf-codec`) |
| `html5ever` | `Apache-2.0 OR MIT` | Spec-compliant HTML5 parser (`rupdf-reflow`) |
| `hypher` | `Apache-2.0 OR MIT` | Multi-language Liang-Knuth hyphenation (`rupdf-reflow`) |
| `icu_segmenter` | `Unicode-3.0` | Unicode grapheme, word, and line segmentation (`rupdf-core`) |
| `image-webp` | `Apache-2.0 OR MIT` | Pure-Rust WebP decoding (`rupdf-codec`) |
| `jpeg-encoder` | `Apache-2.0 OR MIT` | Pure-Rust JPEG encoding (`rupdf-codec`) |
| `jxl-oxide` | `Apache-2.0 OR MIT` | Pure-Rust JPEG XL decoding (`rupdf-codec`) |
| `lzma-rust2` | `Apache-2.0` | Pure-Rust LZMA / LZMA2 decompression (`rupdf-core`) |
| `miniz_oxide` | `MIT OR Zlib OR Apache-2.0` | Pure-Rust DEFLATE / zlib codec (`rupdf-core`, `rupdf-codec`, `rupdf-font`, `rupdf-output`, `rupdf-pdf`) |
| `ocrs`, `rten` | `Apache-2.0 OR MIT` | Pure-Rust neural OCR runtime (`rupdf-ocr`) |
| `png` | `Apache-2.0 OR MIT` | Pure-Rust PNG decoding and encoding (`rupdf-codec`, `rupdf-parity`) |
| `rayon` | `Apache-2.0 OR MIT` | Work-stealing data parallelism for rendering, search, OCR, and CLI batch jobs |
| `read-fonts`, `skrifa` | `Apache-2.0 OR MIT` | Pure-Rust SFNT/OpenType table reading, glyph outlines, and `AGL` glyph name tables (`rupdf-font`, `rupdf-pdf`) |
| `regex` | `Apache-2.0 OR MIT` | Regular-expression search and redaction matching (`rupdf-stext`) |
| `serde`, `serde_json` | `Apache-2.0 OR MIT` | JSON serialization for CLI `--json`, MCP JSON-RPC 2.0, and lossless PDF/JSON |
| `sevenz-rust2` | `Apache-2.0` | Optional 7z comic archive reader (`sevenz` feature in `rupdf-core` / `rupdf-reflow` / `rupdf`) |
| `stringprep` | `Apache-2.0 OR MIT` | SASLprep password normalization for PDF 2.0 AES-256 (`rupdf-pdf`) |
| `taffy` | `MIT` | Pure-Rust CSS Flexbox and Grid layout (`rupdf-reflow`) |
| `tar` | `Apache-2.0 OR MIT` | TAR / CBT comic archive reader (`rupdf-core`) |
| `unicode-bidi`, `unicode-bidi-mirroring`, `unicode-normalization`, `unicode-script` | `Apache-2.0 OR MIT` | Unicode bidirectional algorithm, normalization, and script classification (`rupdf-core`) |
| `wuff` | `MIT OR Apache-2.0` | WOFF / WOFF2 web font decompression (`rupdf-font`) |
| `zune-jpeg` | `MIT OR Apache-2.0 OR Zlib` | Pure-Rust baseline, progressive, and arithmetic JPEG decoding (`rupdf-codec`) |

## Desktop Viewer, CLI Networking & Test-Only Dependencies

| Crate | License(s) | Purpose |
|---|---|---|
| `accesskit`, `accesskit_winit` | `Apache-2.0 OR MIT` | Cross-platform screen-reader accessibility tree (`rupdf-viewer`) |
| `arboard` | `Apache-2.0 OR MIT` | Clipboard integration (`rupdf-viewer`) |
| `pollster` | `Apache-2.0 OR MIT OR Zlib` | Minimal async executor for `wgpu` initialization (`rupdf-viewer`) |
| `rfd` | `MIT` | Native file open/save dialogs (`rupdf-viewer`) |
| `rustls`, `rustls-pure`, `ureq` | `Apache-2.0 OR MIT OR ISC` | Pure-Rust HTTPS client for progressive HTTP loading and LTV verification (`rupdf-viewer`, `rupdf-cli`) |
| `wgpu`, `winit` | `Apache-2.0 OR MIT` | Cross-platform GPU rendering and windowing (`rupdf-viewer`). On Linux, the Wayland backend uses `wayland-backend`, which is permitted in `deny.toml` |
| `rxing` (dev-dependency only) | `Apache-2.0` | Cross-verification oracle in `rupdf-barcode` unit tests |

## Language Binding Tooling

- **C11 / C++20 / C# / Apple iOS &amp; macOS (`bindings/cpp`, `bindings/csharp`, `bindings/ios`):** Direct `extern "C"` ABI (`rupdf_c`) packaged via CMake, .NET 8 `P/Invoke`, and Swift Package Manager (`RuPDF.xcframework`).
- **Python (`bindings/python`):** `pyo3` (`Apache-2.0 OR MIT`)
- **Java &amp; Android (`bindings/java`):** `jni` (`Apache-2.0 OR MIT`)
- **WebAssembly &amp; TypeScript (`bindings/wasm`):** `wasm-bindgen`, `console_error_panic_hook` (`Apache-2.0 OR MIT`)

## Bundled Fonts, CMaps, Glyph Lists & Public Test Fixtures

- **URW Base 35 Standard PDF Fonts (`crates/font/assets/*.otf.deflate`, `LICENSE-URW`):** `NimbusRoman`, `NimbusSans`, `NimbusMonoPS`, `StandardSymbolsPS`, and `D050000L` are distributed under **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`) with the Font Exception**. This exception permits embedding in PostScript and PDF documents regardless of the document's license.
- **Predefined CJK CMap Resources (`crates/font/assets/cmaps.deflate`, `LICENSE-CMAP`):** Derived from `adobe-type-tools/cmap-resources`, licensed under the **3-Clause BSD License** (`Copyright 1990-2023 Adobe. All rights reserved.`). See `crates/font/assets/LICENSE-CMAP` for the full notice.
- **Adobe Glyph List (`crates/font/src/encoding/glyphlist.txt`, `zapfdingbats.txt`):** Licensed under the **3-Clause BSD License** (`Copyright 1997, 1998, 2002, 2007, 2010 Adobe Systems Incorporated`).
- External test fixtures fetched by `cargo xtask fetch-corpus` are downloaded from public, permissively licensed upstream test suites and verified by pinned SHA-256 digests in `parity/external_corpus.tsv`. They are not shipped inside published crate artifacts.
