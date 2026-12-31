# Known Limits & Beta Boundaries

RuPDF is currently in **public beta (`0.1.x`)**. It is ready for evaluation, rendering, text and table extraction, format conversion, and workflows where outputs are verified. It is **not** yet recommended as the sole tool for legally binding archival certification without external validation.

This page collects every known limit, untested surface, and disk-write behavior in one place so you can judge fit accurately before adopting RuPDF.

---

## Archival Compliance (`PDF/A` & `PDF/UA`)

- **Built-in checks are not a legal substitute for `veraPDF`.** In the 30 December 2026 audit (`v0.1.0-beta.3`), RuPDF caught `1,026 / 1,333` (`77%`) faulty PDF/A files (`47 / 832` = `6%` false alarms). It also caught `77 / 156` PDF/UA-1 and `42 / 84` PDF/UA-2 faults. All `10 / 10` converted and visibly signed files passed `veraPDF`. Among 120 converted PDF/A-2b files, however, `15 / 85` files reported as done still failed `veraPDF`. Version `v0.1.0-beta.4` adds those seven missing validator checks, repairs glyph widths and canonical XMP metadata during conversion, and covers top missed PDF/A and PDF/UA rules (`U-03`, `U-09`). For legally binding archival compliance, continue running external [`veraPDF`](https://verapdf.org/) alongside RuPDF.
- **Public API stability.** Rust crate APIs (`rupdf`, `ruoffice`) and binding surfaces may still see minor breaking adjustments prior to `1.0.0`.

---

## Redaction Boundaries

Version `v0.1.0-beta.4` closes the attachment and PDF Name gaps identified in the `beta.3` audit (`U-04`, `U-06`). Passing `--scrub-attachments` now removes every embedded attachment (text, Word/Office, zip, gzip, PDF, and image files). Omitting `--scrub-attachments` keeps uninspected attachments, prints a warning naming `rupdf attach --remove <name>`, and exits with code `3`.

Redaction also scrubs signature `/Reason`, article `/Title`, `/URI /Base`, `/Collection` fields, wide letter spacing, and soft hyphens (`U+00AD`). Post-save verification scans every string, every non-standard PDF Name across dictionaries, arrays, and content streams, decoded indirect streams, and raw image streams before exiting `0`.

Two structural limits still apply:

- **Text drawn as vector outlines.** If a PDF converts characters into raw Bezier paths rather than glyph operators, string or regex redaction cannot locate those shapes. Redact those regions with `--rect <page:x0,y0,x1,y1>` or rasterize the page first.
- **Shared raster image XObjects.** When a single image XObject is placed on multiple pages, scrubbing pixels inside it affects every page referencing that image. RuPDF emits an explicit warning whenever this occurs.

---

## Format & Damaged-File Limits

- **Damaged PDF recovery.** Opening a corrupt PDF does not guarantee visible content. Across 260 damaged files that only RuPDF opened (`v0.1.0-beta.3`), `101` (`39%`) rendered blank pages while emitting an explicit warning. Pass `--strict-warnings` in automated pipelines so degraded recoveries fail with exit code `3`.
- **EPS PostScript subset.** `DocumentFormat::Eps` implements a bounded pure-Rust PostScript graphics subset. In `v0.1.0-beta.3`, RuPDF opened `100 / 120` fresh EPS files (`86` matched Ghostscript). Nine GIMP planar `colorimage` files drew as black squares, and two `xfig` files shifted or dropped labels and circles (`U-02`). Version `v0.1.0-beta.4` fixes filtered planar `ASCII85Decode` + `RunLengthDecode` `colorimage` decoding, refuses unrecognized image filter procedures instead of drawing black squares, stores construction-time device/page coordinates for `moveto`/`rlineto`/`arc`/`show`, and adds `cvrs`. Files relying on encrypted `eexec` Type 1 fonts or unsupported operators refuse cleanly while naming the operator.
- **AVIF images.** AVIF files are recognized and probed for ISOBMFF metadata, but compressed AV1 pixel decoding is not implemented yet. Decoding returns `Unsupported` and emits a CLI warning.
- **DjVu bitonal layers.** `Sjbz` JB2 bitonal layers in DjVu files return `Unsupported`.
- **`aes-256-gcm` interoperability.** AES-256-GCM (ISO/TS 32003) is a newer PDF 2.0 extension that many third-party viewers cannot open yet. Use the default `aes-256` (`-E aes-256`) whenever broad viewer compatibility matters.

---

## Resource Limits & Pathological Files

- **Form XObject caps and plots inside papers (`U-01`).** In `v0.1.0-beta.3`, standalone 100,000-point plots succeeded, but plots inside LaTeX or Typst papers hit the `4,096` nested Form XObject limit. Version `v0.1.0-beta.4` raises both flat and nested Form XObject defaults to `1,000,000`, display events to `10,000,000`, and per-page characters to `5,000,000`. Repeated-ancestor exponential recursion remains capped at `4,096` so 3 KB nested bombs still stop in milliseconds. `--max-form-expansions <N>` adjusts both flat and nested limits and scales the event budget.
- **Extreme vector and transparency stress files (`U-12`).** Version `v0.1.0-beta.3` reduced 10,000 empty transparency layers from `16 s` to `2 s`, while a synthetic page with 2 million full-page crossing lines still exceeded `100 s`. Version `v0.1.0-beta.4` adds consecutive identical-path deduplication and cumulative coverage and segment budgets so crossing-line floods abort cleanly. Always pass `--timeout <secs>` (or wire `CancelToken`) when serving untrusted uploads.
- **Font subsetting edge cases (`U-14`).** `clean -S` re-subsets embedded fonts. In `v0.1.0-beta.3`, `clean -S` changed copied text on 2 of 567 audited files. Version `v0.1.0-beta.4` preserves `/ToUnicode`, `/Encoding`, `/Differences`, and `/CIDToGIDMap` mappings and skips subsetting any font whose Unicode mapping cannot be kept intact.

---

## Packaging, Signing & Untested Surfaces

- **Unsigned Windows binaries (`U-11`).** Windows `.exe` and `.msi` packages embed Win32 `VERSIONINFO` metadata and release dates, but they are not Authenticode-signed during the beta cycle. Windows SmartScreen may show a warning before running downloaded binaries. Verify every file against `SHA256SUMS.txt` on the release page.
- **Package registries not live yet.** Crates.io (`rupdf`, `ruoffice`), PyPI (`pyrupdf`), npm (`@rupdf/wasm`), NuGet (`RuPDF`), and Maven Central packages are distributed via [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) and Git tags during beta. Do **not** install `rupdf` from PyPI, as that name belongs to an unrelated project.
- **Platforms and features not covered by the independent audit.** The 30 December 2026 `beta.3` audit measured x86_64 Linux (Ubuntu 26.04/WSL) and Windows binaries on predominantly English documents. Macs, phones, ARM computers, the desktop viewer, RTL/CJK text groups, OCR, XFA, PDF/X, templates, document comparison, Rust examples, and cold Windows first runs were outside that audit's scope.

---

## Files RuPDF Writes to Disk

RuPDF runs fully offline and writes only to output paths you explicitly specify (`-o`, `--diff-dir`, `--index`), with two documented exceptions:

| Surface | Path Written | Behavior & Control |
|---|---|---|
| **Java standalone JAR (`rupdf-java`)** | `<java.io.tmpdir>/rupdf-native/<version>-<sha16>/<libname>` | On first load, extracts the matching bundled JNI library (for example `%TEMP%\rupdf-native\...` on Windows) and verifies size and SHA-256 on subsequent runs. Reuses the same cached file across runs so temp libraries do not accumulate. Override with `-Drupdf.library.path=<dir>` to load a pre-installed shared library without extracting. |
| **System font index (opt-in only)** | Path set in `RUPDF_FONT_CACHE_PATH` | Starting in `v0.1.0-beta.3`, RuPDF writes **nothing** to your home folder by default. Set `RUPDF_FONT_CACHE_PATH=<file>` only if you explicitly want to persist discovered host font metadata between runs. |

See [Troubleshooting](../guides/troubleshooting.md) for concrete fixes when you encounter any of these boundaries.
