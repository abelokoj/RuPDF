# Security & Safety Model

Untrusted documents (PDFs, Office archives, fonts, images, and embedded scripts) are one of the highest-risk attack surfaces in software. RuPDF treats adversarial input handling as a primary architectural invariant rather than an afterthought.

---

## Compile-Time Memory Safety (`#![forbid(unsafe_code)]`)

RuPDF's root `Cargo.toml` enforces workspace-wide safety lints inherited by all **20 workspace crates** (including `ruoffice`):

```toml
[workspace.lints.rust]
unsafe_code = "forbid"
unsafe_op_in_unsafe_fn = "forbid"
unreachable_pub = "deny"
private_interfaces = "deny"
keyword_idents_2024 = "forbid"
```

Every parser executes in 100% safe Rust, covering PDF syntax, XRef recovery, stream filters, and 15+ image codecs. Safe parsers also handle OpenType/CFF/Type 1 fonts, ICC profiles, archives (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`), XML/HTML/CSS/XFA, barcodes, and OCR neural layers. This eliminates out-of-bounds reads, heap overflows, use-after-free, double-free, and data races inside the engine.

---

## Zero C/C++ Build Policy (`cargo deny`)

RuPDF's `deny.toml` enforces a strict zero-C/C++ supply-chain gate in CI across all six target triples (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, and `wasm32-unknown-unknown`):

- `cmake` and `bindgen` are unconditionally **denied**.
- `cc` is **denied** for all core engine, CLI, MCP, and WebAssembly crates (permitted solely as a wrapper for Linux desktop Wayland windowing via `wayland-backend` inside `rupdf-viewer`).
- Unknown registries and git dependencies are **denied**, and all crate licenses are checked against an explicit allowlist.

---

## Cancellation and Resource Limits

Adversarial documents frequently attempt denial-of-service via zip bombs, recursive Form XObjects, 100,000 × 100,000 pixel images, or infinite JS loops. RuPDF bounds every stage with:

1. **`Limits` (`rupdf_core::Limits`).** Caps decoded streams (`max_decoded_stream`, default 512 MiB), image/page bitmaps (`max_bitmap`, default 512 MiB), and pre-allocation image dimensions and decompression ratios (`rupdf-render` and `rupdf-codec`). During page interpretation, RuPDF caps flat and nested Form XObject calls (`max_form_expansions` and `max_nested_form_expansions`, default `1,000,000` each) while capping repeated-ancestor exponential recursion at `4,096`. Display events (`max_events`, default `10,000,000`) and per-page characters (`max_chars`, default `5,000,000`) are bounded before allocation, alongside rasterizer coverage and segment budgets for crossing-line floods. Additional caps govern cache memory (`max_cache`, default 256 MiB), recursion depth (`max_depth`, default 256), sampled functions (`max_function_samples`, default 100 MiB), and JS execution (`max_script_steps` / `max_script_memory`). Tighten these freely for multi-tenant server workloads (e.g. 64 MiB bitmap cap, 64 nesting depth).
2. **`CancelToken` &amp; CLI `--timeout` (`rupdf_core::CancelToken`).** Atomic, `Send + Sync` cooperative cancellation checked inside stream decoders, page interpreters, rasterizer scanlines/tiles, text extractors, searchers, and PDF writers. Pass global `rupdf --timeout <secs>` on the CLI (or wire a deadline thread to `cancel.cancel()` in Rust) to enforce hard SLA deadlines cleanly.
3. **Strict warning escalation (`--strict-warnings`).** Blank/damaged recovery pages emit explicit diagnostics rather than failing silently, while unsupported formats such as AVIF return an explicit error. Enable `--strict-warnings` in server pipelines to fail fast.
4. **Zero silent network access.** Document opening, HTML/SVG/EPUB parsing, and OCR never make outbound HTTP requests. Remote I/O is strictly opt-in (`rupdf-viewer` HTTP URLs, `rupdf sign --tsa` / `--aia` / `--revocation`).

---

## Cryptography, Encryption & Permissions

- **Pure-Rust cryptography:** AES-128-CBC, AES-256-CBC (R6), AES-256-GCM (ISO/TS 32003), SHA-256/384/512, RSA, ECDSA, and PureEdDSA Ed25519 run in safe Rust (`rupdf-codec` + `rupdf-pdf`). PKCS#7/CMS, PKCS#12, X.509 `/PubSec`, and ISO/TS 32004 `/MAC` use the same pure-Rust stack.
- **SHA-256 signing default:** New PDF digital signatures always default to SHA-256 (`PAdES B-B`). SHA-1 is refused for new signatures and flagged with warnings during verification.
- **Credential hygiene:** Passwords in `OpenOptions` and `ViewerConfig` are redacted in `Debug` output. C# marshaling zeroes password buffers with `Marshal.ZeroFreeCoTaskMemUTF8`.
- **Permissions API & PDF/UA accessibility:** `Document::permissions()` exposes standard ISO 32000-2 access flags (`print`, `copy`, `modify`, `annotate`, `forms`, `accessibility`, `assemble`, `print_hq`). In `v0.1.0-beta.5`, `rupdf clean -P print` (and `Security::create` with `Permissions::ACCESSIBILITY`) preserves screen-reader access on restricted tagged PDFs.
- **Atomic file writes:** CLI write commands (`redact`, `clean`, `merge`, `pdfa`, `pdfua`, `tag`, `sign`) stage output to a sibling temporary file before atomic rename, refusing to leave partial or unverified outputs on disk.

---

## True Content-Stream Redaction Safety

Unlike superficial visual overlays, `rupdf redact` (`rupdf_pdf::protect::redact`):

- Removes redacted glyphs directly from rewritten content streams (`Tj`/`TJ`), preventing text copy or search recovery.
- Scrubs pixels inside raster images intersecting any redaction area, emitting a structured warning when a redacted image XObject is shared across pages. Whenever a PDF is redacted, RuPDF also strips JPEG `COM`, EXIF/XMP (`APP1`), `APP12`, and IPTC (`APP13`) metadata segments.
- Scrubs matching terms in destination names (`/Dest`, `/Dests`, `/Names/Dests`, `/A`), stream-valued AcroForm fields (`/V`, `/DV`, `/RV`), OCG layer names (`/OCProperties`), and page labels (`/PageLabels`). It also scrubs signature `/Reason`, article `/Title`, `/URI /Base`, and `/Collection` fields while normalizing wide letter spacing and soft hyphens (`U+00AD`).
- Removes intersecting annotations and reports any `uninspected_attachments` (including `/Names/EmbeddedFiles`, `/FileAttachment` annotations, and document/page `/AF` associated files) loudly in stderr and JSON while naming `rupdf attach --remove <name>`. Starting in `v0.1.0-beta.4`, passing `--scrub-attachments` removes **every** embedded attachment (text, Word/Office, zip, gzip, PDF, and image files). The command returns exit code `3` when zero matches are found (without `--allow-empty`) or when uninspected attachments remain.
- Runs a **mandatory post-save re-open verification scan** (`verify_redacted_bytes`) walking every PDF string, every non-standard PDF Name, decoded indirect streams, and raw embedded image streams. Non-standard names are checked across all dictionaries, arrays, and content streams. If any redacted term survives, the CLI deletes the output file and fails with **exit code `1`** (refused), while exit code `3` indicates zero matches or uninspected attachments. See [Known Limits](known-limits.md#redaction-boundaries) for remaining boundaries such as vector-outline text and shared raster images.

---

## Sandboxing in JavaScript & MCP

| Surface | Sandbox Mechanism | Default Behavior |
|---|---|---|
| **PDF Form JavaScript (`rupdf-js`)** | `ScriptHost` trait + `RefusingHost` + step/memory meter | Refuses all host I/O and UI actions by default. The viewer requires explicit `JsConsentState` user opt-in. |
| **CLI Scripting (`rupdf run`)** | `FileAccess::Denied` (`--sandbox`) or `FileAccess::AllowedDirs` (`--allow-dir`), plus `--max-steps`, `--max-memory`, `--max-depth` | Canonicalizes paths and blocks traversal/escapes outside allowed directories. |
| **MCP Server (`rupdf-mcp`)** | `AllowedRoot` canonical path containment + symlink rejection (`resolve_path` & `resolve_output_path`) + `max_render_dpi` & `max_pages_per_call` | Empty `allowed_roots` fails closed. Rejects `..` traversal and live or dangling symlinks on both reads and writes. |

---

## Continuous Fuzzing & Soak Testing

RuPDF maintains **13 dedicated libFuzzer targets** under `fuzz/fuzz_targets/` covering every untrusted input parser:

| Fuzz Target | Coverage |
|---|---|
| `pdf_syntax` | PDF tokenizer, XRef tables/streams, repair, object parsing |
| `pdf_content` | Content-stream operators, inline images, graphics state |
| `pdf_filters` | Flate, LZW, Brotli, CCITT, JBIG2, ASCII85/Hex, predictors |
| `images` | All 15+ raster image decoders |
| `fonts_cmaps` | OpenType, TrueType, CFF, Type 1, Adobe CMaps |
| `icc_color` | ICC v2/v4 profile parsing and color conversion |
| `archives` | ZIP, TAR, RAR, 7z, CAB, CFB containers |
| `xml_html_css` | XML, HTML5, CSS parser and layout |
| `svg_xps` | SVG paths/filters and XPS/OpenXPS packages |
| `ebooks_office` | EPUB, MOBI, FB2, DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX |
| `djvu_ofd_chm_legacy` | DjVu, OFD, CHM, RTF, EML, legacy DOC/XLS/PPT |
| `barcodes` | All 21 1D/2D barcode decoders |
| `js_guard` | Metered JS parser, step cap, memory cap, recursion guard |

In addition, every CI commit runs a deterministic **2,500-iteration fuzz-smoke gate** across all 13 parser categories (`0` panics) and a **1,000-document multi-format soak gate** (`0` broken valid docs, `0` panics, `0` timeouts).

---

## Files Written to Disk & Reporting Security Vulnerabilities

RuPDF runs fully offline and writes no default font cache file to your home folder as of `v0.1.0-beta.3`. See [Known Limits](known-limits.md#files-rupdf-writes-to-disk) for full details on optional `RUPDF_FONT_CACHE_PATH` and the deterministic Java native cache.

Please report suspected security vulnerabilities privately via **[GitHub Security Advisories](https://github.com/abelokoj/RuPDF/security/advisories/new)** (Private Vulnerability Reporting is enabled on this repository) rather than opening a public issue. See [`SECURITY.md`](https://github.com/abelokoj/RuPDF/blob/main/SECURITY.md) for supported versions, scope, and response timelines.
