# Benchmarks & Verification

RuPDF reports two distinct sets of measurements so you can evaluate real-world behavior without cold-start distortion or corpus overfitting:

1. **[Independent Audit Benchmarks (29 December 2026)](#independent-audit-benchmarks-29-december-2026).** Measured on **572 real-world web and government PDFs** (1,031 pages from GovDocs1 and SafeDocs), **12 long 100-page books**, **5,000 randomly damaged files**, and **16 hostile DoS files**. The audit also tested **254 web text files**, **39 redaction hiding places**, and **16 signature tampering attacks**, reporting both **work-only** (start-up removed) and **one-start-per-file** timings.
2. **[Continuous CI Regression Gates](#continuous-ci-regression-gates).** Automated checks run on every push to `main`. They cover the 1,017-PDF 72-DPI page-1 wild-corpus gate, full public `veraPDF` corpus accuracy ratchet, tightened `ci-bench` microbenchmark, 53-file SHA-256 parity, `qpdf`, `pdfsig`, fuzz-smoke, and multi-format soak.

!!! info "Benchmark Freshness & Held-Out Policy"
    The 572-file corpus was completely unseen when first audited on 28 December 2026. Several findings from the 28–29 December independent audits have since guided bug fixes in `v0.1.0-beta.1` and `v0.1.0-beta.2`, so these files are no longer strictly unseen for future builds. Subsequent release benchmarks will be validated against a fresh held-out corpus split that is never inspected during development.

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0.21%</span>
    <span class="rupdf-stat-label">Standalone outlier rate across <strong>572 PDFs</strong> (<code>2/952</code> pages), tying PDFium &amp; hayro. Ahead of MuPDF (<code>0.41%</code>) &amp; Poppler (<code>1.54%</code>), with <code>98.9%</code> MuPDF agreement.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">27.7 s &middot; 3.7 s</span>
    <span class="rupdf-stat-label"><strong>Tie</strong> with MuPDF (<code>27.8 s</code>) &amp; PDFium (<code>28.1 s</code>) on 1,200 book pages (work only). Runs <strong><code>3.7 s</code></strong> on 8 threads vs MuPDF CLI <code>9.0 s</code> (<code>~2.5&times;</code>).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 / 5,000</span>
    <span class="rupdf-stat-label">Crashes &amp; hangs on damaged PDFs (<code>4,330</code> opened, <code>670</code> refused, while hayro crashed on <code>986</code>). Max hostile draw RAM is <strong><code>532 MB</code></strong> vs PDFium <code>5.1 GB</code>.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">36 / 39 &middot; 16 / 16</span>
    <span class="rupdf-stat-label">Default redaction cleanup (<code>beta.2</code> adds <code>/AF</code> scrubbing &amp; mandatory post-save scan) and <code>16/16</code> signature tampering attacks caught.</span>
  </div>
</div>

---

## Independent Audit Benchmarks (29 December 2026)

**Test environment:** RuPDF `v0.1.0-beta.1` release binaries (`#![forbid(unsafe_code)]`), measured 29 December 2026 on an AMD Ryzen 7 6800H running Ubuntu 26.04 under WSL. All tools ran on identical files with identical settings (`150 DPI`, single thread unless noted, uncompressed raster output). Each timing is the **median of three runs** (two runs for the 12 long books).

**Versions compared:** Raster comparisons ran [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7), [PDFium 162.0.8230](https://github.com/bblanchon/pdfium-binaries), Poppler `26.01.0`, Xpdf `4.06`, and hayro `0.10`. Extended speed runs added Ghostscript `10.08.0`, pdf.js `6.5.438`, and PDFBox `3.0.8`. Text, redaction, rewrite, signing, and conformance checks added PyMuPDF `2.3`, pypdf `7.4.2`, `qpdf 12.4.4`, `pyHanko 0.38.2`, and `veraPDF`.

### 1. Visual Rendering Accuracy (572 Web and Government PDFs)

Rendered **1,031 pages** from **572 web and government files** (`257` GovDocs1 + `315` SafeDocs web files and papers). Rather than declaring any single engine ground truth, a page counts against an engine **only when the five other engines agree with each other and that engine stands alone**:

| Engine | Standalone Outlier Pages | Outlier Share | Notes |
|---|---:|---:|---|
| Xpdf `4.06` | `0 / 956` | `0.00%` | Consensus tie with top group |
| **RuPDF beta** | **`2 / 952`** | **`0.21%`** | **98.9% agreement with MuPDF** (both pages in `351599.pdf`, pages 4–5) |
| hayro `0.10` | `2 / 957` | `0.21%` | Tied with RuPDF &amp; PDFium |
| PDFium `162.0` | `2 / 967` | `0.21%` | Tied with RuPDF &amp; hayro |
| MuPDF `1.28.7` | `4 / 965` | `0.41%` | Within noise of top group |
| Poppler `26.01.0` | `15 / 973` | `1.54%` | Highest outlier rate in group |

*(All five leading engines (Xpdf, RuPDF, hayro, PDFium, and MuPDF) differ on only 0 to 4 pages out of ~960. In `v0.1.0-beta.2`, RuPDF aligns its built-in `DeviceCMYK` inks to standard coated-paper inks with an opt-in pure-black toggle. This addresses the 2 remaining CMYK outlier pages in `351599.pdf` while keeping embedded ICC profiles authoritative.)*

### 2. Rendering Speed, Start-Up & Memory

Two real-world scenarios produce different answers, so both are reported side by side:

- **Work only:** Subtracts per-process start-up time and any one-time host font scan to represent a long-running server or desktop app that loads the library once.
- **One program start per file:** Subtracts nothing, representing shell scripts and short-lived CLI invocations.

#### 40 Mixed Files (&le;8 Pages Each, 150 DPI, Median of 3 Runs)

| Engine | Work Only | RuPDF / Tool (95% Range) | One Start Per File | RuPDF / Tool (95% Range) |
|---|---:|---|---:|---|
| **RuPDF beta** | `11.7 s` | `1.00` | `12.0 s` | `1.00` |
| PDFium `162.0` | **`10.7 s`** | `1.04` (`0.93–1.16`) | `13.4 s` | `0.82` (`0.73–0.92`) |
| MuPDF `1.28.7` | `11.0 s` | `1.13` (`1.02–1.28`) | **`11.2 s`** | `1.13` (`1.02–1.27`) |
| hayro `0.10` | `13.3 s` | `0.77` (`0.66–0.92`) | `13.4 s` | `0.78` (`0.67–0.93`) |
| Xpdf `4.06` | `17.7 s` | `0.63` (`0.55–0.71`) | `19.2 s` | `0.58` (`0.52–0.66`) |
| Poppler `26.01.0` | `19.8 s` | `0.59` (`0.52–0.67`) | `21.7 s` | `0.53` (`0.48–0.60`) |

*(A ratio `< 1.00` means RuPDF is faster, while `> 1.00` means the compared engine is faster. MuPDF is slightly faster than RuPDF on mixed files in both modes. PDFium is slightly faster work-only and slower per-file when a host font scan triggers.)*

#### 12 Long Books (100 Pages Each = 1,200 Pages, Work Only, Median of 2 Runs)

| Engine | Total Time (1,200 Pages) | Standing |
|---|---:|---|
| **RuPDF beta** | `27.7 s` | Statistical tie with MuPDF &amp; PDFium (~1% spread) |
| MuPDF `1.28.7` | `27.8 s` | Statistical tie with RuPDF &amp; PDFium |
| PDFium `162.0` | `28.1 s` | Statistical tie with RuPDF &amp; MuPDF |
| hayro `0.10` | `39.8 s` | ~1.44&times; slower |
| Poppler `26.01.0` | `50.3 s` | ~1.82&times; slower |
| Xpdf `4.06` | `57.9 s` | ~2.09&times; slower |

#### Process Start-Up & One-Time System Font Scan

Earlier drafts misstated PDFium's blank-page start-up time by attributing its one-time host font search to process initialization. Separating blank pages from pages referencing an unembedded font shows the true breakdown:

| Engine | Blank Page Start-Up | Page With Unembedded Font (One-Time Font Scan) | Typical RAM (40 Mixed) |
|---|---:|---:|---:|
| PDFium `162.0` | **`3 ms`** | `94 ms` | `24 MB` |
| hayro `0.10` | `4 ms` | **`4 ms`** | `30 MB` |
| MuPDF `1.28.7` | `5 ms` | `13 ms` | `24 MB` |
| **RuPDF beta** | `5 ms` | `9 ms` | `31 MB` |
| Poppler `26.01.0` | `21 ms` | `48 ms` | `35 MB` |
| Xpdf `4.06` | `37 ms` | `38 ms` | **`20 MB`** |

#### Comparison Against Ghostscript, pdf.js & PDFBox (24-File Subset, 28 Dec Audit, Work Only)

Not re-timed on 29 December. Included here for order-of-magnitude comparison against interpreter, browser-JS, and JVM engines:

| Engine | 24-File Total (Work Only) | Per-File Ratio (RuPDF / Engine) | Typical RAM | Peak RAM |
|---|---:|---:|---:|---:|
| **RuPDF `0.1.0`** | **`7.4 s`** | `1.00x` | **`32 MB`** | **`76 MB`** |
| Ghostscript `10.08.0` | `19.6 s` | **`0.33x`** (~3.0&times; faster) | `39 MB` | `79 MB` |
| pdf.js `6.5.438` | `33.2 s` | **`0.18x`** (~5.6&times; faster) | `514 MB` | `603 MB` |
| PDFBox `3.0.8` | `44.7 s` | **`0.14x`** (~7.1&times; faster) | `247 MB` | `332 MB` |

### 3. Multi-Threaded Scaling (8 Threads, 300 Pages from 5 Documents)

Start-up included, **median of three runs** (29 December 2026):

| Configuration | 1 Thread | 8 Threads | Notes |
|---|---:|---:|---|
| **RuPDF beta (`rupdf draw -T 8`)** | `9.6 s` | **`3.7 s`** | **~2.5&times; faster** than `mutool` CLI at 8 threads |
| MuPDF CLI (`mutool draw -T 8`) | `13.0 s` | `9.0 s` | CLI-to-CLI comparison only (see note below) |

!!! note "CLI vs Library Parallelism"
    This benchmark compares the **MuPDF command-line tool (`mutool`)** against `rupdf draw`. `mutool` parallelizes band painting within a page rather than scheduling whole pages across threads. An application calling the MuPDF C library directly can dispatch separate pages across threads using independent `fz_context` handles. PDFium does not support concurrent multi-threaded rendering in one process.

### 4. Hostile & Damaged Files

**5,000 randomly damaged real-world PDFs (29 December 2026):**

| Engine | Opened (of 5,000) | Refused Cleanly | Crashed | Hung (>15 s) |
|---|---:|---:|---:|---:|
| **RuPDF beta** | **`4,330`** | `670` | **`0`** | **`0`** |
| hayro `0.10` | `4,014` | `0` | `986` | **`0`** |
| MuPDF `1.28.7` | `2,919` | `2,081` | **`0`** | **`0`** |
| PDFium `162.0` | `2,892` | `2,107` | **`0`** | `1` |
| Poppler `26.01.0` | `2,700` | `2,297` | `1` | `2` |

!!! note "Honest Caveat on Damaged-File Recovery"
    "Opened" does not guarantee a visibly repaired page. Among 260 damaged files that RuPDF opened while MuPDF and PDFium refused them, **96 (`37%`) rendered blank** even though the undamaged original was not blank. RuPDF emitted an explicit warning in **all 260 cases**, and passing `--strict-warnings` exits with code `3` so automated pipelines can reject degraded recoveries immediately.

**16 adversarial DoS files (nested Form XObjects, 60k&times;60k pixel headers, 2M short lines, 10k transparent groups):**

- **Peak draw memory:** RuPDF capped at **`532 MB`** vs PDFium **`5.1 GB`**.
- **60,000&times;60,000 pixel image bomb:** Reduced to **`42 ms`** (down from `13 s`), and `--timeout 5` halted runaway jobs cleanly after 5–6 seconds.
- **Hardening landed in `v0.1.0-beta.2`:** Enforces nested Form XObject, event, and character budgets **during page interpretation** before `DisplayList` allocation, closing the 3 KB / 2.9 GB nested-form text extraction case. It also adds dirty-rectangle transparency layer compositing (eliminating >20 s on 10,000 stacked transparency groups), row-bucketed scanline rasterization, and clip-bounded shading mesh triangles (fixing damaged `perf_shadings_mesh_patches.pdf`).

### 5. Text Extraction, Redaction, Digital Signatures & Lossless Saving

| Quality / Security Dimension | RuPDF Result (29 Dec Audit) | Comparison & `v0.1.0-beta.2` Notes |
|---|---|---|
| **Text extraction (254 web files)** | **`97.22%` words** (`90.20%` with order) | Beat MuPDF (`97.11%` / `97.93%`) and Poppler (`97.14%` / `89.62%`) on word recall, while trailing PDFium (`97.85%` / `98.22%`) and pypdf (`97.38%` / `98.11%`) on ordering. On 39 files (1 start/file), text extraction took `2.0 s` for MuPDF and Poppler, `2.2 s` for RuPDF, `2.4 s` for Xpdf, and `3.8 s` for PDFium. `v0.1.0-beta.2` lands space+dot multi-char glyph preservation, letter-spacing tracking, baseline line joining, and per-page plain-text ordering. |
| **Redaction thoroughness (39 hiding places)** | **`36 / 39` secrets removed** *(default mode, without `--scrub-attachments`)* | vs PyMuPDF `19 / 39` default, `25 / 39` extra clean-up. The 29 Dec audit exposed an `/AF` associated-file leak when `--scrub-attachments` was used. **`v0.1.0-beta.2`** removes all document/page `/AF` links, nullifies underlying `/EF` streams, warns on `/AF`-only attachments, and adds a **mandatory post-save re-open scan** that deletes the output and exits `3` if any redacted term survives. |
| **Signature tampering detection (16 attacks + 5 valid)** | **`21 / 21` judged accurately** (`16/16` tampered caught) | Matched `pyHanko 0.38.2` (`21/21`). Harmless trailing unused objects are handled without false `INVALID` verdicts. |
| **Lossless rewrite fidelity (160 files, 6 modes)** | **`160 / 160` unchanged** | Zero page, visual, or word drift, and `qpdf` found zero new faults. Smallest lossless size reached **`93.0%`** of original (vs MuPDF `93.7%`). |
| **EPS reading (`DocumentFormat::Eps`)** | Bounded pure-Rust PostScript subset | `v0.1.0-beta.1` opened only 3/68 local EPS files because `copy` and control-flow operators were absent. `v0.1.0-beta.2` adds `copy`, bounded `if`/`ifelse`/`for`/`repeat`/`loop`/`exit` (strictly step/depth/memory-capped), common prolog operators, and names any unsupported operator explicitly. |

!!! info "Independent Benchmark Caveats"
    Measured on a single machine (Ryzen 7 6800H, Ubuntu 26.04/WSL) on a predominantly English corpus. Differences under ~5–10% are within measurement noise. macOS, Android, iOS, ARM, OCR, XFA, PDF/X, and right-to-left / CJK groups were not benchmarked in this audit. For legally binding PDF/A archival certification, continue running external **[`veraPDF`](https://verapdf.org/)** alongside RuPDF.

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

**3-Way Pairwise Visual Metrics on the 1,017-PDF Regression Gate (Page 1, 72 DPI):**

| Visual Comparison Pair | Shared Files | Median PSNR | Mean Finite PSNR | Bit-Exact Pages | `>= 28 dB` | `>= 35 dB` |
|---|---:|---:|---:|---:|---:|---:|
| **`RuPDF` vs `MuPDF 1.28.7`** | 954 | `46.86 dB` | `44.96 dB` | 94 | `89.5%` | `78.4%` |
| **`RuPDF` vs `PDFium 162.0`** | 975 | `41.38 dB` | `40.34 dB` | 120 | `81.5%` | `65.5%` |
| `MuPDF 1.28.7` vs `PDFium 162.0` *(inter-oracle)* | 949 | `41.06 dB` | `39.85 dB` | 91 | `79.1%` | `63.4%` |

### Gate B: 24-Cell CI Cold-Process Microbenchmark (`rupdf-parity ci-bench`)

CI runs `rupdf-parity ci-bench` on **6 small multi-page fixtures** (pages 1–3, 150 DPI, 5 cold-process runs per cell) with tightened `--max-median-ratio` and `--max-single-ratio` gates to catch performance regressions on pull requests.

!!! warning "Start-Up & Font-Scan Caveat for Cold-Process CI Numbers"
    Because `ci-bench` spawns a fresh CLI process for short 3-page documents, short cells are strongly influenced by process start-up (`3 ms` PDFium, `5 ms` RuPDF/MuPDF). One-time host font scanning on unembedded fonts (`94 ms` PDFium vs `9 ms` RuPDF and `13 ms` MuPDF) also skews short cells. **Do not extrapolate cold-process small-file ratios to steady-state server throughput.** Use the [29 December work-only and per-file tables](#2-rendering-speed-start-up-memory) above for engine-to-engine comparisons.

### Gate C: Full `veraPDF` Corpus Ratchet, Parity, Fuzz & Consumer Smoke Checks

| CI Gate | Scope | Verified Mechanism |
|---|---|---|
| **Full Public `veraPDF` Corpus Ratchet (`verapdf-accuracy`)** | Full 2,000+ file [`veraPDF/veraPDF-corpus`](https://github.com/veraPDF/veraPDF-corpus) (`PDF_A-1b`, `PDF_A-2b`, `PDF_A-4`, `PDF_UA-1`, `PDF_UA-2`) | Reports exact per-level TP/FN/FP/TN counts and enforces monotonic `--min-tp` / `--max-fp` floors so PDF/A and PDF/UA detection can only improve. |
| **53-File SHA-256 Parity (`ci-report --dpi 150`)** | 53 external files + encrypted + 18 damaged + 6 Office docs | `50/50` planted mutations, `45/45` 3-way page counts, `104/104` floor ratchet, `6/6` Office superset (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`). |
| **Structural & Linearization Validation (`qpdf`)** | Output of `bake`, `clean`, `clean -l`, `clean-gz`, `merge`, `poster`, `trim` | `qpdf --check` &amp; `qpdf --check-linearization` automated in CI. |
| **External Signature Verification (Poppler `pdfsig`)** | PAdES SHA-256 signed PDF written by RuPDF | `Signature is Valid.` |
| **Parser Fuzz-Smoke & Multi-Format Soak** | 2,500 deterministic iterations across all 13 parser categories + 1,000 mixed-format docs | **`0` panics, `0` timeouts, `0` broken valid docs**. |
| **Release Consumer Smoke Tests** | Clean Debian 12 (`glibc 2.36`), Node 22 (`@rupdf/wasm` packed tarball), JVM 17 (release JAR without `-Djava.library.path`), and Python (`pyrupdf` wheel) | Automated pre-publish release gate verifying real-world end-user installs. |

---

## Safe-Rust Rasterizer Architecture Notes

RuPDF achieves C/C++-class rendering throughput under `#![forbid(unsafe_code)]` via safe-Rust optimizations across `rupdf-render`, `rupdf-color`, `rupdf-font`, `rupdf-pdf`, and `rupdf-cli`:

1. **Row-bucketed rasterizer & fixed-point DDA.** Buckets edge cells per scanline row, fast-paths axis-aligned rectangles and short segments, and skips clipped-out outlines before flattening. Hot coverage and blit loops operate over fixed-width safe slices for LLVM auto-vectorization.
2. **Direct 1-bit bitmap downsampling & precomputed tiling patterns.** Downsamples packed 1-bit scans via `u64::count_ones()` without 7&times; byte expansion, and precomputes axis-aligned repeating tiling patterns once per row set.
3. **Dirty-rect transparency layers & clipped shading meshes.** Composites only the painted bounding box of each transparency group (skipping empty groups) and clips oversized Gouraud/Coons/Tensor triangles to the page before scanline filling.
4. **ICC LUT caching & lazy disk-cached system font index.** Caches recent color conversions, pre-baked 8-bit sRGB LUT outputs, and font metadata across runs. Host font scans run only when a glyph genuinely needs fallback, and skip entirely when PDF widths and `/ToUnicode` suffice for text extraction.
5. **Per-thread pixmap reuse & heavy-page-first scheduling.** Gives each worker thread a reusable `Pixmap` buffer and schedules heavy pages first. Tail heavy pages split into bands across idle threads while finished pages stream to `stdout` in order.
