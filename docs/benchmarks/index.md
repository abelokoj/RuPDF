# Benchmarks & Verification

RuPDF reports two distinct sets of measurements so you can evaluate real-world behavior without cold-start distortion or corpus overfitting:

1. **[Independent Audit Benchmarks (31 December 2026, `v0.1.0-beta.4`)](#independent-audit-benchmarks-31-december-2026).** Measured on published `v0.1.0-beta.4` binaries (`a30bea4`) across **233 unseen government PDFs**, **1,283 earlier PDFs**, **80 mixed files**, and **22 long documents**. The audit also tested **3,800 newly damaged files**, **200 Office files**, **10 books in up to 9 formats**, and **63 redaction tests**. Standards coverage included **435 PDF/UA files**, **37 PDF/UA writer elements**, **120 tagged files**, and **80 new PDF/A files**.
2. **[Continuous CI Regression & External-Judge Gates (`v0.1.0-beta.5`, `c06a98e`)](#continuous-ci-regression-external-judge-gates).** Automated checks run on every push to `main`. External judges test `veraPDF 1.30.4` 37-element PDF/UA writing, `DjVuLibre` decoding, `mutool`/`pdftoppm` `clean -S` CFF subsetting, and 500-patch CMYK accuracy. Core gates also run the 1,017-PDF wild-corpus check, 2,475-file `veraPDF` ratchet, `ci-bench`, `qpdf`, `pdfsig`, fuzz-smoke, soak, and consumer smoke tests.

!!! info "Benchmark Freshness & Separation of `v0.1.0-beta.5` Changes"
    Every measured audit table below reports the published **`v0.1.0-beta.4`** release tested on 31 December 2026 (side by side with `v0.1.0-beta.3`). All absolute timings are higher than in earlier reports across every tool, so compare only inside each table. Fixes and verified CI gate results from **`v0.1.0-beta.5`** (`c06a98e`) are clearly separated in [What `v0.1.0-beta.5` Changes](#what-v010-beta5-changes-verified-in-ci-pending-independent-re-audit) and are not claimed as independently audited timings yet.

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">8.6 s &middot; 22.0 s</span>
    <span class="rupdf-stat-label"><strong><code>beta.4</code> #1 drawing speed.</strong> <code>8.6 s</code> on 40 new PDFs (MuPDF <code>11.6 s</code>, PDFium <code>13.4 s</code>) and <code>22.0 s</code> on 10 new books (MuPDF <code>25.5 s</code>).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0.89 s &middot; 2.7 s</span>
    <span class="rupdf-stat-label"><strong><code>beta.4</code> text &amp; threads.</strong> <code>0.89 s</code> text on 40 new PDFs (<code>1.50 s</code> single-thread vs MuPDF <code>1.51 s</code>) and <code>2.7 s</code> on 8 threads vs MuPDF CLI <code>12.8 s</code>.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">37/37 &middot; 89.3%</span>
    <span class="rupdf-stat-label"><strong><code>beta.5</code> CI PDF/UA &amp; PDF/A.</strong> <code>37/37</code> UA-1 and <code>37/37</code> UA-2 writer pass in external <code>veraPDF</code>, plus <code>89.27%</code> recall (<code>0</code> PDF/UA FP) across 2,475 files.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">1.418 &middot; 0.00</span>
    <span class="rupdf-stat-label"><strong><code>beta.5</code> CI color &amp; DjVu.</strong> <code>1.418</code> CMYK 500-patch CIE76 (<code>1.210</code> at <code>K=100%</code>), <code>0.0000%</code> CFF subset diff, and <code>0.00</code> MAE on <code>DjVuLibre</code>.</span>
  </div>
</div>

---

## Independent Audit Benchmarks (31 December 2026)

**Test environment:** Published RuPDF `v0.1.0-beta.4` release binaries (`a30bea4`, `#![forbid(unsafe_code)]`) run side by side with `v0.1.0-beta.3` on an AMD Ryzen 7 6800H running Ubuntu 26.04 under WSL. Drawing ran at `150 DPI` with one thread per tool on a quiet machine, interleaved in random order. Speed tables report the best of three runs (best of two for long documents).

**Versions compared:** Raster and text runs used [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7), [PDFium 162.0.8230](https://github.com/bblanchon/pdfium-binaries), Poppler `26.01.0`, Xpdf `4.06`, hayro `0.10`, pdf.js, PDFBox, and pypdf. Format, signing, and conformance checks added Ghostscript, `veraPDF 1.30.4`, LibreOffice, Calibre, `DjVuLibre`, `qpdf`, and `pyHanko`.

### 1. Rendering Speed, Text Speed, Threads & Memory (`v0.1.0-beta.4`)

Two real-world scenarios are reported side by side:

- **One start per file (start-up included):** Represents shell scripts and short-lived CLI invocations.
- **Process kept running (work only):** Subtracts per-process start-up and font lookup, representing a long-running server or desktop app.

#### One Start per File (Start-Up Included, Lower Is Better)

| Engine | 40 Mixed (Known) | 40 Mixed (New) | 12 Long (Known) | 10 Long (New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.4`** | **`10.7 s`** | **`8.6 s`** | **`25.0 s`** | **`22.0 s`** |
| RuPDF `beta.3` | `11.3 s` | `8.8 s` | `26.2 s` | `32.9 s` |
| MuPDF `1.28.7` | `12.0 s` | `11.6 s` | `31.7 s` | `25.5 s` |
| hayro `0.10` | `13.8 s` | `13.3 s` | `40.4 s` | `33.1 s` |
| PDFium `162.0` | `14.0 s` | `13.4 s` | `33.0 s` | `46.2 s` |
| Xpdf `4.06` | `21.4 s` | `20.4 s` | — | — |
| Poppler `26.01.0` | `23.3 s` | `21.3 s` | — | — |

#### Process Kept Running (Work Only, Lower Is Better)

| Engine | 40 Mixed (Known) | 40 Mixed (New) | 12 Long (Known) | 10 Long (New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.4`** | **`10.5 s`** | **`8.4 s`** | **`24.9 s`** | **`21.9 s`** |
| RuPDF `beta.3` | `11.1 s` | `8.5 s` | `26.1 s` | `32.8 s` |
| PDFium `162.0` | `11.4 s` | `11.1 s` | `32.4 s` | `45.6 s` |
| MuPDF `1.28.7` | `11.7 s` | `11.4 s` | `31.7 s` | `25.4 s` |
| hayro `0.10` | `13.7 s` | `13.2 s` | `40.4 s` | `33.1 s` |

File-by-file median ratios (95% confidence range, below `1.00` means RuPDF `beta.4` is faster):

| RuPDF `beta.4` Against | 40 Known | 40 New | 12 Known Long | 10 New Long |
|---|---:|---:|---:|---:|
| RuPDF `beta.3` | `0.96` (`0.90–1.02`) | `1.01` (`0.96–1.06`) | `0.98` (`0.89–1.09`) | `0.96` (`0.76–1.15`) |
| MuPDF `1.28.7` | `0.97` (`0.89–1.06`) | **`0.86`** (`0.73–0.98`) | `0.94` (`0.77–1.10`) | `1.01` (`0.89–1.13`) |
| PDFium `162.0` | **`0.68`** (`0.61–0.76`) | **`0.62`** (`0.56–0.70`) | **`0.72`** (`0.64–0.81`) | **`0.58`** (`0.42–0.75`) |
| hayro `0.10` | **`0.69`** (`0.60–0.79`) | **`0.61`** (`0.55–0.68`) | **`0.55`** (`0.43–0.71`) | **`0.53`** (`0.42–0.79`) |
| Poppler `26.01.0` | **`0.45`** (`0.41–0.50`) | **`0.40`** (`0.36–0.44`) | — | — |
| Xpdf `4.06` | **`0.47`** (`0.43–0.52`) | **`0.41`** (`0.37–0.45`) | — | — |

*(RuPDF `beta.4` holds the lowest total across all eight drawing columns. File by file, RuPDF and MuPDF are broadly level (`22/40` known, `20/40` new, `11/22` long faster). The largest `beta.4` gains came from packed 1-bit scans (`689573.pdf` `1.14 s` to `0.57 s`) and heavy vector pages (`619841.pdf` `19.7 s` to `8.7 s`). On some large JPEG or scan files, hayro remains faster.)*

#### Text Speed, Start-Up, Memory & Multi-Threading (`v0.1.0-beta.4`, Lower Is Better)

| Engine | Text (40 Known) | Text (40 New) | Start (Blank / Std Font) | Typical / Peak RAM (40 New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.4`** | **`0.90 s`** | **`0.89 s`** | `6 ms` / `11 ms` | `28` / `92 MB` |
| RuPDF `beta.3` | `2.16 s` | `2.16 s` | `7 ms` / `10 ms` | `29` / `156 MB` |
| MuPDF `1.28.7` | `1.95 s` | `1.61 s` | `5 ms` / `13 ms` | `22` / `81 MB` |
| Poppler `26.01.0` | `1.98 s` | `1.73 s` | `22 ms` / `45 ms` | `34` / `38 MB` |
| Xpdf `4.06` | `2.33 s` *(1 fail)* | `2.42 s` | `35 ms` / `36 ms` | **`20` / `27 MB`** |
| PDFium `162.0` | `3.74 s` | `3.39 s` | **`3 ms`** / `89 ms` | `24` / `30 MB` |
| hayro `0.10` | — | — | `4 ms` / **`5 ms`** | `29` / `36 MB` |

| 300 Pages from Five Long Documents | 1 Thread | 8 Threads |
|---|---:|---:|
| **RuPDF `beta.4`** | **`8.3 s`** | **`2.7 s`** |
| RuPDF `beta.3` | `10.2 s` | `2.8 s` |
| MuPDF `1.28.7` *(CLI `mutool`)* | `13.5 s` | `12.8 s` |

!!! note "Honest Notes on Text Parallelism & CLI Threading"
    RuPDF `beta.4` extracts multi-page text across threads by default, reaching `0.89 s` on 40 new files. On a single thread (`-T 1`), RuPDF took `1.50 s` vs MuPDF `1.51 s`, so per-thread text speed is equal. Likewise, the 8-thread drawing row compares `rupdf draw` against `mutool` (which parallelizes bands within a page rather than whole pages). Library callers using MuPDF directly can dispatch pages across independent `fz_context` handles.

---

### 2. Visual Rendering Accuracy & CMYK Printing Colors (`v0.1.0-beta.4`)

A page check counts against a tool only when all other judges agree with each other and that tool differs from all of them (lower is better):

| Engine | 233 Unseen GovDocs1 Files | 1,283 Earlier Test Files |
|---|---:|---:|
| **RuPDF `beta.4`** | **`0 / 404` (`0.00%`)** | `1 / 1,902` (`0.05%`) |
| RuPDF `beta.3` | **`0 / 404` (`0.00%`)** | **`0 / 1,902` (`0.00%`)** |
| PDFium `162.0` | **`0 / 416` (`0.00%`)** | `3 / 1,939` (`0.15%`) |
| pdf.js | **`0 / 404` (`0.00%`)** | — |
| MuPDF `1.28.7` | `1 / 407` (`0.25%`) | `25 / 1,955` (`1.28%`) |
| hayro `0.10` | `2 / 406` (`0.49%`) | — |
| Xpdf `4.06` | `2 / 409` (`0.49%`) | **`0 / 1,907` (`0.00%`)** |
| PDFBox | `18 / 404` (`4.5%`) | — |
| Poppler `26.01.0` | `23 / 430` (`5.3%`) | `19 / 1,932` (`0.98%`) |

*(Five of 2,492 page checks changed between `beta.3` and `beta.4`. All five rendered unembedded `Arial Black` accurately heavy while the other engines drew it thin, including the lone `1 / 1,902` outlier.)*

**Printing colors (500 CMYK patches without a profile, average CIE76 difference vs. median of MuPDF, PDFium, and Poppler, lower is better):**

| Engine | MuPDF `1.28.7` | PDFium `162.0` | RuPDF `beta.3` | **RuPDF `beta.4`** | Poppler `26.01.0` |
|---|---:|---:|---:|---:|---:|
| **500-patch avg CIE76** | **`0.2`** | `0.7` | `2.8` | **`4.0`** | `5.0` |

| Black Ink (`K`) Slice | RuPDF `beta.3` | RuPDF `beta.4` | Audit Diagnosis (`V-18`) |
|---|---:|---:|---|
| `0%` black | `1.7` | **`1.5`** | Slight improvement on non-black CMYK mixes |
| `25%` black | **`2.1`** | `2.4` | Mild lift from `COATED_SURFACE_FLOOR` |
| `50%` black | **`3.3`** | `4.6` | Dark mixtures lifted above Acrobat/MuPDF/PDFium |
| `100%` black | **`4.0`** | `7.4` | Rich black became dark gray `(20, 19, 18)` vs `(0, 0, 0)` |
| **All 500 patches** | **`2.8`** | `4.0` | `beta.5` applies coated-paper BPC and an external 500-patch CI check |

!!! warning "Correction on `beta.4` CMYK Documentation (`F-01`, `V-18`)"
    Earlier `beta.4` notes mistakenly described a 4D LUT replacing the 16-corner model with a `< 1.0` target. The shipped `beta.4` code used the 16-primary model with `COATED_SURFACE_FLOOR`, and its unit test compared RuPDF against its own derived ICC profile. In `v0.1.0-beta.5`, press-space 16-primary Yule-Nielsen modeling adds K-C-M-Y wet-ink trapping and post-mix ISO 18619 BPC. External CI (`c06a98e`) measured **`1.418`** mean CIE76 across 500 patches against `mutool` and `pdfium` (`1.414` at `K=0%`, `1.433` at `K=25%`, `1.614` at `K=50%`, and **`1.210`** at `K=100%`).

---

### 3. Text Extraction Accuracy (`v0.1.0-beta.4`, Higher Is Better)

| Engine | 254 Web Files (Words) | 254 Web Files (With Order) | 15 Papers (Words) | 15 Papers (With Order) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.4`** | `97.67%` | `93.57%` *(`95.84%` `--order stream`)* | `95.47%` | `96.51%` |
| RuPDF `beta.3` | **`97.98%`** | `93.58%` | `94.35%` | `93.75%` |
| PDFium `162.0` | `97.85%` | **`98.22%`** | `94.28%` | `98.06%` |
| pypdf | `97.38%` | `98.11%` | `86.81%` | `89.13%` |
| Poppler | `97.14%` | `89.62%` | `94.75%` | `93.72%` |
| PDFBox | `97.14%` | `97.97%` | `95.31%` | **`98.17%`** |
| MuPDF `1.28.7` | `97.11%` | `97.93%` | `94.13%` | **`98.17%`** |
| Xpdf | `96.78%` | `89.60%` | **`95.71%`** | `95.60%` |

*(Scientific papers jumped from `94.35%` to `95.47%` words and `93.75%` to `96.51%` order in `beta.4`. Web word recall dipped slightly from `97.98%` to `97.67%` because `beta.4` always joined line-end hyphens (`V-19`). Version `v0.1.0-beta.5` preserves in-document hyphenated compounds and adds `--keep-hyphens` to `draw` and `convert`.)*

---

### 4. Damaged Files, Redaction, Standards & Conversions (`v0.1.0-beta.4` Audit)

**3,800 newly damaged real-world PDFs (31 December 2026):**

| Engine | Opened (Higher Is Better) | Refused Cleanly | Crashed (Lower Is Better) | Over 15 s (Lower Is Better) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.4`** | **`3,339` (`88%`)** | `461` | **`0`** | **`0`** |
| hayro `0.10` | `3,091` | `0` | `708` | `1` |
| MuPDF `1.28.7` | `2,253` | `1,545` | **`0`** | `2` |
| PDFium `162.0` | `2,193` | `1,606` | **`0`** | `1` |
| Poppler `26.01.0` | `2,057` | `1,741` | `1` | `1` |

*(Among 260 damaged files that only RuPDF `beta.4` opened, `110` (`42%`) rendered blank with an explicit warning. Pass `--strict-warnings` to fail fast with exit code `3`.)*

| Quality / Conversion Dimension | `v0.1.0-beta.4` Audit Result (31 Dec) | `v0.1.0-beta.5` Fixes & Notes |
|---|---|---|
| **Redaction & Signatures** | **`0` leaks across 63 cases** (`54` clean, `9` refused/no-match). All 7 attachment types removed under `--scrub-attachments`. **`18 / 18`** signature checks matched. | Same zero-leak engine preserved, with docs fixed for exact exit codes (`1` refused on surviving text, `3` on zero matches or uninspected attachments, `F-04`). |
| **PDF/A & PDF/UA validation (`veraPDF`)** | PDF/A **`1,162 / 1,333`** (`87%`, `50 / 832` = `6%` FP). PDF/UA-1 **`98 / 156`** (`3` FP), PDF/UA-2 **`42 / 84`** (`1` FP). | `beta.5` fixes the 3 PDF/UA-1 false alarms, corrects misreported clause numbers, and adds missing PDF/A and PDF/UA-1/UA-2 rules (`V-12`, `V-13`). |
| **PDF/A, PDF/UA writing & `tag --auto`** | PDF/A conversion had `15%`–`37%` invalid "done" files (`V-12`). PDF/UA writer passed `4/37` UA-1 and `0/37` UA-2 (`V-06`), `tag --auto` invented `88,251` `"Figure"` tags (`V-05`), and `merge`/`split`/`resize` dropped tags (`V-11`). | `beta.5` fixes glyph widths (`V-04`), wires `StructureAttributes` for PDF/UA-1/UA-2 (`V-06`), removes fake `"Figure"` alt text (`V-05`), preserves tags across edits (`V-11`), and gates all 37 elements with external `veraPDF 1.30.4`. |
| **Saving & `clean -S` (288 files, 6 modes)** | `1,728 / 1,728` readable, `0` lost pages, `0` text diffs, smallest **`89.3%`**. CFF subsetting (`-S`) dropped Turkish letters on `261808.pdf` in MuPDF/PDFium/Poppler (`V-17`). | `beta.5` replaces empty strings in subsetted CFF String INDEX tables with unique names and adds an external `mutool`/`pdftoppm` pixel gate in CI (`V-17`). |
| **Document export & Office/book input** | **56 / 56** exported Office files opened in LibreOffice (`99.6–99.9%` words) and `3/3` EPUBs in Calibre. **150 / 216** damaged Office/book/image files opened (`0` crashes). Major `beta.4` PDF-writing faults: `58 s` *Alice* (`V-03`), lost bold/italic (`V-02`), ODS hangs (`V-07`), cut wide sheets (`V-08`), broken DjVu (`V-01`), hyphen paragraphs (`V-20`). | `beta.5` fixes `V-01`, `V-02`, `V-03`, `V-07`, `V-08`, `V-09`, `V-10`, `V-14`, `V-15`, `V-16`, and `V-20`, plus adds real `DjVuLibre` decoding in CI. |
| **EPS reading (`DocumentFormat::Eps`)** | **`63 / 63`** older EPS files matched Ghostscript (up from `56`), **`96 / 120`** fresh EPS files matched (up from `77`), `15` refused, `9` differed. | `beta.5` fixes Ghostscript `eps2write` boolean stack handling without turning refusals into wrong images (`V-16`). |

---

## What `v0.1.0-beta.5` Changes (Verified in CI, Pending Independent Re-Audit)

The following fixes shipped in `v0.1.0-beta.5` (`c06a98e`) and passed unit tests plus all four external-judge CI gates, though they have **not** been independently re-audited yet:

1. **~200&times; faster PDF writing & exact font metrics (`V-03`, `V-04`, `V-02`).** Caches `ensure_cid_font` before checking `font.has_bytes()` and writes unkerned font advance widths into `/W`. Preserves bold and italic for common names and emits `2 Tr` / shear for synthetic styles.
2. **Authentic DjVu v3 ZP-coder (`V-01`) & fast Office conversion (`V-07`, `V-08`, `V-10`, `V-14`, `V-16`).** Replaces the wrong DjVu probability table (`0.00` MAE vs `ddjvu` in CI) and trims trailing empty `Default`-styled ODS cells. Paginates wide spreadsheets, renders inline SVG slide charts, footers, and numbers, resolves HWPX root paths, and caches word widths for long text/EPUB layout.
3. **PDF/UA-1 & PDF/UA-2 writer, `rupdf pdfua`, honest `tag --auto`, and tag-preserving edits (`V-05`, `V-06`, `V-11`, `V-20`).** Connects `StructureAttributes` on `Event::BeginStructure` (`37/37` UA-1 and `37/37` UA-2 pass in external `veraPDF 1.30.4` CI) and scopes soft-hyphen `ActualText` to inline hyphens. Adds `rupdf pdfua` + `tag --report`/`--answers`, removes invented `"Figure"` alt text, preserves tags across `merge`/`split`/`assemble`/`stamp`/`redact`/`sign`/`encrypt`/`pdfa`, and writes atomically.
4. **CFF subsetting, calibrated CMYK BPC, installed Office fonts & `--keep-hyphens` (`V-17`, `V-18`, `V-09`, `V-19`).** Empty CFF strings are eliminated (`0.0000%` diff on `mutool` and `pdftoppm` in CI). Press-space CMYK BPC brings mean CIE76 to `1.418` across 500 patches in CI. Installed `Calibri`/`Cambria`/`Verdana`/`Georgia`/`Segoe UI` fonts are preferred for drawing, and `--keep-hyphens` is available on `draw` and `convert`.

---

## Continuous CI Regression & External-Judge Gates

Every push to `main` runs automated CI checks on Ubuntu Linux x86_64 GitHub Actions runners (`--release`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`). Following the 31 December audit's core rule (*"Never let RuPDF be the only judge of RuPDF"*), `v0.1.0-beta.5` expands external-program verification directly in CI.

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

### Gate B: CI Microbenchmark & Real-PDF Fast-Path Guards (`rupdf-parity ci-bench`)

CI runs `rupdf-parity ci-bench` on 10 multi-page fixtures in RAM-backed `/dev/shm` with cyclic engine rotation (150 DPI, 5 runs/cell, `--max-median-ratio 1.15`, `--max-single-ratio 2.5`). Real-PDF fixtures guard a 1-bit scan (`decode_packed_1bit`), an unembedded `Arial`/`TimesNewRoman` PDF, a 1,500-command dense vector report, and nested LaTeX/Typst plots alongside the 3 KB bomb. On `v0.1.0-beta.5` (`c06a98e`), CI measured `0.99×` MuPDF / `0.72×` PDFium overall (`text` `0.86×` / `0.77×`), and the 1,017-PDF Wild Corpus measured `0.71×` total draw vs MuPDF and `0.63×` vs PDFium (`0` bugs).

### Gate C: External-Judge Gates, `veraPDF` Ratchet, Fuzz & Release Asset Checks

| CI Gate | Scope | Verified `v0.1.0-beta.5` (`c06a98e`) Result & Gate |
|---|---|---|
| **External `veraPDF 1.30.4` 37-Element PDF/UA Matrix** | All 37 HTML/Markdown page elements converted with `--pdfua 1` and `--pdfua 2` | **`37 / 37` PDF/UA-1 (`100%`)** and **`37 / 37` PDF/UA-2 (`100%`)** PASS in external `veraPDF 1.30.4` (`pdfua-writer-matrix --min-ua1 30 --min-ua2 30`, `V-06`). |
| **External `DjVuLibre` Real-File Decoding Gate** | Real `IW44` color photo, `TXTz` text layer, and multi-page `DIRM` DjVu files | Generated by `c44`, `djvused`, and `djvm`. Verified verbatim text and **`MAE = 0.00 / 255`** vs `ddjvu` on both pages (gate `MAE <= 12.0`, `V-01`). |
| **External `clean -S` CFF Pixel & 500-Patch CMYK Gates** | Subsetted CFF font PDFs and 500 coated CMYK patches | `cff-subset-check` **`0.0000%` diff** on `mutool` and `pdftoppm` (`V-17`). `cmyk-500-check` **`1.418`** avg CIE76 (`K=100%`: **`1.210`**) vs `mutool` and `pdfium` (`V-18`). |
| **Full Public `veraPDF` Corpus Ratchet (`verapdf-accuracy`)** | Full 2,475-file [`veraPDF/veraPDF-corpus`](https://github.com/veraPDF/veraPDF-corpus) (`PDF_A-1b`, `PDF_A-2b`, `PDF_A-4`, `PDF_UA-1`, `PDF_UA-2`) | **`1,348 TP / 37 FP`** (**`89.27%`** recall, **`97.33%`** prec, **`3.83%`** FP). **`PDF/UA-1` `91.67%` (`0` FP)**, **`PDF/UA-2` `90.48%` (`0` FP)**, `PDF/A-1b` `93.46%`, `PDF/A-2b` `89.98%` (`99.10%` prec). Gate `--min-tp 1250 --max-fp 45`. |
| **External `veraPDF 2b` + Visible Signature & `pdfsig`** | `rupdf pdfa --level 2b` + `rupdf sign --visible` + PAdES SHA-256 | Verified with external `veraPDF --flavour 2b` and Poppler `pdfsig` (`Signature is Valid.`). |
| **Structural & Linearization Validation (`qpdf`)** | Output of `bake`, `clean`, `clean -l`, `clean-gz`, `merge`, `poster`, `trim` | `qpdf --check` &amp; `qpdf --check-linearization` automated in CI (`241/241` PASS). |
| **53-File SHA-256 Parity, Fuzz-Smoke & Multi-Format Soak** | 53 external files + 2,500 fuzz iterations across 13 parsers + 1,000 mixed docs | **`0` panics, `0` timeouts, `0` broken valid docs**. |
| **Binding, Docs & Release Filename Verification** | C11, C++20, Python (`pyrupdf`), Java JAR, `@rupdf/wasm`, Debian 12 smoke tests, strict `SHA256SUMS.txt` and `README.md` checks | Verifies every documented asset name (`0` `~` filenames) and end-user package on every CI and release run. |

---

## Safe-Rust Rasterizer Architecture Notes

RuPDF achieves C/C++-class rendering throughput under `#![forbid(unsafe_code)]` via safe-Rust optimizations across `rupdf-render`, `rupdf-color`, `rupdf-font`, `rupdf-pdf`, and `rupdf-cli`:

1. **Row-bucketed rasterizer & axis-aligned vector fast paths.** Buckets edge cells per scanline row and fast-paths axis-aligned solid rectangles, thin rules, and sub-2px segments. Skips clipped-out outlines and reuses scratch buffers across draw commands.
2. **Packed 1-bit bitmap downsampling & direct 1:1 image blits.** Wired to `PdfImage::decode_packed_1bit`, downsampling packed 1-bit scans via `u64::count_ones()` without 8&times; byte expansion. Bypasses resampling on 1:1 axis-aligned blits and precomputes repeating tiling patterns.
3. **Lazy dirty-rect transparency layers & clipped shading meshes.** Allocates transparency backing buffers lazily on first non-empty draw and composites only painted bounding boxes. Clips oversized Gouraud, Coons, and Tensor triangles to the page before scanline filling.
4. **Calibrated coated-paper CMYK & two-tier font resolution.** Evaluates coated-paper CMYK via press-space 16-primary Yule-Nielsen modeling with post-mix ISO 18619 BPC and caches ICC conversions. Base 14 aliases resolve without OS scans, installed Office fonts take priority when drawing, and nothing is written to `$HOME` by default.
5. **Dynamic work-stealing & banded single-page threading.** Gives each worker thread a reusable `Pixmap` buffer and schedules pages dynamically via atomic work-stealing. Splits heavy single pages into parallel bands and streams finished pages in order.
