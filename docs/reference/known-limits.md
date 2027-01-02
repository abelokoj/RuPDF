# Known Limits & Beta Boundaries

RuPDF is currently in **public beta (`0.1.x`)**. It is ready for evaluation, PDF rendering, text and table extraction, verified redaction, and document conversion where outputs are checked. PDF/A and PDF/UA writing remain in active beta and are **not** yet recommended as the sole tool for legally binding archival or accessibility certification without external validation.

This page collects every known limit, untested surface, and disk-write behavior in one place so you can judge fit accurately before adopting RuPDF.

---

## Archival & Accessibility Compliance (`PDF/A` & `PDF/UA`)

- **Built-in checks are not a legal substitute for `veraPDF`.** In the 1 January 2027 audit (`v0.1.0-beta.5`), RuPDF caught `143 / 156` (`92%`, `0` FP) PDF/UA-1 and `76 / 84` (`90%`, `0` FP) PDF/UA-2 faults. It also caught `1,168 / 1,333` (`88%`) PDF/A faults (`50 / 832` = `6%` FP). Version `v0.1.0-beta.6` adds PDF/UA-2 Private Use Area (`8.4.3`) and ISO 32005 Table 5 containment checks to the built-in validator.
- **PDF/A and PDF/UA writing are beta and evolving.** In the 1 January 2027 audit (`v0.1.0-beta.5`), small-page PDF/UA writing passed `36 / 37` old elements and `55 / 62` unseen elements (`53 / 62` UA-2), while `23 / 33` edit operations preserved PDF/UA-1 validity. Real documents lagged in `beta.5` (`13 / 158` plain, `57 / 158` with `-O` title/lang, `83` invalid exit-`0` writes, and `10%` invalid PDF/A "done" files). Version `v0.1.0-beta.6` enforces full post-write conformance checks (`W-02`), adds `--title`/`--lang` and heading/table/slide repairs (`W-03`–`W-06`), upgrades `pdfua --level 2` (`W-10`), and hardens PDF/A conversion (`W-08`). For legally binding archival or accessibility certification, always validate output with external [`veraPDF`](https://verapdf.org/) (plus a real screen reader or PAC for PDF/UA).
- **`rupdf tag --auto` and `rupdf pdfua` require human review.** Automated tagging cannot know the meaning of photographs or complex diagrams. `tag --auto` and `pdfua` never invent `"Figure"` alt text (`V-05`) and mark most decorative lines and borders as `/Artifact`. In `v0.1.0-beta.6`, pages with more than 20 fragmented drawings group into one figure, `--force` keeps existing author `/Alt` descriptions (`W-07`), and Office converters only accept real author descriptions (never internal names like `"Image1"`, `W-04`). Remaining open auto-tagger limits include high false-heading rates (`2,897` vs `377` author headings in 60 files) and unembedded fonts on existing PDFs.
- **Public API stability.** Rust crate APIs (`rupdf`, `ruoffice`) and binding surfaces may still see minor breaking adjustments prior to `1.0.0`.

---

## Redaction Boundaries

In the 1 January 2027 audit (`v0.1.0-beta.5`), RuPDF leaked **zero** secrets across 63 redaction tests (`54` clean, `9` safely refused or zero-match). Passing `--scrub-attachments` removes every embedded attachment (text, Word/Office, zip, gzip, PDF, and image files). Omitting `--scrub-attachments` keeps uninspected attachments, prints `rupdf attach --remove <name>`, and returns exit code `3`.

Post-save verification scans every string, every non-standard PDF Name across dictionaries, arrays, and content streams, decoded indirect streams, and raw image streams. If any redacted term survives verification, the CLI deletes the output file and fails with **exit code `1`** (refused).

Two structural limits still apply:

- **Text drawn as vector outlines.** If a PDF converts characters into raw Bezier paths rather than glyph operators, string or regex redaction cannot locate those shapes. Redact those regions with `--rect <page:x0,y0,x1,y1>` or rasterize the page first.
- **Shared raster image XObjects.** When a single image XObject is placed on multiple pages, scrubbing pixels inside it affects every page referencing that image. RuPDF emits an explicit warning whenever this occurs.

---

## Format, Converter & Damaged-File Limits

- **Damaged PDF recovery.** Opening a corrupt PDF does not guarantee visible content. Across 260 damaged files that only RuPDF opened (`v0.1.0-beta.5`), `116` (`45%`) rendered blank pages while emitting an explicit warning. Pass `--strict-warnings` in automated pipelines so degraded recoveries fail with exit code `3`.
- **Office, e-book, and PDF-writing status (`beta.5` & `beta.6`).** In the 1 January 2027 audit (`v0.1.0-beta.5`), 13 of 20 prior findings were fixed and 6 were improved. One finding (`V-15`, old fonts converted to drawings on 9 of 69 PDF-to-PDF rewrites) stayed open. Version `v0.1.0-beta.6` fixes multi-chapter EPUB/CHM slowdowns (`W-01`, `W-13`), styled-empty Excel page bloat and numeric mid-word breaks (`W-05`), ODP text clipping (`W-09`), HTML-to-EPUB/DOCX lost titles (`W-11`), and HWPX field memos (`W-14`). Remaining partial areas include exact Word/ODT page-count matching against LibreOffice, some ODP template/chart text, legacy EMF/WMF metafiles, and `V-15` legacy fonts.
- **DjVu support (`V-01`).** `IW44` color/grayscale photos, `TXTz` hidden text, and multi-page `DIRM` files matched `DjVuLibre` with `0.0` diff in the 1 January 2027 audit. Bi-level **`JB2` (`Sjbz`) scanned DjVu pages remain unsupported** and return an explicit error.
- **EPS PostScript subset.** In the 1 January 2027 audit (`v0.1.0-beta.5`), RuPDF matched Ghostscript on `63 / 63` older EPS files and `96 / 120` fresh EPS files (`13` refused cleanly, `7` differed, `4` differed in size). Encrypted `eexec` Type 1 fonts and unsupported operators refuse cleanly while naming the operator.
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
- **Platforms and features not covered by the independent audit.** The 1 January 2027 `beta.5` audit measured x86_64 Linux (Ubuntu 26.04/WSL) and Windows binaries. Macs, phones, ARM computers, the desktop viewer (its README visual is an illustrative SVG diagram), RAR/7z comics, old `.prc` files, and standalone JPEG XR/JBIG2 were outside that audit's scope. OCR, WTPDF, PDF/X, `chunks`/`hocr`/`alto`, table-export accuracy benchmarks, and real screen-reader/PAC testing were also untested.

---

## Files RuPDF Writes to Disk

RuPDF runs fully offline and writes only to output paths you explicitly specify (`-o`, `--diff-dir`, `--index`), with two documented exceptions:

| Surface | Path Written | Behavior & Control |
|---|---|---|
| **Java standalone JAR (`rupdf-java`)** | `<java.io.tmpdir>/rupdf-native/<version>-<sha16>/<libname>` | On first load, extracts the matching bundled JNI library (for example `%TEMP%\rupdf-native\...` on Windows) and verifies size and SHA-256 on subsequent runs. Reuses the same cached file across runs so temp libraries do not accumulate. Override with `-Drupdf.library.path=<dir>` to load a pre-installed shared library without extracting. |
| **System font index (opt-in only)** | Path set in `RUPDF_FONT_CACHE_PATH` | RuPDF writes **nothing** to your home folder by default. Set `RUPDF_FONT_CACHE_PATH=<file>` only if you explicitly want to persist discovered host font metadata between runs. |

See [Troubleshooting](../guides/troubleshooting.md) for concrete fixes when you encounter any of these boundaries.
