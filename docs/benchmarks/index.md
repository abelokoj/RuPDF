# Benchmarks & Verification

RuPDF reports two distinct sets of measurements so you can evaluate real-world behavior without cold-start distortion or corpus overfitting:

1. **[Independent Audit Benchmarks (30 December 2026)](#independent-audit-benchmarks-30-december-2026).** Measured on the published `v0.1.0-beta.2` release binaries across **711 fresh unseen PDFs**, **572 known web and government PDFs**, **12 long 100-page books**, **5,200 newly damaged files**, and **16 hostile DoS files**. The audit also tested **254 web text files**, **15 scientific papers**, **57 redaction hiding places**, **21 signature tests**, **120 fresh TeX Live EPS files**, and the full `veraPDF` corpus.
2. **[Continuous CI Regression Gates](#continuous-ci-regression-gates).** Automated checks run on every push to `main`. They cover the 1,017-PDF 72-DPI page-1 wild-corpus gate, full public `veraPDF` accuracy ratchet, `ci-bench` microbenchmark, 53-file SHA-256 parity, `qpdf`, `pdfsig`, `veraPDF 2b` visible-signature validation, fuzz-smoke, soak, and consumer example builds.

!!! info "Benchmark Freshness & Version Transparency"
    Every measurement below states the exact RuPDF version tested (`v0.1.0-beta.2`, audited on 30 December 2026, alongside `v0.1.0-beta.1` where re-measured on the same host). Findings from this audit guided `v0.1.0-beta.3` fixes (`T-01`–`T-16`), and future releases will be evaluated on a separate held-out corpus split. See [Known Limits](../reference/known-limits.md) for platforms and features outside this audit's scope.

<div class="rupdf-stats">
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">19.8 s &middot; 9.90 s</span>
    <span class="rupdf-stat-label"><strong><code>beta.2</code> speed:</strong> <code>19.8 s</code> on 1,200 book pages (vs <code>23.2 s</code> PDFium, <code>23.4 s</code> MuPDF) and <code>9.90 s</code> per-file on 40 mixed PDFs.</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">2.69 s &middot; 97.98%</span>
    <span class="rupdf-stat-label"><strong><code>beta.2</code> scale &amp; text:</strong> <code>2.69 s</code> on 8 threads vs MuPDF CLI <code>8.51 s</code>, plus <code>97.98%</code> web text word recall (highest of 10 tools).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">0 / 5,200</span>
    <span class="rupdf-stat-label"><strong><code>beta.2</code> stability:</strong> <code>0</code> crashes and <code>0</code> hangs across 5,200 newly damaged PDFs (<code>4,521</code> opened, <code>679</code> refused, hayro crashed on <code>1,001</code>).</span>
  </div>
  <div class="rupdf-stat-card">
    <span class="rupdf-stat-value">965 / 1,333</span>
    <span class="rupdf-stat-label"><strong><code>beta.2</code> PDF/A &amp; signing:</strong> <code>72%</code> full <code>veraPDF</code> PDF/A recall (<code>8%</code> FP), <code>21/21</code> signature agreement with <code>pyHanko</code>, and <code>beta.3</code> redaction hardening.</span>
  </div>
</div>

---

## Independent Audit Benchmarks (30 December 2026)

**Test environment:** Published RuPDF `v0.1.0-beta.2` release binaries (commit `1d2fb70`, `#![forbid(unsafe_code)]`), measured 30 December 2026 on an AMD Ryzen 7 6800H running Ubuntu 26.04 under WSL. All tools ran on identical files at `150 DPI` with one thread unless noted and uncompressed raster output. Because host frequency was faster than on 29 December, `v0.1.0-beta.1` was re-measured on the same day for direct comparison.

**Versions compared:** Raster comparisons ran [MuPDF 1.28.7](https://github.com/ArtifexSoftware/mupdf-downloads/releases/tag/1.28.7), [PDFium 162.0.8230](https://github.com/bblanchon/pdfium-binaries), Poppler `26.01.0`, Xpdf `4.06`, and hayro `0.10`. Text, redaction, rewrite, signing, and conformance checks added PyMuPDF `2.3`, pypdf `7.4.2`, PDFBox `3.0.8`, `pdf_oxide`, `pdfminer`, `pdf-extract`, `qpdf 12.4.4`, `pyHanko 0.38.2`, and `veraPDF`.

### 1. Rendering Speed, Start-Up & Memory (`v0.1.0-beta.2`)

Two real-world scenarios produce different rankings, so both are reported side by side:

- **Program kept running (work only):** Subtracts per-process start-up time, representing a long-running server or desktop app that loads the library once.
- **One program start per file:** Subtracts nothing, representing shell scripts and short-lived CLI invocations.

#### 40 Mixed Files (&le;8 Pages Each) & 12 Long Books (1,200 Pages), 150 DPI

| Engine | 40 Mixed (Work Only) | 40 Mixed (1 Start/File) | 12 Long Books (Work Only) | Typical / Peak RAM (Mixed) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.2`** | `9.65 s` | **`9.90 s`** | **`19.8 s`** | `30 MB` / `74 MB` |
| RuPDF `beta.1` | `10.94 s` | `11.16 s` | `22.4 s` | — |
| PDFium `162.0` | **`9.08 s`** | `11.49 s` | `23.2 s` | `24 MB` / `34 MB` |
| MuPDF `1.28.7` | `10.17 s` | `10.36 s` | `23.4 s` | `24 MB` / `48 MB` |
| hayro `0.10` | `11.70 s` | `11.82 s` | `34.4 s` | — |

Because totals can be shaped by a few heavy files, per-file ratios (with 95% confidence ranges) show typical file-by-file standing. Below `1.00` means RuPDF `beta.2` is faster:

| RuPDF `beta.2` Against | 40 Mixed (Work Only) | 40 Mixed (1 Start/File) | 12 Books (Start Included) |
|---|---:|---:|---:|
| RuPDF `beta.1` | `0.91` | `0.91` (`0.87–0.95`) | `0.92` |
| PDFium `162.0` | `0.95` (`0.88–1.04`) | **`0.77`** | **`0.78`** |
| MuPDF `1.28.7` | `1.04` (`0.95–1.14`) | `1.05` (`0.95–1.15`) | `0.98` (`0.81–1.13`) |

*(On mixed files, the top three engines are statistically tied when kept running. For per-file CLI scripts, RuPDF `beta.2` and MuPDF tie while PDFium is slower. On long books, RuPDF `beta.2` has the lowest total (`19.8 s`), beats PDFium consistently, and stays near a tie with MuPDF (`5` of `12` books faster).)*

#### Threads, Start-Up & Text Speed (`v0.1.0-beta.2`)

| Engine | 300 Pages (1 Thread) | 300 Pages (8 Threads) | Start (Blank Page) | Start (Standard PDF Font) | Text Speed (40 Files) |
|---|---:|---:|---:|---:|---:|
| **RuPDF `beta.2`** | `7.29 s` | **`2.69 s`** | `6 ms` | `9.5 ms` | `2.16 s` |
| RuPDF `beta.1` | `7.69 s` | `2.75 s` | `5 ms` | `9 ms` | `2.22 s` |
| MuPDF `1.28.7` | `10.2 s` | `8.51 s` *(CLI only)* | `5 ms` | `12.5 ms` | **`2.06 s`** |
| PDFium `162.0` | — | Single-threaded | **`2.7 ms`** | `82 ms` | `3.92 s` |
| Poppler `26.01.0` | — | — | `19 ms` | `42 ms` | `2.11 s` |
| Xpdf `4.06` | — | — | `30 ms` | `33 ms` | `2.45 s` |

!!! note "CLI vs Library Parallelism & System Font Lookup (`T-06`)"
    The 8-thread benchmark compares the **MuPDF command-line tool (`mutool`)** against `rupdf draw`. `mutool` parallelizes band painting within a page rather than scheduling whole pages across threads. An application calling the MuPDF C library directly can dispatch separate pages across threads using independent `fz_context` handles. Separately, "Standard PDF Font" above uses RuPDF's bundled Base 35 fonts. In `v0.1.0-beta.2`, an eager on-disk scan for other missing host fonts caused 10 to 15 second cold delays (`T-06`). Version `v0.1.0-beta.3` eliminates that stall by restoring lazy per-family lookup with no default home-folder writes.

#### Order-of-Magnitude Comparison Against Ghostscript, pdf.js & PDFBox (`beta.1`, 28 Dec Audit)

Not re-timed on 30 December. Included for reference against interpreter, browser-JS, and JVM engines on the 24-file work-only subset:

| Engine | 24-File Total (Work Only) | Per-File Ratio (RuPDF / Engine) | Typical RAM | Peak RAM |
|---|---:|---:|---:|---:|
| **RuPDF `beta.1`** | **`7.4 s`** | `1.00x` | **`32 MB`** | **`76 MB`** |
| Ghostscript `10.08.0` | `19.6 s` | **`0.33x`** (~3.0&times; faster) | `39 MB` | `79 MB` |
| pdf.js `6.5.438` | `33.2 s` | **`0.18x`** (~5.6&times; faster) | `514 MB` | `603 MB` |
| PDFBox `3.0.8` | `44.7 s` | **`0.14x`** (~7.1&times; faster) | `247 MB` | `332 MB` |

---

### 2. Visual Rendering Accuracy (`v0.1.0-beta.2` & `v0.1.0-beta.3` CMYK Fix)

A page counts against an engine **only when all other compared engines agree with each other and that engine stands alone**:

| Engine | 711 Fresh Unseen Files (TeX Live & Local Docs) | 572 Known Web & Government Files |
|---|---:|---:|
| Xpdf `4.06` | `0.00%` | `0 / 956` (`0.00%`) |
| PDFium `162.0` | `0.00%` | `2 / 967` (`0.21%`) |
| hayro `0.10` | `0.00%` | `2 / 957` (`0.21%`) |
| RuPDF `beta.1` | *(0 of the 15 `beta.2` pages)* | `2 / 952` (`0.21%`) |
| Poppler `26.01.0` | `0.31%` (`3` pages) | `15 / 973` (`1.54%`) |
| **RuPDF `beta.2`** | **`1.59%` (`15 / 945` pages)** | **`4 / 952` (`0.42%`)** |
| MuPDF `1.28.7` | `1.64%` (`16` pages) | `4 / 965` (`0.41%`) |

!!! warning "Transparent Note on `beta.2` Light CMYK Tint Regression (`T-02`, Fixed in `beta.3`)"
    All 15 standalone outlier pages in `v0.1.0-beta.2` on the 711 fresh files stemmed from linear CMYK tint mixing (14 logos from one LaTeX package plus one Adobe drawing). The 4 outliers on the 572 known files shared the same cause. Full inks improved (`0.3` off vs `5.6` in `beta.1`) and greys improved (`1.5` off vs `8.0`), but light tints worsened (`7.4` off vs `5.7`). Version `v0.1.0-beta.3` replaces linear mixing with a calibrated 16-corner coated-paper colorimetric model and dot-gain curves (`< 2.0` average error across 500 patches) while preserving embedded ICC profile precedence.

---

### 3. Text Extraction Accuracy (`v0.1.0-beta.2` & `beta.3` Order Refinement)

| Engine | 254 Web Files (Words) | 254 Web Files (With Order) | 15 Papers (Words) | 15 Papers (With Order) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.2`** | **`97.98%`** | `92.02%` | `94.35%` | `94.46%` |
| PDFium `162.0` | `97.85%` | **`98.22%`** | `94.28%` | `98.06%` |
| pypdf `7.4.2` | `97.38%` | `98.11%` | *(timed out)* | *(timed out)* |
| RuPDF `beta.1` | `97.22%` | `90.20%` | `94.35%` | `92.40%` |
| Poppler `26.01.0` | `97.14%` | `89.62%` | `94.75%` | `93.72%` |
| PDFBox `3.0.8` | `97.14%` | `97.97%` | `95.31%` | `98.17%` |
| MuPDF `1.28.7` | `97.11%` | `97.93%` | `94.13%` | **`98.17%`** |
| Xpdf `4.06` | `96.78%` | `89.60%` | `95.71%` | `95.60%` |
| `pdf_oxide` | `96.69%` | `91.56%` | **`96.06%`** | `97.11%` |
| `pdfminer` | `96.03%` | `88.92%` | *(timed out)* | *(timed out)* |
| `pdf-extract` | `93.00%` | `94.90%` | *(timed out)* | *(timed out)* |

*(The 254 web files guided `beta.2` text repairs, so `97.98%` reflects a known set. On the 711 fresh files, RuPDF agreed with the other engines on `97.9%` of words. Because `beta.2` rejected content-stream order on a single backward jump, `v0.1.0-beta.3` excludes headers, footers, and narrow side notes and switches on transition ratio instead (`T-11`).)*

---

### 4. Hostile & Damaged Files (`v0.1.0-beta.2` & `beta.3` Hardening)

**5,200 newly corrupted real-world PDFs (30 December 2026):**

| Engine | Opened (of 5,200) | Refused Cleanly | Crashed | Hung (>15 s) |
|---|---:|---:|---:|---:|
| **RuPDF `beta.2`** | **`4,521`** | `679` | **`0`** | **`0`** |
| hayro `0.10` | `4,199` | `0` | `1,001` | **`0`** |
| MuPDF `1.28.7` | `3,123` | `2,075` | **`0`** | `2` |
| PDFium `162.0` | `3,026` | `2,170` | **`0`** | `4` |
| Poppler `26.01.0` | `2,872` | `2,316` | `3` | `9` |

!!! note "Honest Caveat on Damaged-File Recovery (`T-15`)"
    "Opened" does not guarantee visible content. Among 260 damaged files that RuPDF `beta.2` opened while MuPDF and PDFium refused them, **94 (`36%`) rendered blank** even though the undamaged original was not blank. RuPDF printed an explicit warning in **all 260 cases**, and passing `--strict-warnings` exits with code `3` so automated pipelines can reject degraded recoveries immediately.

**16 adversarial DoS files (honest status across `beta.1`, `beta.2`, and `beta.3`):**

- **Peak draw memory:** RuPDF capped at **`532 MB`** vs PDFium **`5.1 GB`**.
- **3 KB nested Form XObject bomb:** Reduced from `11.4 s` / `2.9 GB` in `beta.1` to **`0.02 s`** in `beta.2`. Because `beta.2` applied the `4,096` cap to flat repeated symbols too, 5,000-point matplotlib scatter plots failed (`T-01`). Version `v0.1.0-beta.3` splits flat top-level calls (`1,000,000` default, overridable via `--max-form-expansions`) from nested expansions (`4,096`).
- **60,000&times;60,000 pixel image bomb:** Reduced to **`42 ms`**, and `--timeout 5` halts runaway jobs cleanly after 5 to 6 seconds.
- **10,000 stacked transparency layers & 2M short vector lines (`T-14`):** In `v0.1.0-beta.2`, the 10,000-layer file took **`16 s`** before refusal (down from `>20 s` in `beta.1`). The 2-million-line file still exceeded **`20 s`**. Version `v0.1.0-beta.3` tightens stacked transparency caps, allocates empty layers lazily, and adds a fast sub-2px segment path, though servers handling untrusted uploads should still set `--timeout <secs>`.

---

### 5. PDF/A, Redaction, Signatures, Saving & EPS (`v0.1.0-beta.2` & `beta.3` Fixes)

| Quality / Security Dimension | `v0.1.0-beta.2` Audit Result (30 Dec) | `v0.1.0-beta.3` Fixes & Comparison Notes |
|---|---|---|
| **PDF/A & PDF/UA (`veraPDF` corpus)** | **`965 / 1,333`** PDF/A faults caught (`72%`, `68 / 832` = `8%` FP). PDF/UA-1 `49 / 156` (`1 / 141` FP), PDF/UA-2 `30 / 84` (`1 / 54` FP). | Up from `41%` PDF/A recall on 29 Dec. Of 47 files converted as valid by `beta.2`, `veraPDF` accepted `42`. Version `beta.3` adds converter self-verification, top missed PDF/A and PDF/UA rules (`T-05`), and embedded signature appearance fonts (`T-04`). |
| **Redaction thoroughness (39 older + 18 new places)** | `/AF` leak fixed. `34 / 39` older secrets removed + `3` refused (vs PyMuPDF `19 / 39`). Audit found **3 silent leaks** among 18 new places. | `v0.1.0-beta.3` closes all 3 newly tested silent leaks (link destination names, stream-valued form `/V`, JPEG `COM`/EXIF/IPTC comments), scrubs OCG layer names, page labels, and Latin-1 attachments, and expands post-save scanning across every string, name, decoded stream, and raw image stream (`T-03`). |
| **Signature tampering detection (21 files)** | **`21 / 21` judged accurately** (`16/16` tampered caught, `5/5` valid) | Matched `pyHanko 0.38.2` in every case. Visible signatures now preserve PDF/A-2b (`T-04`). |
| **Lossless rewrite fidelity (567 files, 6 modes)** | **`567 / 567` readable**, zero lost pages, smallest size **`88.9%`** of original | Two files changed slightly under `clean -S` font subsetting (`T-16`). Version `beta.3` preserves Greek and math `/ToUnicode` mappings (`ω`, `′`). |
| **EPS reading (`DocumentFormat::Eps`)** | **`63 / 63`** older files opened (`48` match Ghostscript). **`65 / 120`** fresh TeX Live EPS files opened. | Version `beta.3` adds PostScript `/Separation` color spaces and multi-source `colorimage` (`T-12`), covering up to 35 of the 55 previously refused TeX Live files. |

!!! info "Independent Benchmark Caveats"
    Measured on a single x86_64 machine (Ryzen 7 6800H, Ubuntu 26.04/WSL) on predominantly English documents. Differences under ~5 to 10% are within measurement noise. See [Known Limits](../reference/known-limits.md) for untested platforms and features. For legally binding PDF/A archival certification, continue running external **[`veraPDF`](https://verapdf.org/)** alongside RuPDF.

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

### Gate B: 24-Cell CI Cold-Process Microbenchmark (`rupdf-parity ci-bench`)

CI runs `rupdf-parity ci-bench` on **6 small multi-page fixtures** (pages 1–3, 150 DPI, 5 cold-process runs per cell) enforcing `--max-median-ratio 1.15` and `--max-single-ratio 2.5` to catch speed regressions on pull requests.

!!! warning "Start-Up & Font-Scan Caveat for Cold-Process CI Numbers"
    Because `ci-bench` spawns a fresh CLI process for short 3-page documents, short cells are strongly influenced by process start-up (`2.7 ms` PDFium, `5–6 ms` RuPDF/MuPDF). One-time host font scanning on unembedded standard fonts (`82 ms` PDFium vs `9.5 ms` RuPDF and `12.5 ms` MuPDF) also skews short cells. **Do not extrapolate cold-process small-file ratios to steady-state server throughput.** Use the [30 December work-only and per-file tables](#1-rendering-speed-start-up-memory-v010-beta2) above for engine-to-engine comparisons.

### Gate C: Full `veraPDF` Corpus Ratchet, Parity, Fuzz & Consumer Example Checks

| CI Gate | Scope | Verified Mechanism |
|---|---|---|
| **Full Public `veraPDF` Corpus Ratchet (`verapdf-accuracy`)** | Full 2,475-file [`veraPDF/veraPDF-corpus`](https://github.com/veraPDF/veraPDF-corpus) (`PDF_A-1b`, `PDF_A-2b`, `PDF_A-4`, `PDF_UA-1`, `PDF_UA-2`) | Enforces tight monotonic floors (`--min-tp 1000 --max-fp 58 --min-recall 0.66 --max-fp-rate 0.061`) in `.github/workflows/ci.yml` so PDF/A and PDF/UA detection can only improve. |
| **External `veraPDF 2b` + Visible Signature Check** | `rupdf pdfa --level 2b` followed by `rupdf sign --visible` | Validates both the converted PDF/A-2b file and the visibly signed output with external `veraPDF --flavour 2b` in CI (`T-04`). |
| **53-File SHA-256 Parity (`ci-report --dpi 150`)** | 53 external files + encrypted + 18 damaged + 6 Office docs | `50/50` planted mutations, `45/45` 3-way page counts, `104/104` floor ratchet, `6/6` Office superset (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`). |
| **Structural & Linearization Validation (`qpdf`)** | Output of `bake`, `clean`, `clean -l`, `clean-gz`, `merge`, `poster`, `trim` | `qpdf --check` &amp; `qpdf --check-linearization` automated in CI. |
| **External Signature Verification (Poppler `pdfsig`)** | PAdES SHA-256 signed PDF written by RuPDF | `Signature is Valid.` |
| **Parser Fuzz-Smoke & Multi-Format Soak** | 2,500 deterministic iterations across all 13 parser categories + 1,000 mixed-format docs | **`0` panics, `0` timeouts, `0` broken valid docs**. |
| **Binding & Docs Consumer Smoke Tests** | C11, C++20 (`doc.page(0)`), Python (`pyrupdf`), Java auto-extract JAR, `@rupdf/wasm` `npm pack`, plus Debian 12 release smoke tests | Verifies documented examples and end-user packages on every CI and release run. |

---

## Safe-Rust Rasterizer Architecture Notes

RuPDF achieves C/C++-class rendering throughput under `#![forbid(unsafe_code)]` via safe-Rust optimizations across `rupdf-render`, `rupdf-color`, `rupdf-font`, `rupdf-pdf`, and `rupdf-cli`:

1. **Row-bucketed rasterizer & fixed-point DDA.** Buckets edge cells per scanline row, fast-paths axis-aligned rectangles and sub-2px short segments, and skips clipped-out outlines before flattening. Hot coverage and blit loops operate over fixed-width safe slices for LLVM auto-vectorization.
2. **Direct 1-bit bitmap downsampling & precomputed tiling patterns.** Downsamples packed 1-bit scans via `u64::count_ones()` without 7&times; byte expansion, and precomputes axis-aligned repeating tiling patterns once per row set.
3. **Lazy dirty-rect transparency layers & clipped shading meshes.** Allocates transparency backing buffers lazily on first non-empty draw, composites only painted bounding boxes, and clips oversized Gouraud/Coons/Tensor triangles to the page before scanline filling.
4. **Calibrated CMYK LUT & lazy host font lookup.** Evaluates coated-paper CMYK tints through a calibrated 16-corner colorimetric model, caches recent ICC conversions, and looks up missing host fonts lazily by family without scanning all system fonts or writing default files to `$HOME`.
5. **Per-thread pixmap reuse & heavy-page-first scheduling.** Gives each worker thread a reusable `Pixmap` buffer and schedules heavy pages first. Tail heavy pages split into bands across idle threads while finished pages stream to `stdout` in order.
