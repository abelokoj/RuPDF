# Known Limits & Beta Boundaries

RuPDF is currently in **public beta (`0.1.x`)**. It is ready for evaluation, rendering, text and table extraction, format conversion, and workflows where outputs are verified. It is **not** yet recommended as the sole tool for legally binding archival certification without external validation.

This page collects every known limit, untested surface, and disk-write behavior in one place so you can judge fit accurately before adopting RuPDF.

---

## Archival Compliance (`PDF/A` & `PDF/UA`)

- **Built-in checks are not a legal substitute for `veraPDF`.** In the 30 December 2026 audit (`v0.1.0-beta.2`), RuPDF detected `965 / 1,333` (`72%`) faulty PDF/A files across the `veraPDF` corpus (`68 / 832` = `8%` false alarms), plus `79 / 240` PDF/UA faults. Version `v0.1.0-beta.3` adds converter self-verification and additional rules, reducing false passes. For legally binding archival compliance, run external [`veraPDF`](https://verapdf.org/) alongside RuPDF.
- **Public API stability.** Rust crate APIs (`rupdf`, `ruoffice`) and binding surfaces may still see minor breaking adjustments prior to `1.0.0`.

---

## Redaction Boundaries

Version `v0.1.0-beta.3` closes the three silent redaction leaks identified in the 30 December audit (link destination names, stream-valued AcroForm `/V` fields, and JPEG `COM`/EXIF/IPTC comments). It also scrubs OCG layer names, page labels, and Latin-1 text attachments under `--scrub-attachments`, and scans the rewritten PDF on disk before exiting `0`.

Three structural limits still apply:

- **Text drawn as vector outlines.** If a PDF converts characters into raw Bezier paths rather than glyph operators, string or regex redaction cannot locate those shapes. Redact those regions with `--rect <page:x0,y0,x1,y1>` or rasterize the page first.
- **Binary embedded attachments.** RuPDF does not parse inside attached `.docx`, `.zip`, `.gz`, or nested `.pdf` files during redaction. Instead, it warns about uninspected attachments and exits with code `3` unless you remove them with `--scrub-attachments`.
- **Shared raster image XObjects.** When a single image XObject is placed on multiple pages, scrubbing pixels inside it affects every page referencing that image. RuPDF emits an explicit warning whenever this occurs.

---

## Format & Damaged-File Limits

- **Damaged PDF recovery.** Opening a corrupt PDF does not guarantee visible content. Across 260 damaged files that only RuPDF opened (`v0.1.0-beta.2`), `94` (`36%`) rendered blank pages while emitting an explicit warning. Pass `--strict-warnings` in automated pipelines so degraded recoveries fail with exit code `3`.
- **EPS PostScript subset.** `DocumentFormat::Eps` implements a bounded pure-Rust PostScript graphics subset. Version `v0.1.0-beta.3` adds `/Separation` color spaces and multi-source `colorimage`, expanding TeX Live EPS coverage beyond the `65 / 120` files opened in `beta.2`. Files relying on encrypted `eexec` Type 1 fonts or arbitrary PostScript programs still fail cleanly while naming the unsupported operator.
- **AVIF images.** AVIF files are recognized and probed for ISOBMFF metadata, but compressed AV1 pixel decoding is not implemented yet. Decoding returns `Unsupported` and emits a CLI warning.
- **DjVu bitonal layers.** `Sjbz` JB2 bitonal layers in DjVu files return `Unsupported`.
- **`aes-256-gcm` interoperability.** AES-256-GCM (ISO/TS 32003) is a newer PDF 2.0 extension that many third-party viewers cannot open yet. Use the default `aes-256` (`-E aes-256`) whenever broad viewer compatibility matters.

---

## Resource Limits & Pathological Files

- **Form XObject caps.** Version `v0.1.0-beta.3` allows up to `1,000,000` flat top-level Form XObject placements per page so large scatter plots and maps render cleanly. Nested Form XObjects stay capped at `4,096` to stop exponential 3 KB bombs in milliseconds. Override flat limits with `--max-form-expansions <N>` if a CAD or cartographic file needs more.
- **Extreme vector and transparency stress files.** Hostile synthetic files with millions of tiny vector strokes or thousands of stacked transparency layers can still take several seconds on a single CPU thread. Always pass `--timeout <secs>` (or configure `CancelToken` in library code) when processing untrusted uploads on a server.
- **Font subsetting edge cases.** `clean -S` re-subsets embedded fonts. Version `v0.1.0-beta.3` fixes `/ToUnicode` symbol loss (`ω`, `′`) found on 1 of 567 audited files, though re-subsetting unusual legacy encodings should still be checked visually when fidelity is critical.

---

## Packaging, Signing & Untested Surfaces

- **Unsigned Windows binaries.** Windows `.exe` and `.msi` packages embed Win32 `VERSIONINFO` metadata and release dates, but they are not Authenticode-signed during the beta cycle. Windows SmartScreen may show a warning before running downloaded binaries. Verify every file against `SHA256SUMS.txt` on the release page.
- **Package registries not live yet.** Crates.io (`rupdf`, `ruoffice`), PyPI (`pyrupdf`), npm (`@rupdf/wasm`), NuGet (`RuPDF`), and Maven Central packages are distributed via [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) and Git tags during beta. Do **not** install `rupdf` from PyPI, as that name belongs to an unrelated project.
- **Platforms and features not covered by the independent audit.** The 30 December 2026 audit measured x86_64 Linux (Ubuntu 26.04/WSL) and Windows binaries on predominantly English documents. Apple macOS, Android, iOS, 32-bit, and ARM builds are verified in CI but were not benchmarked independently. Right-to-left and CJK text groups, OCR, XFA, PDF/X, templates, document comparison, and interactive desktop viewer printing were also outside that audit's scope.

---

## Files RuPDF Writes to Disk

RuPDF runs fully offline and writes only to output paths you explicitly specify (`-o`, `--diff-dir`, `--index`), with two documented exceptions:

| Surface | Path Written | Behavior & Control |
|---|---|---|
| **Java standalone JAR (`rupdf-java`)** | `<java.io.tmpdir>/rupdf-native/<version>-<sha16>/<libname>` | On first load, extracts the matching bundled JNI library (for example `%TEMP%\rupdf-native\...` on Windows) and verifies size and SHA-256 on subsequent runs. Reuses the same cached file across runs so temp libraries do not accumulate. Override with `-Drupdf.library.path=<dir>` to load a pre-installed shared library without extracting. |
| **System font index (opt-in only)** | Path set in `RUPDF_FONT_CACHE_PATH` | Starting in `v0.1.0-beta.3`, RuPDF writes **nothing** to your home folder by default. Set `RUPDF_FONT_CACHE_PATH=<file>` only if you explicitly want to persist discovered host font metadata between runs. |

See [Troubleshooting](../guides/troubleshooting.md) for concrete fixes when you encounter any of these boundaries.
