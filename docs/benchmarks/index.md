# Benchmarks & Verification

RuPDF reports two distinct sets of measurements so you can evaluate real-world behavior without cold-start distortion or corpus overfitting:

1. **[Independent Audit Benchmarks (30 December 2026, `v0.1.0-beta.3`)](#independent-audit-benchmarks-30-december-2026).** Measured on the published `v0.1.0-beta.3` binaries (`ebd303e`) across **1,509 real PDFs** (including **226 unseen government PDFs**, 7,211 pages). Speed and stress tests covered **80 mixed files**, **22 long books**, **4,400 newly damaged files**, and **16 hostile files**. The audit also tested **254 web text files**, **15 papers**, **102 redaction places**, **18 signature checks**, **120 fresh EPS files**, **120 PDF/A conversions**, and the full `veraPDF` corpus.
2. **[Continuous CI Regression Gates](#continuous-ci-regression-gates).** Automated checks run on every push to `main`. They cover the 1,017-PDF 72-DPI page-1 wild-corpus gate, full public `veraPDF` accuracy ratchet, real-PDF `ci-bench` guards, 53-file SHA-256 parity, `qpdf`, `pdfsig`, `veraPDF 2b` visible-signature checks, fuzz-smoke, soak, and consumer smoke tests.

!!! info "Benchmark Freshness & Separation of `v0.1.0-beta.4` Changes"
    Every measured table below reports the published **`v0.1.0-beta.3`** release tested in the fourth independent audit on 30 December 2026 (side by side with `v0.1.0-beta.2` on the same machine). New speed and accuracy upgrades implemented in **`v0.1.0-beta.4`** are separated clearly in [What `v0.1.0-beta.4` Changes](#what-v010-beta4-changes-pending-independent-re-audit) and are not claimed as independently audited timings yet. See [Known Limits](../reference/known-limits.md) for platforms and features outside the audit's scope.

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 / 2,252</span>
    <span class="rupdf-stat-label"><strong><code>beta.3</code> visual accuracy:</strong> <code>0</code> standalone outlier page checks across 1,509 real PDFs (including <code>0 / 355</code> on 226 unseen GovDocs1 files, tied #1 with Xpdf).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">19.1 s &middot; 2.63 s</span>
    <span class="rupdf-stat-label"><strong><code>beta.3</code> books &amp; threads:</strong> <code>19.1 s</code> / <code>14.5 s</code> on known/new books (vs <code>21.8 s</code> / <code>22.4 s</code> MuPDF) and <code>2.63 s</code> on 8 threads vs MuPDF CLI <code>8.89 s</code>.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 / 4,400</span>
    <span class="rupdf-stat-label"><strong><code>beta.3</code> stability:</strong> <code>0</code> crashes and <code>0</code> hangs across 4,400 newly damaged PDFs (<code>3,835</code> opened, <code>565</code> refused, hayro crashed on <code>805</code>).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">1,026 / 1,333</span>
    <span class="rupdf-stat-label"><strong><code>beta.3</code> PDF/A &amp; signing:</strong> <code>77%</code> full <code>veraPDF</code> PDF/A recall (<code>6%</code> FP), <code>10/10</code> converted and visibly signed files passing <code>veraPDF</code>, and <code>18/18</code> signature checks.</span>
  </div>
</div>

---

## Independent Audit Benchmarks (30 December 2026)

**Test environment:** Published RuPDF `v0.1.0-beta.3` release binaries (`ebd303e`, `#![forbid(unsafe_code)]`) run side by side with `v0.1.0-beta.2` on an AMD Ryzen 7 6800H running Ubuntu 26.04 under WSL. All tools ran at `150 DPI` uncompressed with one thread unless noted. Speed tables report the best of six runs across two rounds for RuPDF, MuPDF, PDFium, and hayro (best of three runs for Poppler and Xpdf) with tools interleaved in random order.

**Versions compared:** Raster comparisons ran [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7), [PDFium 162.0.8230](https://github.com/bblanchon/pdfium-binaries), Poppler `26.01.0`, Xpdf `4.06`, and hayro `0.10`. Text, redaction, rewrite, signing, EPS, and conformance checks added PyMuPDF, pypdf, PDFBox, `pdf_oxide`, `pdfminer`, `pdf-extract`, Ghostscript, `qpdf`, `pyHanko`, and `veraPDF`.

### 1. Rendering Speed, Start-Up, Text Speed & Memory (`v0.1.0-beta.3`)

Two real-world scenarios produce different rankings, so both are reported side by side:

- **One start per file (start-up included):** Represents shell scripts and short-lived CLI invocations.
- **Process kept running (work only):** Subtracts per-process start-up and font lookup, representing a long-running server or desktop app.

#### One Start per File (Start-Up Included, Lower Is Better)

| Engine | 40 Mixed (Known) | 40 Mixed (New) | 12 Books (Known) | 10 Books (New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.3`** | `9.8 s` | `9.4 s` | `19.1 s` | `14.5 s` |
| RuPDF `beta.2` | **`9.5 s`** | **`8.7 s`** | **`18.8 s`** | **`14.3 s`** |
| MuPDF `1.28.7` | `10.1 s` | `10.2 s` | `21.8 s` | `22.4 s` |
| PDFium `162.0` | `11.4 s` | `10.2 s` | `22.8 s` | `19.6 s` |
| hayro `0.10` | `11.9 s` | `10.5 s` | `32.8 s` | `26.1 s` |
| Poppler (3 runs) | `19.2 s` | `18.0 s` | — | — |
| Xpdf (3 runs) | `18.3 s` | `15.0 s` | — | — |

#### Process Kept Running (Work Only, Lower Is Better)

| Engine | 40 Mixed (Known) | 40 Mixed (New) | 12 Books (Known) | 10 Books (New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.3`** | `9.3 s` | `8.5 s` | `18.9 s` | **`14.2 s`** |
| RuPDF `beta.2` | `9.3 s` | `8.4 s` | **`18.7 s`** | **`14.2 s`** |
| MuPDF `1.28.7` | `9.9 s` | `10.0 s` | `21.7 s` | `22.3 s` |
| PDFium `162.0` | **`8.9 s`** | **`7.7 s`** | `22.3 s` | `18.9 s` |
| hayro `0.10` | `11.8 s` | `10.3 s` | `32.7 s` | `26.0 s` |
| Poppler (3 runs) | `17.5 s` | `16.3 s` | — | — |
| Xpdf (3 runs) | `16.9 s` | `13.7 s` | — | — |

Because totals can be shaped by a few heavy files, file-by-file median ratios (95% range) show typical standing. Below `1.00` means RuPDF `beta.3` is faster:

| RuPDF `beta.3` Against | 40 Known | 40 New | 12 Known Books | 10 New Books |
|---|---:|---:|---:|---:|
| RuPDF `beta.2` | `1.03` (`0.99–1.07`) | `1.08` (`1.03–1.13`) | `1.01` (`0.99–1.03`) | `1.01` (`0.98–1.03`) |
| MuPDF `1.28.7` | `1.05` (`0.94–1.17`) | `1.01` (`0.86–1.17`) | `1.03` (`0.85–1.20`) | `0.86` (`0.50–1.24`) |
| PDFium `162.0` | **`0.77`** (`0.69–0.86`) | **`0.83`** (`0.75–0.93`) | **`0.80`** (`0.71–0.89`) | **`0.74`** (`0.66–0.83`) |
| hayro `0.10` | **`0.72`** (`0.63–0.85`) | **`0.79`** (`0.69–0.91`) | **`0.55`** (`0.43–0.70`) | **`0.55`** (`0.47–0.63`) |
| Poppler | **`0.50`** (`0.45–0.56`) | **`0.51`** (`0.47–0.57`) | — | — |
| Xpdf | **`0.51`** (`0.46–0.57`) | **`0.57`** (`0.52–0.63`) | — | — |

*(On mixed files, RuPDF, MuPDF, and PDFium are broadly level, with PDFium `5` to `10%` faster when kept running and MuPDF faster on more individual files while RuPDF gains back time on heavy files. On books, RuPDF has the lowest total, beats PDFium on 20 of 22 books, and ties MuPDF file by file. The `8%` difference between `beta.3` and `beta.2` on the 40 new files came from repeated per-start system font lookups (`U-07`), addressed in `v0.1.0-beta.4`.)*

#### Threads, Start-Up, Text Speed & Memory (`v0.1.0-beta.3`, Lower Is Better)

| Engine | 300 Pages (1T / 8T) | Start (Blank / Std Font) | Text (40 Known / 40 New) | Typical / Peak RAM (Known, New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.3`** | **`7.15 s`** / **`2.63 s`** | `6 ms` / `9.5 ms` | `2.39 s` / `2.86 s` | `32` / `76 MB`, `31` / `164 MB` |
| RuPDF `beta.2` | `7.21 s` / `2.88 s` | `6 ms` / `10 ms` | `2.14 s` / `2.15 s` | `29` / `70 MB`, `30` / `158 MB` |
| MuPDF `1.28.7` | `10.2 s` / `8.89 s` *(CLI)* | `5 ms` / `13 ms` | `2.19 s` / **`1.80 s`** | `24` / `48 MB`, `23` / `84 MB` |
| PDFium `162.0` | Single-threaded | **`3 ms`** / `87 ms` | `4.06 s` / `3.73 s` | `24` / `34 MB`, `24` / `29 MB` |
| Poppler | — | `19 ms` / `42 ms` | `2.20 s` / `1.81 s` | `35` / `54 MB`, `35` / `45 MB` |
| Xpdf | — | `33 ms` / `33 ms` | `2.55 s` *(1 fail)* / `2.37 s` | **`20` / `32 MB`**, `20` / `39 MB` |
| hayro `0.10` | — | `3 ms` / **`4 ms`** | — | `30` / `49 MB`, `31` / `43 MB` |

!!! note "Honest Notes on Parallelism, Font Queries (`U-07`) & Scans (`U-08`)"
    The 8-thread benchmark compares the **MuPDF command-line tool (`mutool`)** against `rupdf draw`. An application calling the MuPDF C library directly can dispatch pages across threads using independent `fz_context` handles. Separately, `beta.3` cut cold first-run delays to `0.4` to `0.6 s` on Linux (`0.24 s` on Windows) and stopped writing to `$HOME`. However, it still queried OS fonts (`~62 ms`/file) during `draw -F txt`, causing the `2.86 s` text slowdown (`U-07`). The audit also discovered that `beta.2`'s packed 1-bit scan fast path was never connected to `PdfImage` (`U-08`), explaining why large monochrome scans (`689573.pdf`, `272545.pdf`) took 2 to 4&times; longer than hayro. Both `U-07` and `U-08` are fixed in `v0.1.0-beta.4`.

#### Order-of-Magnitude Comparison Against Ghostscript, pdf.js & PDFBox (`beta.1`, 28 Dec Audit)

Not re-timed on 30 December. Included for reference against interpreter, browser-JS, and JVM engines on the 24-file work-only subset:

| Engine | 24-File Total (Work Only) | Per-File Ratio (RuPDF / Engine) | Typical RAM | Peak RAM |
|---|---:|---:|---:|---:|
| **RuPDF `beta.1`** | **`7.4 s`** | `1.00x` | **`32 MB`** | **`76 MB`** |
| Ghostscript `10.08.0` | `19.6 s` | **`0.33x`** (~3.0&times; faster) | `39 MB` | `79 MB` |
| pdf.js `6.5.438` | `33.2 s` | **`0.18x`** (~5.6&times; faster) | `514 MB` | `603 MB` |
| PDFBox `3.0.8` | `44.7 s` | **`0.14x`** (~7.1&times; faster) | `247 MB` | `332 MB` |

---

### 2. Visual Rendering Accuracy & Printing Colors (`v0.1.0-beta.3`)

A page check counts against an engine **only when all other compared engines agree with each other and that engine stands alone** (lower is better). The 226 new government files are the fairest column because nobody working on RuPDF had seen them:

| Engine | 226 Unseen GovDocs1 Files | 711 Manuals & Package Docs | 572 Web & Gov Files |
|---|---:|---:|---:|
| **RuPDF `beta.3`** | **`0 / 355` (`0.00%`)** | **`0 / 945` (`0.00%`)** | **`0 / 952` (`0.00%`)** |
| Xpdf `4.06` | `0 / 360` (`0.00%`) | `0 / 947` (`0.00%`) | `0 / 956` (`0.00%`) |
| PDFium `162.0` | `1 / 366` (`0.27%`) | `0 / 961` (`0.00%`) | `2 / 967` (`0.21%`) |
| hayro `0.10` | `4 / 359` (`1.11%`) | `0 / 945` (`0.00%`) | `2 / 957` (`0.21%`) |
| MuPDF `1.28.7` | `4 / 364` (`1.10%`) | `16 / 974` (`1.64%`) | `4 / 965` (`0.41%`) |
| RuPDF `beta.2` | `1 / 355` (`0.28%`) | `15 / 945` (`1.59%`) | `4 / 952` (`0.42%`) |
| Poppler `26.01.0` | `34 / 393` (`8.65%`) | `3 / 953` (`0.31%`) | `15 / 973` (`1.54%`) |

*(Across 1,509 real PDFs compared between `beta.2` and `beta.3`, zero files regressed, and all 37 changed page checks moved closer to consensus. "`0`" means RuPDF was never the sole outlier, not that every pixel on every page is perfect.)*

**Printing colors (500 CMYK patches, average CIE76 color difference against the median of MuPDF, PDFium, and Poppler, lower is better):**

| Engine | MuPDF `1.28.7` | PDFium `162.0` | **RuPDF `beta.3`** | Poppler `26.01.0` | RuPDF `beta.2` |
|---|---:|---:|---:|---:|---:|
| **500-patch avg CIE76** | **`0.2`** | `0.7` | **`2.8`** | `5.0` | `5.8` |

*(The `beta.3` 16-corner model cut light-tint error from `7.4` to `1.8` and eliminated all 15 `beta.2` visual outliers, while averaging `2.8` CIE76 across the full 500-patch audit grid. Earlier docs cited `< 2.0` from an internal 19-patch check, which has been corrected here. Version `v0.1.0-beta.4` replaces the 16-corner model with a calibrated 4D tetrahedral-interpolated coated-paper CMYK LUT targeting `< 1.0` CIE76 across 500 patches.)*

---

### 3. Text Extraction Accuracy (`v0.1.0-beta.3`, Higher Is Better)

| Engine | 254 Web Files (Words) | 254 Web Files (With Order) | 15 Papers (Words) | 15 Papers (With Order) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.3`** | **`97.98%`** | `93.58%` *(`95.86%` `--order stream`)* | `94.35%` | `93.75%` |
| RuPDF `beta.2` | `97.98%` | `92.02%` | `94.35%` | `94.46%` |
| PDFium `162.0` | `97.85%` | **`98.22%`** | `94.28%` | `98.06%` |
| pypdf | `97.38%` | `98.11%` | `86.81%` *(1 fail)* | `89.13%` |
| Poppler | `97.14%` | `89.62%` | `94.75%` | `93.72%` |
| PDFBox | `97.14%` | `97.97%` | `95.31%` | `98.17%` |
| MuPDF `1.28.7` | `97.11%` | `97.93%` | `94.13%` | **`98.17%`** |
| Xpdf | `96.78%` | `89.60%` | **`95.71%`** | `95.60%` |
| `pdf_oxide` | `96.69%` | `91.56%` | `89.45%` *(1 fail)* | `88.28%` |
| `pdfminer` | `96.03%` | `88.92%` | `81.08%` *(2 fail)* | `74.81%` |
| `pdf-extract` | `93.00%` *(4 fail)* | `94.90%` | `88.18%` *(1 fail)* | `89.26%` |

*(The 254 web files guided earlier text fixes, so RuPDF's word lead may not hold equally on unseen web sets. Version `v0.1.0-beta.4` refines multi-column vs. stream selection, same-baseline span merging, and hyphenated line-wrap joining to close the reading-order gap (`U-10`).)*

---

### 4. Hostile & Damaged Files (`v0.1.0-beta.3`)

**4,400 newly damaged real-world PDFs (30 December 2026):**

| Engine | Opened (Higher Is Better) | Refused Cleanly | Crashed (Lower Is Better) | Over 15 s (Lower Is Better) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.3`** | **`3,835` (`87%`)** | `565` | **`0`** | **`0`** |
| hayro `0.10` | `3,593` | `0` | `805` | `2` |
| MuPDF `1.28.7` | `2,632` | `1,767` | **`0`** | `1` |
| PDFium `162.0` | `2,529` | `1,869` | **`0`** | `2` |
| Poppler `26.01.0` | `2,406` | `1,984` | **`0`** | `10` |

!!! note "Honest Caveat on Damaged-File Recovery (`U-13`)"
    "Opened" does not guarantee visible content. Among 260 damaged files that only RuPDF `beta.3` opened, **101 (`39%`) rendered blank** while emitting a warning. Pass `--strict-warnings` in automated pipelines so degraded recoveries fail cleanly with exit code `3`.

**Adversarial stress files & plots (`beta.3` audit and `beta.4` fixes):**

- **10,000 empty transparent layers:** Reduced from `16 s` in `beta.2` to **`2 s`** in `beta.3`.
- **3 KB exponential nested Form bomb:** Refused cleanly in **`0.02 s`**.
- **Plots inside LaTeX and Typst papers (`U-01`):** In `beta.3`, standalone 5,000-point (`0.1 s`) and 100,000-point (`1.0 s` vs MuPDF `3.0 s`) matplotlib plots succeeded. The same plots placed inside LaTeX or Typst papers failed against the `4,096` nested cap. Version `v0.1.0-beta.4` raises nested Form limits to `1,000,000` (and events to `10,000,000`) while capping repeated-ancestor amplification at `4,096`.
- **2 million full-page crossing lines (`U-12`):** Exceeded `100 s` in both `beta.3` and MuPDF. Version `v0.1.0-beta.4` adds consecutive identical-path deduplication and cumulative coverage and segment budgets so crossing-line floods abort cleanly.

---

### 5. PDF/A, Redaction, Signatures, Saving, Barcodes & EPS (`v0.1.0-beta.3` Audit)

| Quality / Security Dimension | `v0.1.0-beta.3` Audit Result (30 Dec) | `v0.1.0-beta.4` Fixes & Notes |
|---|---|---|
| **PDF/A & PDF/UA (`veraPDF` corpus)** | **`1,026 / 1,333`** PDF/A (`77%`, `47 / 832` = `6%` FP). PDF/UA-1 **`77 / 156`** (`2` FP), PDF/UA-2 **`42 / 84`** (`1` FP). **`10 / 10`** converted and visibly signed passed `veraPDF`. | Among 120 real files converted to PDF/A-2b, `15 / 85` marked done still failed `veraPDF` (`U-03`). Version `beta.4` adds all 7 missing checks, repairs glyph widths and XMP metadata during conversion, and adds top missed PDF/A and PDF/UA rules (`U-09`). |
| **Redaction thoroughness (57 older + 45 new places)** | All 3 earlier silent leaks closed (`35 / 39` oldest removed, `2` refused, `2` known limits). On 45 new places: `33` removed, `7` refused, `5` non-standard PDF Names stayed with exit `0` (`U-06`). | Version `beta.4` removes all attachment types under `--scrub-attachments` (`U-04`), scans every non-standard PDF Name during post-save verification (`U-06`), and scrubs signature `/Reason`, article `/Title`, `/URI /Base`, `/Collection` fields, wide letter spacing, and soft hyphens. |
| **Signatures & Barcodes** | **`18 / 18`** signature checks matched expected output. **100%** barcode interoperability with MuPDF in both directions. | Same verified signing and barcode stack preserved in `beta.4`. |
| **Lossless rewrite (567 files, 6 modes)** | **`567 / 567`** readable, zero lost pages, smallest size **`88.9%`**. `clean -S` altered copied text on 2 files (`761573.pdf`, `227409.pdf`), general save on 1 (`safedocs-6445165.pdf`). | Version `beta.4` protects `/ToUnicode`, `/Encoding`, `/Differences`, and `/CIDToGIDMap` mappings under `clean -S` and skips subsetting fonts when exact text round-trip cannot be guaranteed (`U-14`). |
| **EPS reading (120 fresh files)** | **`100 / 120`** opened (up from `65`), **`86`** matched Ghostscript (up from `62`), `14` differed (9 GIMP black squares, 2 `xfig` shifted/lost text+circles, 1 rupee glyph, 2 logos). | Version `beta.4` fixes GIMP planar `ASCII85Decode` + `RunLengthDecode` `colorimage` decoding, refuses unsupported filter procedures cleanly, fixes PostScript construction-time CTM (`xfig`), and adds `cvrs` (`U-02`). |

---

## What `v0.1.0-beta.4` Changes (Pending Independent Re-Audit)

The following performance and accuracy changes are implemented in `v0.1.0-beta.4` and covered by unit tests and real-PDF CI guards, but have **not** been externally timed yet:

1. **Packed 1-bit scan fast path wired to `PdfImage` (`U-08`).** Implements `PdfImage::decode_packed_1bit` for CCITT, JBIG2, and raw/Flate 1-bit grayscale images and stencil masks, finally connecting the `u64::count_ones()` packed box-downsampler on real scanned PDFs.
2. **Direct 1:1 image blits & axis-aligned vector fast paths.** Bypasses bilinear/Mitchell resampling on axis-aligned 1:1 image blits and adds fast anti-aliased solid-rectangle and horizontal/vertical thin-rule paths with scratch-buffer reuse to speed up database reports and cut peak RAM.
3. **Zero-scan text speed & bundled font aliases (`U-07`).** Enables `skip_system_fonts` and `skip_images_and_clips` across all text, Markdown, JSON, grep, chunk, and intelligence commands. Common Office font names (`Arial`, `Times New Roman`, `Courier New`, `Calibri`, `Symbol`) map directly to bundled Base 35 fonts before touching OS font discovery.
4. **Dynamic work-stealing & banded single-page threading.** Replaces static page chunks with atomic work-stealing across threads and splits heavy single pages into parallel horizontal bands.
5. **Calibrated 4D coated-paper CMYK LUT & reading-order upgrades (`U-10`, `U-15`).** Replaces the 16-corner CMYK approximation with a 4D tetrahedral-interpolated coated-paper LUT targeting `< 1.0` average CIE76 across 500 patches, and refines multi-column reading order and hyphenated word joining.

---

## Continuous CI Regression Gates

Every push to `main` runs automated CI regression checks on Ubuntu Linux x86_64 GitHub Actions runners (`--release`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`):

### Gate A: 1,017-PDF Wild-Corpus Page-1 Regression Gate (72 DPI)

CI fetches **1,017 real-world PDFs** from five public open-source collections (`mozilla/pdf.js`, `qpdf/qpdf`, `veraPDF/veraPDF-corpus`, `py-pdf/sample-files`, `pdf-association/safedocs`). It compares `RuPDF`, `MuPDF 1.28.7`, and `PDFium 162.0` on **page 1 at 72 DPI** (`--max-bugs 0`, 15 s timeout, 4 workers).

!!! warning "Regression Gate, Not an Unseen Benchmark"
    RuPDF bugs discovered on these public test suites were fixed against them. This 1,017-PDF suite is therefore a **72-DPI page-1 regression gate** guarding against regressions, panics, and timeouts, **not** an out-of-sample accuracy benchmark.

| Upstream Suite | Total | `OK` | `ENGINE_VARIANCE` | `ALL_REJECT` | Visual Bugs | Text Bugs | Open Diffs | Page Diffs | Timeouts | Panics |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| [`pdf.js`](https://github.com/mozilla/pdf.js) | 450 | 231 | 215 | 4 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`qpdf`](https://github.com/qpdf/qpdf) | 250 | 201 | 31 | 18 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`veraPDF`](https://github.com/veraPDF/veraPDF-corpus) | 250 | 229 | 21 | 0 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`pypdf`](https://github.com/py-pdf/sample-files) | 41 | 27 | 13 | 1 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`SafeDocs`](https://github.com/pdf-association/safedocs) | 26 | 8 | 13 | 5 | **0** | **0** | **0** | **0** | **0** | **0** |
| **Total** | **1,017** | **696 (68.4%)** | **293 (28.8%)** | **28 (2.8%)** | **0** | **0** | **0** | **0** | **0** | **0** |

!!! info "Understanding `ALL_REJECT` (28 files) and `ENGINE_VARIANCE` (293 files)"
    - **`ALL_REJECT` (`28 / 1,017`)** is **not** a RuPDF failure. All three engines (`RuPDF`, `MuPDF 1.28.7`, and `PDFium 162.0`) unanimously rejected the file or reported `0` pages without crashing or hanging. These include password-protected fixtures run without a password, intentionally 0-page fixtures, and deliberately corrupt negative tests. Whenever MuPDF and PDFium open a file that RuPDF fails to open, the gate records an `OPEN_DIFF` failure (`0 / 1,017`).
    - **`ENGINE_VARIANCE` (`293 / 1,017`)** marks files where `MuPDF 1.28.7` and `PDFium 162.0` disagreed with each other (for example, unembedded-font substitution differences, hinting/anti-aliasing variations, or damaged-PDF recovery heuristics).

### Gate B: CI Microbenchmark & Real-PDF Fast-Path Guards (`rupdf-parity ci-bench`)

CI runs `rupdf-parity ci-bench` on small multi-page fixtures (150 DPI, 5 runs per cell, `--max-median-ratio 1.15`, `--max-single-ratio 2.5`). Real-PDF fixtures guard a 1-bit scan (`decode_packed_1bit`) and an unembedded `Arial`/`TimesNewRoman` PDF (zero OS font scan). They also guard a 1,500-command dense vector report and nested LaTeX/Typst plots alongside the 3 KB bomb.

!!! warning "Start-Up & Font-Scan Caveat for Cold-Process CI Numbers"
    Because `ci-bench` spawns a fresh CLI process for short fixtures, short cells are strongly influenced by process start-up (`3 ms` PDFium, `5–6 ms` RuPDF/MuPDF) and one-time font setup. **Do not extrapolate cold-process small-file ratios to steady-state server throughput.** Use the [30 December work-only and per-file tables](#1-rendering-speed-start-up-text-speed-memory-v010-beta3) above for engine-to-engine comparisons.

### Gate C: Full `veraPDF` Corpus Ratchet, Parity, Fuzz & Release Asset Checks

| CI Gate | Scope | Verified Mechanism |
|---|---|---|
| **Full Public `veraPDF` Corpus Ratchet (`verapdf-accuracy`)** | Full 2,475-file [`veraPDF/veraPDF-corpus`](https://github.com/veraPDF/veraPDF-corpus) (`PDF_A-1b`, `PDF_A-2b`, `PDF_A-4`, `PDF_UA-1`, `PDF_UA-2`) | Enforces tight monotonic floors (`--min-tp 1100 --max-fp 45 --min-recall 0.725 --max-fp-rate 0.048`) in `.github/workflows/ci.yml` locking in the `beta.3` `1,106 TP / 38 FP` baseline. |
| **External `veraPDF 2b` + Visible Signature Check** | `rupdf pdfa --level 2b` followed by `rupdf sign --visible` | Validates both the converted PDF/A-2b file and the visibly signed output with external `veraPDF --flavour 2b` in CI. |
| **53-File SHA-256 Parity (`ci-report --dpi 150`)** | 53 external files + encrypted + 18 damaged + 6 Office docs | `50/50` planted mutations, `45/45` 3-way page counts, `104/104` floor ratchet, `6/6` Office superset (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`). |
| **Structural & Linearization Validation (`qpdf`)** | Output of `bake`, `clean`, `clean -l`, `clean-gz`, `merge`, `poster`, `trim` | `qpdf --check` &amp; `qpdf --check-linearization` automated in CI. |
| **External Signature Verification (Poppler `pdfsig`)** | PAdES SHA-256 signed PDF written by RuPDF | `Signature is Valid.` |
| **Parser Fuzz-Smoke & Multi-Format Soak** | 2,500 deterministic iterations across all 13 parser categories + 1,000 mixed-format docs | **`0` panics, `0` timeouts, `0` broken valid docs**. |
| **Binding, Docs & Release Filename Verification** | C11, C++20 (`doc.page(0)`), Python (`pyrupdf`), Java JAR, `@rupdf/wasm`, Debian 12 smoke tests, strict `SHA256SUMS.txt` and `README.md` asset checks | Verifies every documented asset name and end-user package on every CI and release run. |

---

## Safe-Rust Rasterizer Architecture Notes

RuPDF achieves C/C++-class rendering throughput under `#![forbid(unsafe_code)]` via safe-Rust optimizations across `rupdf-render`, `rupdf-color`, `rupdf-font`, `rupdf-pdf`, and `rupdf-cli`:

1. **Row-bucketed rasterizer & axis-aligned vector fast paths.** Buckets edge cells per scanline row, fast-paths axis-aligned solid rectangles, horizontal/vertical thin rules, and sub-2px short segments, skips clipped-out outlines, and reuses scratch buffers across draw commands.
2. **Packed 1-bit bitmap downsampling & direct 1:1 image blits.** Wired to `PdfImage::decode_packed_1bit` in `v0.1.0-beta.4`, downsampling packed 1-bit scans via `u64::count_ones()` without 7&times; byte expansion, bypassing resampling on 1:1 axis-aligned blits, and precomputing repeating tiling patterns.
3. **Lazy dirty-rect transparency layers & clipped shading meshes.** Allocates transparency backing buffers lazily on first non-empty draw, composites only painted bounding boxes, and clips oversized Gouraud/Coons/Tensor triangles to the page before scanline filling.
4. **4D coated-paper CMYK LUT & zero-scan font aliases.** Evaluates coated-paper CMYK tints through a 4D tetrahedral-interpolated LUT (upgraded in `v0.1.0-beta.4`) and caches ICC conversions. Common Office font names map directly to bundled Base 35 fonts, text extraction skips OS fonts, and nothing is written to `$HOME` by default.
5. **Dynamic work-stealing & banded single-page threading.** Gives each worker thread a reusable `Pixmap` buffer, schedules pages dynamically via atomic work-stealing, splits heavy single pages into parallel bands, and streams finished pages in order.
