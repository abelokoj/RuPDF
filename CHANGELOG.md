# Changelog

All notable changes to **RuPDF** are documented in this file. RuPDF is currently in public beta (`0.1.x`).

---

## `v0.1.0-beta.4` (2026-12-30)

This release resolves all 15 findings (`U-01`–`U-15`) and all 10 documentation items (`E-01`–`E-10`) from the fourth independent audit on 30 December 2026 while delivering major rendering, text, and multi-threading speedups.

### Fixes & Improvements

- **Plots inside LaTeX and Typst papers (`U-01`).** Raised both flat and nested Form XObject defaults to `1,000,000`, display events to `10,000,000`, and per-page characters to `5,000,000`. Exponential repeated-ancestor recursion stays capped at `4,096` so 3 KB nested bombs still stop in milliseconds, and `--max-form-expansions <N>` now adjusts both flat and nested limits while scaling the event budget.
- **EPS planar filter decoding and construction-time CTM (`U-02`).** Fixed GIMP 3-plane `ASCII85Decode` + `RunLengthDecode` `colorimage` rendering so packed streams unpack accurately instead of drawing black squares, and refused unsupported filter procedures cleanly. Stored EPS path vertices and `currentpoint` in device/page space at construction time (fixing `xfig` labels, circles, `scale`, and `translate`), and added `cvrs`.
- **PDF/A conversion honesty and `veraPDF` coverage (`U-03`, `U-09`).** Added checks for glyph widths (`6.2.11.5`), XMP schemas (`6.6.2.3.1`), overprint and ICC profiles (`6.2.4.2`), and appearance streams (`6.3.3`–`6.5.1`). Expanded `.notdef`, `/CIDSet`, stream, syntax, and xref rules (`6.1.4`, `6.1.7.2`, `6.1.13`, `6.2.2`), plus PDF/UA (`7.2`, `7.18.1`). The `rupdf pdfa` converter now repairs glyph widths from embedded fonts, writes canonical PDF/A-2b XMP packets, sanitizes overprint, and fixes appearance dictionaries.
- **Complete attachment removal and full PDF Name redaction verification (`U-04`, `U-06`).** `--scrub-attachments` removes every embedded attachment (text, Word/Office, zip, gzip, PDF, and image files). Omitting it warns with `rupdf attach --remove <name>` and exits `3`. Post-save verification now scans every non-standard PDF Name across all dictionaries, arrays, and content streams. Redaction also scrubs signature `/Reason`, article `/Title`, `/URI /Base`, `/Collection` fields, wide letter spacing, and soft hyphens (`U+00AD`).
- **Linux `.deb`/`.rpm` asset filenames and checksums (`U-05`).** Named uploaded Linux packages with dots (`rupdf_0.1.0.beta.4_amd64.deb`, `rupdf-0.1.0.beta.4-1.x86_64.rpm`) before computing `SHA256SUMS.txt` so GitHub Releases never rewrites filenames. Internal package metadata keeps `0.1.0~beta.4` tilde sorting so final `0.1.0` upgrades cleanly. Users upgrading a `.deb` from `v0.1.0-beta.2` pass `--allow-downgrades` once (`sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb`).
- **Zero-scan text speed and bundled font aliases (`U-07`).** Wired `skip_system_fonts` and `skip_images_and_clips` across all text, Markdown, JSON, grep, chunk, and intelligence commands, eliminating the 33% text slowdown seen in `beta.3`. Added O(1) aliases mapping common Windows and Office names (`Arial`, `Times New Roman`, `Courier New`, `Calibri`, `Cambria`, `Verdana`, `Georgia`, `Symbol`) directly to bundled Base 35 fonts before touching OS font discovery.
- **Packed 1-bit scan fast path, 1:1 image blits, vector fast paths, and threading (`U-08`, `U-12`).** Wired `PdfImage::decode_packed_1bit` so black-and-white scans use the packed `u64::count_ones()` box-downsampler directly on real PDFs. Bypassed smoothing on axis-aligned 1:1 image blits and added direct solid-rectangle and thin-rule rasterizer paths. Added dynamic work-stealing and banded single-page parallelism for multi-threaded `draw`, consecutive identical-path deduplication, and cumulative coverage/segment budgets so 2 million full-page crossing lines abort cleanly.
- **Coated-paper CMYK LUT, reading order, and font subsetting (`U-10`, `U-14`, `U-15`).** Upgraded default `DeviceCMYK` conversion to a 4D tetrahedral-interpolated coated-paper LUT, improved multi-column and same-baseline reading order with hyphenated line-wrap joining, and protected `/ToUnicode`, `/Encoding`, `/Differences`, and `/CIDToGIDMap` mappings under `clean -S`.

### Documentation

- Closed `U-15` and `E-01`–`E-10` across all docs and localized READMEs. Updated `.deb`/`.rpm` dot filenames and `v0.1.0-beta.4` artifacts across `README.md`, `docs/getting-started/installation.md`, and all 17 localized READMEs, and added the `v0.1.0-beta.2` Debian upgrade note.
- Aligned all benchmark tables with the 30 December `v0.1.0-beta.3` audit, including the 500-patch `2.8` CIE76 CMYK measurement. Added the `nested form XObject expansions` troubleshooting entry, removed team-internal `Docs Hosting` from user site navigation, and added the `docs/assets/viewer-preview.svg` desktop viewer preview.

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
