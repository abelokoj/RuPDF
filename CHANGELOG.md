# Changelog

All notable changes to **RuPDF** are documented in this file. RuPDF is currently in public beta (`0.1.x`).

---

## `v0.1.0-beta.3` (2026-12-30)

This release addresses the regressions and audit findings reported on 30 December 2026 while keeping `v0.1.0-beta.2` speed improvements intact.

### Fixes & Improvements

- **Flat vs. nested Form XObject limits (`T-01`).** Split flat top-level Form XObject calls (default cap `1,000,000`, allowing 100,000-point scatter plots and maps) from nested Form XObject expansions (default cap `4,096`, still blocking exponential 3 KB bombs). Added `--max-form-expansions <N>` to the CLI and stopped `Document` defaults from clamping caller-raised limits.
- **Calibrated coated-paper CMYK tints (`T-02`).** Replaced linear CMYK mixing with a calibrated 16-corner coated-paper colorimetric model and dot-gain tone curves, fixing the light-tint regression seen in `v0.1.0-beta.2` while preserving full-ink accuracy and embedded ICC precedence.
- **Redaction hardening (`T-03`).** Closed the three silent leaks found in the 30 December audit by scrubbing link destination names (`/Dest`, `/Dests`, `/Names/Dests`, `/A`) and stream-valued AcroForm `/V`/`/DV`/`/RV` fields. Redaction also strips JPEG `COM`, EXIF/XMP, and IPTC comments, scrubs OCG layer names, page labels, and Latin-1 attachments under `--scrub-attachments`, and scans every string, name, decoded stream, and raw image stream after saving.
- **PDF/A-preserving visible signatures (`T-04`).** Visible signature appearances (`rupdf sign --visible`) now embed a subsetted font instead of referencing unembedded Standard 14 Helvetica, and `rupdf validate --pdfa` now checks fonts inside annotation and widget `/AP` appearance streams.
- **PDF/A converter self-check and validator coverage (`T-05`).** `rupdf pdfa` now runs RuPDF's validator on its own output so remaining violations are reported honestly. Added checks for top missed PDF/A and PDF/UA rules while reducing PDF/A-4 false alarms.
- **Fast lazy system font lookup (`T-06`).** Removed the eager full-directory system font scan and default home-directory cache file that caused 10 to 15 second cold stalls on Linux and Windows. Persistent font caching is now opt-in via `RUPDF_FONT_CACHE_PATH`.
- **Upgrade-safe package versions (`T-08`).** Switched Debian `.deb` and Fedora `.rpm` beta versions to tilde prerelease sorting (`0.1.0~beta.3`) so final `0.1.0` cleanly upgrades beta installations, and enabled clean same-version upgrades in Windows `.msi` installers.
- **Deterministic Java native library caching (`T-09`).** `rupdf-java` now extracts its bundled JNI library once to `<java.io.tmpdir>/rupdf-native/<version>-<sha16>/` with size and SHA-256 verification, preventing 48 MB temp `.dll` leaks on every Windows run.
- **Reading order, EPS, subsetting, and hostile-file speed (`T-11`, `T-12`, `T-14`, `T-16`).** Improved per-page stream-vs-layout reading-order heuristics, added PostScript `/Separation` color spaces and multi-source `colorimage` to EPS reading, preserved symbol `/ToUnicode` mappings under `clean -S`, and sped up short-segment rasterization and empty transparency layers.
- **Security reporting and CI gates (`T-07`, `T-10`).** Enabled GitHub Private Vulnerability Reporting on `abelokoj/RuPDF`, tightened CI `veraPDF` and `ci-bench` regression floors, and added docs and binding consumer example tests to CI.

### Documentation

- Fixed all 18 documentation defects (`D-01`–`D-18`), including `doc.page(0)` in C++, `dotnet add package --prerelease`, real `0.1.0-beta.3` artifact names, Android `.aar` Gradle setup, and non-overlapping stamp placement. Also fixed Python redaction verification, `pip install --find-links . pyrupdf --pre`, the live `wasm-pack` URL, viewer `F` vs. `Ctrl+Shift+F` shortcuts, and `edit replace-text --pages` help text.
- Added [Known Limits](docs/reference/known-limits.md), [Troubleshooting](docs/guides/troubleshooting.md), [Migrating from PyMuPDF](docs/migration/from-pymupdf.md), [Migrating from PDFium, Poppler & qpdf](docs/migration/from-pdfium-poppler-qpdf.md), and this `CHANGELOG.md`.
- Streamlined `README.md` with an up-front download selector, removed external Google Fonts requests from the documentation site (`font: false`), and aligned all benchmark figures with the 30 December 2026 audit.

---

## `v0.1.0-beta.2` (2026-12-30)

This release delivered ~12% faster rendering across mixed files and long books, hardened `/AF` attachment redaction, and resolved 17 findings from the 28–29 December independent audits.

### Breaking & Notable Changes

- **Python package renamed from `rupdf` to `pyrupdf` (`S-08`).** Because `rupdf` on PyPI belongs to an unrelated project, the official Python package and import module changed to `pyrupdf` (`import pyrupdf`).
- **Live documentation moved to GitHub Pages.** Primary documentation moved to [https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/) alongside the Read the Docs mirror at [https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/).

### Highlights

- **Rendering and text accuracy (`P-1`–`P-5`, `S-10`).** Added row-bucketed scanline rasterization, direct 1-bit bitmap downsampling, dirty-rect transparency compositing, and ICC LUT caching. Restored space-and-dot glyph preservation, letter-spacing tracking, baseline line joining, and per-page automatic reading order.
- **Redaction and PDF/A checks (`S-01`, `S-04`, `S-05`).** Fixed `/AF` associated-file redaction leaks, added mandatory post-save re-open verification (deleting the output and exiting `3` on survival), and lifted full `veraPDF` PDF/A recall from 41% to 72%.
- **Packaging and consumer smoke tests (`S-02`, `S-03`, `S-07`, `S-11`, `S-13`, `S-16`).** Built Linux desktop binaries against `glibc 2.35` alongside self-contained `musl` binaries, fixed `@rupdf/wasm` packaging, and embedded native libraries in the Java JAR. Added Windows `VERSIONINFO` metadata and gated releases on clean Debian 12, Node 22, JVM 17, and Python smoke tests.
- **Security policy (`S-17`).** Added root [`SECURITY.md`](SECURITY.md) and verified GitHub `AGPL-3.0` license detection.

---

## `v0.1.0-beta.1` (2026-12-29)

Initial public beta release of **RuPDF** on [github.com/abelokoj/RuPDF](https://github.com/abelokoj/RuPDF).

### Highlights

- Twenty `#![forbid(unsafe_code)]` pure-Rust workspace crates (`rupdf`, `ruoffice`, core engine, codecs, color, fonts, JS, PDF, reflow, render, stext, output, barcode, OCR, CLI, viewer, MCP, parity, xtask) with zero C/C++ engine dependencies.
- Support for 29+ input formats (including PDF 1.0–2.0, EPS, modern and legacy Office, e-books, XPS, SVG, DjVu, OFD, comics, and 15+ image codecs) and 35+ output writers.
- 43-subcommand multicall `rupdf` CLI (including `rupdf raster`), GPU desktop viewer (`rupdf-viewer`), starter WebViewer (`apps/webviewer/`), and 11-tool sandboxed MCP server (`rupdf-mcp`). Native bindings cover C11, C++20, .NET 8, Python, Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework, and WebAssembly/TypeScript.
