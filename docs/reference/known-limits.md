# Known Limits & Beta Boundaries

RuPDF is currently in **public beta (`0.1.x`)**. It is ready for evaluation, PDF rendering, text and table extraction, verified redaction, and document conversion where outputs are checked. PDF/A and PDF/UA writing remain in active beta and are **not** yet recommended as the sole tool for legally binding archival or accessibility certification without external validation.

This page collects every known limit, untested surface, and disk-write behavior in one place so you can judge fit accurately before adopting RuPDF.

---

## Archival & Accessibility Compliance (`PDF/A` & `PDF/UA`)

- **Built-in checks are not a legal substitute for `veraPDF`.** In the 31 December 2026 audit (`v0.1.0-beta.4`), RuPDF caught `1,162 / 1,333` (`87%`) faulty PDF/A files (`50 / 832` = `6%` false alarms), plus `98 / 156` PDF/UA-1 and `42 / 84` PDF/UA-2 faults. In `v0.1.0-beta.5` CI (`c06a98e`), full 2,475-file `veraPDF` coverage rose to `89.27%` (`1,348 TP / 37 FP`), with `91.67%` PDF/UA-1 (`0` FP) and `90.48%` PDF/UA-2 (`0` FP).
- **PDF/A and PDF/UA writing are beta and evolving.** In `v0.1.0-beta.4`, `15%` to `37%` of converted PDF/A files marked done failed `veraPDF` (`V-12`). PDF/UA writing passed only `4 / 37` UA-1 and `0 / 37` UA-2 elements (`V-06`). Version `v0.1.0-beta.5` fixes unkerned font widths (`V-04`), connects full `StructureAttributes` (`V-06`), and preserves structure trees across edits (`V-11`). Refused runs write atomically and leave no broken file (`V-16`), and CI passes **`37 / 37` UA-1** and **`37 / 37` UA-2** in external `veraPDF 1.30.4`. For legally binding archival or accessibility certification, always validate output with external [`veraPDF`](https://verapdf.org/) (plus a real screen reader or PAC for PDF/UA).
- **`rupdf tag --auto` and `rupdf pdfua` require human review.** Automated tagging cannot know the meaning of photographs or complex diagrams. Starting in `v0.1.0-beta.5`, `tag --auto` and `pdfua` never invent `"Figure"` alt text (`V-05`) and mark decorative lines and borders as `/Artifact`. They tag detected tables and links, enforce monotonic heading levels, and write missing picture descriptions to `--report todo.json` for human completion via `--answers`.
- **Public API stability.** Rust crate APIs (`rupdf`, `ruoffice`) and binding surfaces may still see minor breaking adjustments prior to `1.0.0`.

---

## Redaction Boundaries

In the 31 December 2026 audit (`v0.1.0-beta.4`), RuPDF leaked **zero** secrets across 63 redaction tests (`54` clean, `9` safely refused or zero-match). Passing `--scrub-attachments` removes every embedded attachment (text, Word/Office, zip, gzip, PDF, and image files). Omitting `--scrub-attachments` keeps uninspected attachments, prints `rupdf attach --remove <name>`, and returns exit code `3`.

Post-save verification scans every string, every non-standard PDF Name across dictionaries, arrays, and content streams, decoded indirect streams, and raw image streams. If any redacted term survives verification, the CLI deletes the output file and fails with **exit code `1`** (refused).

Two structural limits still apply:

- **Text drawn as vector outlines.** If a PDF converts characters into raw Bezier paths rather than glyph operators, string or regex redaction cannot locate those shapes. Redact those regions with `--rect <page:x0,y0,x1,y1>` or rasterize the page first.
- **Shared raster image XObjects.** When a single image XObject is placed on multiple pages, scrubbing pixels inside it affects every page referencing that image. RuPDF emits an explicit warning whenever this occurs.

---

## Format, Converter & Damaged-File Limits

- **Damaged PDF recovery.** Opening a corrupt PDF does not guarantee visible content. Across 260 damaged files that only RuPDF opened (`v0.1.0-beta.4`), `110` (`42%`) rendered blank pages while emitting an explicit warning. Pass `--strict-warnings` in automated pipelines so degraded recoveries fail with exit code `3`.
- **Office, e-book, and PDF-writing fixes in `v0.1.0-beta.5`.** Version `v0.1.0-beta.5` resolves the major converter faults found in the `beta.4` audit. It restores bold and italic styles for common fonts (`V-02`), speeds up PDF writing ~200&times; (`V-03`), trims styled empty ODS cells (`V-07`), and paginates wide spreadsheets (`V-08`). It also adds slide charts, footers, and numbers (`V-10`), resolves HWPX root paths (`V-14`), protects `clean -S` CFF subsetting (`V-17`), and fixes hyphenated paragraph tags (`V-20`). Legacy Windows EMF/WMF metafiles inside Office documents and exact Word/ODT page-break matching against LibreOffice remain partial.
- **DjVu support (`V-01`).** Version `v0.1.0-beta.5` replaces the wrong probability table used earlier with the authentic 251-entry DjVu v3 ZP-coder. CI verifies `IW44` color photos, `TXTz` text layers, and multi-page `DIRM` files directly against `DjVuLibre`. Bi-level **`JB2` (`Sjbz`) scanned DjVu pages remain unsupported** and return an explicit error.
- **EPS PostScript subset.** In `v0.1.0-beta.4`, RuPDF matched Ghostscript on `63 / 63` older EPS files and `96 / 120` fresh EPS files (`15` refused, `9` differed). Version `v0.1.0-beta.5` fixes Ghostscript `eps2write` boolean stack handling (`V-16`). Encrypted `eexec` Type 1 fonts and unsupported operators refuse cleanly while naming the operator.
- **AVIF images (`V-16`).** AVIF files are probed for ISOBMFF metadata, while compressed AV1 pixel decoding is not implemented yet. Starting in `v0.1.0-beta.5`, decoding returns an explicit `Unsupported` error rather than silently producing a blank page.
- **Line-end dehyphenation (`V-19`).** By default, text extraction joins line-end hyphenated words for cleaner reading and search (`95.47%` paper word recall in `beta.4`). Starting in `v0.1.0-beta.5`, RuPDF preserves hyphens for compounds that also appear hyphenated mid-line, and `draw`, `convert`, and `grep` accept `--keep-hyphens` to keep all line-end hyphens intact.
- **`aes-256-gcm` interoperability.** AES-256-GCM (ISO/TS 32003) is a newer PDF 2.0 extension that `qpdf`, PDFium, and MuPDF cannot open yet. Use `-E aes-256` whenever broad viewer compatibility matters.

---

## Resource Limits & Pathological Files

- **Form XObject caps and plots inside papers.** Both flat and nested Form XObject limits default to `1,000,000` (with `10,000,000` display events and `5,000,000` page characters). Large 100,000-point plots inside LaTeX and Typst papers therefore render cleanly. Repeated-ancestor exponential recursion stays capped at `4,096` so 3 KB nested bombs stop in milliseconds. `--max-form-expansions <N>` adjusts both flat and nested limits and scales the event budget.
- **Extreme vector and transparency stress files (`U-12`).** Version `v0.1.0-beta.4` refused a synthetic 2-million crossing-line page cleanly, though after `74 s`. Version `v0.1.0-beta.5` tightens pre-rasterizer stroke budgets so crossing-line floods abort quickly. Always pass `--timeout <secs>` (or wire `CancelToken`) when serving untrusted uploads.
- **Font subsetting (`clean -S`, `V-17`).** Version `v0.1.0-beta.5` replaces empty strings in subsetted CFF String INDEX tables with unique placeholders, fixing missing Turkish and custom-SID letters seen on `261808.pdf`. CI verifies `0.0000%` pixel diff on both `mutool` and `pdftoppm`.

---

## Packaging, Signing & Untested Surfaces

- **Unsigned Windows binaries (`U-11`).** Windows `.exe` and `.msi` packages embed Win32 `VERSIONINFO` metadata and release dates, but they are not Authenticode-signed during the beta cycle. Windows SmartScreen may show a warning before running downloaded binaries. Verify every file against `SHA256SUMS.txt` on the release page.
- **Package registries not live yet.** Crates.io (`rupdf`, `ruoffice`), PyPI (`pyrupdf`), npm (`@rupdf/wasm`), NuGet (`RuPDF`), and Maven Central packages are distributed via [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) and Git tags during beta. Do **not** install `rupdf` from PyPI, as that name belongs to an unrelated project.
- **Platforms and features not covered by the independent audit.** The 31 December 2026 `beta.4` audit measured x86_64 Linux (Ubuntu 26.04/WSL) and Windows binaries. Macs, phones, ARM computers, the desktop viewer, RAR/7z comics, old `.prc` files, and standalone JPEG XR/JBIG2 were outside that audit's scope. OCR, WTPDF, PDF/X, `chunks`/`hocr`/`alto`, table-export accuracy benchmarks, and screen-reader/PAC testing were also untested.

---

## Files RuPDF Writes to Disk

RuPDF runs fully offline and writes only to output paths you explicitly specify (`-o`, `--diff-dir`, `--index`), with two documented exceptions:

| Surface | Path Written | Behavior & Control |
|---|---|---|
| **Java standalone JAR (`rupdf-java`)** | `<java.io.tmpdir>/rupdf-native/<version>-<sha16>/<libname>` | On first load, extracts the matching bundled JNI library (for example `%TEMP%\rupdf-native\...` on Windows) and verifies size and SHA-256 on subsequent runs. Reuses the same cached file across runs so temp libraries do not accumulate. Override with `-Drupdf.library.path=<dir>` to load a pre-installed shared library without extracting. |
| **System font index (opt-in only)** | Path set in `RUPDF_FONT_CACHE_PATH` | RuPDF writes **nothing** to your home folder by default. Set `RUPDF_FONT_CACHE_PATH=<file>` only if you explicitly want to persist discovered host font metadata between runs. |

See [Troubleshooting](../guides/troubleshooting.md) for concrete fixes when you encounter any of these boundaries.
