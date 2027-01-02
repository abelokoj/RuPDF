# Benchmarks & Verification

RuPDF reports two distinct sets of measurements so you can evaluate real-world behavior without cold-start distortion or corpus overfitting:

1. **[Independent Audit Benchmarks (1 January 2027, `v0.1.0-beta.5`)](#independent-audit-benchmarks-1-january-2027).** Measured on published `v0.1.0-beta.5` binaries (`c06a98e`) across **241 unseen GovDocs1 PDFs**, **2,136 earlier page checks**, **80 mixed files**, and **22 long documents**. The audit also tested **5,800 newly damaged PDFs**, **200 Office files**, **158 real PDF/UA conversions**, **37 + 62 small-page PDF/UA checks**, and **63 redaction tests**.
2. **[Continuous CI Regression & External-Judge Gates (`v0.1.0-beta.6`, `9e9c02a`)](#continuous-ci-regression-external-judge-gates).** Automated checks run on every push to `main`. External judges test `veraPDF 1.30.4` 37-element PDF/UA writing, `DjVuLibre` decoding, `mutool`/`pdftoppm` `clean -S` CFF subsetting, and 500-patch CMYK accuracy. Core gates also run the 1,017-PDF wild-corpus check, 2,475-file `veraPDF` ratchet, `ci-bench`, `qpdf`, `pdfsig`, fuzz-smoke, soak, and consumer smoke tests.

!!! info "Benchmark Freshness & Separation of `v0.1.0-beta.6` Changes"
    Every measured audit table below reports the published **`v0.1.0-beta.5`** release tested on 1 January 2027 (side by side with `v0.1.0-beta.4`). Absolute timings depend on test machine load and corpus slice, so compare only inside each table. Fixes and verified CI gate results from **`v0.1.0-beta.6`** (`9e9c02a`) are clearly separated in [What `v0.1.0-beta.6` Changes](#what-v010-beta6-changes-verified-in-ci-pending-independent-re-audit) and are not claimed as independently audited timings yet.

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">5.4 s &middot; 15.3 s</span>
    <span class="rupdf-stat-label"><strong><code>beta.5</code> #1 drawing speed.</strong> <code>5.4 s</code> on 40 new PDFs (MuPDF <code>7.4 s</code>, PDFium <code>9.0 s</code>) and <code>15.3 s</code> on 10 new books (MuPDF <code>15.9 s</code>).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0.78 s &middot; 2.6 s</span>
    <span class="rupdf-stat-label"><strong><code>beta.5</code> text &amp; threads.</strong> <code>0.78 s</code> text on 40 new PDFs (<code>1.31 s</code> single-thread vs MuPDF <code>1.42 s</code>) and <code>2.6 s</code> on 8 threads vs MuPDF CLI <code>9.8 s</code>.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 / 430 &middot; 1.6</span>
    <span class="rupdf-stat-label"><strong><code>beta.5</code> visual &amp; CMYK.</strong> <code>0 / 430</code> unseen GovDocs1 outliers (MuPDF <code>4 / 442</code>, Poppler <code>17 / 453</code>) and <code>1.6</code> avg 500-patch CIE76.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">37/37 &middot; 0.00</span>
    <span class="rupdf-stat-label"><strong><code>beta.6</code> CI external judges.</strong> <code>37/37</code> UA-1 and <code>37/37</code> UA-2 pass in <code>veraPDF</code>, <code>0.0000%</code> CFF subset diff, <code>0.00</code> MAE on <code>DjVuLibre</code>, and <code>1.418</code> CMYK.</span>
  </div>
</div>

---

## Independent Audit Benchmarks (1 January 2027)

**Test environment:** Published RuPDF `v0.1.0-beta.5` release binaries (`c06a98e`, `#![forbid(unsafe_code)]`) run side by side with `v0.1.0-beta.4` on an AMD Ryzen 7 6800H running Ubuntu 26.04 under WSL. Drawing ran at `150 DPI` with one thread per tool on a quiet machine, interleaved in random order. Speed tables report the best of three runs (best of two for long documents).

**Versions compared:** Raster and text runs used [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7), [PDFium 162.0.8230](https://github.com/bblanchon/pdfium-binaries), Poppler `26.01.0`, Xpdf `4.06`, hayro `0.10`, pdf.js, PDFBox, and pypdf. Format, signing, and conformance checks added Ghostscript, `veraPDF 1.30.4`, LibreOffice, Calibre, `DjVuLibre`, `qpdf`, and `pyHanko`.

### 1. Rendering Speed, Text Speed, Threads & Memory (`v0.1.0-beta.5`)

Two real-world scenarios are reported side by side:

- **One start per file (start-up included):** Represents shell scripts and short-lived CLI invocations.
- **Process kept running (work only):** Subtracts per-process start-up and font lookup, representing a long-running server or desktop app.

#### One Start per File (Start-Up Included, Lower Is Better)

| Engine | 40 Mixed (Known) | 40 Mixed (New) | 12 Long (Known) | 10 Long (New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.5`** | **`10.0 s`** | **`5.4 s`** | **`24.2 s`** | **`15.3 s`** |
| MuPDF `1.28.7` | `11.0 s` | `7.4 s` | `25.4 s` | `15.9 s` |
| PDFium `162.0` | `13.4 s` | `9.0 s` | `30.8 s` | `19.8 s` |
| hayro `0.10` | `14.1 s` | `9.8 s` | `37.6 s` | `23.5 s` |

#### Process Kept Running (Work Only, Lower Is Better)

| Engine | 40 Mixed (Known) | 40 Mixed (New) | 12 Long (Known) | 10 Long (New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.5`** | **`9.7 s`** | **`5.2 s`** | **`24.2 s`** | **`15.2 s`** |
| MuPDF `1.28.7` | `10.8 s` | `7.2 s` | `25.3 s` | `15.8 s` |
| PDFium `162.0` | `10.6 s` | `6.6 s` | `30.2 s` | `19.1 s` |
| hayro `0.10` | `13.9 s` | `9.6 s` | `37.5 s` | `23.4 s` |

*(RuPDF `beta.5` holds the lowest total across all eight drawing columns, both with start-up included and with start-up subtracted.)*

#### Text Speed, Start-Up, Memory & Multi-Threading (`v0.1.0-beta.5`, Lower Is Better)

| Engine | Text (40 Known) | Text (40 New) | Start (Blank / Std Font) | Typical / Peak RAM (40 New) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.5`** | **`0.99 s`** | **`0.78 s`** | `6 ms` / `10 ms` | **`27` / `49 MB`** |
| MuPDF `1.28.7` | `2.28 s` | `1.40 s` | `5 ms` / `13 ms` | — |
| PDFium `162.0` | `4.32 s` | `3.00 s` | **`3 ms`** / `89 ms` | — |

| 300 Pages from Five Long Documents | 1 Thread | 8 Threads |
|---|---:|---:|
| **RuPDF `beta.5`** | **`8.3 s`** | **`2.6 s`** |
| MuPDF `1.28.7` *(CLI `mutool`)* | `14.5 s` | `9.8 s` |

!!! note "Honest Notes on Text Parallelism & CLI Threading"
    RuPDF `beta.5` extracts multi-page text across threads by default, reaching `0.78 s` on 40 new files. On a single thread (`-T 1`), RuPDF took `1.31 s` vs MuPDF `1.42 s`, so single-thread text speed is slightly faster than MuPDF. Likewise, the 8-thread drawing row compares `rupdf draw` against `mutool` (which parallelizes bands within a page rather than whole pages). Library callers using MuPDF directly can dispatch pages across independent `fz_context` handles.

---

### 2. Visual Rendering Accuracy & CMYK Printing Colors (`v0.1.0-beta.5`)

A page check counts against a tool only when all other judges agree with each other and that tool differs from all of them (lower is better):

| Engine | 241 Unseen GovDocs1 Files | 2,136 Earlier Page Checks |
|---|---:|---:|
| **RuPDF `beta.5`** | **`0 / 430` (`0.00%`)** | **`0` regressions** |
| PDFium `162.0` | **`0 / 435` (`0.00%`)** | — |
| MuPDF `1.28.7` | `4 / 442` (`0.90%`) | — |
| Poppler `26.01.0` | `17 / 453` (`3.75%`) | — |

**Printing colors (500 CMYK patches without a profile, average CIE76 difference vs. median of MuPDF, PDFium, and Poppler, lower is better):**

| Engine | MuPDF `1.28.7` | PDFium `162.0` | **RuPDF `beta.5`** | RuPDF `beta.3` | RuPDF `beta.4` | Poppler `26.01.0` |
|---|---:|---:|---:|---:|---:|---:|
| **500-patch avg CIE76** | **`0.2`** | `0.7` | **`1.6`** | `2.8` | `4.0` | `5.0` |

*(Press-space 16-primary Yule-Nielsen modeling with K-C-M-Y wet-ink trapping and post-mix ISO 18619 BPC cut CMYK error from `4.0` in `beta.4` to **`1.6`** in the 1 January 2027 independent audit. External CI on `v0.1.0-beta.6` (`9e9c02a`) holds **`1.418`** mean CIE76 and **`1.210`** at `K=100%` against `mutool` and `pdfium`.)*

---

### 3. Text Extraction Accuracy (`v0.1.0-beta.5`, Higher Is Better)

| Engine | 254 Web Files (Words) | 254 Web Files (With Order) | 15 Papers (Words) | 15 Papers (With Order) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.5`** | `97.66%` *(`97.98%` `--keep-hyphens`)* | `94.13%` *(`94.16%` `--keep-hyphens`)* | `95.46%` | `96.55%` |
| RuPDF `beta.4` | `97.67%` | `93.57%` | `95.47%` | `96.51%` |
| PDFium `162.0` | `97.85%` | **`98.22%`** | `94.28%` | `98.06%` |
| MuPDF `1.28.7` | `97.11%` | `97.93%` | `94.13%` | **`98.17%`** |

*(Passing `--keep-hyphens` lifts RuPDF `beta.5` web word recall from `97.66%` to **`97.98%`**, ahead of PDFium and MuPDF, while web reading order rose from `93.57%` to `94.13%`.)*

---

### 4. Damaged Files, Redaction, Standards & Conversions (`v0.1.0-beta.5` Audit)

**5,800 newly damaged real-world PDFs (1 January 2027):**

| Engine | Opened (Higher Is Better) | Crashed (Lower Is Better) | Over 15 s (Lower Is Better) |
|---|---:|---:|---:|
| **RuPDF `beta.5`** | **`5,025` (`87%`)** | **`0`** | **`0`** |
| hayro `0.10` | — | `1,115` | — |
| MuPDF `1.28.7` | — | **`0`** | `4` |
| PDFium `162.0` | — | **`0`** | `4` |
| Poppler `26.01.0` | — | — | `7` |

*(Among 260 damaged files that only RuPDF `beta.5` opened, `116` (`45%`) rendered blank with an explicit warning. Pass `--strict-warnings` to fail fast with exit code `3`.)*

| Quality / Conversion Dimension | `v0.1.0-beta.5` Audit Result (1 Jan 2027) | `v0.1.0-beta.6` Fixes & Notes |
|---|---|---|
| **Redaction & Signatures** | **`0` leaks across 63 cases** (`54` clean, `9` refused/no-match). `17 / 18` signature checks matched (`1` file with appended junk accepted with coverage note, matching `pyHanko`). | Same zero-leak verification engine preserved with strict post-save string, name, and stream scanning. |
| **PDF/A & PDF/UA validation (`veraPDF 1.30.4`)** | PDF/UA-1 **`143 / 156`** (`92%`, **`0` FP**), PDF/UA-2 **`76 / 84`** (`90%`, **`0` FP**), PDF/A **`1,168 / 1,333`** (`50 / 832` FP). | `beta.6` adds PDF/UA-2 Private Use Area check (`8.4.3`, `0` FP) and ISO 32005 Table 5 nesting rules (`W-02`, `W-10`). |
| **PDF/UA writing & `tag --auto` (`G-05`)** | Small pages: **`36 / 37`** old & **`55 / 62`** unseen (`53 / 62` UA-2). **Real documents:** `13 / 158` plain & `57 / 158` with `-O` title/lang, `23 / 33` edits kept UA-1, and `pdfua --level 2` produced `0` valid files (`W-02`, `W-03`, `W-06`, `W-07`, `W-10`). | `beta.6` adds post-write conformance checks in `convert --pdfua`, idempotent PDF 2.0 namespace upgrades, heading clamping, LCID language mapping, real Office alt text, and author `/Alt` retention across `--force` (audited patch hit `137/158` UA-1, `129/158` UA-2, `0` silent invalid, `104` UA-2 upgrades, pending re-audit). |
| **PDF/A conversion** | `35` conversions reported success on invalid output (`W-08`). | `beta.6` scans `/Separation` conflicts including inline `/ColorSpace` sub-dictionaries and Form XObjects (audited patch dropped wrong "done" from `35` to `6`, pending re-audit). |
| **Saving & `clean -S` (2,112 saves)** | **`2,112 / 2,112`** valid, smallest **`89.6%`**. `clean -S` CFF rendered dot-for-dot on MuPDF and Poppler. | Same verified saving and CFF subsetting preserved (`0.0000%` CI gate). |
| **E-books, Office, DjVu & EPS** | *Alice* EPUB→PDF **`0.8–1.1 s`** (`0.57 MB` vs MuPDF `5.7 MB`). ODS **`20 / 20`** (`0.5 s`, `98.0%` PDF words). HWPX **`344 / 344`** open (`339` &ge;95%). DjVu **`0.0`** diff vs `DjVuLibre` (`JB2` refused). EPS **`63 / 63`** old & **`96 / 120`** fresh (`13` refused, `7` diff, `4` size). Remaining gaps: 368-chapter EPUB/CHM stalls (`W-01`, `W-13`), wide Excel clipping (`W-05`), ODP/HWPX gaps (`W-09`, `W-11`). | `beta.6` adds lock-free `AtomicUsize` chapter caching (*War and Peace* `>100 s` to `5.9 s`, CHM `29–33 s` to `1.2–1.6 s`), bounded styled gaps + numeric `nowrap` (`897` to `490` Excel pages, `326` to `10` clipped words), and ODP (`82%` to `92%`) + HWPX (`11–82%` to `100%`) fixes (pending re-audit). |

---

## What `v0.1.0-beta.6` Changes (Verified in CI, Pending Independent Re-Audit)

The following fixes shipped in `v0.1.0-beta.6` (`9e9c02a`) and passed unit tests plus all external-judge CI gates, though they have **not** been independently re-audited yet:

1. **Lock-free multi-chapter book pagination (`W-01`, `W-13`).** Replaced per-page mutex scans and parallel chapter cache rebuilds with lock-free per-chapter `AtomicUsize` page counts and a zero-allocation `Book::locate()` fast path. Verified against the 368-chapter *War and Peace* (`> 100 s` down to `5.9 s`) and CHM (`29–33 s` down to `1.2–1.6 s`) audit benchmarks, plus a 300-chapter regression unit test.
2. **Real-document PDF/UA-1 and PDF/UA-2 writing (`W-02`, `W-03`, `W-04`, `W-06`, `W-10`).** Added post-write `check_conformance` in `convert --pdfua`, Private Use Area glyph detection (`ISO 14289-2, 8.4.3`) across all font types, and ISO 32005 Table 5 nesting rules. Added `H1`–`H6` heading clamping, RTF/DOC LCID language detection, `--title`/`--lang` forwarding across all formats, and `MAX_TABLE_COLS = 1,024` guards. Real Office alt text now respects `draw:decorative="true"` and filters placeholders, while PDF 2.0 namespace upgrades are idempotent.
3. **Honest `tag --auto`, spreadsheets, ODP/HWPX, and PDF/A separation checks (`W-05`, `W-07`, `W-08`, `W-09`, `W-11`, `W-12`, `W-14`).** Preserved existing author `/Alt` strings across `--force` and indirect `/Properties` MCIDs, and broke merged `> 20`-figure groups at distinct author alt text. Capped styled empty spreadsheet rows and columns (`MAX_STYLED_GAP_ROWS = 12`, `MAX_STYLED_GAP_COLS = 12`) with numeric `nowrap`. Improved ODP and HWPX extraction, and scanned inline `/ColorSpace` dictionaries and Form XObjects for `/Separation` conflicts.
4. **Dependency security update (`RUSTSEC-2026-0752`).** Upgraded `zbus` and `zbus_macros` to `5.19.3` in `Cargo.lock`.

---

## Continuous CI Regression & External-Judge Gates

Every push to `main` runs automated CI checks on Ubuntu Linux x86_64 GitHub Actions runners (`--release`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`). Following the audit rule (*"Never let RuPDF be the only judge of RuPDF"*), CI runs four external-program verification gates on every push.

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

CI runs `rupdf-parity ci-bench` on 10 multi-page fixtures in RAM-backed `/dev/shm` with cyclic engine rotation (150 DPI, 5 runs/cell, `--max-median-ratio 1.15`, `--max-single-ratio 2.5`). Real-PDF fixtures guard a 1-bit scan (`decode_packed_1bit`), an unembedded `Arial`/`TimesNewRoman` PDF, a 1,500-command dense vector report, and nested LaTeX/Typst plots alongside the 3 KB bomb. On `v0.1.0-beta.6` (`9e9c02a`), CI measured **`0.94×` MuPDF** / **`0.68×` PDFium** overall, and the 1,017-PDF Wild Corpus passed with **`0` bugs**.

### Gate C: External-Judge Gates, `veraPDF` Ratchet, Fuzz & Release Asset Checks

| CI Gate | Scope | Verified `v0.1.0-beta.6` (`9e9c02a`) Result & Gate |
|---|---|---|
| **External `veraPDF 1.30.4` 37-Element PDF/UA Matrix** | All 37 HTML/Markdown page elements converted with `--pdfua 1` and `--pdfua 2` | **`37 / 37` PDF/UA-1 (`100%`)** and **`37 / 37` PDF/UA-2 (`100%`)** PASS in external `veraPDF 1.30.4` (`pdfua-writer-matrix --min-ua1 30 --min-ua2 30`). |
| **External `DjVuLibre` Real-File Decoding Gate** | Real `IW44` color photo, `TXTz` text layer, and multi-page `DIRM` DjVu files | Generated by `c44`, `djvused`, and `djvm`. Verified verbatim text and **`MAE = 0.00 / 255`** vs `ddjvu` on both pages (gate `MAE <= 12.0`). |
| **External `clean -S` CFF Pixel & 500-Patch CMYK Gates** | Subsetted CFF font PDFs and 500 coated CMYK patches | `cff-subset-check` **`0.0000%` diff** on `mutool` and `pdftoppm`. `cmyk-500-check` **`1.418`** avg CIE76 (`K=100%`: **`1.210`**) vs `mutool` and `pdfium`. |
| **Full Public `veraPDF` Corpus Ratchet (`verapdf-accuracy`)** | Full 2,475-file [`veraPDF/veraPDF-corpus`](https://github.com/veraPDF/veraPDF-corpus) (`PDF_A-1b`, `PDF_A-2b`, `PDF_A-4`, `PDF_UA-1`, `PDF_UA-2`) | Passed ratchet (`--min-tp 1250 --max-fp 45`) with `0` PDF/UA-1 and `0` PDF/UA-2 false positives, including new `8.4.3` PUA and ISO 32005 Table 5 rules. |
| **External `veraPDF 2b` + Visible Signature & `pdfsig`** | `rupdf pdfa --level 2b` + `rupdf sign --visible` + PAdES SHA-256 | Verified with external `veraPDF --flavour 2b` (`CONFORMANT`) and Poppler `pdfsig` (`Signature is Valid.`). |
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
