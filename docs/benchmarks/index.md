# Benchmarks & Verification

RuPDF reports two distinct sets of measurements so you can evaluate real-world performance without cold-start distortion or corpus overfitting:

1. **[Independent Unseen-Corpus Benchmarks](#independent-unseen-corpus-benchmarks-start-up-removed)** — Run on **572 unseen real-world PDFs** (1,031 pages from GovDocs1 and SafeDocs web collections never used during development), **12 long 100-page books**, **3,000 randomly damaged files**, **16 hostile DoS files**, **39 redaction hiding places**, and **16 signature tampering attacks**, with **process start-up time removed** from rendering speed comparisons.
2. **[Continuous CI Regression Gates](#continuous-ci-regression-gates)** — Automated checks run on every push to `main` (1,017-PDF 72-DPI page-1 wild-corpus gate, 24-cell cold-process microbenchmark, 53-file SHA-256 parity, `qpdf`, `veraPDF`, `pdfsig`, fuzz-smoke, and multi-format soak).

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0.21%</span>
    <span class="rupdf-stat-label">Standalone outlier rate across <strong>572 unseen PDFs</strong> (1,031 pages) — tying PDFium &amp; hayro, beating MuPDF (<code>0.42%</code>) &amp; Poppler (<code>1.55%</code>)</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">21.2 s</span>
    <span class="rupdf-stat-label"><strong>#1</strong> across 12 &times; 100-page books (1,200 pages, start-up removed) vs MuPDF <code>21.5 s</code> &amp; PDFium <code>23.8 s</code>; <strong><code>3.1 s</code></strong> on 8 threads vs MuPDF <code>7.9 s</code></span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 / 3,000</span>
    <span class="rupdf-stat-label">Crashes &amp; hangs on damaged PDFs (hayro crashed on <code>612</code>, Poppler on <code>1</code>); max hostile draw RAM <strong><code>532 MB</code></strong> vs PDFium <code>5.1 GB</code></span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">36 / 39 &middot; 16 / 16</span>
    <span class="rupdf-stat-label">Redaction hiding places cleaned (vs PyMuPDF <code>19&ndash;25/39</code>) &amp; <code>16/16</code> signature tampering attacks caught</span>
  </div>
</div>

---

## Independent Unseen-Corpus Benchmarks (Start-Up Removed)

**Test environment:** RuPDF `0.1.0` (`1fbb2e9`, `--release`, `#![forbid(unsafe_code)]`), measured 28 December 2026 on an AMD Ryzen 7 6800H running Ubuntu 26.04 under WSL. All engines ran on identical files and identical settings (`150 DPI`, single thread unless noted, uncompressed raster output).

**Versions compared:** [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7), [PDFium 162.0.8230](https://github.com/bblanchon/pdfium-binaries), Poppler `26.01.0`, Xpdf `4.06`, Ghostscript `10.08.0`, hayro `0.10`, pdf.js `6.5.438`, PDFBox `3.0.8`, PyMuPDF `2.3`, pypdf `7.4.2`, pdfminer.six `20260107`, pdf_oxide `0.3.82`, pdf-extract `0.12`, `qpdf 12.4.4`, `pyHanko 0.38.2`, and `veraPDF`.

### 1. Visual Rendering Accuracy (572 Unseen Web and Government PDFs)

Rendered **1,031 pages** from **572 unseen files** (`257` GovDocs1 + `315` SafeDocs web files and papers from the py-pdf benchmark) that RuPDF was never tuned on. Rather than declaring any single engine ground truth, a page counts against an engine **only when the five other engines agree with each other and that engine stands alone** (~950 consensus-judged pages per engine):

| Engine | Standalone Outlier Rate | Outlier Pages | Notes |
|---|---:|---:|---|
| Xpdf `4.06` | `0.00%` | `0` | Consensus tie with top group |
| **RuPDF `0.1.0`** | **`0.21%`** | **`2`** | **98.9% agreement with MuPDF** (MuPDF &amp; PDFium agreed on `96.6%`) |
| PDFium `162.0` | `0.21%` | `2` | Tied with RuPDF &amp; hayro |
| hayro `0.10` | `0.21%` | `2` | Tied with RuPDF &amp; PDFium |
| MuPDF `1.28.7` | `0.42%` | `4` | 2&times; RuPDF's outlier count |
| Poppler `26.01.0` | `1.55%` | `15` | 7.4&times; RuPDF's outlier count |

*(The difference across Xpdf, PDFium, hayro, RuPDF, and MuPDF is only a handful of pages out of ~950 — effectively equal visual accuracy on unseen real-world documents.)*

### 2. Start-Up-Removed Rendering Speed and Memory

CLI microbenchmarks that spawn a fresh process per small file heavily penalize engines with slower process initialization (PDFium takes **`85 ms`** to initialize vs RuPDF's **`11 ms`** and MuPDF's **`7 ms`**). Because applications load a library once, the speed tables below **subtract per-process start-up time** so steady-state engine throughput is compared fairly:

| Engine | 40 Mixed Files (&le;8p each) | 12 Long Books (100p each, 1,200p) | Per-File Ratio vs Engine (95% CI, 40 mixed) | Start-Up | Typical RAM | Peak RAM |
|---|---:|---:|---|---:|---:|---:|
| **RuPDF `0.1.0`** | `12.4 s` | **`21.2 s` (#1)** | `1.00x` | `11 ms` | `32 MB` | `76 MB` |
| PDFium `162.0` | **`10.2 s`** | `23.8 s` | `1.09x` (`0.96–1.24`) | `85 ms` | **`24 MB`** | `34 MB` |
| MuPDF `1.28.7` | `11.6 s` | `21.5 s` | `1.11x` (`0.99–1.24`) | `7 ms` | **`24 MB`** | `48 MB` |
| hayro `0.10` | `13.5 s` | `33.7 s` | `0.76x` (`0.64–0.91`) | **`4 ms`** | `30 MB` | `49 MB` |
| Xpdf `4.06` | `19.8 s` | `51.1 s` | `0.58x` (`0.52–0.66`) | `36 ms` | `20 MB` | **`32 MB`** |
| Poppler `26.01.0` | `21.3 s` | `44.3 s` | `0.56x` (`0.50–0.65`) | `41 ms` | `35 MB` | `53 MB` |

*(Ratio `< 1.00x` means RuPDF is faster; `> 1.00x` means the compared engine is faster. Across the 40 mixed files, RuPDF is within ~10% of MuPDF and PDFium, ~1.8&times; faster than Xpdf/Poppler, and #1 on 1,200-page long books.)*

**Comparison against Ghostscript, pdf.js, and PDFBox (24-file subset, start-up removed):**

| Engine | 24-File Total | Per-File Ratio (RuPDF / Engine) | Start-Up | Typical RAM | Peak RAM |
|---|---:|---:|---:|---:|---:|
| **RuPDF `0.1.0`** | **`7.4 s`** | `1.00x` | **`11 ms`** | **`32 MB`** | **`76 MB`** |
| Ghostscript `10.08.0` | `19.6 s` | **`0.33x`** (~3.0&times; faster) | `245 ms` | `39 MB` | `79 MB` |
| pdf.js `6.5.438` | `33.2 s` | **`0.18x`** (~5.6&times; faster) | `1,282 ms` | `514 MB` | `603 MB` |
| PDFBox `3.0.8` | `44.7 s` | **`0.14x`** (~7.1&times; faster) | `788 ms` | `247 MB` | `332 MB` |

### 3. Multi-Threaded Scaling (8 Threads, 300 Pages from 5 Documents)

Single run, start-up included:

| Configuration | Wall Time (300 pages) | Speedup vs 1-Thread MuPDF |
|---|---:|---:|
| **RuPDF (`-T 8`, 8 threads)** | **`3.1 s`** | **3.81&times;** (**2.55&times; faster** than MuPDF 8-thread CLI) |
| MuPDF CLI (8 threads) | `7.9 s` | `1.49x` |
| RuPDF (1 thread) | `9.3 s` | `1.27x` |
| MuPDF CLI (1 thread) | `11.8 s` | `1.00x` |

*(Note: MuPDF's `mutool` CLI parallelizes band painting within a page rather than scheduling whole pages across threads; custom library callers can schedule MuPDF pages concurrently across separate `fz_context`s. PDFium does not support concurrent multi-threaded rendering in one process.)*

### 4. Hostile & Damaged Files

**3,000 randomly damaged real-world PDFs:**

| Engine | Opened | Refused Cleanly | Crashed | Hung (>15 s) |
|---|---:|---:|---:|---:|
| **RuPDF `0.1.0`** | **`2,585`** | `415` | **`0`** | **`0`** |
| MuPDF `1.28.7` | `1,748` | `1,252` | **`0`** | **`0`** |
| PDFium `162.0` | `1,746` | `1,254` | **`0`** | **`0`** |
| Poppler `26.01.0` | `1,631` | `1,368` | `1` | **`0`** |
| hayro `0.10` | `2,388` | `0` | `612` | **`0`** |

!!! note "Honest Caveat on Damaged-File Recovery"
    "Opened" is not identical to "visibly repaired": on a 260-file sample of damaged PDFs that only RuPDF opened, 46% rendered identically to the undamaged original, 17% rendered altered content, and 36% rendered blank pages. Starting in **`v0.1.0-beta.1`**, RuPDF emits explicit warnings for blank/damaged pages and unsupported decoders (such as AVIF) and provides global `--strict-warnings` so pipelines can fail fast on any warning.

**16 adversarial DoS files (nested Form XObjects, 60k&times;60k pixel headers, 2M short lines, 10k transparent groups):**

- **Peak draw memory:** RuPDF capped at **`532 MB`** vs PDFium **`5.1 GB`**.
- **20-second timeout hits:** RuPDF `2/16` (vs MuPDF `3`, PDFium `3`, Ghostscript `5`, Poppler `7`, hayro `1` + `3` crashes).
- **Hardening landed for `v0.1.0-beta.1`:** Added hard nested-form & character caps in `rupdf-stext`, pre-allocation dimension/ratio caps in `rupdf-render` & `rupdf-codec`, and global CLI `--timeout <secs>` watchdog cancellation.

### 5. Redaction, Digital Signatures, Saving & Text Extraction

| Security / Quality Dimension | RuPDF Result | Comparison & Notes |
|---|---|---|
| **Redaction thoroughness (39 hiding places)** | **`36 / 39` secrets removed** | vs PyMuPDF `19 / 39` default, `25 / 39` with extra clean-up. `v0.1.0-beta.1` adds `--scrub-attachments`, uninspected-attachment warnings, exit code `3` on zero matches or uninspected attachments, and quote/dash normalization. |
| **Signature tampering detection (16 attacks)** | **`16 / 16` caught** | Matched `pyHanko 0.38.2` (`16/16`). Poppler `pdfsig` reported valid on 11 with only a partial-coverage note. `v0.1.0-beta.1` also handles harmless unused trailing objects without false `INVALID` verdicts. |
| **Lossless rewrite fidelity (224 real PDFs)** | **`224 / 224` unchanged** | Zero visual or text drift in normal modes; lossless size **`92.0%`** of original (vs MuPDF `92.4%`). |
| **Text extraction (pre-beta baseline, 254 unseen web files)** | `96.24%` words (`89.96%` with order); `94.35%` on 15 papers | Behind PDFium (`97.85%` / `98.22%`) and MuPDF (`97.11%` / `97.93%`) in the 28 Dec audit due to three issues now fixed in `v0.1.0-beta.1`: Apple Mac `/ToUnicode` tab-to-space fallback, dropped dot leaders/top page numbers, and block-sorting order (plus `--order stream`). |

!!! info "Independent Benchmark Caveats"
    Measured on a single machine (Ryzen 7 6800H, Ubuntu/WSL) on a predominantly English corpus. Speed differences under ~10% are within measurement noise. Desktop viewer, mobile SDKs, and Python/Java/C#/WASM bindings were not part of that CLI audit. For PDF/A archival certification, continue running external **`veraPDF`** alongside RuPDF's built-in validator while conformance rules expand.

---

## Continuous CI Regression Gates

In addition to the unseen-corpus benchmarks above, every push to `main` runs automated CI regression checks on Ubuntu Linux x86_64 GitHub Actions runners (`--release`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`):

### Gate A — 1,017-PDF Wild-Corpus Page-1 Regression Gate (72 DPI)

CI fetches **1,017 real-world PDFs** from five public open-source test collections (`mozilla/pdf.js`, `qpdf/qpdf`, `veraPDF/veraPDF-corpus`, `py-pdf/sample-files`, `pdf-association/safedocs`) and compares `RuPDF`, `MuPDF 1.28.7`, and `PDFium 162.0` on **page 1 at 72 DPI** (`--max-bugs 0`, 15 s timeout, 4 workers).

!!! warning "Regression Gate, Not an Unseen Benchmark"
    Because RuPDF bugs discovered on these public test suites were fixed against them, this 1,017-PDF suite is a **72-DPI page-1 regression gate** guarding against regressions, panics, and timeouts — **not** an unseen accuracy benchmark. Use the [572 unseen GovDocs1 + SafeDocs benchmark](#1-visual-rendering-accuracy-572-unseen-web-and-government-pdfs) above for unbiased out-of-sample visual fidelity.

| Upstream Suite | Total | `OK` | `ENGINE_VARIANCE` | `ALL_REJECT` | Visual Bugs | Text Bugs | Open Diffs | Page Diffs | Timeouts | Panics |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| [`pdf.js`](https://github.com/mozilla/pdf.js) | 450 | 231 | 215 | 4 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`qpdf`](https://github.com/qpdf/qpdf) | 250 | 201 | 31 | 18 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`veraPDF`](https://github.com/veraPDF/veraPDF-corpus) | 250 | 229 | 21 | 0 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`pypdf`](https://github.com/py-pdf/sample-files) | 41 | 27 | 13 | 1 | **0** | **0** | **0** | **0** | **0** | **0** |
| [`SafeDocs`](https://github.com/pdf-association/safedocs) | 26 | 8 | 13 | 5 | **0** | **0** | **0** | **0** | **0** | **0** |
| **Total** | **1,017** | **696 (68.4%)** | **293 (28.8%)** | **28 (2.8%)** | **0** | **0** | **0** | **0** | **0** | **0** |

!!! info "Understanding `ALL_REJECT` (28 files) and `ENGINE_VARIANCE` (293 files)"
    - **`ALL_REJECT` (`28 / 1,017`)** is **not** a RuPDF failure: all three engines (`RuPDF`, `MuPDF 1.28.7`, and `PDFium 162.0`) unanimously rejected the file or reported `0` pages without crashing or hanging (password-protected fixtures run without a password, intentionally 0-page fixtures, and deliberately non-PDF/corrupt negative tests). Whenever MuPDF and PDFium open a file that RuPDF fails to open, the gate records an `OPEN_DIFF` failure (`0 / 1,017`).
    - **`ENGINE_VARIANCE` (`293 / 1,017`)** marks files where `MuPDF 1.28.7` and `PDFium 162.0` disagreed with each other (for example, unembedded-font substitution differences, hinting/anti-aliasing variations, or damaged-PDF recovery heuristics where no single reference image exists).

**3-Way Pairwise Visual & Text Metrics on the 1,017-PDF Regression Gate (Page 1, 72 DPI):**

| Visual Comparison Pair | Shared Files | Median PSNR | Mean Finite PSNR | Bit-Exact Pages | `>= 28 dB` | `>= 35 dB` |
|---|---:|---:|---:|---:|---:|---:|
| **`RuPDF` vs `MuPDF 1.28.7`** | 954 | `46.86 dB` | `44.96 dB` | 94 | `89.5%` | `78.4%` |
| **`RuPDF` vs `PDFium 162.0`** | 975 | `41.38 dB` | `40.34 dB` | 120 | `81.5%` | `65.5%` |
| `MuPDF 1.28.7` vs `PDFium 162.0` *(inter-oracle)* | 949 | `41.06 dB` | `39.85 dB` | 91 | `79.1%` | `63.4%` |

### Gate B — 24-Cell CI Cold-Process Microbenchmark (`rupdf-parity ci-bench`)

CI also runs `rupdf-parity ci-bench --out-dir target/parity --max-median-ratio 2.0` on **6 small multi-page fixtures** (pages 1–3, 150 DPI, 5 cold-process runs per cell) to catch accidental performance regressions on pull requests.

!!! warning "Start-Up Time Caveat for Cold-Process CI Numbers"
    Because `ci-bench` spawns a fresh CLI process for small 3-page documents, **process startup overhead dominates short cells** (PDFium takes ~85 ms to initialize vs RuPDF ~11 ms and MuPDF ~7 ms). On those 6 small fixtures, cold-process `draw-150dpi` medians measure `28.77 ms` for RuPDF (`0.847x` MuPDF `1.28.7`, `0.520x` PDFium `162.0`), `text` `8.68 ms` (`0.941x` MuPDF, `0.789x` PDFium), `info` `2.66 ms` (`0.993x` MuPDF), and `clean` `1.200x` MuPDF (`0.489x` on the 1,000-page fixture).

    **Do not extrapolate cold-process small-file ratios to steady-state server throughput.** For fair engine-to-engine speed comparisons, use the [start-up-removed unseen-corpus benchmarks](#2-start-up-removed-rendering-speed-and-memory) above (`12.4 s` vs `11.6 s` MuPDF / `10.2 s` PDFium on 40 mixed files; `21.2 s` #1 vs `21.5 s` MuPDF / `23.8 s` PDFium on 1,200 book pages).

### Gate C — Locked Parity, Structural, Fuzz & Soak CI Checks

| CI Gate | Scope | Verified Result |
|---|---|---|
| **53-File SHA-256 Parity (`ci-report --dpi 150`)** | 53 external files + encrypted + 18 damaged + 6 Office docs | `50/50` planted mutations, `45/45` 3-way page counts, `104/104` floor ratchet, `6/6` Office superset (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`) |
| **Structural & Linearization Validation (`qpdf 12.3.2`)** | Output of `bake`, `clean`, `clean -l`, `clean-gz`, `merge`, `poster`, `trim` | `qpdf --check` &amp; `qpdf --check-linearization` automated in CI |
| **External PDF/A Validation (`veraPDF 1.30.4`)** | Built-in writer output &amp; veraPDF accuracy checks | Checked against [`veraPDF 1.30.4`](https://verapdf.org/) in CI |
| **External Signature Verification (Poppler `pdfsig`)** | PAdES SHA-256 signed PDF written by RuPDF | `Signature is Valid.` |
| **Parser Fuzz-Smoke** | 2,500 deterministic iterations across all 13 parser categories | **`0` panics** |
| **Multi-Format Soak** | 1,000 mixed-format documents | **`0` broken valid, `0` panics, `0` timeouts** |
| **Cross-OS, Cross-Arch &amp; Bindings** | Linux x64/ARM64, Windows x64, macOS ARM64, C/C++/C#, Python, Java, live Node `.wasm` | Automated on every push |

---

## Safe-Rust Rasterizer Architecture Notes

RuPDF achieves C/C++-class rendering throughput under `#![forbid(unsafe_code)]` via five architectural optimizations in `rupdf-render`, `rupdf-font`, and `rupdf-pdf`:

1. **Exact fixed-point DDA & inline rounding** — Avoids per-pixel `libm` calls inside edge/scanline loops via 32.32 fixed-point row stepping (`RowDda`).
2. **Dense small-bbox rasterizer & direct RGB8 blitters** — `Storage::Dense` (`<= 4096 px`) avoids per-glyph cell sorting and multi-`Vec` coverage allocations, paired with direct RGB8 blitters and tiled solid fills.
3. **Lock-free per-font `GlyphOutlineCache`** — `OnceLock` dense outline table (up to 4,096 glyphs + bounded sparse fallback) decodes CFF/glyf outlines once per glyph rather than per placement.
4. **2,048-slot L1 glyph cache + persistent `RenderScratch` + direct streaming** — Whole-page PDFs stream directly via `PdfDocument::interpret_into` without materializing an intermediate `DisplayList`.
5. **Continuous-ribbon curve strokes** — Merges smooth curve segments into closed ribbon polygons to cut active edge counts roughly 4&times;.
